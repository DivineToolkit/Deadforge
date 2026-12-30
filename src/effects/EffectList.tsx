// The list of effects. Only the rows on screen exist: the game has some eighteen thousand.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { LayoutGrid, Loader2, Plus } from "lucide-react";
import { rangeLeft } from "../lib/cacheText";
import { abilityLabels, countUnnamed, effectName, filterEffects, folderParts, isTest, joinNamed, visibleRows, withoutTests, type EffectFile } from "./list";
import { countGrades, GRADES, type Grade, type Grades } from "./grades";
import { UNNAMED_WHY } from "./remarks";
import { KINDS, readText, type Ability, type Kind, type Known, type Plays } from "./tree";
import { grouped } from "../lib/numbers";

const ROW = 42;
/** Milliseconds the arrow keys rest on a row before it opens. */
const SETTLE = 180;

type Props = {
  files: EffectFile[];
  picked: string | null;
  /** `from`: the codes of the ability or item that the list is narrowed to. */
  onPick: (path: string, from?: string[]) => void;
  search: string;
  setSearch: (s: string) => void;
  /** What the index says; null while the game's files are read. */
  known: Map<string, Known> | null;
  indexFault: string | null;
  /** How many files the index has read, and of how many. */
  read: [number, number] | null;
  abilities: Ability[];
  /** Heroes' code names to the names players know. */
  heroes: Record<string, string>;
  grades: Grades;
  /** Begins to grade every effect, or goes on; null while it is not known what starts them. */
  grade: (() => void) | null;
  /** Opens the library of emitters. */
  library: () => void;
  /** Begins an effect from nothing. */
  make: () => void;
};

export default function EffectList({ files, picked, onPick, search, setSearch, known, indexFault, read, abilities, heroes, grades, grade, library, make }: Props) {
  const [hero, setHero] = useState("");
  const [ability, setAbility] = useState("");
  const [kind, setKind] = useState<Kind | "">("");
  const [plays, setPlays] = useState<Plays | "">("");
  const [graded, setGraded] = useState<Grade | "">("");
  const [onlyUnnamed, setOnlyUnnamed] = useState(false);
  useSyncExternalStore(grades.subscribe, () => grades.step);
  const gradeOf = grades.of;
  const [onlyMod, setOnlyMod] = useState(false);
  /** The developers' tries and what the game gives no name are listed too. */
  const [internal, setInternal] = useState(false);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(0);
  const [cursor, setCursor] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
  const hasMod = files.some((f) => f.mod);
  const mine = onlyMod && hasMod;
  const heroNames = useMemo(() => [...new Set(files.flatMap((f) => f.hero ?? []))].sort((a, b) => a.localeCompare(b)), [files]);
  // Without a hero: what belongs to none, such as items.
  const offered = useMemo(() => joinNamed(abilities.filter((a) => (hero ? a.heroes.some((h) => heroes[h] === hero) : !a.heroes.length) && (internal || (a.name && !isTest(a.code))))), [abilities, heroes, hero, internal]);
  // A search finds them all the same.
  const listed = useMemo(() => (internal || search.trim() ? files : withoutTests(files, new Set(abilities.flatMap((a) => a.effects)))), [files, abilities, internal, search]);
  const tries = useMemo(() => files.length - withoutTests(files, new Set(abilities.flatMap((a) => a.effects))).length, [files, abilities]);
  const { named, unnamed } = useMemo(() => abilityLabels(offered), [offered]);
  const many = useMemo(() => new Map(offered.map((a) => [a.code, a.effects.length])), [offered]);
  const options = (of: [string, string][]) =>
    of.map(([code, label]) => (
      <option key={code} value={code} title={code}>
        {label} ({many.get(code)})
      </option>
    ));
  const matches = useMemo(() => filterEffects(listed, search, mine, {}, known), [listed, search, mine, known]);
  const found = useMemo(() => {
    const one = offered.find((a) => a.code === ability);
    // An ability may start effects of another hero's folder.
    const narrow = { hero: one ? undefined : hero || undefined, paths: one && new Set(one.effects), kind: kind || undefined, plays: plays || undefined, unnamed: onlyUnnamed };
    const all = filterEffects(matches, "", false, narrow, known);
    return graded ? all.filter((f) => gradeOf.get(f.path) === graded) : all;
  }, [matches, offered, ability, hero, kind, plays, onlyUnnamed, known, graded, gradeOf]);
  // As many as the list shows with nothing else chosen.
  const counts = useMemo(() => countGrades(matches.map((f) => f.path), gradeOf), [matches, gradeOf]);
  const leftOver = useMemo(() => countUnnamed(matches.map((f) => f.path), known), [matches, known]);
  const isRead = useMemo(() => countUnnamed(files.map((f) => f.path), known) != null, [files, known]);
  const shownLeftOver = useMemo(() => countUnnamed(found.map((f) => f.path), known), [found, known]);
  const done = useMemo(() => countGrades(files.map((f) => f.path), gradeOf).all, [files, gradeOf]);
  const time = grades.time();
  const left = !grades.isRunning ? "" : time ? rangeLeft(time) : "working out how long it takes";
  const from = useMemo(() => {
    const one = offered.find((a) => a.code === ability);
    return one && abilities.filter((a) => a.code === one.code || (!!a.name && a.name === one.name)).map((a) => a.code);
  }, [offered, abilities, ability]);
  const isNarrow = !!(hero || ability || kind || plays || graded || onlyUnnamed);
  const at = cursor ?? picked;

  useLayoutEffect(() => {
    const el = box.current!;
    const watch = new ResizeObserver(() => setHeight(el.clientHeight));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  useEffect(() => () => clearTimeout(timer.current), []);
  // Another search starts at its first result.
  useEffect(() => void box.current?.scrollTo({ top: 0 }), [search, mine, hero, ability, kind, plays, graded, onlyUnnamed]);

  // An effect opened from elsewhere, such as the one of the last time, is brought into view.
  const mineNow = useRef<string | null>(null);
  useEffect(() => {
    const i = picked && picked !== mineNow.current ? found.findIndex((f) => f.path === picked) : -1;
    if (i < 0 || !height) return;
    mineNow.current = picked;
    const el = box.current!;
    if (i * ROW < el.scrollTop || (i + 1) * ROW > el.scrollTop + height) el.scrollTo({ top: Math.max(0, i * ROW - height / 2) });
  }, [picked, found, height]);

  const move = (e: React.KeyboardEvent) => {
    const page = Math.max(1, Math.floor(height / ROW) - 1);
    const by = ({ ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page } as Record<string, number>)[e.key];
    if (e.key === "Enter" && at) {
      clearTimeout(timer.current);
      onPick(at, from);
    }
    if (!by || !found.length) return;
    e.preventDefault();
    const was = found.findIndex((f) => f.path === at);
    const to = was < 0 ? 0 : Math.max(0, Math.min(found.length - 1, was + by));
    const el = box.current!;
    if (to * ROW < el.scrollTop) el.scrollTop = to * ROW;
    if ((to + 1) * ROW > el.scrollTop + height) el.scrollTop = (to + 1) * ROW - height;
    setCursor(found[to].path);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      setCursor(null);
      onPick(found[to].path, from);
    }, SETTLE);
  };

  const { from: first, to } = visibleRows(found.length, ROW, top, height);
  return (
    <div className="efx-list" onKeyDown={move}>
      <button className="small-btn efx-lib-open" title="See every emitter of the game, and copy one into the open effect" onKeyDown={(e) => e.stopPropagation()} onClick={library}>
        <LayoutGrid size={13} /> Emitter library
      </button>
      <button className="small-btn ghost efx-lib-open" title="Begin an empty effect in your mod and fill it from the library" onKeyDown={(e) => e.stopPropagation()} onClick={make}>
        <Plus size={13} /> New effect
      </button>
      <input className="search" type="search" placeholder="Hero, name or C_OP_ class…" title="Every word must match: a hero, a part of the name, or a class such as C_OP_PositionLock" aria-label="Search effects" value={search} onChange={(e) => setSearch(e.target.value)} />
      <div className="efx-filters">
        <select
          aria-label="Hero"
          value={hero}
          onChange={(e) => {
            setHero(e.target.value);
            setAbility("");
          }}
        >
          <option value="">Any hero</option>
          {heroNames.map((h) => (
            <option key={h}>{h}</option>
          ))}
        </select>
        <select aria-label={hero ? "Ability" : "Item"} value={ability} disabled={!offered.length} onChange={(e) => setAbility(e.target.value)}>
          <option value="">{hero ? "Any ability" : "Any item"}</option>
          {options(named)}
          {unnamed.length > 0 && <optgroup label="Without a name in the game">{options(unnamed)}</optgroup>}
        </select>
        <select aria-label="How it draws" value={kind} disabled={!known} title={known ? undefined : "Reading what the effects are made of…"} onChange={(e) => setKind(e.target.value as Kind | "")}>
          <option value="">Any kind</option>
          {(Object.keys(KINDS) as Kind[]).map((k) => (
            <option key={k} value={k}>
              {KINDS[k]}
            </option>
          ))}
        </select>
        <select aria-label="How much of it plays here" value={plays} disabled={!known} title={known ? undefined : "Reading what the effects are made of…"} onChange={(e) => setPlays(e.target.value as Plays | "")}>
          <option value="">Plays or not</option>
          <option value="alike">Every part as in the game</option>
          <option value="fully">Every part, some about right</option>
          <option value="partly">Some parts missing</option>
          <option value="nothing">Nothing to see yet</option>
        </select>
        <select className="efx-wide" aria-label="Whether the game names it" disabled={!isRead} title={isRead ? UNNAMED_WHY : "Reading what the effects are made of…"} value={onlyUnnamed ? "unnamed" : ""} onChange={(e) => setOnlyUnnamed(e.target.value === "unnamed")}>
          <option value="">Named by the game or not</option>
          <option value="unnamed">
            Not named by the game{leftOver != null && ` (${grouped(leftOver)})`}
          </option>
        </select>
        {done > 0 && (
          <select className="efx-wide" aria-label="How alike the game it plays" title="How the whole effect plays, with everything it starts" value={graded} onChange={(e) => setGraded(e.target.value as Grade | "")}>
            <option value="">Any grade</option>
            {(Object.keys(GRADES) as Grade[]).map((g) => (
              <option key={g} value={g}>
                {GRADES[g]} ({grouped(counts[g])})
              </option>
            ))}
          </select>
        )}
      </div>
      {done < files.length && (
        <div className="efx-count muted small">
          {done > 0 && <span>{`${grouped(done)} of ${grouped(files.length)} graded${left && `, ${left}`}`}</span>}
          <button className="chip" disabled={!grade} title="Plays the first seconds of every effect once, those that may be exact first. It can take half an hour or more; once it runs, it says how much is left. You can go on working. The grades last until the app closes." onClick={() => (grades.isRunning ? grades.stop() : grade!())}>
            {grades.isRunning ? "Stop grading" : done ? "Go on grading" : "Grade every effect"}
          </button>
        </div>
      )}
      {grades.fault && <p className="efx-none small vfx-err">The effects could not be graded: {grades.fault}</p>}
      {indexFault && <p className="efx-none small vfx-err">{indexFault}</p>}
      <div className="efx-count muted small">
        <span>{search.trim() ? `${grouped(found.length)} ${found.length === 1 ? "effect" : "effects"} found` : found.length === listed.length ? `${grouped(listed.length)} effects` : `${grouped(found.length)} of ${grouped(listed.length)} effects`}</span>
        {!known && !indexFault && files.length > 0 && (
          <span className="efx-reading" title="The filters below the search, class names and “Started by” work once this is done">
            <Loader2 size={11} className="spin" /> reading parts…{readText(read)}
          </span>
        )}
        {!!shownLeftOver && !onlyUnnamed && <span title={UNNAMED_WHY}>{grouped(shownLeftOver)} of them not named</span>}
        {isNarrow && (
          <button
            className="chip"
            onClick={() => {
              setHero("");
              setAbility("");
              setKind("");
              setPlays("");
              setGraded("");
              setOnlyUnnamed(false);
            }}
          >
            Clear filters
          </button>
        )}
        <button
          className={"chip" + (internal ? " on" : "")}
          aria-pressed={internal}
          title={`Also lists ${grouped(tries)} tests of the developers, and abilities and items the game gives no name${internal ? "" : ". The counts of the grades leave those tests out"}`}
          onClick={() => {
            setInternal(!internal);
            if (!offered.find((a) => a.code === ability)?.name) setAbility("");
          }}
        >
          Show internal{tries > 0 && ` (${grouped(tries)})`}
        </button>
        {hasMod && (
          <button className={"chip" + (mine ? " on" : "")} aria-pressed={mine} onClick={() => setOnlyMod(!mine)}>
            Only my mod
          </button>
        )}
      </div>
      <div className="efx-rows" ref={box} tabIndex={0} role="listbox" aria-label="Effects" onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
        <div style={{ height: found.length * ROW, position: "relative" }}>
          {found.slice(first, to).map((f, i) => (
            <div
              key={f.path}
              role="option"
              aria-selected={f.path === at}
              className={"efx-row" + (f.path === at ? " on" : "")}
              style={{ top: (first + i) * ROW, height: ROW }}
              title={f.path}
              onClick={() => {
                clearTimeout(timer.current);
                setCursor(null);
                onPick(f.path, from);
              }}
            >
              <span className="efx-name">{effectName(f.path)}</span>
              <span className="efx-where">
                {f.mod && <span className="tag warn">mod</span>}
                {known?.get(f.path)?.unnamed && !onlyUnnamed && (
                  <span className="tag" title={UNNAMED_WHY}>
                    not named
                  </span>
                )}
                {f.hero && <b>{f.hero}</b>}
                <span className="efx-folder">
                  {folderParts(f.path).map((part, i) => (
                    <span key={i}>
                      <bdi>{part}</bdi>
                    </span>
                  ))}
                </span>
              </span>
            </div>
          ))}
        </div>
        {!found.length && <p className="muted small efx-none">No effect matches. Try fewer words{isNarrow ? " or clear the filters" : ", such as a hero's name"}.</p>}
      </div>
    </div>
  );
}
