// The list of effects, in groups: the game has some eighteen thousand.
import { useMemo, useState } from "react";
import { LayoutGrid, Loader2, Plus, SlidersHorizontal } from "lucide-react";
import FindBox from "../components/FindBox";
import { usePane } from "../components/PaneGrip";
import GroupList, { type ListItem } from "../components/GroupList";
import { toggleStar, useMarks } from "../lib/marks";
import { memory, remember } from "../lib/settings";
import { abilityLabels, effectGroup, effectName, filterEffects, isTest, joinNamed, MY_MOD, OTHERS, SHARED, shownFolder, withoutTests, type EffectFile } from "./list";
import Still from "./Still";
import { KINDS, readText, type Ability, type Kind, type Known, type Plays } from "./tree";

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
  onPick: (path: string) => void;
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
  /** Opens the library of emitters. */
  library: () => void;
  /** Begins an effect from nothing. */
  make: () => void;
};

export default function EffectList({ files, picked, onPick, search, setSearch, known, indexFault, read, abilities, heroes, library, make }: Props) {
  const [hero, setHero] = useState("");
  const [ability, setAbility] = useState("");
  const [kind, setKind] = useState<Kind | "">("");
  const [plays, setPlays] = useState<Plays | "">("");
  const [tab, setTab] = useState<Tab>("all");
  const [more, setMore] = useState(false);
  const { stars, recent: opened } = useMarks();
  // As it was when the tab was picked: an effect opened from it must not jump to the top.
  const [recent, setRecent] = useState(opened);
  const [pictures, setPictures] = useState(() => memory().effectPictures !== false);
  /** The developers' tries and what the game gives no name are listed too. */
  const [internal, setInternal] = useState(false);
  const { pane, grip } = usePane("effects");
  const hasMod = files.some((f) => f.mod);
  const shown = tab === "mod" && !hasMod ? "all" : tab;
  const mine = shown === "mod";
  const heroNames = useMemo(() => [...new Set(files.flatMap((f) => f.hero ?? []))].sort((a, b) => a.localeCompare(b)), [files]);
  // Without a hero: what belongs to none, such as items.
  const offered = useMemo(() => joinNamed(abilities.filter((a) => (hero ? a.heroes.some((h) => heroes[h] === hero) : !a.heroes.length) && (internal || (a.name && !isTest(a.code))))), [abilities, heroes, hero, internal]);
  // A search finds them all the same.
  const listed = useMemo(() => (internal || search.trim() || shown !== "all" ? files : withoutTests(files, new Set(abilities.flatMap((a) => a.effects)))), [files, abilities, internal, search, shown]);
  const { named, unnamed } = useMemo(() => abilityLabels(offered), [offered]);
  const many = useMemo(() => new Map(offered.map((a) => [a.code, a.effects.length])), [offered]);
  const options = (of: [string, string][]) =>
    of.map(([code, label]) => (
      <option key={code} value={code} title={code}>
        {label} ({many.get(code)})
      </option>
    ));
  const found = useMemo(() => {
    const one = offered.find((a) => a.code === ability);
    // An ability may start effects of another hero's folder.
    const narrow = { hero: one ? undefined : hero || undefined, paths: one && new Set(one.effects), kind: kind || undefined, plays: plays || undefined };
    const all = filterEffects(listed, search, mine, narrow, known);
    if (shown !== "stars" && shown !== "recent") return all;
    // In the order they were starred or opened.
    const at = new Map((shown === "stars" ? stars : recent).map((p, i) => [p, i]));
    return all.filter((f) => at.has(f.path)).sort((a, b) => at.get(a.path)! - at.get(b.path)!);
  }, [listed, search, mine, offered, ability, hero, kind, plays, known, shown, stars, recent]);
  const isNarrow = !!(hero || ability || kind || plays);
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
          sub: [f.hero, shownFolder(f.path)].filter(Boolean).join(" · "),
          tags: f.mod ? <span className="tag warn">mod</span> : undefined,
        }),
      ),
    [found, shown, hero, abilityOf],
  );
  // Heroes first, then what no hero owns.
  const shared = useMemo(() => [...[...new Set(items.map((i) => i.group))].filter((g) => g.endsWith(SHARED)).sort((a, b) => a.localeCompare(b)), OTHERS], [items]);
  const hidden = [kind, plays, internal].filter(Boolean).length;
  const tabs: [Tab, string, string][] = [
    ["all", "All", "Every effect"],
    ["stars", `Starred${stars.length ? ` ${stars.length}` : ""}`, "The effects you gave a star"],
    ["recent", "Recent", "The effects you opened last"],
    ["mod", "My mod", hasMod ? "The effects in the opened mod" : "The opened mod has no effects"],
  ];

  return (
    <div className={"efx-list " + pane.className} style={pane.style}>
      <div className="efx-begin">
        <button className="small-btn" title="Begin an empty effect in your mod and fill it from the library" onClick={make}>
          <Plus size={14} /> New effect
        </button>
        <button className="small-btn" title="See every emitter of the game, and copy one into the open effect" onClick={library}>
          <LayoutGrid size={14} /> Emitter library
        </button>
      </div>
      <FindBox shortcut value={search} onChange={setSearch} label="Search effects" placeholder="Search effects" title="A hero, a part of the name, or a class such as C_OP_PositionLock. Every word must match." />
      <div className="list-tabs" role="group" aria-label="Which effects">
        {tabs.map(([t, label, title]) => (
          <button key={t} className={shown === t ? "on" : ""} aria-pressed={shown === t} disabled={t === "mod" && !hasMod} title={title} onClick={() => (setRecent(opened), setTab(t))}>
            {label}
          </button>
        ))}
      </div>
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
        <button className={"small-btn efx-more-filters" + (more || hidden ? " on" : "")} aria-expanded={more} onClick={() => setMore(!more)}>
          <SlidersHorizontal size={13} /> More filters{hidden ? ` (${hidden})` : ""}
        </button>
        {isNarrow && (
          <button
            className="small-btn"
            onClick={() => {
              setHero("");
              setAbility("");
              setKind("");
              setPlays("");
            }}
          >
            Clear filters
          </button>
        )}
        {more && (<>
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
          <label className="vfx-check small efx-internal" title="Also lists the developers' tests, and abilities and items the game gives no name">
            <input
              type="checkbox"
              checked={internal}
              onChange={() => {
                setInternal(!internal);
                if (!offered.find((a) => a.code === ability)?.name) setAbility("");
              }}
            />
            Show the developers' tests too
          </label>
          <label className="vfx-check small efx-internal" title="Each is made once, when it is scrolled to. Turn them off if the list is slow on your computer.">
            <input
              type="checkbox"
              checked={pictures}
              onChange={() => {
                setPictures(!pictures);
                remember({ effectPictures: !pictures });
              }}
            />
            Show pictures in the list
          </label>
        </>)}
      </div>
      {indexFault && <p className="efx-none small vfx-err">{indexFault}</p>}
      <div className="efx-count muted small">
        <span>{found.length === files.length ? `${files.length.toLocaleString("en")} effects` : `${found.length.toLocaleString("en")} of ${files.length.toLocaleString("en")} effects`}</span>
        {!known && !indexFault && files.length > 0 && (
          <span className="efx-reading" title="The filters below the search, class names and “Started by” work once this is done">
            <Loader2 size={11} className="spin" /> reading parts…{readText(read)}
          </span>
        )}
      </div>
      <GroupList
        label="Effects"
        items={items}
        picked={picked}
        onPick={onPick}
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
