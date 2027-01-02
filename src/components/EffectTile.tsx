// One effect in the Recolor page's gallery: a still picture in the new colours that moves while the pointer is on it.
import { useLayoutEffect, useRef, useState } from "react";
import { Loader2 } from "lucide-react";
import "../effects/effects.css";
import { stillOf, useClip, useStill } from "../effects/stills";
import type { Recolor } from "../vfx/color";
import { openColored, planNow } from "../vfx/open";
import { noteOf } from "../vfx/notes";
import { colorsOf } from "../vfx/plan";

type Props = {
  path: string;
  name: string;
  recolor: Recolor;
  edits: ReadonlyMap<string, { changed: number; hidden?: boolean }>;
  /** Another text when the files are others. */
  version: string;
  onOpen: () => void;
};

export default function EffectTile({ path, name, recolor, edits, version, onOpen }: Props) {
  const [over, setOver] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const colors = colorsOf(recolor);
  // What it starts may be changed too.
  const key = JSON.stringify([path, colors, version, colors === "now" && [...edits]]);
  // Before the hooks below ask for the picture.
  useLayoutEffect(() => {
    const open = async () => {
      const info = await openColored(await planNow(path, version), colors);
      setWhy(noteOf(info).none);
      return info;
    };
    return stillOf(key, () => open().catch((e) => (setWhy(`Cannot preview: ${e instanceof Error ? e.message : e}`), Promise.reject(e))));
  }, [key]);
  const still = useStill(key);
  const clip = useClip(over && still ? key : null);
  // The old colours stay until the new ones are there.
  const last = useRef<string | null>(null);
  if (still !== undefined) last.current = still;
  return (
    <button className="fx-tile" onClick={onOpen} title={why ? `${path}\n${why}` : path} onMouseEnter={() => setOver(true)} onMouseLeave={() => setOver(false)}>
      <span className={"fx-still" + (still === undefined ? " wait" : "")}>
        {clip ? (
          <i className="efx-clip" style={{ backgroundImage: `url("${clip.url}")`, backgroundSize: `${clip.count * 100}% 100%`, animationDuration: `${clip.seconds}s`, animationTimingFunction: `steps(${clip.count}, jump-none)` }} />
        ) : (
          last.current && <img src={last.current} alt="" />
        )}
        {still === undefined && !last.current && (
          <span className="efx-nothing" role="status" aria-label="Drawing its picture">
            <Loader2 size={18} className="spin" />
          </span>
        )}
        {still === null && <span className="efx-nothing">{why ?? "Its picture could not be drawn."}</span>}
      </span>
      <span className="fx-name">
        <span>{name}</span> {edits.has(path) && <span className="tag ok">{edits.get(path)!.hidden ? "hidden" : "changed"}</span>}
      </span>
    </button>
  );
}
