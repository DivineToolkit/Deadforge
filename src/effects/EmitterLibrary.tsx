// Every emitter of the game and the mod as moving pictures, to take one into the open effect.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, Loader2, SlidersHorizontal } from "lucide-react";
import FindBox from "../components/FindBox";
import Popover from "../components/Popover";
import { emitters, findEmitters, shownTiles, ANY, type Emitter, type Wanted } from "./library";
import { effectFolder, effectName, type EffectFile } from "./list";
import { DRAWN_AS, lookText, pointsText, useName, type DrawnAs } from "./look";
import Pieces from "./Pieces";
import Still from "./Still";
import { readText, waysUp, type Known } from "./tree";
import type { Taken } from "../effect-edit/taken";
import { grouped } from "../lib/numbers";

const TILE: [number, number] = [184, 192];
const FEW = 6;

// The same when it is opened again.
let last: Wanted = ANY;

type Props = {
  files: EffectFile[];
  /** What the index says; null while the game's files are read. */
  known: Map<string, Known> | null;
  /** The effects that abilities name. */
  fault: string | null;
  /** How many files the index has read, and of how many. */
  read: [number, number] | null;
  /** The effect an emitter goes into, by name; null when none is open. */
  into: string | null;
  take: (t: Taken) => void;
  open: (path: string) => void;
  close: () => void;
};

export default function EmitterLibrary({ files, known, fault, read, into, take, open, close }: Props) {
  const [wanted, setWanted] = useState(last);
  const [mine, setMine] = useState(false);
  const [chosen, setChosen] = useState<Emitter | null>(null);
  const [top, setTop] = useState(0);
  const [[width, height], setSize] = useState([0, 0]);
  const box = useRef<HTMLDivElement>(null);
  last = wanted;
  const all = useMemo(() => (known ? emitters(files, known) : []), [files, known]);
  const heroes = useMemo(() => [...new Set(all.flatMap((e) => e.heroes))].sort((a, b) => a.localeCompare(b)), [all]);
  const found = useMemo(() => findEmitters(all, wanted), [all, wanted]);
  useLayoutEffect(() => {
    const el = box.current!;
    const watch = new ResizeObserver(() => setSize([el.clientWidth, el.clientHeight]));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  // Another search starts at its first result.
  useEffect(() => void box.current?.scrollTo({ top: 0 }), [wanted]);
  const now = chosen && (all.find((e) => e.path === chosen.path) ?? null);

  const want = (some: Partial<Wanted>) => setWanted((w) => ({ ...w, ...some }));
  const check = (key: "glows" | "anywhere" | "helpers", text: string, hint: string) => (
    <label className="pop-check" title={hint}>
      <input type="checkbox" checked={wanted[key]} onChange={() => want({ [key]: !wanted[key] })} /> {text}
    </label>
  );
  const picks = <T extends "drawn" | "starts">(key: T, all: [Wanted[T], string][]) => (
    <div className="chips">
      {all.map(([v, text]) => (
        <button key={v} className={"chip" + (wanted[key] === v ? " on" : "")} aria-pressed={wanted[key] === v} onClick={() => want({ [key]: v })}>
          {text}
        </button>
      ))}
    </div>
  );
  const narrowed = +!!wanted.drawn + +!!wanted.starts + +(wanted.anywhere !== ANY.anywhere) + +(wanted.glows !== ANY.glows) + +(wanted.helpers !== ANY.helpers);
  const { across, rows, from, to } = shownTiles(found.length, width, TILE, top, height);
  return (
    <div className="efx-lib">
      <header className="efx-head">
        <button className="icon-btn" aria-label={into ? "Back to the effect" : "Close the library"} title={into ? "Back to the effect" : "Close the library"} onClick={close}>
          <ArrowLeft size={18} />
        </button>
        <h1>Emitter library</h1>
        <span className="muted small">{into ? `Pick one to copy it into “${into}”.` : "Open an effect first to copy an emitter into it."}</span>
        <span className="seg efx-mode" role="group" aria-label="Which emitters">
          <button className={mine ? "" : "on"} aria-pressed={!mine} onClick={() => setMine(false)}>
            All emitters
          </button>
          <button className={mine ? "on" : ""} aria-pressed={mine} title="What you saved on this computer, for any mod" onClick={() => setMine(true)}>
            My pieces
          </button>
        </span>
      </header>
      {mine && <Pieces into={into} take={take} />}
      <div className="efx-lib-filters" hidden={mine}>
        <FindBox value={wanted.search} onChange={(search) => want({ search })} label="Search emitters" placeholder="Hero, effect or texture" shortcut />
        <select aria-label="Hero" value={wanted.hero} onChange={(e) => want({ hero: e.target.value })}>
          <option value="">Any hero</option>
          {heroes.map((h) => (
            <option key={h}>{h}</option>
          ))}
        </select>
        <Popover
          bare
          panel="efx-filters"
          title="Filters"
          count={narrowed}
          label={
            <>
              <SlidersHorizontal size={16} /> Filters
            </>
          }
        >
          <h4 className="pop-h">Drawn as</h4>
          {picks("drawn", [["", "Anything"], ...(Object.keys(DRAWN_AS) as DrawnAs[]).map((k): [DrawnAs, string] => [k, DRAWN_AS[k]])])}
          <h4 className="pop-h">Its particles come</h4>
          {picks("starts", [["", "Either way"], ["burst", "In a burst"], ["stream", "In a stream"]])}
          <h4 className="pop-h">Only show</h4>
          {check("anywhere", "What works anywhere", "Only emitters that need nothing but the place of the effect")}
          {check("glows", "What glows", "Only emitters that add light to what is behind them")}
          <h4 className="pop-h">Also show</h4>
          {check("helpers", "Helpers", "Also emitters that draw nothing themselves and only start or steer others")}
          {narrowed > 0 && (
            <button className="small-btn ghost" onClick={() => setWanted({ ...ANY, search: wanted.search, hero: wanted.hero })}>
              Clear filters
            </button>
          )}
        </Popover>
        <span className="muted small efx-lib-count">{known ? `${grouped(found.length)} emitter${found.length === 1 ? "" : "s"}` : ""}</span>
      </div>
      <div className="efx-lib-body" hidden={mine}>
        <div className="efx-lib-tiles" ref={box} role="listbox" aria-label="Emitters" tabIndex={0} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
          {!known && (
            <p className={"efx-none " + (fault ? "vfx-err" : "muted")}>
              {fault ?? (
                <>
                  <Loader2 size={13} className="spin" /> Reading every emitter of the game. This can take a minute the first time…{readText(read)}
                  {read && <progress className="efx-lib-read" value={read[0]} max={read[1]} />}
                </>
              )}
            </p>
          )}
          {known && !found.length && <p className="efx-none muted">No emitter matches. Try fewer words, or fewer filters.</p>}
          <div style={{ height: rows * TILE[1], position: "relative" }}>
            {found.slice(from, to).map((e, i) => (
              <button
                key={e.path}
                role="option"
                aria-selected={now?.path === e.path}
                className={"efx-tile" + (now?.path === e.path ? " on" : "")}
                style={{ left: `${(((from + i) % across) * 100) / across}%`, top: Math.floor((from + i) / across) * TILE[1], width: `calc(${100 / across}% - 8px)`, height: TILE[1] - 8 }}
                title={e.path}
                onClick={() => setChosen(e)}
              >
                <Still path={e.path} className="of-tile" />
                <b>{effectName(e.path)}</b>
                <span className="muted">{[e.mod && "your mod", e.heroes.slice(0, 2).join(", ") || effectFolder(e.path)].filter(Boolean).join(" · ")}</span>
              </button>
            ))}
          </div>
        </div>
        {now && <Chosen key={now.path} emitter={now} into={into} known={known} take={take} open={open} />}
      </div>
    </div>
  );
}

function Chosen({ emitter: e, into, known, take, open }: { emitter: Emitter; known: Props["known"]; into: string | null; take: Props["take"]; open: Props["open"] }) {
  const uses = [...new Map(e.look.uses.map((u) => [useName(u), u])).entries()];
  return (
    <aside className="efx-lib-one" aria-label="The chosen emitter">
      <Still path={e.path} moving="always" className="of-one" />
      <h2>{effectName(e.path)}</h2>
      <p>{lookText(e.look)}.</p>
      <p className={e.look.points.length ? "fxe-warn" : "muted"}>{pointsText(e.look.points)}.</p>
      {uses.length > 0 && (
        <>
          <h3>Draws with</h3>
          <ul>
            {uses.map(([name, path]) => (
              <li key={path} title={path}>
                {name}
              </li>
            ))}
          </ul>
        </>
      )}
      <button className="primary" disabled={!into} title={into ? undefined : "Open an effect first"} onClick={() => take({ path: e.path, ways: waysUp(e.files, known) })}>
        Copy into {into ? `“${into}”` : "my effect"}
      </button>
      <button className="ghost" onClick={() => open(e.path)}>
        Open it
      </button>
      {e.parents.length > 0 && (
        <>
          <h3>Used by {e.parents.length}</h3>
          <ul>
            {e.parents.slice(0, FEW).map((p) => (
              <li key={p}>
                <button className="efx-link" title={p} onClick={() => open(p)}>
                  {effectName(p)}
                </button>
              </li>
            ))}
            {e.parents.length > FEW && <li className="muted">and {e.parents.length - FEW} more</li>}
          </ul>
        </>
      )}
      {e.files.length > 1 && <p className="muted small">{e.files.length} files of the game hold exactly this emitter.</p>}
    </aside>
  );
}
