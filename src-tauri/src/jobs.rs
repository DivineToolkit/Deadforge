//! Long work: jobs with an id, progress and cancel, and the threads that draw thumbnails.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::ops::ControlFlow;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::async_runtime::Receiver;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use super::error::{AppError, ErrorKind};
use super::{held, AppState};

/// Between two progress events of a job, but for its last step and a new total.
const PACE: Duration = Duration::from_millis(50);

/// How a job went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Failed,
    Cancelled,
}

/// What a job's listener is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobEvent {
    pub id: u64,
    pub kind: &'static str,
    pub done: usize,
    pub total: usize,
    pub item: String,
    /// How many bytes are done of all, where they are counted too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<(u64, u64)>,
    /// The last event of the job.
    pub over: bool,
    /// Said with the last event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
}

/// What a worker reports to between two units of work, and stops on `Break`.
pub trait Progress: Sync {
    /// `total` is 0 while it is not known.
    fn step(&self, done: usize, total: usize, item: &str) -> ControlFlow<()>;

    /// Whether to stop, where there is nothing new to tell.
    fn stopped(&self) -> bool {
        false
    }

    /// How many bytes are done of `_total`: told with the next step.
    fn bytes(&self, _done: u64, _total: u64) {}

    /// Between two pieces of one file: tells how far it is, and ends the work when asked to.
    fn still(&self) -> Result<(), AppError> {
        if self.stopped() {
            return Err(AppError::cancelled());
        }
        Ok(())
    }

    /// `step`, for work that ends with an error.
    fn go_on(&self, done: usize, total: usize, item: &str) -> Result<(), AppError> {
        if self.step(done, total, item).is_break() {
            return Err(AppError::cancelled());
        }
        Ok(())
    }
}

/// Nobody watches, and nobody stops it.
impl Progress for () {
    fn step(&self, _: usize, _: usize, _: &str) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}

/// The bytes of work that goes through all its files several times: each time is an equal share.
pub struct Passes<'a> {
    pub job: &'a dyn Progress,
    count: u64,
    total: Cell<u64>,
}

impl<'a> Passes<'a> {
    pub fn new(job: &'a dyn Progress, count: u64, total: u64) -> Passes<'a> {
        Passes { job, count, total: Cell::new(total) }
    }

    /// For a total that is known only later.
    pub fn set_total(&self, total: u64) {
        self.total.set(total);
    }

    /// Pass `pass`, the first is 0, has done `done` of its `of` bytes.
    pub fn at(&self, pass: u64, done: u64, of: u64) {
        let (done, of) = if of == 0 { (1, 1) } else { (done.min(of), of) };
        let (all, wide) = (self.total.get(), u128::from);
        let done = (wide(pass) * wide(of) + wide(done)) * wide(all) / (wide(self.count) * wide(of));
        self.job.bytes(done as u64, all);
    }
}

type Running = Arc<Mutex<BTreeMap<u64, Arc<AtomicBool>>>>;

/// The jobs that run.
#[derive(Default)]
pub struct Jobs {
    last: AtomicU64,
    running: Running,
}

impl Jobs {
    /// A new job, telling `sink` how far it is. It is over when dropped.
    pub fn start(&self, kind: &'static str, sink: impl Fn(&JobEvent) + Send + Sync + 'static) -> Job {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        held(&self.running).insert(id, cancel.clone());
        tracing::info!(job = id, kind, "job started");
        Job { id, kind, cancel, running: self.running.clone(), sink: Box::new(sink), last: Mutex::default(), outcome: None }
    }

    /// Asks job `id` to stop. `false` when there is no such job any more.
    pub fn cancel(&self, id: u64) -> bool {
        held(&self.running).get(&id).map(|c| c.store(true, Ordering::SeqCst)).is_some()
    }
}

/// A job's last step.
#[derive(Default)]
struct Last {
    /// When the last event went.
    told: Option<Instant>,
    done: usize,
    total: usize,
    item: String,
    bytes: Option<(u64, u64)>,
}

pub struct Job {
    id: u64,
    kind: &'static str,
    cancel: Arc<AtomicBool>,
    running: Running,
    sink: Box<dyn Fn(&JobEvent) + Send + Sync>,
    last: Mutex<Last>,
    /// Not known when the work broke off.
    outcome: Option<Outcome>,
}

impl Job {
    #[cfg(test)]
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Ends the job with what its work came to.
    pub fn end<T>(mut self, made: &Result<T, AppError>) {
        self.outcome = Some(match made {
            Ok(_) => Outcome::Done,
            Err(e) if e.kind() == ErrorKind::Cancelled => Outcome::Cancelled,
            Err(_) => Outcome::Failed,
        });
    }

    fn tell(&self, done: usize, total: usize, item: &str, outcome: Option<Outcome>) {
        let bytes = held(&self.last).bytes;
        (self.sink)(&JobEvent { id: self.id, kind: self.kind, done, total, item: item.to_string(), bytes, over: outcome.is_some(), outcome });
    }
}

impl Progress for Job {
    fn stopped(&self) -> bool {
        self.cancelled()
    }

    fn bytes(&self, done: u64, total: u64) {
        held(&self.last).bytes = Some((done, total));
    }

    fn still(&self) -> Result<(), AppError> {
        let (done, total, item) = {
            let last = held(&self.last);
            (last.done, last.total, last.item.clone())
        };
        self.go_on(done, total, &item)
    }

    fn step(&self, done: usize, total: usize, item: &str) -> ControlFlow<()> {
        if self.cancelled() {
            return ControlFlow::Break(());
        }
        let due = {
            let mut last = held(&self.last);
            let news = total != last.total || (total > 0 && done >= total && done != last.done);
            let due = news || last.told.is_none_or(|t| t.elapsed() >= PACE);
            (last.done, last.total, last.item) = (done, total, item.to_string());
            if due {
                last.told = Some(Instant::now());
            }
            due
        };
        if due {
            self.tell(done, total, item, None);
        }
        if self.cancelled() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let (done, total) = {
            let last = held(&self.last);
            (last.done, last.total)
        };
        let outcome = self.outcome.unwrap_or(Outcome::Failed);
        tracing::info!(job = self.id, done, total, ?outcome, "job over");
        self.tell(done, total, "", Some(outcome));
        // Only now: a cancel that finds no job means its end was told.
        held(&self.running).remove(&self.id);
    }
}

/// Asks a running job to stop between two units of its work.
#[tauri::command]
pub fn cancel_job(id: u64, jobs: State<Jobs>) -> bool {
    jobs.cancel(id)
}

type Task = Box<dyn FnOnce() + Send>;

/// Work no thread has taken yet.
#[derive(Default)]
struct Waiting {
    first: VecDeque<Task>,
    rest: VecDeque<Task>,
}

/// A few threads that take work in the order it comes, but for what goes first.
pub struct Pool {
    waiting: Arc<Mutex<Waiting>>,
    /// One for each waiting task.
    wake: mpsc::Sender<()>,
}

impl Pool {
    pub fn new(threads: usize) -> Pool {
        let (wake, woken) = mpsc::channel::<()>();
        let woken = Arc::new(Mutex::new(woken));
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        for n in 0..threads.max(1) {
            let (woken, waiting) = (woken.clone(), waiting.clone());
            let next = move || {
                held(&woken).recv().ok()?;
                let mut waiting = held(&waiting);
                waiting.first.pop_front().or_else(|| waiting.rest.pop_front())
            };
            let work = move || {
                while let Some(task) = next() {
                    task();
                }
            };
            if let Err(e) = std::thread::Builder::new().name(format!("thumbnails-{n}")).spawn(work) {
                tracing::error!("a thumbnail thread did not start: {e}");
            }
        }
        Pool { waiting, wake }
    }

    /// Runs `f` on one of the threads; a panic in it comes back as an error.
    pub async fn run<T: Send + 'static, E: Into<AppError>>(&self, f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, AppError> {
        answer(self.queue(false, f)?).await
    }

    /// Like `run`, but ahead of all that waits there.
    pub async fn run_first<T: Send + 'static, E: Into<AppError>>(&self, f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, AppError> {
        answer(self.queue(true, f)?).await
    }

    fn queue<T: Send + 'static, E: Into<AppError>>(
        &self,
        first: bool,
        f: impl FnOnce() -> Result<T, E> + Send + 'static,
    ) -> Result<Receiver<Result<T, AppError>>, AppError> {
        let (out, back) = tauri::async_runtime::channel(1);
        let task: Task = Box::new(move || {
            let made = match catch_unwind(AssertUnwindSafe(f)) {
                Ok(r) => r.map_err(Into::into),
                // The panic hook wrote it to the log, with its place.
                Err(panic) => {
                    Err(broke(panic.downcast_ref::<&str>().copied().or(panic.downcast_ref::<String>().map(String::as_str)).unwrap_or("panic")).already_logged())
                }
            };
            // Nobody waits any more when the command was dropped.
            let _ = out.try_send(made);
        });
        let mut waiting = held(&self.waiting);
        if first {
            waiting.first.push_back(task);
        } else {
            waiting.rest.push_back(task);
        }
        drop(waiting);
        self.wake.send(()).map_err(broke)?;
        Ok(back)
    }
}

async fn answer<T>(mut back: Receiver<Result<T, AppError>>) -> Result<T, AppError> {
    back.recv().await.unwrap_or_else(|| Err(broke("no answer")))
}

fn broke(cause: impl std::fmt::Display) -> AppError {
    AppError::internal("Deadforge could not finish this.").because(cause)
}

/// The pool every thumbnail is drawn on: one core stays for the rest of the app.
pub fn thumbnails() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool::new(std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1))))
}

/// Runs file or decode work off the threads that answer the page.
pub async fn run_blocking<T: Send + 'static, E: Into<AppError> + Send + 'static>(f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| broke(e).already_logged())?.map_err(Into::into)
}

/// Runs `work` as a job the page hears of as `job` events, off the threads that answer it.
pub async fn run<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    kind: &'static str,
    work: impl FnOnce(&State<AppState>, &Job) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let page = app.clone();
    let job = app.state::<Jobs>().start(kind, move |e| drop(page.emit("job", e)));
    let id = job.id;
    run_blocking(move || {
        let made = work(&app.state::<AppState>(), &job);
        job.end(&made);
        made
    })
    .await
    .map_err(|e| e.of_job(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dl_workspace::Blob;
    use std::sync::atomic::AtomicUsize;

    fn heard(events: &Arc<Mutex<Vec<JobEvent>>>) -> impl Fn(&JobEvent) + Send + Sync + 'static {
        let events = events.clone();
        move |e: &JobEvent| held(&events).push(e.clone())
    }

    #[test]
    fn a_job_reports_its_steps_and_ends() {
        let jobs = Jobs::default();
        let events = Arc::new(Mutex::new(Vec::new()));
        let job = jobs.start("test", heard(&events));
        let other = jobs.start("test", |_| ());
        assert_ne!(job.id(), other.id());
        assert_eq!(job.step(0, 2, "a"), ControlFlow::Continue(()));
        assert_eq!(job.step(2, 2, "b"), ControlFlow::Continue(()));
        let id = job.id();
        drop(job);
        let told: Vec<_> = held(&events).iter().map(|e| (e.id, e.done, e.total, e.item.clone(), e.over)).collect();
        assert_eq!(told, [(id, 0, 2, "a".into(), false), (id, 2, 2, "b".into(), false), (id, 2, 2, String::new(), true)]);
        assert!(!jobs.cancel(id), "a job that is over is gone");
        assert!(jobs.cancel(other.id()) && other.cancelled());
    }

    #[test]
    fn the_last_event_says_how_it_went() {
        let ended = |made: Option<Result<(), AppError>>| {
            let events = Arc::new(Mutex::new(Vec::new()));
            let job = Jobs::default().start("test", heard(&events));
            let _ = job.step(0, 3, "a");
            match made {
                Some(made) => job.end(&made),
                None => drop(job),
            }
            let told = serde_json::to_value(&*held(&events)).unwrap();
            assert_eq!(told[0], serde_json::json!({ "id": 1, "kind": "test", "done": 0, "total": 3, "item": "a", "over": false }));
            assert_eq!(told[1]["over"], true);
            told[1]["outcome"].as_str().unwrap().to_string()
        };
        assert_eq!(ended(Some(Ok(()))), "done");
        assert_eq!(ended(Some(Err(AppError::refused("no")))), "failed");
        assert_eq!(ended(Some(Err(AppError::cancelled()))), "cancelled");
        assert_eq!(ended(None), "failed", "a panic drops it");
    }

    #[test]
    fn a_job_is_there_to_cancel_until_its_end_is_told() {
        let jobs = Arc::new(Jobs::default());
        let (page, found) = (jobs.clone(), Arc::new(Mutex::new(Vec::new())));
        let sink = found.clone();
        let job = jobs.start("test", move |e| held(&sink).push((e.outcome, page.cancel(e.id))));
        let id = job.id();
        job.end(&Ok(()));
        assert_eq!(*held(&found), [(Some(Outcome::Done), true)]);
        assert!(!jobs.cancel(id));
    }

    #[test]
    fn a_new_total_is_told_at_once_and_a_full_one_once() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let job = Jobs::default().start("test", heard(&events));
        for (done, total) in [(0, 0), (0, 0), (0, 4), (1, 4), (4, 4), (4, 4)] {
            let _ = job.step(done, total, "");
        }
        // The other steps are told only when the machine is slow.
        let told: Vec<_> = held(&events).iter().map(|e| (e.done, e.total)).collect();
        assert_eq!(told[0], (0, 0));
        assert!(told.contains(&(0, 4)) && told.contains(&(4, 4)), "{told:?}");
    }

    #[test]
    fn bytes_move_while_one_file_is_worked_on() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let jobs = Jobs::default();
        let job = jobs.start("test", heard(&events));
        let passes = Passes::new(&job, 2, 100);
        passes.at(0, 0, 100);
        assert!(held(&events).is_empty(), "told with the step");
        job.go_on(0, 2, "big").unwrap();
        for (pass, done, of) in [(0, 100, 100), (1, 3, 6), (1, 9, 6), (1, 0, 0)] {
            passes.at(pass, done, of);
            std::thread::sleep(PACE);
            job.still().unwrap();
        }
        let told: Vec<_> = held(&events).iter().map(|e| (e.item.clone(), e.done, e.bytes.unwrap())).collect();
        assert_eq!(told, [0, 50, 75, 100, 100].map(|b| ("big".to_string(), 0, (b, 100))));
        jobs.cancel(job.id());
        assert_eq!(job.still(), Err(AppError::cancelled()));
    }

    #[test]
    fn a_stopped_job_tells_no_further_step() {
        let jobs = Jobs::default();
        let events = Arc::new(Mutex::new(Vec::new()));
        let job = jobs.start("test", heard(&events));
        jobs.cancel(job.id());
        assert_eq!(job.go_on(2, 2, "").unwrap_err().kind(), ErrorKind::Cancelled);
        assert!(held(&events).is_empty());
    }

    /// The pack stops between two files, and leaves the old file and nothing else.
    #[test]
    fn cancel_stops_the_packer_between_two_files() {
        let dir = std::env::temp_dir().join(format!("df-job-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("pak01_dir.vpk");
        std::fs::write(&out, b"old").unwrap();

        let jobs = Arc::new(Jobs::default());
        let stop = jobs.clone();
        // The user presses cancel as the second file comes.
        let job = jobs.start("pack", move |e| {
            if e.item == "f1.txt" {
                stop.cancel(e.id);
            }
        });
        let asked = AtomicUsize::new(0);
        let files = (0..100usize).map(|i| {
            let path = format!("f{i}.txt");
            // Past the pace, so each step is told.
            std::thread::sleep(PACE);
            if job.step(i, 100, &path).is_break() {
                return Err(AppError::cancelled());
            }
            asked.fetch_add(1, Ordering::Relaxed);
            Ok((path, Blob::from_static(b"x")))
        });
        let e = dl_workspace::write_pack(&out, files, |_, _| -> Result<(), AppError> { panic!("a cancelled pack is not placed") }).unwrap_err();

        assert_eq!((e.kind(), e.to_string().as_str()), (ErrorKind::Cancelled, "Cancelled."));
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert_eq!(std::fs::read(&out).unwrap(), b"old");
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["pak01_dir.vpk"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_page_can_cancel_a_job() {
        let app = tauri::test::mock_builder()
            .manage(Jobs::default())
            .invoke_handler(tauri::generate_handler![cancel_job])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let job = tauri::Manager::state::<Jobs>(&app).start("test", |_| ());
        let call = |id: u64| {
            let request = tauri::webview::InvokeRequest {
                cmd: "cancel_job".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: "http://tauri.localhost".parse().unwrap(),
                body: tauri::ipc::InvokeBody::Json(serde_json::json!({ "id": id })),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.to_string(),
            };
            tauri::test::get_ipc_response(&window, request).unwrap().deserialize::<bool>().unwrap()
        };
        assert!(call(job.id()) && job.cancelled());
        assert!(!call(job.id() + 1));
    }

    #[test]
    fn the_pool_runs_no_more_at_once_than_it_has_threads() {
        let pool = Arc::new(Pool::new(2));
        let now = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let all: Vec<_> = (0..8usize)
            .map(|i| {
                let (pool, now, most) = (pool.clone(), now.clone(), most.clone());
                tauri::async_runtime::spawn(async move {
                    pool.run(move || {
                        most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(20));
                        now.fetch_sub(1, Ordering::SeqCst);
                        Ok::<_, String>(i)
                    })
                    .await
                })
            })
            .collect();
        let got: Vec<usize> = all.into_iter().map(|h| tauri::async_runtime::block_on(h).unwrap().unwrap()).collect();
        assert_eq!(got, (0..8).collect::<Vec<_>>());
        assert!(most.load(Ordering::SeqCst) <= 2);
    }

    #[test]
    fn a_large_picture_goes_ahead_of_waiting_thumbnails() {
        let pool = Pool::new(1);
        let (go, held_up) = mpsc::channel::<()>();
        let order = Arc::new(Mutex::new(Vec::new()));
        let draw = |name: &'static str| {
            let order = order.clone();
            move || {
                held(&order).push(name);
                Ok::<_, String>(())
            }
        };
        // The one thread is busy until all wait.
        let busy = pool.queue(false, move || held_up.recv().map_err(|e| e.to_string())).unwrap();
        let mut all = vec![busy];
        for (first, name) in [(false, "small 1"), (false, "small 2"), (true, "large 1"), (false, "small 3"), (true, "large 2")] {
            all.push(pool.queue(first, draw(name)).unwrap());
        }
        go.send(()).unwrap();
        for back in all {
            tauri::async_runtime::block_on(answer(back)).unwrap();
        }
        assert_eq!(*held(&order), ["large 1", "large 2", "small 1", "small 2", "small 3"]);
    }

    #[test]
    fn a_panic_is_not_written_to_the_log_again_on_its_way_to_the_page() {
        let e = tauri::async_runtime::block_on(Pool::new(1).run(|| -> Result<(), String> { panic!("boom") })).unwrap_err();
        let text = crate::logging::heard(|| {
            serde_json::to_string(&e).unwrap();
            serde_json::to_string(&AppError::refused("another fault")).unwrap();
        });
        assert!(!text.contains("could not finish") && text.contains("another fault"), "{text}");
    }

    #[test]
    fn a_panic_in_a_worker_is_an_error_and_the_thread_lives_on() {
        let pool = Pool::new(1);
        let e = tauri::async_runtime::block_on(pool.run(|| -> Result<(), String> { panic!("boom") })).unwrap_err();
        assert_eq!((e.kind(), e.to_string().as_str(), e.cause()), (ErrorKind::Internal, "Deadforge could not finish this.", Some("boom")));
        assert_eq!(tauri::async_runtime::block_on(pool.run(|| Ok::<_, String>(1))), Ok(1));
        let e = tauri::async_runtime::block_on(run_blocking(|| Err::<(), _>("no VPK open"))).unwrap_err();
        assert_eq!(e.to_string(), "no VPK open");
    }
}
