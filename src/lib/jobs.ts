// Long backend work: what runs, how far it is, and how to stop it (see jobs.rs).
import { listen } from "./listen.ts";
import { useSyncExternalStore } from "react";
import { call, CallError, showError } from "./call.ts";
import { mb } from "./pack.ts";
import { grouped } from "./numbers.ts";

/** The `job` event, as the backend sends it. */
export type JobEvent = {
  id: number;
  kind: string;
  done: number;
  total: number;
  item: string;
  /** Done and all, where bytes are counted too. */
  bytes?: [number, number];
  over: boolean;
  /** With the last event. */
  outcome?: "done" | "failed" | "cancelled";
};

/** `ended`: the last event did not say how it went. */
export type Outcome = "done" | "ended" | "failed" | "cancelled";

export type Job = {
  id: number;
  kind: string;
  done: number;
  total: number;
  item: string;
  bytes?: [number, number];
  state: "running" | Outcome;
  /** Cancel was pressed. */
  stopping: boolean;
  /** Why it failed, as the command answered. */
  reason?: string;
  /** A page says itself that it ended this way. */
  said?: "cancelled" | "failed";
  /** Its page has not shown this end yet: the row does not go by itself. */
  held?: "cancelled" | "failed";
  since: number;
  endedAt: number | null;
};

/** What these do is seen on their page: only that they run or fail is said. */
const READS = new Set(["voice_open", "animations"]);
/** A shorter job never shows a bar. */
export const SHOW_AFTER = 400;
export const LINGER: Record<Outcome, number> = { done: 1500, ended: 1500, failed: 10000, cancelled: 5000 };

/** The command of a job answers this when it was cancelled. */
export const wasCancelled = (e: unknown) => String(e) === "Cancelled.";

const NAMES: Record<string, string> = { extract: "Extract", pack: "Pack", export: "Export", test: "Test in game",
  voice_open: "Read voicelines", voice_mute: "Delete voicelines", voice_replace: "Replace voicelines",
  animations: "Read animations", recolor: "Recolor", library: "Add mods" };
export const jobName = (kind: string) => NAMES[kind] ?? (kind.charAt(0).toUpperCase() + kind.slice(1)).replace(/[_-]+/g, " ");

export const countText = (done: number, total: number) =>
  total > 0 ? `${grouped(Math.min(done, total))} of ${grouped(total)}` : "";

/** A total of 0: the files are still being found. */
export const countLabel = (j: Job) => (j.bytes?.[1] ? `${mb(j.bytes[0])} of ${mb(j.bytes[1])}` : "") || countText(j.done, j.total) || (j.kind === "extract" ? "gathering" : "");

/** `null` while the total is not known. */
export const percent = (done: number, total: number) => (total > 0 ? Math.min(100, Math.floor((done / total) * 100)) : null);

/** Of a running job: by its bytes where they are known. */
export const share = (j: Job) => (j.bytes?.[1] ? percent(...j.bytes) : percent(j.done, j.total));

export const stateText = (j: Job) =>
  j.state === "failed" && j.reason
    ? `${jobName(j.kind)} failed: ${j.reason}`
    : `${jobName(j.kind)} ${{ running: "running", done: "done", ended: "finished", failed: "failed", cancelled: "cancelled" }[j.state]}.`;

const end = (j: Job, state: Outcome, now: number): Job => ({ ...j, state, item: "", endedAt: j.endedAt ?? now });

/** `jobs` after one event. */
export function reduce(jobs: Job[], e: JobEvent, now: number): Job[] {
  // The sidebar shows the Preload.
  if (e.kind === "cache") return jobs;
  const old = jobs.find((j) => j.id === e.id);
  // Nothing comes after the end.
  if (old && old.state !== "running") return jobs;
  // A step that was overtaken.
  if (old && !e.over && e.total === old.total && e.done < old.done) return jobs;
  let job: Job = old ?? { id: e.id, kind: e.kind, done: 0, total: 0, item: "", state: "running", stopping: false, since: now, endedAt: null };
  job = { ...job, done: Math.max(e.done, e.total === job.total ? job.done : 0), total: e.total, item: e.item, bytes: e.bytes };
  if (e.over) {
    const all = job.total > 0 && job.done >= job.total;
    job = end(job, e.outcome ?? (all ? "done" : job.stopping ? "cancelled" : "ended"), now);
  }
  return old ? jobs.map((j) => (j === old ? job : j)) : [...jobs, job].sort((a, b) => a.id - b.id);
}

const waits = (j: Job) => j.held === j.state && j.said !== j.state;
const over = (j: Job, now: number) => j.state !== "running" && !waits(j) && now - j.endedAt! >= LINGER[j.state];

export const prune = (jobs: Job[], now: number) => (jobs.some((j) => over(j, now)) ? jobs.filter((j) => !over(j, now)) : jobs);

export function isShown(j: Job, now: number): boolean {
  // `said`: its page is on screen and says it.
  if (over(j, now) || j.said === j.state) return false;
  if (j.state === "running") return now - j.since >= SHOW_AFTER;
  if (READS.has(j.kind) && (j.state === "done" || j.state === "ended")) return false;
  // A quick success was never on screen; a failure is said all the same.
  return j.state === "failed" || j.state === "cancelled" || j.endedAt! - j.since >= SHOW_AFTER;
}

/** When what is shown changes without an event. */
export function nextChange(jobs: Job[], now: number): number | null {
  const at = jobs
    .map((j) => (j.state === "running" ? j.since + SHOW_AFTER : waits(j) ? 0 : j.endedAt! + LINGER[j.state]))
    .filter((t) => t > now);
  return at.length ? Math.min(...at) : null;
}

/** The number of the job whose command answered `e`, where the backend gave it. */
const jobOf = (e: unknown) => (e instanceof CallError ? e.job : null);

/**
 * `jobs` without those of `kind` that ended as `state`. When the last event is still to come, the
 * running job of `kind` is marked instead, and stays unsaid if it ends that way. With `id` only that job.
 */
export function unsaid(jobs: Job[], kind: string, state: "cancelled" | "failed" = "cancelled", id: number | null = null): Job[] {
  if (id !== null) {
    const mine = jobs.find((j) => j.id === id);
    if (mine?.state === state) return jobs.filter((j) => j !== mine);
    return mine?.state === "running" ? jobs.map((j) => (j === mine ? { ...j, said: state } : j)) : jobs;
  }
  // One noted before it ended stays here, hidden, until it is pruned: it is not the one meant now.
  const left = jobs.filter((j) => !(j.kind === kind && j.state === state && !j.said));
  if (left.length < jobs.length) return left;
  const job = jobs.filter((j) => j.kind === kind && j.state === "running" && !j.said).pop();
  return job ? jobs.map((j) => (j === job ? { ...j, said: state } : j)) : jobs;
}

/**
 * The last event says only that a job failed: gives the reason to the failed job of `kind`, or to the
 * running one when that event is still to come.
 */
export function blamed(jobs: Job[], kind: string, reason: string, id: number | null = null): Job[] {
  if (id !== null) return jobs.some((j) => j.id === id) ? jobs.map((j) => (j.id === id ? { ...j, reason } : j)) : jobs;
  const mine = jobs.filter((j) => j.kind === kind && !j.reason);
  // The newest: an older row without a reason was overtaken and is not the one answered.
  const job = mine.filter((j) => j.state === "failed").pop() ?? mine.filter((j) => j.state === "running").pop();
  return job ? jobs.map((j) => (j === job ? { ...j, reason } : j)) : jobs;
}

/**
 * `jobs` with the row of an end held until it is said: that of job `id`, else the newest of `kind` that ended so,
 * else the running one.
 */
export function holding(jobs: Job[], kind: string, state: "cancelled" | "failed", id: number | null = null): Job[] {
  const mine = jobs.filter((j) => j.kind === kind && !j.said && !j.held);
  const job = id !== null ? jobs.find((j) => j.id === id) : (mine.filter((j) => j.state === state).pop() ?? mine.filter((j) => j.state === "running").pop());
  return job ? jobs.map((j) => (j === job ? { ...j, held: state } : j)) : jobs;
}

/** An end a page holds: of job `id`, or of any of `kind` where the number is not known. */
export type Held = { kind: string; id: number | null };
const meant = (ends: Held[], id: number, kind?: string) => ends.some((x) => (x.id === null ? x.kind === kind : x.id === id));

/** `jobs` with the holds of `ends` let go: each such row stays for its usual time from `now`. */
export function released(jobs: Job[], ends: Held[], now: number): Job[] {
  const goes = (j: Job) => !!j.held && meant(ends, j.id, j.kind);
  return jobs.some(goes) ? jobs.map((j) => (goes(j) ? { ...j, held: undefined, endedAt: j.state === "running" ? null : now } : j)) : jobs;
}

let all: Job[] = [];
// What was answered for a job whose first event is still to come.
type Answer = Partial<Pick<Job, "kind" | "said" | "reason" | "held">>;
const early = new Map<number, Answer>();
let shown: Job[] = [];
let timer: ReturnType<typeof setTimeout> | undefined;
let listening = false;
const subs = new Set<() => void>();

function set(jobs: Job[]) {
  const now = Date.now();
  all = prune(jobs, now);
  const next = all.filter((j) => isShown(j, now));
  clearTimeout(timer);
  const at = nextChange(all, now);
  if (at !== null) timer = setTimeout(() => set(all), at - now);
  if (next.length === shown.length && next.every((j, i) => j === shown[i])) return;
  shown = next;
  subs.forEach((f) => f());
}

function subscribe(f: () => void) {
  subs.add(f);
  if (!listening) {
    listening = true;
    listen<JobEvent>("job", (e) => set(told(reduce(all, e.payload, Date.now()), e.payload.id))).catch((e) => {
      listening = false;
      console.error(e);
    });
  }
  return () => void subs.delete(f);
}

/** `jobs` with what was answered for job `id` before it was heard of. */
function told(jobs: Job[], id: number) {
  const known = early.get(id);
  if (!known || !jobs.some((j) => j.id === id)) return jobs;
  early.delete(id);
  return jobs.map((j) => (j.id === id ? { ...j, ...known } : j));
}

function answered(id: number | null, known: Answer) {
  if (id !== null && !all.some((j) => j.id === id)) early.set(id, { ...early.get(id), ...known });
}

/** A page has an end to say that is not on screen yet. */
export function hold(kind: string, state: "cancelled" | "failed", e: unknown) {
  const id = jobOf(e);
  answered(id, { kind, held: state });
  set(holding(all, kind, state, id));
}

/** A page dropped what it had to say of the jobs that failed with `ends`, or is gone. */
export function release(ends: { kind: string; e: unknown }[]) {
  const gone = ends.map((x) => ({ kind: x.kind, id: jobOf(x.e) }));
  for (const [id, known] of early) if (meant(gone, id, known.kind)) delete known.held;
  set(released(all, gone, Date.now()));
}

/** The jobs to put on screen. */
export const useJobs = () => useSyncExternalStore(subscribe, () => shown);

/** A page said itself how the job ended: the strip does not say it again. */
export function noted(kind: string, state: "cancelled" | "failed" = "cancelled", e?: unknown) {
  const id = jobOf(e);
  answered(id, { said: state });
  set(unsaid(all, kind, state, id));
}

/** A command that is a job answered with an error. */
export function blame(kind: string, e: unknown) {
  const id = jobOf(e);
  answered(id, { reason: String(e) });
  set(blamed(all, kind, String(e), id));
}

/** The strip has a failed row of `kind` that waits for its reason. */
export const awaitsReason = (jobs: Job[], kind: string) => jobs.some((j) => j.kind === kind && j.state === "failed" && !j.reason && !j.said);

/** `blame`, where no page says it: a toast does when the strip has no row for it. */
export function sayFailed(kind: string, e: unknown, what: string) {
  const id = jobOf(e);
  if (awaitsReason(id === null ? all : all.filter((j) => j.id === id), kind)) return blame(kind, e);
  noted(kind, "failed", e);
  showError(e, what);
}

const patch = (id: number, change: (j: Job) => Job) => set(all.map((j) => (j.id === id ? change(j) : j)));

/** Cancel did nothing: the job's last event, here or on the way, says how it went. */
export const tooLate = (j: Job): Job => ({ ...j, stopping: false });

export async function cancelJob(id: number) {
  patch(id, (j) => ({ ...j, stopping: true }));
  try {
    if (!(await call<boolean>("cancel_job", { id }))) patch(id, tooLate);
  } catch (e) {
    patch(id, tooLate);
    showError(e);
  }
}
