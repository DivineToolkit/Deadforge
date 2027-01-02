import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { ChevronRight, Loader2, RotateCcw, Sparkles } from "lucide-react";
import { closeEffect, indexEffects, indexReads, listAbilities, listEffects, lookAt, openEffect, openTogether, readTree, type EffectList as Listed, type Off } from "../effects/api";
import { newEffect } from "../effect-edit/api";
import EffectActions from "../effect-edit/EffectActions";
import NameSheet from "../effect-edit/NameSheet";
import SlotSheet from "../effect-edit/SlotSheet";
import AbilityEffect from "../components/AbilityEffect";
import CopySheet from "../effect-edit/CopySheet";
import EffectEditor from "../effect-edit/EffectEditor";
import { take, type Taken } from "../effect-edit/taken";
import EffectHero from "../effects/EffectHero";
import EffectList from "../effects/EffectList";
import EffectParts from "../effects/EffectParts";
import EffectPoints from "../effects/EffectPoints";
import EffectReport, { EffectBadge, Facts } from "../effects/EffectReport";
import { tagNote } from "../effects/remarks";
import EffectStage from "../effects/EffectStage";
import EffectTree from "../effects/EffectTree";
import EffectUse from "../effects/EffectUse";
import type { Fit } from "../effects/fit";
import { isPlayed, lacksDrawing, mayGoOn, madeAlike, nothingSeen, nothingTogether, shownMembers, verdict, type EffectInfo, type JointInfo, type Vec3 } from "../effects/info";
import { effectFiles, effectHeroes, effectName, otherNames, realHeroes, type EffectFile } from "../effects/list";
import EmitterLibrary from "../effects/EmitterLibrary";
import { Live } from "../effects/live";
import { goneText, isGone, homesFor, Opening, sameAt, wayBack, wayIn, without, type At } from "../effects/opening";
import type { Hand } from "../effects/points";
import { forgetStills, stillsKnow } from "../effects/stills";
import { ALL_SHOWN, allShown, isShown, placeKey, type Shown } from "../effects/shown";
import { leftOut, readIndex, rowsOf, wayTo, type Ability, type Known, type Node } from "../effects/tree";
import { Grades, moved, touched } from "../effects/grades";
import { useFrom, useOf, type Use } from "../effects/uses";
import { heroCode, useHeroNames } from "../lib/heroes";
import { openedEffect } from "../lib/marks";
import { hasPending, onPending } from "../lib/pending";
import { memory, remember, type Memory } from "../lib/settings";
import { toast } from "../lib/toast";
import "../effects/effects.css";

type Root = Node & { uses: Use[]; uses_fault: string | null };
/** `again`: the same as before, after an edit. */
type Open = { at: At; tree: Root; info: EffectInfo | null; joint: JointInfo | null; again?: boolean };

type Tab = "parts" | "edit" | "setup" | "about";
const TABS: [Tab, string, string][] = [
  ["parts", "Parts", "The systems it starts, and what each is made of"],
  ["edit", "Edit", "Change it in your mod"],
  ["setup", "Setup", "How it is played here: whose use, on which hero, and where its points are"],
  ["about", "About", "How close this is to the game, and why"],
];

const NOTHING_OFF: Off[] = [];
const NOTHING_PLACED: Hand = {};

/** Play an effect of the game by the game's own rules, and see what it is made of. */
export default function Effects({ active, epoch }: { active: boolean; epoch: number }) {
  const every = useHeroNames();
  const names = useMemo(() => realHeroes(every.shown), [every]);
  const [list, setList] = useState<Listed | null>(null);
  const [files, setFiles] = useState<EffectFile[]>([]);
  const [listFault, setListFault] = useState<string | null>(null);
  const [known, setKnown] = useState<Map<string, Known> | null>(null);
  const [indexFault, setIndexFault] = useState<string | null>(null);
  const [read, setRead] = useState<[number, number] | null>(null);
  const [abilities, setAbilities] = useState<Ability[]>([]);
  const [abilityFault, setAbilityFault] = useState<string | null>(null);
  const [search, setSearch] = useState("");

  const [picked, setPicked] = useState<At | null>(null);
  const [open, setOpen] = useState<Open | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Changes by hand; another effect starts without them.
  const [off, setOff] = useState(NOTHING_OFF);
  const [hand, setHand] = useState(NOTHING_PLACED);
  const [shown, setShown] = useState<Shown>(ALL_SHOWN);
  const [ends, setEnds] = useState<number | null>(null);
  const [seeded, setSeeded] = useState(false);
  /** A value that is no number came up after the first seconds were looked at. */
  const [broken, setBroken] = useState(false);
  const [live] = useState(() => new Live<number[]>([]));

  /** The library is open, for the emitter at `place` to start what is taken. */
  const [library, setLibrary] = useState<{ place: number[] } | null>(null);
  const [sheet, setSheet] = useState<{ from: Taken; place: number[] } | null>(null);
  /** The effect that is to take the place of another one. */
  const [putting, setPutting] = useState<string | null>(null);
  const [naming, setNaming] = useState(false);
  /** What to know after a change of the effect at `path`, until it is closed. */
  const [told, setTold] = useState<{ path: string; notes: string[] } | null>(null);

  // Once allowed, other random numbers are fine for every effect until the app closes.
  const inexact = useRef(false);
  const session = useRef<number | null>(null);
  const [opening] = useState(() => new Opening());

  /** Places the editor just set. */
  const fit = useRef<Fit | null>(null);
  const last = useRef<Open | null>(null);
  last.current = open;
  const now = useRef<At | null>(null);
  now.current = picked;
  // A slow action may ask before the page is drawn again.
  const pick = useCallback((at: At | null) => setPicked((now.current = at)), []);
  /** Nothing is open any more. */
  const shut = useCallback(() => {
    opening.stop();
    if (session.current != null) void closeEffect(session.current).catch(() => {});
    session.current = null;
    pick(null);
    setOpen(null);
    setFault(null);
    setBusy(false);
    setLibrary(null);
    setSheet(null);
    setPutting(null);
  }, [opening, pick]);

  /** `why`, when nobody chose this way to play it. `edited`: what plays may have changed, and is not another effect.
   *  `another`: another mod is open. `found`: `openPath` found it. */
  const go = useCallback(async (at: At, tree?: Root, why?: "edited" | "another" | "found") => {
    const edited = why === "edited";
    const isNewest = opening.play(!why);
    pick(at);
    setBusy(true);
    if (!edited) setFault(null);
    let root = tree;
    try {
      root ??= await readTree(at.path);
      if (!isNewest()) return;
      const way = wayTo(root, at.place);
      // After an edit the way down may be shorter.
      const place = at.place.slice(0, way.length - 1);
      const path = way[way.length - 1].path;
      const by = useOf(root.uses, at.use);
      const inside = at.inside && place.length > 0;
      const [info, joint] = inside
        ? [null, await openTogether(root.path, inexact.current, by, at.hero ?? null, place)]
        : at.together
          ? [null, await openTogether(path, inexact.current, by, at.hero ?? null)]
          : [await openEffect(path, inexact.current, by, at.hero ?? null), null];
      if (!isNewest()) return;
      session.current = (joint ?? info)!.session;
      const before = last.current;
      const played = before && (before.joint ?? before.info);
      const again = edited && !!played && sameAt(before.at, { ...at, place });
      // A part that was turned off here may be another one now.
      if (!again || !madeAlike(played, (joint ?? info)!)) {
        setOff(NOTHING_OFF);
        setShown(ALL_SHOWN);
      }
      if (!again) {
        setHand(NOTHING_PLACED);
        setEnds(null);
        setSeeded(false);
      }
      setBroken(false);
      setFault(null);
      pick({ ...at, place, inside });
      setOpen({ at: { ...at, place, inside }, tree: root, info, joint, again });
      remember({ effect: at.picked ?? at.path, within: at.picked && inside ? at.path : undefined, from: came.current, system: !at.picked && place.length ? { place, path, together: at.together, inside: !!inside } : undefined });
      openedEffect(at.picked ?? at.path);
    } catch (e) {
      if (!isNewest()) return;
      const gone = isGone(e, at.path);
      const said = gone ? goneText(at.path, why === "another") : String(e);
      // An undo or another mod took away what was open.
      if (gone && why && why !== "found" && last.current?.at.path === at.path) return shut(), void toast(said);
      // It may still play when only the tree of the new one could not be read.
      if (session.current != null) void closeEffect(session.current).catch(() => {});
      session.current = null;
      // The tree stays, to go back to a system that opens, and the editor, to undo what broke it.
      const here = gone ? undefined : root;
      setOpen((o) => (edited && o && sameAt(o.at, at) ? { ...o, tree: here ?? o.tree } : here ? { at, tree: here, info: null, joint: null } : null));
      setFault(said);
    }
    setBusy(false);
  }, [opening, pick, shut]);
  const [grades] = useState(() => new Grades(lookAt));
  /** What starts each effect is read: without it, one that others start opens alone. */
  const isKnown = !!known;
  const sought = useRef<Memory["system"]>(undefined);
  /** The ability or item that what is open was picked at. */
  const came = useRef<string[] | undefined>(undefined);
  /** What only others start plays inside the first of them that does: they give it its control points.
   *  `system`: the one of it that was open the last time. `from`: the ability or item it was picked at, whose use plays. */
  const openPath = useCallback(
    async (path: string, system?: Memory["system"], from?: string[]) => {
      setLibrary(null);
      sought.current = system;
      came.current = from;
      const isNewest = opening.find(path, isKnown);
      const before = memory();
      const homes = !isKnown && before.effect === path && before.within ? [before.within] : homesFor(path, known);
      if (system || !homes.length) pick({ path, place: [], together: false });
      setBusy(true);
      const back = system && (await wayBack(path, system, readTree));
      if (!isNewest()) return;
      if (back) return void go({ ...back.at, use: useFrom(back.tree.uses, from) }, back.tree);
      const way = await wayIn(path, homes, readTree, isNewest);
      if (way) void go(way.at.path === path && way.tree ? { ...way.at, use: useFrom(way.tree.uses, from) } : way.at, way.tree, "found");
    },
    [go, opening, pick, isKnown, known],
  );
  const whole = useCallback((path: string) => ((came.current = undefined), go({ path, place: [], together: true })), [go]);
  /** The system at `gone` of the effect at `path` was removed. */
  const leave = useCallback(
    (path: string, gone: number[]) => {
      const to = opening.isAt(now.current, path) ? without(now.current, gone) : null;
      if (to) void go(to);
    },
    [go, opening],
  );

  // Another mod, or an edit made on another page: the open effect may have changed.
  const old = useRef<"edited" | "another" | null>(null);
  const [edits, setEdits] = useState(0);
  useEffect(() => {
    const changed = () => {
      old.current ??= "edited";
      setEdits((n) => n + 1);
    };
    window.addEventListener("df-edits", changed);
    return () => window.removeEventListener("df-edits", changed);
  }, []);
  useEffect(() => {
    old.current = "another";
    forgetStills();
  }, [epoch]);

  useEffect(() => {
    let live = true;
    listEffects().then(
      (l) => live && (setList(l), setListFault(null)),
      (e) => live && (setList(null), setListFault(String(e))),
    );
    listAbilities().then(
      (a) => live && (setAbilities(a), setAbilityFault(null)),
      (e) => live && (setAbilities([]), setAbilityFault(`The abilities could not be read, so effects cannot be found by them: ${e}`)),
    );
    return () => void (live = false);
  }, [epoch]);
  const abilityNames = useMemo(() => new Map(abilities.map((a) => [a.code, a.name])), [abilities]);
  // Copies come and go with edits.
  useEffect(() => {
    if (!edits) return;
    let live = true;
    listEffects().then(
      (l) => live && setList((now) => (now && now.mod_files.join() === l.mod_files.join() && now.changed.join() === l.changed.join() ? now : l)),
      () => {},
    );
    return () => void (live = false);
  }, [edits]);
  useEffect(() => {
    if (known) return;
    const stop = indexReads(setRead);
    return () => void stop.then((f) => f());
  }, [known]);
  useEffect(() => void stillsKnow(known), [known]);
  // Reading the whole game takes some seconds once: after the page is seen, and again for edits.
  const indexed = useRef("");
  useEffect(() => {
    const want = `${epoch}/${edits}`;
    if (!active || !list || indexed.current === want) return;
    indexed.current = want;
    indexEffects().then(
      (i) => indexed.current === want && (setKnown(readIndex(i)), setIndexFault(null)),
      (e) => indexed.current === want && (setKnown(null), setIndexFault(`Filters and "started by" do not work: ${e}`)),
    );
  }, [active, list, epoch, edits]);

  useEffect(() => {
    if (!list) return void setFiles([]);
    const game = realHeroes(list.heroes);
    const { heroOf, ownerOf } = effectHeroes(game, names, abilities, (x, game) => heroCode(x, { game, shown: game }));
    setFiles(effectFiles(list, heroOf, ownerOf, otherNames(game, names)));
  }, [list, names, abilities]);

  // An edit may change how what is near it plays, and another mod anything.
  const inMod = useRef<string[]>([]);
  const graded = useRef(epoch);
  const homed = useRef(known);
  useEffect(() => {
    if (!list || !known) return;
    const now = [...list.mod_files, ...list.changed];
    const all = [...inMod.current, ...now];
    inMod.current = now;
    const others = moved(homed.current, known);
    homed.current = known;
    if (graded.current !== epoch) grades.forget();
    else if ((all.length || others.length) && (grades.of.size || grades.isRunning)) {
      grades.forget(new Set([...touched(all, known), ...others]));
      if (grades.isRunning) grade();
    }
    graded.current = epoch;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [list, known, epoch, edits]);
  useEffect(() => () => grades.stop(), [grades]);
  const grade = () => known && void grades.run(files.map((f) => f.path), known, (p) => homesFor(p, known));

  // The effect of the last time, once.
  const started = useRef(false);
  useEffect(() => {
    if (!active || started.current || !list) return;
    started.current = true;
    const { effect: last, system, from } = memory();
    if (last && !picked && (list.game_files.includes(last) || list.mod_files.includes(last))) void openPath(last, system, from);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, list]);
  useEffect(() => {
    if (!active || !old.current) return;
    const why = old.current;
    old.current = null;
    const again = opening.edited(now.current);
    if (again && "find" in again) void openPath(again.find, sought.current, came.current);
    else if (again) void go(again.play, undefined, why);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, epoch, edits]);
  useEffect(
    () => () => {
      opening.stop();
      if (session.current != null) void closeEffect(session.current).catch(() => {});
    },
    [opening],
  );

  const [tab, setTab] = useState<Tab>("parts");
  /** The editor was looked at: it keeps what is open in it. */
  const [editing, setEditing] = useState(false);
  const { info = null, joint = null, tree = null } = open ?? {};
  const play = joint ?? info;
  const place = open?.at.place ?? [];
  const way = tree ? wayTo(tree, place) : [];
  const node = way.length ? way[way.length - 1] : null;
  const path = node?.path ?? picked?.path;
  const inside = !!open?.at.inside;
  const within = !!tree && place.length > 0 && !leftOut(tree, place);
  const homes = useMemo(() => (path && !place.length ? homesFor(path, known) : []), [path, known, place]);
  const starter = within ? tree!.path : homes[0];
  // Systems that would play together with this one.
  const others = useMemo(() => (node ? rowsOf(node).filter((r) => r.place.length && !leftOut(node, r.place)).length : 0), [node]);
  const systems = useMemo(() => new Map(joint?.members.map((m, i) => [placeKey(m.place), i])), [joint]);
  const seen = useCallback(
    (renderer: number) => {
      const r = joint?.renderers.find((r) => r.index === renderer);
      return isShown(shown, joint && r ? placeKey(joint.members[r.system].place) : String(renderer));
    },
    [joint, shown],
  );
  const edited = off.length > 0 || Object.keys(hand).length > 0 || !allShown(shown);
  // Opening again takes a value away that is typed and not sent.
  const isTyping = useSyncExternalStore(onPending, hasPending);
  useEffect(() => {
    if (!active || !isKnown) return;
    const isTouched = edited || ends != null || !!(sheet || library || putting || naming);
    const again = opening.known(isTouched, (p) => !!now.current?.inside !== homesFor(p, known).length > 0, isTyping);
    if (again) void openPath(again, sought.current, came.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, isKnown, isTyping]);
  const word = broken && !edited ? "not" : verdict(play, edited, ends != null, seeded);
  const none = joint ? nothingTogether(joint) : info && nothingSeen(info);
  const parents = useMemo(() => (path && known ? (known.get(path)?.parents ?? []) : null), [path, known]);
  const setPlace = useCallback((point: number, at: Vec3) => setHand((h) => ({ ...h, [point]: at })), []);
  const hero = files.find((f) => f.path === open?.at.path)?.hero;
  const playAnyway = () => {
    inexact.current = true;
    if (open) void go(open.at, open.tree);
  };
  /** Takes back what was turned off, hidden or moved here. */
  const reset = () => {
    setOff(NOTHING_OFF);
    setHand(NOTHING_PLACED);
    setShown(ALL_SHOWN);
  };

  return (
    <div className="efx">
      {listFault ? (
        <div className="efx-list">
          <p className="efx-none vfx-err">{listFault}</p>
        </div>
      ) : list ? (
        <EffectList library={() => setLibrary({ place: [] })} make={() => setNaming(true)} files={files} picked={picked?.picked ?? picked?.path ?? null} onPick={(path, from) => void openPath(path, undefined, from)} search={search} setSearch={setSearch} known={known} indexFault={indexFault ?? abilityFault} read={read} abilities={abilities} heroes={names} grades={grades} grade={isKnown ? grade : null} />
      ) : (
        <div className="efx-list">
          <p className="efx-none muted">
            <Loader2 size={13} className="spin" /> Reading the game's effects…
          </p>
        </div>
      )}
      {library && <EmitterLibrary files={files} known={known} fault={indexFault} read={read} into={tree ? effectName(tree.path) : null} take={(from) => setSheet({ from, place: library.place })} open={openPath} close={() => setLibrary(null)} />}
      {sheet && tree && (
        <CopySheet
          from={sheet.from}
          root={tree}
          place={sheet.place}
          known={known}
          close={() => setSheet(null)}
          done={(notes) => {
            setSheet(null);
            setLibrary(null);
            setTold({ path: tree.path, notes });
            // The copy is seen only when all of it plays.
            if (!open?.at.together || place.length) void whole(tree.path);
          }}
        />
      )}
      {putting && (
        <SlotSheet
          from={putting}
          files={files}
          known={known}
          abilities={abilities}
          heroes={names}
          close={() => setPutting(null)}
          done={(path, notes) => {
            setPutting(null);
            setTold({ path, notes });
            void whole(path);
          }}
        />
      )}
      {naming && (
        <NameSheet
          title="New effect"
          text="It begins empty, in your mod. Fill it with emitters from the library, then use it for an ability."
          button="Create"
          close={() => setNaming(false)}
          act={async (name) => {
            const { path } = await newEffect(name);
            setNaming(false);
            await whole(path);
            setLibrary({ place: [] });
          }}
        />
      )}
      <div className="efx-main" hidden={!!library}>
        {picked && (
          <header className="efx-head">
            {way.length > 1 && (
              <nav className="efx-way" aria-label="The effects that start this one">
                {way.slice(0, -1).map((n, i) => (
                  <span key={i}>
                    <button className="efx-link" disabled={busy} title={n.path} onClick={() => void go({ ...open!.at, place: place.slice(0, i), together: false, inside: false, picked: undefined }, tree!)}>
                      {effectName(n.path)}
                    </button>
                    <ChevronRight size={13} />
                  </span>
                ))}
              </nav>
            )}
            <h1 title={path}>{effectName(path!)}</h1>
            {play && !busy && <EffectBadge verdict={word} info={play} open={() => setTab("about")} />}
            {busy && <Loader2 size={15} className="spin" />}
            {edited && play && !busy && (
              <button className="small-btn" title="Parts you turned off or hid, and points you moved, only here. Your mod stays as it is." onClick={reset}>
                <RotateCcw size={13} /> Reset
              </button>
            )}
            {(others > 0 || starter) && (
              <span className="seg efx-mode" role="group" aria-label="What plays">
                <button className={joint ? "" : "on"} aria-pressed={!joint} disabled={busy} title="Plays this system and nothing it starts" onClick={() => joint && void go({ ...open!.at, together: false, inside: false }, tree!)}>
                  Alone
                </button>
                {others > 0 && (
                  <button
                    className={joint && !inside ? "on" : ""}
                    aria-pressed={!!joint && !inside}
                    disabled={busy}
                    title="Plays it with everything it starts, as the game does"
                    onClick={() => (!joint || inside) && void go({ ...open!.at, together: true, inside: false }, tree!)}
                  >
                    With {others} more
                  </button>
                )}
                {starter && (
                  <button
                    className={inside ? "on" : ""}
                    aria-pressed={inside}
                    disabled={busy}
                    title={`${effectName(starter)} starts it in the game and tells it where to stand. All of that plays, and only this part is shown`}
                    onClick={() => !inside && (within ? void go({ ...open!.at, together: false, inside: true }, tree!) : void openPath(path!))}
                  >
                    In its effect
                  </button>
                )}
              </span>
            )}
          </header>
        )}
        {fault && !play ? (
          <div className="empty-page">
            <div className="empty-card">
              <h1>This effect cannot be opened</h1>
              <p>{fault}</p>
            </div>
          </div>
        ) : play ? (
          <EffectStage info={play} alone={info} active={active && !library} busy={busy} again={!!open?.again} fit={fit} gone={fault} none={none} lacks={lacksDrawing(play)} unsure={edited || mayGoOn(play) || !isPlayed(play, known?.get(path ?? ""))} seen={seen} off={off} hand={hand} place={setPlace} ends={ends} setEnds={setEnds} seeded={seeded} setSeeded={setSeeded} playAnyway={playAnyway} live={live} onBroken={() => setBroken(true)} />
        ) : (
          !picked && (
            <div className="empty-page">
              <div className="empty-card">
                <Sparkles size={34} strokeWidth={1.4} />
                <h1>Pick an effect</h1>
                <p>It plays here by the game's own rules. Beside it you see what it is made of and can change every part of it.</p>
              </div>
            </div>
          )
        )}
      </div>
      {tree && open && (
        <aside className="efx-report" key={open.at.path} hidden={!!library}>
          {told?.path === open.at.path && told.notes.length > 0 && (
            <section className="fxe">
              <div className="fxe-note" role="status">
                {told.notes.map((n) => (
                  <p key={n}>{n}</p>
                ))}
                <button className="small-btn" onClick={() => setTold(null)}>
                  OK
                </button>
              </div>
            </section>
          )}
          <div className="seg efx-tabs" role="tablist" aria-label="About this effect">
            {TABS.map(([t, label, tip]) => (
              <button key={t} role="tab" aria-selected={tab === t} className={tab === t ? "on" : ""} title={tip} onClick={() => (setTab(t), t === "edit" && setEditing(true))}>
                {label}
              </button>
            ))}
          </div>
          <div className="efx-tab" hidden={tab !== "parts"}>
            <EffectTree
              root={tree}
              hero={hero}
              place={place}
              busy={busy}
              open={(to) => void go({ ...open.at, place: to, together: false, inside: false, picked: undefined }, tree)}
              together={joint && { from: inside ? [] : place, only: joint.part, systems, shown, setShown, live }}
              parents={parents}
              openPath={openPath}
              take={(t) => {
                take(t);
                toast(`“${effectName(t.path)}” is taken. Open the effect it should go into, edit it, and add it under “Emitters it starts”.`);
              }}
            />
            {info && !fault && (
              <div className="efx-parts" key={`${path}/${!!joint}`}>
                <EffectParts info={info} note={fault || edited ? null : tagNote(info, word)} edit={{ off, setOff, shown, setShown }} find={setSearch} />
              </div>
            )}
          </div>
          <div className="efx-tab" hidden={tab !== "edit"}>
            {editing && (
              <EffectEditor root={tree} place={place} infos={joint ? shownMembers(joint) : info ? [info] : []} files={files} known={known} version={`${epoch}/${edits}`} placed={(to) => (fit.current = to)} show={joint ? undefined : (to) => void go({ ...open.at, place: to })} left={(gone) => void leave(open.at.path, gone)} library={(place) => setLibrary({ place })} sheet={(from, place) => setSheet({ from, place })} tell={(notes) => setTold({ path: open.at.path, notes })} />
            )}
            {node && (
              <EffectActions
                key={node.path}
                root={tree}
                node={node}
                busy={busy}
                use={() => setPutting(open.at.path)}
                // Another effect may have been picked meanwhile.
                gone={() => opening.isAt(now.current, tree.path) && shut()}
              />
            )}
          </div>
          <div className="efx-tab" hidden={tab !== "setup"}>
            {play && !fault && (
              <div key={`${path}/${!!joint}`}>
                <EffectUse uses={tree.uses} fault={tree.uses_fault} chosen={open.at.use} choose={(use) => void go({ ...open.at, use }, tree)} abilities={abilities} busy={busy} />
                <AbilityEffect path={open.at.path} edits={edits} names={abilityNames} busy={busy} open={openPath} />
                {play.on_hero && <EffectHero hero={play.hero} pose={play.pose} names={names} choose={(hero) => void go({ ...open.at, hero }, tree)} busy={busy} />}
                {play.session != null && <EffectPoints info={play} hand={hand} setHand={setHand} />}
              </div>
            )}
          </div>
          <div className="efx-tab" hidden={tab !== "about"}>
            {play && !fault && (
              <EffectReport
                key={`report ${path}/${!!joint}/${inside}`}
                verdict={word}
                info={info}
                joint={joint}
                node={node}
                ended={ends != null}
                seeded={seeded}
                edited={edited}
                unnamed={!!path && !!known?.get(path)?.unnamed}
                cut={off.length > 0}
                busy={busy}
                playAnyway={playAnyway}
                reset={reset}
              />
            )}
            {info && !fault && <Facts info={info} />}
          </div>
        </aside>
      )}
    </div>
  );
}
