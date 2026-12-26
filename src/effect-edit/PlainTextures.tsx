// Textures of one colour and other plain ones, to choose without knowing their files.
import { useEffect, useState } from "react";
import { plainTextures } from "./api";
import { refusalOf, type PlainTexture } from "./model";

export default function PlainTextures({ label, now, pick }: { label: string; now: string; pick: (t: PlainTexture) => void }) {
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState<PlainTexture[] | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    let live = true;
    plainTextures().then(
      (a) => live && (setAll(a), setWhy(null)),
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [open]);
  return (
    <span className="fxe-stack">
      <button className="small-btn" aria-expanded={open} onClick={() => setOpen(!open)}>
        Plain textures
      </button>
      {why && <span className="fxe-bad">{why}</span>}
      {open && !all && !why && <span className="muted">Reading…</span>}
      {open && all && (
        <ul className="fxe-choose fxe-plain">
          {all.map((t) => (
            <li key={t.file}>
              <button className={"efx-open" + (t.file === now ? " on" : "")} aria-pressed={t.file === now} aria-label={`${label}: ${t.name}`} title={t.file} onClick={() => pick(t)}>
                <i className="fxe-plain-look" style={{ background: t.look }} />
                <span>
                  <b>{t.name}</b>
                  <span className="efx-what">{t.what}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </span>
  );
}
