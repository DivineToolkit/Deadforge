// The list of effects, in groups: the game has some eighteen thousand.
import { useMemo, useState, useSyncExternalStore } from "react";
import { LayoutGrid, Loader2, Plus, SlidersHorizontal, Sparkles } from "lucide-react";
import { openMenu } from "../components/ContextMenu";
import HeroPick from "../components/HeroPick";
import Popover from "../components/Popover";
import FindBox from "../components/FindBox";
import { usePane } from "../components/PaneGrip";
import GroupList, { type ListItem } from "../components/GroupList";
import { toggleStar, useMarks } from "../lib/marks";
import { rangeLeft } from "../lib/cacheText";
import { memory, remember } from "../lib/settings";
import { abilityLabels, countUnnamed, effectGroup, effectName, filterEffects, folderParts, isTest, joinNamed, MY_MOD, OUTSIDE, SHARED, shownFolder, withoutTests, type EffectFile } from "./list";
import Still from "./Still";
import { countGrades, GRADES, type Grade, type Grades } from "./grades";
import { UNNAMED_WHY } from "./remarks";
import { KINDS, readText, type Ability, type Kind, type Known, type Plays } from "./tree";
import { grouped } from "../lib/numbers";

type Tab = "all" | "stars" | "recent" | "mod";
const NOTHING: Record<Tab, string> = {
  all: "",
  stars: "Nothing starred yet. Press the star beside an effect to keep it here.",
  recent: "The effects you open show up here.",
  mod: "",
};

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
  const [tab, setTab] = useState<Tab>("all");
  const { stars, recent: opened } = useMarks();
  // As it was when the tab was picked: an effect opened from it must not jump to the top.
  const [recent, setRecent] = useState(opened);
  const [pictures, setPictures] = useState(() => memory().effectPictures !== false);
  const [graded, setGraded] = useState<Grade | "">("");
  const [onlyUnnamed, setOnlyUnnamed] = useState(false);
  useSyncExternalStore(grades.subscribe, () => grades.step);
  const gradeOf = grades.of;
  /** The developers' tries and what the game gives no name are listed too. */
  const [internal, setInternal] = useState(false);
  const { pane, grip } = usePane("effects");
  const hasMod = files.some((f) => f.mod);
  const shown = tab === "mod" && !hasMod ? "all" : tab;
  const mine = shown === "mod";
  const heroNames = useMemo(() => [...new Set(files.flatMap((f) => f.hero ?? []))].sort((a, b) => a.localeCompare(b)), [files]);
  // The picker goes by code names, the list by those players know.
  const codes = useMemo(() => new Map(Object.entries(heroes).map(([code, name]) => [name, code])), [heroes]);
  // Without a hero: what belongs to none, such as items.
  const offered = useMemo(() => joinNamed(abilities.filter((a) => (hero ? a.heroes.some((h) => heroes[h] === hero) : !a.heroes.length) && (internal || (a.name && !isTest(a.code))))), [abilities, heroes, hero, internal]);
  // A search finds them all the same.
  const listed = useMemo(() => (internal || search.trim() || shown !== "all" ? files : withoutTests(files, new Set(abilities.flatMap((a) => a.effects)))), [files, abilities, internal, search, shown]);
  const tries = useMemo(() => files.length - withoutTests(files, new Set(abilities.flatMap((a) => a.effects))).length, [files, abilities]);
  const { named, unnamed } = useMemo(() => abilityLabels(offered), [offered]);
  const many = useMemo(() => new Map(offered.map((a) => [a.code, a.effects.length])), [offered]);
  const options = (of: [string, string][]) =>
    of.map(([code, label]) => (
      <option key={code} value={code} title={code}>
        {label} ({many.get(code)})
      </option>
    ));
  const matches = useMemo(() => {
    const all = filterEffects(listed, search, mine, {}, known);
    if (shown !== "stars" && shown !== "recent") return all;
    // In the order they were starred or opened.
    const at = new Map((shown === "stars" ? stars : recent).map((p, i) => [p, i]));
    return all.filter((f) => at.has(f.path)).sort((a, b) => at.get(a.path)! - at.get(b.path)!);
  }, [listed, search, mine, known, shown, stars, recent]);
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
  // Below one hero: by ability.
  const abilityOf = useMemo(() => new Map(hero ? offered.filter((a) => a.name).flatMap((a) => a.effects.map((p) => [p, a.name!] as const)) : []), [offered, hero]);
  const items = useMemo(
    () =>
      found.map(
        (f): ListItem => ({
          id: f.path,
          name: effectName(f.path),
          title: f.path,
          group: shown === "recent" || shown === "stars" ? "" : effectGroup(f, hero ? (abilityOf.get(f.path) ?? `Other ${hero} effects`) : undefined),
          sub: (
            <span className="efx-where">
              {f.hero && <b>{f.hero}</b>}
              <span className="efx-folder">
                {folderParts(f.path).map((part, i) => (
                  <span key={i}>
                    <bdi>{part}</bdi>
                  </span>
                ))}
              </span>
            </span>
          ),
          tags: (
            <>
              {f.mod && <span className="tag warn">mod</span>}
              {known?.get(f.path)?.unnamed && !onlyUnnamed && (
                <span className="tag" title={UNNAMED_WHY}>
                  not named
                </span>
              )}
            </>
          ),
        }),
      ),
    [found, shown, hero, abilityOf, known, onlyUnnamed],
  );
  // Heroes first, then what no hero owns.
  const shared = useMemo(() => [...[...new Set(items.map((i) => i.group))].filter((g) => g.endsWith(SHARED)).sort((a, b) => a.localeCompare(b)), OUTSIDE], [items]);
  const hidden = [ability, kind, plays, graded, onlyUnnamed, internal].filter(Boolean).length;
  const tabs: [Tab, string, string][] = [
    ["all", "All", "Every effect"],
    ["stars", "Starred", "The effects you gave a star"],
    ["recent", "Recent", "The effects you opened last"],
    ["mod", "My mod", hasMod ? "The effects in the opened mod" : "The opened mod has no effects"],
  ];

  return (
    <div className={"efx-list " + pane.className} style={pane.style}>
      <div className="efx-top">
        <HeroPick
          heroes={heroNames.map((name) => ({ id: codes.get(name) ?? name }))}
          value={hero ? (codes.get(hero) ?? hero) : null}
          all="Every hero"
          onPick={(code) => {
            setHero(code ? (heroes[code] ?? code) : "");
            setAbility("");
          }}
        />
        <button
          className="icon-btn"
          title="New effect, or an emitter of the game to copy"
          aria-label="New"
          onClick={(e) =>
            openMenu(e, [
              { label: "New empty effect…", icon: Sparkles, run: make },
              { label: "Emitter library", icon: LayoutGrid, run: library },
            ])
          }
        >
          <Plus size={18} />
        </button>
      </div>
      <div className="efx-top">
        <FindBox shortcut value={search} onChange={setSearch} label="Search effects" placeholder="Search effects" title="A hero, a part of the name, or a class such as C_OP_PositionLock. Every word must match." />
        <Popover bare className="icon-btn" panel="efx-filters" title="Filters" label={<SlidersHorizontal size={16} aria-label="Filters" />} count={hidden}>
          <label className="lib-field">
            {hero ? "Ability" : "Item"}
            <select value={ability} disabled={!offered.length} onChange={(e) => setAbility(e.target.value)}>
              <option value="">Any</option>
              {options(named)}
              {unnamed.length > 0 && <optgroup label="Without a name in the game">{options(unnamed)}</optgroup>}
            </select>
          </label>
          <label className="lib-field">
            What it draws
            <select value={kind} disabled={!known} title={known ? undefined : "Reading what the effects are made of…"} onChange={(e) => setKind(e.target.value as Kind | "")}>
              <option value="">Anything</option>
              {(Object.keys(KINDS) as Kind[]).map((k) => (
                <option key={k} value={k}>
                  {KINDS[k]}
                </option>
              ))}
            </select>
          </label>
          <label className="lib-field">
            How much of it plays here
            <select value={plays} disabled={!known} title={known ? undefined : "Reading what the effects are made of…"} onChange={(e) => setPlays(e.target.value as Plays | "")}>
              <option value="">Any</option>
              <option value="alike">Every part as in the game</option>
              <option value="fully">Every part, some about right</option>
              <option value="partly">Some parts missing</option>
              <option value="nothing">Nothing to see yet</option>
            </select>
          </label>
          {done > 0 && (
            <label className="lib-field">
              How alike the game it plays
              <select title="How the whole effect plays, with everything it starts" value={graded} onChange={(e) => setGraded(e.target.value as Grade | "")}>
                <option value="">Any grade</option>
                {(Object.keys(GRADES) as Grade[]).map((g) => (
                  <option key={g} value={g}>
                    {GRADES[g]} ({grouped(counts[g])})
                  </option>
                ))}
              </select>
            </label>
          )}
          <label className="lib-field">
            Name in the game
            <select disabled={!isRead} title={isRead ? UNNAMED_WHY : "Reading what the effects are made of…"} value={onlyUnnamed ? "unnamed" : ""} onChange={(e) => setOnlyUnnamed(e.target.value === "unnamed")}>
              <option value="">Named or not</option>
              <option value="unnamed">
                Not named by the game{leftOver != null && ` (${grouped(leftOver)})`}
              </option>
            </select>
          </label>
          <label className="pop-check" title={`Also lists ${grouped(tries)} tests of the developers, and abilities and items the game gives no name${internal ? "" : ". The counts of the grades leave those tests out"}`}>
            <input
              type="checkbox"
              checked={internal}
              onChange={() => {
                setInternal(!internal);
                if (!offered.find((a) => a.code === ability)?.name) setAbility("");
              }}
            />
            The developers' tests too{tries > 0 && ` (${grouped(tries)})`}
          </label>
          <label className="pop-check" title="Each is made once, when it is scrolled to. Turn them off if the list is slow on your computer.">
            <input
              type="checkbox"
              checked={pictures}
              onChange={() => {
                setPictures(!pictures);
                remember({ effectPictures: !pictures });
              }}
            />
            Pictures in the list
          </label>
          {(hidden > 0 || !!hero) && (
            <button
              className="small-btn"
              onClick={() => {
                setHero("");
                setAbility("");
                setKind("");
                setPlays("");
                setGraded("");
                setOnlyUnnamed(false);
                setInternal(false);
              }}
            >
              Clear all filters
            </button>
          )}
          {done < files.length && !grades.isRunning && (
            <button className="small-btn" disabled={!grade} title="Plays the first seconds of every effect once, those that may be exact first, so they can be filtered by how alike the game they play. It can take half an hour or more, and you can go on working. The grades last until the app closes." onClick={() => grade!()}>
              {done ? "Go on grading" : "Grade every effect"}
            </button>
          )}
        </Popover>
      </div>
      <div className="list-tabs" role="group" aria-label="Which effects">
        {tabs.map(([t, label, title]) => (
          <button key={t} className={shown === t ? "on" : ""} aria-pressed={shown === t} disabled={t === "mod" && !hasMod} title={title} onClick={() => (setRecent(opened), setTab(t))}>
            {label}
          </button>
        ))}
      </div>
      {(grades.isRunning || done > 0) && done < files.length && (
        <div className="efx-count">
          <span>{`${grouped(done)} of ${grouped(files.length)} graded${left && `, ${left}`}`}</span>
          {grades.isRunning && (
            <button className="small-btn" onClick={() => grades.stop()}>
              Stop
            </button>
          )}
        </div>
      )}
      {grades.fault && <p className="efx-none small vfx-err">The effects could not be graded: {grades.fault}</p>}
      {indexFault && <p className="efx-none small vfx-err">{indexFault}</p>}
      {(!!search.trim() || isNarrow || (!known && !indexFault && files.length > 0)) && (
        <div className="efx-count">
          {(!!search.trim() || isNarrow) && <span>{search.trim() ? `${grouped(found.length)} ${found.length === 1 ? "effect" : "effects"} found` : `${grouped(found.length)} of ${grouped(listed.length)} effects`}</span>}
          {!known && !indexFault && files.length > 0 && (
            <span className="efx-reading" title="The filters, class names and “Started by” work once this is done">
              <Loader2 size={12} className="spin" /> reading parts…{readText(read)}
            </span>
          )}
          {!!shownLeftOver && !onlyUnnamed && (!!search.trim() || isNarrow) && <span title={UNNAMED_WHY}>{grouped(shownLeftOver)} of them not named</span>}
        </div>
      )}
      <GroupList
        label="Effects"
        items={items}
        picked={picked}
        onPick={(path) => onPick(path, from)}
        openAll={!!search.trim() || isNarrow}
        first={[MY_MOD]}
        last={shared}
        stars={{ on: stars, toggle: toggleStar }}
        picture={pictures ? (path) => <Still path={path} /> : undefined}
        peek={
          pictures
            ? (path) => (
                <>
                  <Still path={path} moving="always" className="big" />
                  <b>{effectName(path)}</b>
                  <span className="muted small">{shownFolder(path)}</span>
                </>
              )
            : undefined
        }
        empty={<p className="muted small efx-none">{(!search.trim() && !isNarrow && NOTHING[shown]) || `No effect matches. Try fewer words${isNarrow ? " or clear the filters" : ", such as a hero's name"}.`}</p>}
      />
      {grip}
    </div>
  );
}
