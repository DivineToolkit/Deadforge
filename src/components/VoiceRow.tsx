import { memo } from "react";
import { ChevronDown, Download, MoreHorizontal, Pause, Play, RotateCcw, Scissors, Trash2, Upload } from "lucide-react";
import type { VoiceLine } from "../types";
import { takesOf } from "../lib/voiceAsk";
import HeroFace from "./HeroFace";

/** The line of a drop target and its takes are kept on the element as JSON, so a file dropped anywhere on it finds them. */
export const DROP_ATTR = "data-drop-clips";
export const lineKey = (r: { event: string; source: string }) => r.event + "|" + r.source;

/** What a click on a row, a box or a button does. The object stays the same, so rows are drawn again only when they change. */
export type RowActs = {
  click(e: React.MouseEvent, r: VoiceLine): void;
  tick(e: React.MouseEvent, r: VoiceLine): void;
  play(r: VoiceLine, clip?: string): void;
  open(r: VoiceLine): void;
  menu(e: React.MouseEvent, r: VoiceLine): void;
  replace(r: VoiceLine, clip: string): void;
  remove(r: VoiceLine, clip: string): void;
  restore(r: VoiceLine, clip: string): void;
  cut(r: VoiceLine, clip: string): void;
  save(clip: string): void;
};

type Props = {
  r: VoiceLine;
  /** What is said, with heroes by their names. */
  name: string;
  acts: RowActs;
  /** One letter for each take: "r" replaced, "d" deleted, "-" as it was. */
  marks: string;
  kind: string;
  who: string | null;
  mine: boolean;
  picked: boolean;
  at: boolean;
  open: boolean;
  /** The take that is in the player, and whether it is playing. */
  clip: string | null;
  playing: boolean;
  over: string | null;
  busy: boolean;
};

const Mark = ({ of }: { of: string }) => (of === "r" ? <span className="tag warn">replaced</span> : of === "d" ? <span className="tag muted-tag">deleted</span> : null);

function VoiceRow({ r, name, acts, marks, kind, who, mine, picked, at, open, clip, playing, over, busy }: Props) {
  const key = lineKey(r);
  const drop = JSON.stringify(takesOf(r));
  const n = r.clips.length;
  const gone = n > 0 && [...marks].every((m) => m === "d");
  const here = clip != null;
  return (
    <div className={"vl-row" + (picked ? " picked" : "") + (at ? " at" : "") + (here ? " here" : "") + (open ? " open" : "") + (gone ? " gone" : "") + (over === "c:" + drop ? " drop" : "")} data-line={key} role="option" aria-selected={picked} {...(n ? { [DROP_ATTR]: drop } : {})}>
      <div className="vl-line" onClick={(e) => acts.click(e, r)} onDoubleClick={() => n && acts.play(r)} onContextMenu={(e) => acts.menu(e, r)} title={r.event}>
        <input type="checkbox" tabIndex={-1} aria-label="Select this line" checked={picked} readOnly onClick={(e) => (e.stopPropagation(), acts.tick(e, r))} onDoubleClick={(e) => e.stopPropagation()} />
        <button className={"vl-play" + (here && playing ? " on" : "")} disabled={!n} aria-label={here && playing ? "Pause" : "Play"} title={n ? "Play (Space)" : "This event has no sound"} onClick={(e) => (e.stopPropagation(), acts.play(r))} onDoubleClick={(e) => e.stopPropagation()}>
          {here && playing ? <Pause size={14} /> : <Play size={14} />}
        </button>
        {who != null && <HeroFace hero={r.hero} size={26} />}
        <span className="vl-label">{name}</span>
        {marks.includes("r") && <Mark of="r" />}
        {marks.includes("d") && <Mark of="d" />}
        {mine && <span className="tag">in your mod</span>}
        <span className="vl-kind">{who ? `${who} · ${kind}` : kind}</span>
        {n > 1 ? (
          <button className="vl-takes" aria-expanded={open} title="The game picks one of these at random" onClick={(e) => (e.stopPropagation(), acts.open(r))} onDoubleClick={(e) => e.stopPropagation()}>
            {n} takes <ChevronDown size={13} />
          </button>
        ) : (
          <span className="vl-takes" />
        )}
        <span className="vl-dur">{r.duration == null ? "" : r.duration.toFixed(1) + "s"}</span>
        <button className="icon-btn vl-more" title="More (right click)" aria-label="More" onClick={(e) => acts.menu(e, r)}>
          <MoreHorizontal size={16} />
        </button>
      </div>
      {open && (
        <div className="vl-list-takes">
          {r.clips.map((c, i) => {
            const take = JSON.stringify(takesOf(r, [c]));
            const m = marks[i];
            return (
              <div key={c} className={"vl-take" + (over === "c:" + take ? " drop" : "") + (m === "d" ? " gone" : "")} {...{ [DROP_ATTR]: take }}>
                <button className={"vl-play" + (clip === c && playing ? " on" : "")} aria-label="Play this take" title="Play this take" onClick={() => acts.play(r, c)}>
                  {clip === c && playing ? <Pause size={12} /> : <Play size={12} />}
                </button>
                <span className="vl-label" title={c}>{c.split("/").pop()?.replace(/\.vsnd_c$/, "")}</span>
                <Mark of={m} />
                <button className="icon-btn" disabled={busy} title="Replace this take…" aria-label="Replace this take" onClick={() => acts.replace(r, c)}><Upload size={14} /></button>
                <button className="icon-btn" disabled={busy || m === "d"} title="Cut or change the volume…" aria-label="Edit this take" onClick={() => acts.cut(r, c)}><Scissors size={14} /></button>
                <button className="icon-btn" title="Save as MP3…" aria-label="Save as MP3" onClick={() => acts.save(c)}><Download size={14} /></button>
                {m === "-" ? (
                  <button className="icon-btn" disabled={busy} title="Delete this take" aria-label="Delete this take" onClick={() => acts.remove(r, c)}><Trash2 size={14} /></button>
                ) : (
                  <button className="icon-btn" disabled={busy} title="Bring the original back" aria-label="Bring the original back" onClick={() => acts.restore(r, c)}><RotateCcw size={14} /></button>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
export default memo(VoiceRow);
