// The snapshots of the game, to choose by how their points lie.
import { useEffect, useState } from "react";
import { shapes } from "./api";
import { refusalOf, type Shape } from "./model";
import { shapeText } from "./shapes";

export default function SnapshotPicker({ label, now, pick }: { label: string; now: string; pick: (file: string) => void }) {
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState<Shape[] | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  useEffect(() => {
    if (!open) return;
    let live = true;
    shapes().then(
      (a) => live && (setAll(a), setWhy(null)),
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [open]);
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const found = (all ?? []).filter((s) => words.every((w) => s.file.toLowerCase().includes(w)));
  return (
    <span className="fxe-stack">
      <button className="small-btn" aria-expanded={open} onClick={() => setOpen(!open)}>
        Snapshots of the game
      </button>
      {why && <span className="fxe-bad">{why}</span>}
      {open && !all && !why && <span className="muted">Reading…</span>}
      {open && all && (
        <>
          <input className="fxe-text" type="search" placeholder="Part of its name…" aria-label="Search snapshots" value={search} onChange={(e) => setSearch(e.target.value)} />
          <ul className="fxe-choose fxe-plain">
            {found.map((s) => (
              <li key={s.file}>
                <button className={"efx-open" + (s.file === now ? " on" : "")} aria-pressed={s.file === now} aria-label={`${label}: ${shapeText(s).name}`} title={s.file} onClick={() => pick(s.file)}>
                  <svg className="fxe-shape" viewBox="-0.04 -0.04 1.08 1.08" aria-hidden="true">
                    {s.dots.map(([x, y], i) => (
                      <circle key={i} cx={x} cy={y} r={0.02} />
                    ))}
                  </svg>
                  <span>
                    <b>{shapeText(s).name}</b>
                    <span className="efx-what">{shapeText(s).what}</span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {!found.length && <span className="muted">No snapshot matches.</span>}
          <span className="muted">Particles stand on its points with the part “On the points of a snapshot”. New snapshots cannot be made here.</span>
        </>
      )}
    </span>
  );
}
