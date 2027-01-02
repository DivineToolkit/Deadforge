import { filesToVpk } from "../lib/extract";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { EyeOff, FileCode2, Info, LayoutGrid, MoreHorizontal, PackageOpen, Paintbrush, Pause, Play, RotateCcw, SkipBack, SlidersHorizontal, Undo2, X, ZoomIn } from "lucide-react";
import { useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { useUndoable } from "../lib/undo";
import type { HeroNames } from "../lib/commands.gen";
import { heroCode, heroLabel, heroWords, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { usePane } from "../components/PaneGrip";
import Swatches from "../components/Swatches";
import Still from "../effects/Still";
import "../effects/effects.css";
import PartPicker from "../vfx/PartPicker";
import RecolorColors from "../vfx/RecolorColors";
import { knownFor, planAlone, treesOf } from "../vfx/open";
import { listAbilities } from "../effects/api";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import HeroPick from "../components/HeroPick";
import Popover from "../components/Popover";
import FindBox from "../components/FindBox";
import GroupList, { type ListItem } from "../components/GroupList";
import { toggleStar, useMarks } from "../lib/marks";
import { applyRecolor, changesNothing, css, heatRange, PALETTES, toHex, type HeatBy, type Recolor, type Rgb, type Tweak } from "../vfx/color";
import { wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { abilitiesOf, endsLine, EVERY, filesHere, firstHero, hiddenOf, isColorless, leftOut, madeText, nextStep, noColors, parentsIn, withChanged, type Found } from "../vfx/effectList";
import type { ColorSlot } from "../types";
import "./recolor.css";

const EffectPreview = lazy(() => import("../components/EffectPreview"));
const EffectTile = lazy(() => import("../components/EffectTile"));

type Row = { path: string; size: number; origin: string; hero: string | null; colors: number | null; error: string | null; only_edit?: boolean };
type List = { heroes: string[]; detected: string[]; all_heroes: string[]; files: Row[]; /** The opened VPK is the game itself. */ whole_game?: boolean };
/** A color slot and the particle file (the effect or one of its child effects) it is in. */
type FileSlot = ColorSlot & { file: string };
/** An effect changed in the mod: how many colors it changed, and how many could not be written. */
type Saved = { path: string; changed: number; skipped: number; error: string | null; hidden?: boolean; /** Changed on this page, not only in the effect editor. */ look?: boolean; /** Another number with every change of the effect editor. */ own?: number };

/** Pictures added to the overview each time its end is reached. */
const PAGE = 30;
type Tab = "all" | "stars" | "changed" | "mod";
/** Effects looked into at the same time. */
const AT_ONCE = 8;
const TABS: [Tab, string][] = [["all", "All"], ["stars", "Starred"], ["changed", "Changed"], ["mod", "My mod"]];

export default function VfxEditor({ active, epoch }: { active: boolean; epoch: number }) {
  const [query, setQuery] = useState("");
  const [list, setList] = useState<List>({ heroes: [], detected: [], all_heroes: [], files: [] });
  const [loading, setLoading] = useState(false);
  // The hero's own effects from the game VPK are added by default (like the Voicelines page).
  const [withGame, setWithGame] = useState(true);
  // Heroes picked by hand; null = the heroes found in the opened VPK.
  const [heroPick, setHeroPick] = useState<string[] | null>(null);
  // Files playing in the preview (the effect and its child effects) and the colors in all of them.
  const [found, setFound] = useState<Found | null>(null);
  const showFiles = useCallback(({ path, version, ...f }: { path: string; version: string } & Omit<Found, "key">) => setFound({ key: keyOf(path, version), ...f }), []);
  const [scanned, setScanned] = useState<{ found: Found; slots: FileSlot[] } | null>(null);
  const [onlyColored, setOnlyColored] = useState(true);
  const [view, setView] = useState<"edit" | "all">("edit");
  /** How many pictures the overview has so far. */
  const [many, setMany] = useState(PAGE);
  const [tab, setTab] = useState<Tab>("all");
  const { stars } = useMarks();
  const [file, setFile] = useState<string | null>(null);
  /** Effects ticked in the list, to change all of them at once. */
  const [ticked, setTicked] = useState<ReadonlySet<string>>(NO_KEEP);
  /** Parts of the open effect that keep their colors. */
  const [keep, setKeep] = useState<ReadonlySet<string>>(NO_KEEP);
  const { pane, grip } = usePane("recolor");
  // The note stands under the colors.
  const said = useSaidHere(active && !!file);
  const [slots, setSlots] = useState<ColorSlot[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** What the file says, over the picture. */
  const [raw, setRaw] = useState<string | null>(null);
  // Effects changed in the mod, by file.
  const [saved, setSaved] = useState<Map<string, Saved>>(new Map());
  const [saveNote, setSaveNote] = useState<{ ok: boolean; text: string; muted?: boolean } | null>(null);
  const [saving, setSaving] = useState(false);
  const made = useMemo(() => madeText(saved.values()), [saved]);
  const version = `${epoch} ${made}`;
  // Only what belongs to the effect that is open, never what the one before it left.
  const now = found && file && found.key === keyOf(file, version) ? found : null;
  const unread = now?.unread ?? 0;
  const ending = endsLine(now?.ends ?? 0);
  const allSlots = now && scanned?.found === now ? scanned.slots : NO_SLOTS;
  // The palette spans, and the wheel shows, only what changes.
  const layerSlots = useMemo(() => (keep.size ? allSlots.filter((s) => !keep.has(s.file)) : allSlots), [allSlots, keep]);

  // How the colors change: shift sliders, or move everything to a picked color.
  const [mode, setMode] = useUndoable<"shift" | "pick" | "palette">("shift", "recolor mode");
  // Palette: every color moves to the palette by how hot or cold it is (hottest = first color).
  const [palette, setPalette] = useUndoable<Rgb[]>(PALETTES[2].colors, "palette");
  const [heatBy, setHeatBy] = useUndoable<HeatBy>("bright", "palette");
  const [t, setT] = useUndoable<Tweak>({ hue: 0, sat: 1, val: 1 }, "color change");
  const [picked, setPicked] = useUndoable<Rgb>([255, 80, 40], "color");
  const [keepBrightness, setKeepBrightness] = useUndoable(true, "brightness");
  // The effect's coldest and hottest colors, so the palette spans all of it.
  const [heatLo, heatHi] = heatRange(layerSlots.map((x) => x.rgb as Rgb), heatBy);
  const recolor: Recolor = mode === "shift" ? { mode: "shift", t } : mode === "palette" ? { mode: "palette", colors: palette, by: heatBy, lo: heatLo, hi: heatHi, keepBrightness } : { mode: "pick", color: picked, keepBrightness };

  // Preview controls
  const [playing, setPlaying] = useState(true);
  const [restart, setRestart] = useState(0);
  const [zoom, setZoom] = useState(1);
  const [compare, setCompare] = useState(true);

  /** The effect that was opened last: a slow answer for the one before it must not land here. */
  const opened = useRef<string | null>(null);
  async function open(path: string) {
    opened.current = path;
    setFile(path);
    setBusy(true);
    setErr(null);
    setSlots([]);
    setRaw(null);
    setSaveNote(null);
    said.forget("recolor");
    try {
      const found = await editCall<ColorSlot[]>("vfx_scan", { path });
      if (opened.current === path) setSlots(found);
    } catch (e) {
      if (opened.current === path) setErr(String(e));
    } finally {
      if (opened.current === path) setBusy(false);
    }
  }

  async function showRaw(path: string) {
    const text = await editCall<string>("vfx_raw", { path }).catch(String);
    if (opened.current === path) setRaw(text);
  }

  // Auto import: whenever the tab is shown or the opened VPK changes, read the custom VPK's
  // particle files (and with the box ticked, the game's particles of the same hero only).
  useEffect(() => {
    if (!active) return;
    let stale = false;
    setLoading(true);
    editCall<List>("vfx_list", { includeGame: withGame, heroes: heroPick })
      .then((l) => {
        if (stale) return;
        const last = heroPick || (!withGame && !l.whole_game) ? null : firstHero(l, rememberedHero(l.all_heroes, l.detected, heroNames));
        // Only the first answer of a mod picks: an emptied choice stays empty.
        if (!heroPick && last) return setHeroPick([last]);
        setList(l);
        setErr(null);
        setMany(PAGE);
        setFile((cur) => {
          if (cur && l.files.some((r) => r.path === cur)) return cur;
          // Your own recolorable effect first; else the hero's first game effect.
          const first = l.files.find((r) => r.origin === "mod" && (r.colors ?? 0) > 0) ?? l.files.find((r) => r.origin !== "mod");
          if (first) void open(first.path);
          return first ? first.path : null;
        });
      })
      .catch((e) => {
        if (stale) return;
        setList({ heroes: [], detected: [], all_heroes: [], files: [] });
        setFile(null);
        setSlots([]);
        setErr(String(e));
      })
      .finally(() => !stale && setLoading(false));
    return () => {
      stale = true;
    };
  }, [active, epoch, withGame, heroPick]);

  useEffect(() => void setKeep(NO_KEEP), [file]);
  // What is not listed any more cannot be ticked.
  useEffect(() => {
    const here = new Set(list.files.map((f) => f.path));
    setTicked((was) => ([...was].every((p) => here.has(p)) ? was : new Set([...was].filter((p) => here.has(p)))));
  }, [list]);

  const heroNames = useHeroNames();
  const prettyName = (p: string) => readable(p, heroNames);
  const loadSaved = () =>
    editCall<Saved[]>("vfx_edits")
      .then((l) => setSaved(new Map(l.map((x) => [x.path, x]))))
      .catch(() => {});
  useEffect(() => {
    if (active) void loadSaved();
  }, [active, epoch]);
  useExternalEdits(() => {
    setSaveNote(null);
    said.forget("recolor");
    void loadSaved();
  });

  /** Write the current recolor into these particle files. */
  async function applyTo(paths: string[], what: string) {
    setSaving(true);
    setSaveNote(null);
    try {
      const r = await editCall<Saved[]>("vfx_apply", { paths, recolor });
      const ok = r.filter((x) => !x.error && x.changed > 0);
      const colors = ok.reduce((n, x) => n + x.changed, 0);
      const skipped = r.reduce((n, x) => n + x.skipped, 0);
      const bad = r.filter((x) => x.error);
      setSaveNote({
        ok: bad.length === 0,
        text:
          `${what}: ${count(colors, "color")} changed in ${count(ok.length, "file")}.` +
          (skipped ? ` ${count(skipped, "color")} could not be written and keep${skipped === 1 ? "s" : ""} the old value.` : "") +
          (bad.length ? ` ${count(bad.length, "file")} failed: ${bad[0].path.split("/").pop()}: ${bad[0].error}` : ""),
      });
    } catch (e) {
      said.ended("recolor", e);
      setSaveNote(wasCancelled(e) ? { ok: false, muted: true, text: "Recolor cancelled." } : { ok: false, text: String(e) });
    } finally {
      setSaving(false);
      void loadSaved();
    }
  }

  /** Switch these effect files off in game (they load but draw nothing). */
  async function hideFx(paths: string[], what: string) {
    setSaving(true);
    setSaveNote(null);
    try {
      const r = await editCall<Saved[]>("vfx_hide", { paths });
      const ok = r.filter((x) => x.hidden);
      const bad = r.filter((x) => x.error);
      setSaveNote({
        ok: bad.length === 0 && ok.length > 0,
        text: ok.length
          ? `${what}: ${count(ok.length, "file")} hidden in the game. Undo brings them back.` +
            (bad.length ? ` ${bad.length} failed: ${bad[0].path.split("/").pop()}: ${bad[0].error}` : "")
          : bad.length
            ? `Could not hide: ${bad[0].error}`
            : "Nothing to hide: these files emit no particles of their own.",
      });
    } catch (e) {
      said.ended("recolor", e);
      setSaveNote(wasCancelled(e) ? { ok: false, muted: true, text: "Hiding cancelled." } : { ok: false, text: String(e) });
    } finally {
      setSaving(false);
      void loadSaved();
    }
  }

  /** The ticked effects with all they start: most draw nothing by themselves. */
  async function withTicked(act: (paths: string[], what: string) => Promise<void>) {
    const picked = [...ticked];
    setSaving(true);
    const all = new Set<string>();
    for (let i = 0; i < picked.length; i += AT_ONCE)
      for (const files of await Promise.all(picked.slice(i, i + AT_ONCE).map((p) => planAlone(p).then((x) => x.files, () => [p])))) files.forEach((f) => all.add(f));
    await act([...all], count(picked.length, "effect"));
  }

  async function revert(paths: string[] | null) {
    try {
      await editCall("vfx_revert", { paths });
      setSaveNote(null);
    } catch (e) {
      setSaveNote({ ok: false, text: String(e) });
    }
    void loadSaved();
  }

  useEffect(() => void said.forget("recolor"), [epoch]);

  // A new VPK: go back to the heroes found in it.
  useEffect(() => void setHeroPick(null), [epoch]);

  // Colors of every file in the preview (child effects too), for the wheel and the table.
  useEffect(() => {
    if (!found) return;
    let stale = false;
    Promise.all(
      found.paths.map((p) =>
        editCall<ColorSlot[]>("vfx_scan", { path: p })
          .then((ss) => ss.map((x) => ({ ...x, file: p })))
          .catch(() => [] as FileSlot[]),
      ),
    ).then((all) => !stale && setScanned({ found, slots: all.flat() }));
    return () => {
      stale = true;
    };
  }, [found]);

  const files = useMemo(() => withChanged(list.files, list.heroes, saved.keys()), [list, saved]);
  const mineRows = files.filter((f) => f.origin === "mod");
  const withColors = mineRows.filter((f) => (f.colors ?? 0) > 0).length;
  const colorless = noColors(mineRows);
  // If the scan found no colors anywhere, hiding "files without colors" would hide everything.
  const hideEmpty = onlyColored && withColors > 0;
  const empty = hideEmpty ? mineRows.filter(isColorless).length : 0;

  // The ability that names an effect says more than its folder, and finds it.
  const [abilities, setAbilities] = useState<ReadonlyMap<string, string>>(NO_NAMES);
  const links = useRef<{ epoch: number; known: Awaited<ReturnType<typeof knownFor>> } | null>(null);
  useEffect(() => {
    if (!list.files.length) return;
    let live = true;
    void (async () => {
      const all = await listAbilities();
      const named = abilitiesOf(all, null);
      if (live) setAbilities((was) => (links.current?.epoch === epoch ? was : named));
      // Reading every effect of the game takes long: the heroes listed come first.
      const codes = new Set(list.heroes.flatMap((h) => [h, heroCode(h, heroNames)]));
      const theirs = all.filter((a) => a.heroes.some((h) => codes.has(h))).flatMap((a) => a.effects);
      if (links.current?.epoch !== epoch && theirs.length) {
        const near = abilitiesOf(all, parentsIn(await treesOf(theirs)));
        // Another hero may start a shared one too.
        const own = new Set(list.files.filter((f) => f.hero).map((f) => f.path));
        if (live) setAbilities(new Map([...near].filter(([p]) => named.has(p) || own.has(p))));
      }
      if (!live) return;
      // Who starts whom stays while colors change.
      if (links.current?.epoch !== epoch) links.current = { epoch, known: await knownFor(version) };
      const { known } = links.current;
      if (live) setAbilities(abilitiesOf(all, known));
    })().catch(() => {});
    return () => void (live = false);
  }, [list, heroNames]);
  const shown = useMemo(() => {
    // Spaces stand for underscores, and the words may come in any order.
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    const starred = new Set(stars);
    const inTab = (f: Row) => tab === "all" || (tab === "stars" ? starred.has(f.path) : tab === "changed" ? saved.has(f.path) : f.origin === "mod");
    return files.filter((f) => inTab(f) && words.every((w) => [f.path, prettyName(f.path), abilities.get(f.path) ?? ""].some((text) => text.toLowerCase().includes(w))) && !(hideEmpty && isColorless(f)));
  }, [files, query, hideEmpty, tab, stars, saved, abilities]);
  /** In the lists, where the heading says whose effect it is. */
  const nameIn = (f: Row) => (f.origin !== "mod" && f.hero ? within(heroNames.shown[heroCode(f.hero, heroNames)] ?? "", prettyName(f.path)) : prettyName(f.path));
  const items = useMemo(
    () =>
      shown.map(
        (f): ListItem => ({
          id: f.path,
          name: nameIn(f),
          title: f.path,
          group: f.origin === "mod" ? "My mod" : f.hero ? heroLabel(f.hero, heroNames) : "Shared effects",
          sub: abilities.get(f.path) ?? f.path.split("/").slice(1, -1).join("/"),
          tags: (
            <>
              <Swatches path={f.path} version={version} />
              {saved.has(f.path) && <span className="tag ok">{saved.get(f.path)!.hidden ? "hidden" : "changed"}</span>}
              {f.error && <span className="tag bad" title={f.error}>!</span>}
            </>
          ),
        }),
      ),
    [shown, saved, heroNames, version, abilities],
  );

  const tiles = shown.slice(0, many);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (view !== "all" || !end.current || many >= shown.length) return;
    const io = new IntersectionObserver((es) => es[0].isIntersecting && setMany((n) => n + PAGE), { rootMargin: "400px" });
    io.observe(end.current);
    return () => io.disconnect();
  }, [view, many, shown.length]);

  const [thumbRecolor, setThumbRecolor] = useState<Recolor>(recolor);
  const recolorKey = JSON.stringify(recolor);
  useEffect(() => {
    const id = setTimeout(() => setThumbRecolor(JSON.parse(recolorKey)), 250);
    return () => clearTimeout(id);
  }, [recolorKey]);

  const changed = !changesNothing(recolor);

  const own = file ? filesHere(file, keyOf(file, version), found) : [];
  const here = own ?? NONE;
  const chosen = here.filter((p) => !keep.has(p));
  const some = chosen.length < here.length;
  // A palette spans the colors of the effect: they have to be its own.
  const ready = own != null && (mode !== "palette" || scanned?.found === found);
  const name = file ? `“${prettyName(file)}”` : "";
  const looks = [...saved.values()].filter((x) => x.look).length;
  const savedHere = here.filter((p) => saved.get(p)?.look).length;
  const hidden = hiddenOf(now?.drawn ?? NONE, saved);
  const tableSlots: FileSlot[] = allSlots.length > 0 ? layerSlots : slots.map((x) => ({ ...x, file: file ?? "" }));

  // What the buttons under the colors are about: the ticked effects, all in the overview, or the open one.
  const scope = ticked.size ? "ticked" : view === "all" ? "all" : "one";
  const everything = () => [...new Set([...shown.map((f) => f.path), ...(view === "edit" ? chosen : NONE)])];
  const recolorScope = () => (scope === "ticked" ? withTicked(applyTo) : scope === "all" ? applyTo(everything(), "The effects in the list") : applyTo(chosen, name));
  const hideScope = () => (scope === "ticked" ? withTicked(hideFx) : hideFx(chosen, name));
  const undoScope = () => (scope === "ticked" ? withTicked(async (paths) => revert(paths).finally(() => setSaving(false))) : revert(scope === "all" ? null : here));
  const canUndo = scope === "one" ? savedHere > 0 : looks > 0;
  const missing = !ready ? "Reading what this effect is made of…" : scope === "one" && !chosen.length ? "Tick a part to change." : !changed ? "Move a slider or pick a color first." : null;
  const more: MenuItem[] = [
    { label: `Recolor all ${shown.length} in the list`, icon: Paintbrush, off: saving || !changed || !ready || !shown.length, run: () => void applyTo(everything(), "The effects in the list") },
    { label: "Save changed effects as a VPK…", icon: PackageOpen, off: !saved.size, run: () => void filesToVpk("recolor", { paths: [...saved.keys()] }) },
    "line",
    { label: `Undo all recolors${looks ? ` (${looks})` : ""}`, icon: Undo2, off: !looks || saving, danger: true, run: () => void revert(null) },
  ];

  const several = list.heroes.length > 1;
  const pickHero = (h: string | null) => {
    if (h) rememberHero(h, heroNames);
    setHeroPick(h ? [h] : list.whole_game ? [EVERY] : null);
  };

  return (
    <div className="rc">
      <aside className={"rc-list " + pane.className} style={pane.style}>
        {(withGame || list.whole_game) && (
          <HeroPick
            heroes={list.all_heroes.map((id) => ({ id }))}
            value={!several && list.heroes[0] !== EVERY ? (list.heroes[0] ?? null) : null}
            all={list.whole_game ? "Every effect" : list.detected.length ? "Heroes in my mod" : undefined}
            onPick={pickHero}
          />
        )}
        <div className="rc-find">
          <FindBox shortcut label="Search effects" placeholder="Search effects" value={query} onChange={(q) => (setQuery(q), setMany(PAGE))} />
          <Popover bare className="icon-btn" panel="rc-opts" title="What is listed" label={<SlidersHorizontal size={16} />} count={0}>
            <h4 className="pop-h">What is listed</h4>
            <label className="pop-check">
              <input type="checkbox" checked={withGame || !!list.whole_game} disabled={list.whole_game} onChange={(e) => setWithGame(e.target.checked)} /> The hero's effects from the game
            </label>
            <label className="pop-check">
              <input type="checkbox" checked={!onlyColored} onChange={(e) => setOnlyColored(!e.target.checked)} /> My mod's effects without colors
            </label>
            {(withGame || list.whole_game) && list.heroes.length > 0 && list.heroes[0] !== EVERY && (
              <>
                <h4 className="pop-h">Heroes</h4>
                <div className="rc-heroes">
                  {list.heroes.map((h) => (
                    <button key={h} className="chip on" disabled={!several} title={several ? "Take this hero off the list" : undefined} onClick={() => setHeroPick(list.heroes.filter((x) => x !== h))}>
                      {heroLabel(h, heroNames)} {several && <X size={12} />}
                    </button>
                  ))}
                </div>
                <select aria-label="List another hero too" value="" onChange={(e) => e.target.value && setHeroPick([...list.heroes, e.target.value])}>
                  <option value="">List another hero too…</option>
                  {list.all_heroes
                    .filter((h) => !list.heroes.includes(h))
                    .map((h) => (
                      <option key={h} value={h}>
                        {heroLabel(h, heroNames)}
                      </option>
                    ))}
                </select>
              </>
            )}
          </Popover>
        </div>
        <div className="list-tabs" role="group" aria-label="Which effects">
          {TABS.map(([t, label]) => (
            <button key={t} className={tab === t ? "on" : ""} aria-pressed={tab === t} onClick={() => (setTab(t), setMany(PAGE))}>
              {label}
            </button>
          ))}
        </div>
        {!loading && colorless && <p className={"rc-colorless" + (colorless.bad ? " bad" : "")}>{colorless.text}</p>}
        {!loading && empty > 0 && (tab === "all" || tab === "mod") && !query.trim() && (
          <p className="rc-left muted small">
            {leftOut(empty)} <button className="link-btn" onClick={() => setOnlyColored(false)}>Show {empty === 1 ? "it" : "them"}</button>
          </p>
        )}
        <GroupList
          label="Effects"
          items={items}
          picked={file}
          onPick={(path) => (void open(path), setView("edit"))}
          openAll={!!query.trim() || tab !== "all"}
          first={["My mod"]}
          stars={{ on: stars, toggle: toggleStar }}
          ticks={{ on: ticked, set: setTicked }}
          peek={(path) => (
            <>
              <Still path={path} moving="always" className="big" />
              <b>{prettyName(path)}</b>
              <Swatches path={path} version={version} />
            </>
          )}
          empty={
            <p className="muted gl-none">
              {loading ? "Reading the effects…" : tab === "stars" ? "Nothing starred yet. The star beside an effect keeps it here." : tab === "changed" ? "Nothing changed yet." : "No effect matches."}
            </p>
          }
        />
        {grip}
      </aside>

      <section className="rc-main">
        {file && (
          <header className="rc-head">
            <div>
              <h2>{view === "all" ? "All in the list" : prettyName(file)}</h2>
              {view === "edit" && savedHere > 0 && <span className="tag ok">{hidden === "all" ? "hidden" : hidden ? "partly hidden" : "changed"}</span>}
              {view === "edit" && unread > 0 && <span className="tag bad">{count(unread, "part")} could not be read</span>}
              <p title={view === "edit" ? file : undefined}>{view === "all" ? "Point at one to play it, click to open it." : file.split("/").slice(0, -1).join("/")}</p>
            </div>
            <span className="seg" role="group" aria-label="What is shown">
              <button className={view === "edit" ? "on" : ""} aria-pressed={view === "edit"} onClick={() => setView("edit")}>
                <Play size={14} /> One effect
              </button>
              <button className={view === "all" ? "on" : ""} aria-pressed={view === "all"} disabled={!shown.length} onClick={() => setView("all")}>
                <LayoutGrid size={14} /> All {shown.length}
              </button>
            </span>
          </header>
        )}
        {err && <p className="lib-note bad">{err}</p>}
        {!file && !loading && !err && (
          <div className="lib-none">
            <b>Recolor</b>
            <p>{nextStep({ files: files.length, heroes: list.heroes.length, withGame })}</p>
          </div>
        )}
        {file && view === "edit" && (
          <>
            <div className="rc-stage" title="Drag to look around, double-click to reset the view">
              {active && (
                <Suspense fallback={<div className="fx-wrap" />}>
                  <EffectPreview path={file} recolor={recolor} compare={compare} zoom={zoom} playing={playing} restart={restart} onFiles={showFiles} edits={saved} version={version} keep={keep} />
                </Suspense>
              )}
              {compare && (
                <div className="rc-sides" aria-hidden>
                  <span>Before</span>
                  <span>After</span>
                </div>
              )}
              {raw != null && (
                <div className="rc-raw" title="">
                  <header>
                    <b>What the file says</b>
                    <button className="icon-btn" title="Close" aria-label="Close" onClick={() => setRaw(null)}>
                      <X size={16} />
                    </button>
                  </header>
                  <pre>{raw}</pre>
                </div>
              )}
            </div>
            <div className="rc-bar">
              <button className="icon-btn" title={playing ? "Pause" : "Play"} aria-label={playing ? "Pause" : "Play"} onClick={() => setPlaying((p) => !p)}>
                {playing ? <Pause size={17} /> : <Play size={17} />}
              </button>
              <button className="icon-btn" title="Play from the start" aria-label="Play from the start" onClick={() => (setPlaying(true), setRestart((n) => n + 1))}>
                <SkipBack size={17} />
              </button>
              <span className="seg" role="group" aria-label="What the picture shows">
                <button className={compare ? "on" : ""} aria-pressed={compare} onClick={() => setCompare(true)}>
                  Before and after
                </button>
                <button className={!compare ? "on" : ""} aria-pressed={!compare} onClick={() => setCompare(false)}>
                  After
                </button>
              </span>
              <label className="rc-zoom" title="Zoom">
                <ZoomIn size={16} />
                <input type="range" aria-label="Zoom" min={0.4} max={3} step={0.1} value={zoom} onChange={(e) => setZoom(+e.target.value)} onDoubleClick={() => setZoom(1)} />
              </label>
              <Popover bare className="icon-btn" panel="rc-about" title="About this effect" label={<Info size={16} />}>
                {(close) => (
                  <>
                    <h4 className="pop-h">About this effect</h4>
                    {ending && <p>{ending}</p>}
                    {here.length > 1 && <p>It is made of {here.length} files: itself and what it starts.</p>}
                    <p>It plays by the game's own rules, at the place and size of the first ability that uses it. The Effects page shows what is not as in the game yet.</p>
                    <button onClick={() => (close(), void showRaw(file))}>
                      <FileCode2 size={15} /> Show what the file says
                    </button>
                  </>
                )}
              </Popover>
            </div>
          </>
        )}
        {file && view === "all" && (
          <div className="rc-tiles">
            <Suspense fallback={null}>
              {active &&
                tiles.map((f) => (
                  <Near key={f.path} on={ticked.has(f.path)}>
                    <EffectTile path={f.path} name={nameIn(f)} recolor={thumbRecolor} edits={saved} version={version} onOpen={() => (void open(f.path), setView("edit"))} />
                  </Near>
                ))}
            </Suspense>
            <div className="ip-end" ref={end} />
          </div>
        )}
      </section>

      {file && (
        <aside className="rc-side" aria-label="New colors">
          <div className="rc-scroll">
            <RecolorColors
              mode={mode}
              setMode={setMode}
              t={t}
              setT={setT}
              picked={picked}
              setPicked={setPicked}
              palette={palette}
              setPalette={setPalette}
              heatBy={heatBy}
              setHeatBy={setHeatBy}
              keep={keepBrightness}
              setKeep={setKeepBrightness}
              recolor={recolor}
              colors={view === "edit" ? layerSlots.map((x) => x.rgb as Rgb) : NO_COLORS}
            />
            {view === "edit" && here.length > 1 && <PartPicker parts={here} keep={keep} setKeep={setKeep} name={prettyName} done={(p) => (saved.has(p) ? (saved.get(p)!.hidden ? "hidden" : "changed") : null)} version={version} />}
            {view === "edit" && (
              <details className="rc-sec">
                <summary>
                  Every color <span className="muted">{tableSlots.length || (busy ? "…" : "none")}</span>
                </summary>
                <ul className="rc-colors">
                  {tableSlots.map((x) => {
                    const after = keep.has(x.file) ? (x.rgb as Rgb) : applyRecolor(x.rgb, recolor);
                    const where = `${(x.class ?? "").replace(/^C_(INIT|OP)_/, "")} ${x.field.replace(/^m_/, "")}`.trim();
                    return (
                      <li key={x.file + x.path} title={`${toHex(x.rgb)} becomes ${toHex(after)}\n${x.file} : ${x.path}`}>
                        <i style={{ background: css(x.rgb) }} />
                        <i style={{ background: css(after) }} />
                        <span>{x.file !== file ? `${prettyName(x.file)}: ${where}` : where}</span>
                      </li>
                    );
                  })}
                </ul>
              </details>
            )}
          </div>
          <footer className="rc-do">
            {scope === "ticked" && (
              <div className="rc-ticked">
                <b>{count(ticked.size, "effect")} ticked</b>
                <button className="icon-btn" title="Untick all" aria-label="Untick all" onClick={() => setTicked(NO_KEEP)}>
                  <X size={15} />
                </button>
              </div>
            )}
            {ready && missing && !saveNote && <p className="rc-note muted">{missing}</p>}
            {saveNote && (
              <p className={"rc-note " + (saveNote.muted ? "muted" : saveNote.ok ? "ok" : "bad")} role="status">
                {saveNote.text}
              </p>
            )}
            <button className="primary" disabled={saving || !!missing} title={missing ?? (scope === "one" ? undefined : "Changes them with everything they start")} onClick={() => void recolorScope()}>
              <Paintbrush size={16} />
              {saving ? "Working…" : scope === "ticked" ? `Recolor ${count(ticked.size, "effect")}` : scope === "all" ? `Recolor all ${shown.length}` : some ? `Recolor ${count(chosen.length, "part")}` : "Recolor this effect"}
            </button>
            <div>
              <button
                disabled={saving || scope === "all" || (scope === "one" && (!chosen.length || hidden === "all"))}
                title={scope === "all" ? "Tick the effects to hide" : some && scope === "one" ? "Makes only the ticked parts invisible in the game" : "Makes it invisible in the game, with everything it starts"}
                onClick={() => void hideScope()}
              >
                <EyeOff size={15} /> {scope === "one" && hidden === "all" ? "Hidden" : "Hide"}
              </button>
              <button disabled={saving || !canUndo} title={scope === "all" ? "Takes back every recolor and hiding" : "Takes back what this page did to it"} onClick={() => void undoScope()}>
                <RotateCcw size={15} /> {scope === "all" ? "Undo all" : "Undo"}
              </button>
              <button className="icon-btn" title="More" aria-label="More" onClick={(e) => openMenu(e, more)}>
                <MoreHorizontal size={17} />
              </button>
            </div>
          </footer>
        </aside>
      )}
    </div>
  );
}

const NO_COLORS: Rgb[] = [];
const NO_NAMES: ReadonlyMap<string, string> = new Map();

/** A tile of the overview: its picture is drawn only while it is near the screen. */
function Near({ children, on }: { children: ReactNode; on: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    const io = new IntersectionObserver((es) => setNear(es[es.length - 1].isIntersecting), { rootMargin: "250px" });
    io.observe(box.current!);
    return () => io.disconnect();
  }, []);
  return (
    <div className={"rc-tile" + (on ? " on" : "")} ref={box}>
      {near && children}
    </div>
  );
}

const NONE: string[] = [];
const NO_SLOTS: FileSlot[] = [];
const NO_KEEP: ReadonlySet<string> = new Set();
/** An effect as the mod has it now. */
const keyOf = (path: string, version: string) => `${version} ${path}`;

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** A file name people can read: no folder, no extension, underscores as spaces. */
function readable(p: string, names: HeroNames) {
  const folders = p.split("/");
  const words = folders.pop()!.replace(/\.vpcf_c$/, "").replace(/_/g, " ");
  // A code can be a common word: only the hero whose folder it lies in is meant.
  const hero = folders[1] === "abilities" && folders[2] ? heroCode(folders[2], names) : null;
  return hero ? heroWords(words, names, hero) : words;
}
/** The same in the list of a hero, where the name need not say whose it is. */
function within(hero: string, name: string) {
  const rest = name.startsWith(hero + " ") ? name.slice(hero.length + 1) : name;
  return rest.charAt(0).toUpperCase() + rest.slice(1);
}
