import { cancelJob, countText, jobName, percent, stateText, useJobs } from "../lib/jobs";

/** The running jobs, below the page. */
export default function JobBar() {
  const jobs = useJobs();
  if (!jobs.length) return null;
  return (
    <div className="jobbar" role="status" aria-label="Running work">
      {jobs.map((j) => {
        if (j.state !== "running")
          return (
            <div key={j.id} className={"jobbar-row " + j.state}>
              {stateText(j)}
            </div>
          );
        const p = percent(j.done, j.total);
        return (
          <div key={j.id} className="jobbar-row">
            <b>{jobName(j.kind)}</b>
            <span className={"jobbar-bar" + (p === null ? " unknown" : "")} role="progressbar" aria-valuenow={p ?? undefined}>
              <i style={{ width: `${p ?? 100}%` }} />
            </span>
            <span className="jobbar-count">{countText(j.done, j.total)}</span>
            <span className="jobbar-item muted" title={j.item}>
              {j.item}
            </span>
            <button className="small-btn ghost" disabled={j.stopping} onClick={() => void cancelJob(j.id)}>
              {j.stopping ? "Cancelling…" : "Cancel"}
            </button>
          </div>
        );
      })}
    </div>
  );
}
