//! Long work: jobs with an id, progress and cancel, and the threads that draw thumbnails.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;

use super::error::AppError;
use super::held;

/// Between two progress events of a job, but for its last step.
const PACE: Duration = Duration::from_millis(50);

/// What a job's listener is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobEvent {
    pub id: u64,
    pub kind: &'static str,
    pub done: usize,
    pub total: usize,
    pub item: String,
    /// The last event of the job.
    pub over: bool,
}

/// What a worker reports to between two units of work, and stops on `Break`.
#[cfg_attr(not(test), expect(dead_code, reason = "no command is a job yet"))]
pub trait Progress: Sync {
    fn step(&self, done: usize, total: usize, item: &str) -> ControlFlow<()>;
}

type Running = Arc<Mutex<BTreeMap<u64, Arc<AtomicBool>>>>;

/// The jobs that run.
#[derive(Default)]
pub struct Jobs {
    last: AtomicU64,
    running: Running,
}

#[cfg_attr(not(test), expect(dead_code, reason = "no command is a job yet"))]
impl Jobs {
    /// A new job, telling `sink` how far it is. It is over when dropped.
    pub fn start(&self, kind: &'static str, sink: impl Fn(&JobEvent) + Send + Sync + 'static) -> Job {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        held(&self.running).insert(id, cancel.clone());
        tracing::info!(job = id, kind, "job started");
        Job { id, kind, cancel, running: self.running.clone(), sink: Box::new(sink), last: Mutex::new((None, 0, 0)) }
    }
}

impl Jobs {
    /// Asks job `id` to stop. `false` when there is no such job any more.
    pub fn cancel(&self, id: u64) -> bool {
        held(&self.running).get(&id).map(|c| c.store(true, Ordering::SeqCst)).is_some()
    }
}

pub struct Job {
    id: u64,
    kind: &'static str,
    cancel: Arc<AtomicBool>,
    running: Running,
    sink: Box<dyn Fn(&JobEvent) + Send + Sync>,
    /// When the last event went, and how far the job was at its last step.
    last: Mutex<(Option<Instant>, usize, usize)>,
}

#[cfg_attr(not(test), expect(dead_code, reason = "no command is a job yet"))]
impl Job {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn tell(&self, done: usize, total: usize, item: &str, over: bool) {
        (self.sink)(&JobEvent { id: self.id, kind: self.kind, done, total, item: item.to_string(), over });
    }
}

impl Progress for Job {
    fn step(&self, done: usize, total: usize, item: &str) -> ControlFlow<()> {
        let due = {
            let mut last = held(&self.last);
            let due = done >= total || last.0.is_none_or(|t| t.elapsed() >= PACE);
            (last.1, last.2) = (done, total);
            if due {
                last.0 = Some(Instant::now());
            }
            due
        };
        if due {
            self.tell(done, total, item, false);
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
        held(&self.running).remove(&self.id);
        let (_, done, total) = *held(&self.last);
        tracing::info!(job = self.id, done, total, cancelled = self.cancel.load(Ordering::SeqCst), "job over");
        self.tell(done, total, "", true);
    }
}

/// Asks a running job to stop between two units of its work.
#[tauri::command]
pub fn cancel_job(id: u64, jobs: State<Jobs>) -> bool {
    jobs.cancel(id)
}

type Task = Box<dyn FnOnce() + Send>;

/// A few threads that take work in the order it comes.
pub struct Pool {
    send: mpsc::Sender<Task>,
}

impl Pool {
    pub fn new(threads: usize) -> Pool {
        let (send, take) = mpsc::channel::<Task>();
        let take = Arc::new(Mutex::new(take));
        for n in 0..threads.max(1) {
            let take = take.clone();
            let work = move || loop {
                let task = held(&take).recv();
                let Ok(task) = task else { break };
                task();
            };
            if let Err(e) = std::thread::Builder::new().name(format!("thumbnails-{n}")).spawn(work) {
                tracing::error!("a thumbnail thread did not start: {e}");
            }
        }
        Pool { send }
    }

    /// Runs `f` on one of the threads; a panic in it comes back as an error.
    pub async fn run<T: Send + 'static, E: Into<AppError>>(&self, f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, AppError> {
        let (out, mut back) = tauri::async_runtime::channel(1);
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
        self.send.send(task).map_err(broke)?;
        back.recv().await.unwrap_or_else(|| Err(broke("no answer")))
    }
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
#[cfg_attr(not(test), expect(dead_code, reason = "used as commands are converted"))]
pub async fn run_blocking<T: Send + 'static, E: Into<AppError> + Send + 'static>(f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(broke)?.map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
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
