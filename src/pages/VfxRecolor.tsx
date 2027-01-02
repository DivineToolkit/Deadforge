import { filesToVpk } from "../lib/extract";
import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from "react";
import { useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { useUndoable } from "../lib/undo";
import { heroLabel, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import ColorPicker from "../components/ColorPicker";
import ColorChangeWheel from "../components/ColorChangeWheel";
import { usePane } from "../components/PaneGrip";
import Swatches from "../components/Swatches";
import Still from "../effects/Still";
import "../effects/effects.css";
import PartPicker from "../vfx/PartPicker";
import { planAlone } from "../vfx/open";
import FindBox from "../components/FindBox";
import GroupList, { type ListItem } from "../components/GroupList";
import { toggleStar, useMarks } from "../lib/marks";
import GameTest from "../components/GameTest";
import { applyRecolor, changesNothing, css, heatRange, PALETTES, parseHex, rgbToHsv, toHex, tweaked, type HeatBy, type Recolor, type Rgb, type Tweak } from "../vfx/color";
import { wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { endsLine, EVERY, filesHere, firstHero, fromMod, hiddenOf, isColorless, madeText, nextStep, noColors, withChanged, type Found } from "../vfx/effectList";
import type { ColorSlot } from "../types";

const EffectPreview = lazy(() => import("../components/EffectPreview"));
const EffectTile = lazy(() => import("../components/EffectTile"));

type Row = { path: string; size: number; origin: string; hero: string | null; colors: number | null; error: string | null; only_edit?: boolean };
type List = { heroes: string[]; detected: string[]; all_heroes: string[]; files: Row[]; /** The opened VPK is the game itself. */ whole_game?: boolean };
/** A color slot and the particle file (the effect or one of its child effects) it is in. */
type FileSlot = ColorSlot & { file: string };
/** An effect changed in the mod: how many colors it changed, and how many could not be written. */
type Saved = { path: string; changed: number; skipped: number; error: string | null; hidden?: boolean; /** Changed on this page, not only in the effect editor. */ look?: boolean; /** Another number with every change of the effect editor. */ own?: number };

const PAGE = 12;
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
  const [page, setPage] = useState(0);
  const [tab, setTab] = useState<Tab>("all");
  const { stars } = useMarks();
  const [file, setFile] = useState<string | null>(null);
  /** Effects ticked in the list, to change all of them at once. */
  const [ticked, setTicked] = useState<ReadonlySet<string>>(NO_KEEP);
  /** The last note is about the ticked effects. */
  const [batchNote, setBatchNote] = useState(false);
  /** Parts of the open effect that keep their colors. */
  const [keep, setKeep] = useState<ReadonlySet<string>>(NO_KEEP);
  const { pane, grip } = usePane("recolor");
  // The note stands in the one-effect view.
  const said = useSaidHere(active && view === "edit" && !!file);
  const [slots, setSlots] = useState<ColorSlot[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [raw, setRaw] = useState<string | null>(null);
  // Effects changed in the mod, by file.
  const [saved, setSaved] = useState<Map<string, Saved>>(new Map());
  const [saveNote, setSaveNote] = useState<{ ok: boolean; text: string; muted?: boolean } | null>(null);
  const [saving, setSaving] = useState(false);
  const made = useMemo(() => madeText(saved.values()), [saved]);
  const version = `${epoch} ${made}`;
  // Only what belongs to the effect that is open, never what the one before it left.
  const now = found && file && found.key === keyOf(file, version) ? found : null;
  const layerPaths = now?.paths ?? NONE;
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

  async function open(path: string) {
    setFile(path);
    setBusy(true);
    setErr(null);
    setSlots([]);
    setRaw(null);
    setSaveNote(null);
    said.forget("recolor");
    try {
      setSlots(await editCall<ColorSlot[]>("vfx_scan", { path }));
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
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
        setPage(0);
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
          (bad.length ? ` ${count(bad.length, "file")} failed: ${bad[0].path.split("/").pop()}: ${bad[0].error}` : "") +
          (ok.length ? " Save your changes (Ctrl+S), then try it in the game below." : ""),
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
          ? `${what}: ${count(ok.length, "file")} hidden. They won't show in game once packed (Undo brings them back).` +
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
    await act([...all], count(picked.length, "ticked effect"));
    setBatchNote(true);
  }

  async function revert(paths: string[] | null) {
    await editCall("vfx_revert", { paths });
    setSaveNote(null);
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
  const mine = mineRows.length;
  const withColors = mineRows.filter((f) => (f.colors ?? 0) > 0).length;
  const colorless = noColors(mineRows);
  // If the scan found no colors anywhere, hiding "files without colors" would hide everything.
  const hideEmpty = onlyColored && withColors > 0;

  const shown = useMemo(() => {
    // Spaces stand for underscores, and the words may come in any order.
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    const starred = new Set(stars);
    const inTab = (f: Row) => tab === "all" || (tab === "stars" ? starred.has(f.path) : tab === "changed" ? saved.has(f.path) : f.origin === "mod");
    return files.filter((f) => inTab(f) && words.every((w) => f.path.toLowerCase().includes(w)) && !(hideEmpty && isColorless(f)));
  }, [files, query, hideEmpty, tab, stars, saved]);
  const items = useMemo(
    () =>
      shown.map(
        (f): ListItem => ({
          id: f.path,
          name: prettyName(f.path),
          title: f.path,
          group: f.origin === "mod" ? "My mod" : f.hero ? heroLabel(f.hero, heroNames) : "Shared effects",
          sub: f.path.split("/").slice(1, -1).join("/"),
          tags: (
            <>
              <Swatches path={f.path} version={version} />
              {saved.has(f.path) && <span className="tag ok">{saved.get(f.path)!.hidden ? "hidden" : "changed"}</span>}
              {f.error && <span className="tag bad" title={f.error}>!</span>}
            </>
          ),
        }),
      ),
    [shown, saved, heroNames, version],
  );

  const pages = Math.max(1, Math.ceil(shown.length / PAGE));
  const tiles = shown.slice(page * PAGE, page * PAGE + PAGE);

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

  // Slider tracks show what the effect's main color becomes at each point of the slider.
  const tracks = (() => {
    const base = layerSlots.length
      ? layerSlots.map((x) => x.rgb as Rgb).reduce((a, b) => {
          const [, sa, va] = rgbToHsv(a), [, sb, vb] = rgbToHsv(b);
          return sb * vb > sa * va ? b : a;
        })
      : ([255, 80, 40] as Rgb);
    const css = (f: (p: number) => Rgb, n = 13) =>
      `linear-gradient(90deg, ${Array.from({ length: n }, (_, i) => toHex(f(i / (n - 1)))).join(", ")})`;
    return {
      hue: css((p) => tweaked(base, { hue: -180 + 360 * p, sat: t.sat, val: t.val })),
      sat: css((p) => tweaked(base, { hue: t.hue, sat: 2 * p, val: t.val }), 7),
      val: css((p) => tweaked(base, { hue: t.hue, sat: t.sat, val: 2 * p }), 7),
    };
  })();

  const controls = (
    <div className="vfx-card">
      <div className="step-head"><span className="step-n">2</span> Choose the new colors</div>
      <div className="vfx-colors-row">
      <div className="vfx-colors-left">
      <div className="vfx-modes">
        <button className={mode === "shift" ? "on" : ""} onClick={() => setMode("shift")}>Shift all colors</button>
        <button className={mode === "pick" ? "on" : ""} onClick={() => setMode("pick")}>Make it one color</button>
        <button className={mode === "palette" ? "on" : ""} onClick={() => setMode("palette")} title="Hot parts of the effect take the first color, cold parts the last">Palette (by temperature)</button>
      </div>
      {mode === "palette" ? (
        <PaletteEditor colors={palette} onChange={setPalette} by={heatBy} onBy={setHeatBy} keep={keepBrightness} onKeep={setKeepBrightness} />
      ) : mode === "shift" ? (
        <div className="vfx-tweak">
          <label>
            <span>Hue <b>{t.hue > 0 ? "+" : ""}{t.hue}°</b></span>
            <input className="grad-range" style={{ background: tracks.hue }} type="range" min={-180} max={180} value={t.hue} onChange={(e) => setT({ ...t, hue: +e.target.value })} onDoubleClick={() => setT({ ...t, hue: 0 })} />
          </label>
          <label>
            <span>Saturation <b>×{t.sat.toFixed(2)}</b></span>
            <input className="grad-range" style={{ background: tracks.sat }} type="range" min={0} max={2} step={0.05} value={t.sat} onChange={(e) => setT({ ...t, sat: +e.target.value })} onDoubleClick={() => setT({ ...t, sat: 1 })} />
          </label>
          <label>
            <span>Brightness <b>×{t.val.toFixed(2)}</b></span>
            <input className="grad-range" style={{ background: tracks.val }} type="range" min={0} max={2} step={0.05} value={t.val} onChange={(e) => setT({ ...t, val: +e.target.value })} onDoubleClick={() => setT({ ...t, val: 1 })} />
          </label>
          <button disabled={!changed} onClick={() => setT({ hue: 0, sat: 1, val: 1 })}>Reset</button>
          <span className="muted small">Your color settings stay when you pick another effect.</span>
        </div>
      ) : (
        <div className="vfx-pick">
          <ColorPicker value={picked} onChange={setPicked} />
          <label className="vfx-check">
            <input type="checkbox" checked={keepBrightness} onChange={(e) => setKeepBrightness(e.target.checked)} /> keep each color's own brightness (looks more natural)
          </label>
        </div>
      )}
      </div>
      {view === "edit" && layerSlots.length > 0 && (
        <div className="vfx-wheel">
          <ColorChangeWheel
            colors={layerSlots.map((x) => x.rgb as Rgb)}
            recolor={recolor}
            size={170}
            onHue={mode === "shift" ? (hue) => setT({ ...t, hue }) : undefined}
          />
        </div>
      )}
      </div>
    </div>
  );

  return (
    <div className="vfx">
      <aside className={"vfx-list " + pane.className} style={pane.style}>
        <div className="step-head"><span className="step-n">1</span> Pick an effect</div>
        <FindBox shortcut label="Search effects" placeholder="Search effects" value={query} onChange={(q) => (setQuery(q), setPage(0))} />
        <div className="list-tabs" role="group" aria-label="Which effects">
          {TABS.map(([t, label]) => (
            <button key={t} className={tab === t ? "on" : ""} aria-pressed={tab === t} onClick={() => (setTab(t), setPage(0))}>
              {label}
            </button>
          ))}
        </div>
        {(withGame || list.whole_game) && (
          <div className="vfx-heroes">
            <span className="muted small">Hero:</span>
            {list.heroes.map((h) => (
              <button key={h} className="chip on" title="Remove this hero" onClick={() => setHeroPick(list.heroes.filter((x) => x !== h))}>
                {h === EVERY ? "Every effect" : heroLabel(h, heroNames)} ×
              </button>
            ))}
            <select className="chip-add" value="" onChange={(e) => e.target.value && (setHeroPick([...list.heroes, e.target.value]), e.target.value !== EVERY && rememberHero(e.target.value, heroNames))}>
              <option value="">+ hero</option>
              {list.whole_game && !list.heroes.includes(EVERY) && <option value={EVERY}>Every effect in the game</option>}
              {list.all_heroes
                .filter((h) => !list.heroes.includes(h))
                .map((h) => (
                  <option key={h} value={h}>{heroLabel(h, heroNames)}</option>
                ))}
            </select>
            {heroPick && list.detected.length > 0 && (
              <button className="chip" title="Back to the heroes found in your VPK" onClick={() => setHeroPick(null)}>reset</button>
            )}
          </div>
        )}
        <div className="muted vfx-count">
          {loading
            ? "Reading particle files…"
            : `${shown.length} effect${shown.length === 1 ? "" : "s"}${fromMod(mine, hideEmpty ? mineRows.filter(isColorless).length : 0)}${saved.size ? ` · ${saved.size} changed` : ""}`}
        </div>
        {!loading && colorless && <p className={(colorless.bad ? "vfx-err" : "muted small") + " vfx-note"}>{colorless.text}</p>}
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
          empty={!loading && <p className="muted small gl-none">{tab === "stars" ? "Nothing starred here yet. Press the star beside an effect to keep it here." : tab === "changed" ? "Nothing changed yet." : "No effect matches."}</p>}
        />
        {ticked.size > 0 && (
          <div className="vfx-batch" role="group" aria-label="The ticked effects">
            <div className="vfx-batch-head">
              <b>{ticked.size} ticked</b>
              <button className="small-btn" onClick={() => setTicked(NO_KEEP)}>Untick all</button>
            </div>
            <button className="primary" disabled={saving || !changed || !ready} title={changed ? "Gives them the colors of step 2, with everything they start" : "Choose the new colors first"} onClick={() => void withTicked(applyTo)}>
              Recolor all {ticked.size}
            </button>
            <button className="danger-btn" disabled={saving} title="Make them invisible in game, with everything they start" onClick={() => void withTicked(hideFx)}>Hide in game</button>
            <button disabled={saving} title="Take back what this page did to them" onClick={() => void withTicked(async (paths) => revert(paths).finally(() => setSaving(false)))}>Undo</button>
            {batchNote && saveNote && <p className={"small " + (saveNote.muted ? "muted" : saveNote.ok ? "ok-text" : "vfx-err")}>{saveNote.text}</p>}
          </div>
        )}
        <details className="vfx-options">
          <summary>List options</summary>
          <label className="vfx-check"><input type="checkbox" checked={withGame || !!list.whole_game} disabled={list.whole_game} onChange={(e) => setWithGame(e.target.checked)} /> include the hero's effects from the game</label>
          <label className="vfx-check"><input type="checkbox" checked={onlyColored} onChange={(e) => setOnlyColored(e.target.checked)} /> hide my mod's files without colors</label>
        </details>
        {grip}
      </aside>

      <section className="vfx-main">
        <div className="vfx-tabs">
          <button className={view === "edit" ? "on" : ""} onClick={() => setView("edit")}>Edit one effect</button>
          <button className={view === "all" ? "on" : ""} onClick={() => setView("all")} disabled={shown.length === 0}>
            Browse all ({shown.length})
          </button>
        </div>

        {view === "edit" && (
          <>
            {!file && !loading && !err && (
              <p className="muted">
                {nextStep({ files: files.length, heroes: list.heroes.length, withGame })}
              </p>
            )}
            {err && <p className="vfx-err">{err}</p>}

            {file && (
              <>
                <div className="vfx-head">
                  <h2>{prettyName(file)}</h2>
                  <span className="muted small" title={file}>{file.split("/").slice(0, -1).join("/")}</span>
                  {layerPaths.length > 1 && <span className="tag">{count(layerPaths.length - 1, "child effect")}</span>}
                  {savedHere > 0 && <span className="tag ok">{hidden === "all" ? "hidden in game" : hidden ? "partly hidden in game" : "recolor applied"}</span>}
                  {unread > 0 && <span className="tag bad">{count(unread, "part")} of this effect could not be read</span>}
                </div>

                <div className="vfx-card">
                  <div className="vfx-bar">
                    <button onClick={() => setPlaying((p) => !p)}>{playing ? "❚❚ Pause" : "▶ Play"}</button>
                    <button onClick={() => (setPlaying(true), setRestart((n) => n + 1))}>↻ Restart</button>
                    <span className="seg">
                      <button className={compare ? "on" : ""} onClick={() => setCompare(true)}>Before | after</button>
                      <button className={!compare ? "on" : ""} onClick={() => setCompare(false)}>After only</button>
                    </span>
                    <label className="vfx-check">Zoom <input type="range" min={0.4} max={3} step={0.1} value={zoom} onChange={(e) => setZoom(+e.target.value)} /></label>
                  </div>
                  <div className="vfx-stage-row" title="Drag to look around, double-click to reset the view">
                    {active && (
                      <Suspense fallback={<div className="fx-wrap" />}>
                        <EffectPreview path={file} recolor={recolor} compare={compare} zoom={zoom} playing={playing} restart={restart} onFiles={showFiles} edits={saved} version={version} keep={keep} />
                      </Suspense>
                    )}
                  </div>
                </div>

                {here.length > 1 && <PartPicker parts={here} keep={keep} setKeep={setKeep} name={prettyName} done={(p) => (saved.has(p) ? (saved.get(p)!.hidden ? "hidden" : "changed") : null)} version={version} />}

                {controls}

                <div className="vfx-pair">
                <div className="vfx-card">
                  <div className="step-head"><span className="step-n">3</span> Apply the recolor</div>
                  <div className="vfx-save">
                    <button className="primary" disabled={saving || !changed || !ready || chosen.length === 0} onClick={() => (setBatchNote(false), void applyTo(chosen, name))}>
                      {some ? `Apply to ${count(chosen.length, "part")} of this effect` : "Apply to this effect"}
                    </button>
                    <button disabled={saving || !changed || !ready || shown.length === 0} onClick={() => (setBatchNote(false), void applyTo([...new Set([...shown.map((f) => f.path), ...chosen])], "All effects in the list"))}>
                      Apply to all {shown.length} in the list
                    </button>
                    <button
                      className="danger-btn"
                      disabled={saving || chosen.length === 0}
                      title={some ? "Make only the ticked parts invisible in game" : "Make this effect (and its child effects) invisible in game"}
                      onClick={() => (setBatchNote(false), void hideFx(chosen, name))}
                    >
                      {hidden === "all" ? "Hidden in game ✓" : some ? `Hide ${count(chosen.length, "part")} in game` : "Hide in game"}
                    </button>
                    {saved.size > 0 && <button onClick={() => void filesToVpk("recolor", { paths: [...saved.keys()] })} title="Every effect you changed, in a VPK of its own">Extract to VPK…</button>}
                    {savedHere > 0 && <button onClick={() => revert(here)}>Undo for this effect</button>}
                    {looks > 0 && <button onClick={() => revert(null)}>Undo all ({looks})</button>}
                  </div>
                  <p className="muted small">
                    {!ready
                      ? "Reading what this effect is made of…"
                      : !chosen.length
                      ? "Tick a part to change above."
                      : !changed
                      ? "Move a slider or pick a color first."
                      : saved.size
                        ? `${count(saved.size, "effect file")} changed in your mod.`
                        : "Nothing applied yet. The preview alone does not change your mod."}
                  </p>
                  {ending && <p className="muted small">{ending}</p>}
                  {saveNote && <p className={"small " + (saveNote.muted ? "muted" : saveNote.ok ? "ok-text" : "vfx-err")}>{saveNote.text}</p>}
                </div>

                <div className="vfx-card">
                  <div className="step-head"><span className="step-n">4</span> Try it in the game</div>
                  <GameTest refresh={saved.size} bare />
                </div>
                </div>

                <details className="vfx-card vfx-more">
                  <summary>Colors in this effect ({tableSlots.length})</summary>
                  {tableSlots.length === 0 ? (
                    <p className="muted small">{busy ? "Reading…" : "No colors found in this effect."}</p>
                  ) : (
                    <table className="vfx-table">
                      <thead><tr><th>Now</th><th>After</th><th>Where</th></tr></thead>
                      <tbody>
                        {tableSlots.map((x) => {
                          const after = keep.has(x.file) ? (x.rgb as Rgb) : applyRecolor(x.rgb, recolor);
                          return (
                            <tr key={x.file + x.path}>
                              <td><span className="swatch" style={{ background: css(x.rgb) }} /> {toHex(x.rgb)}</td>
                              <td><span className="swatch" style={{ background: css(after) }} /> {toHex(after)}</td>
                              <td className="muted" title={x.file + " : " + x.path}>
                                {x.file !== file ? prettyName(x.file) + " · " : ""}
                                {(x.class ?? "").replace(/^C_(INIT|OP)_/, "")} {x.field.replace(/^m_/, "")}
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  )}
                </details>

                <details className="vfx-card vfx-more">
                  <summary>About the preview</summary>
                  <p className="muted small">
                    The preview plays the effect and what it starts by the game's own rules, like the Effects page, which also says what is not as in the game yet. An effect that only others start plays inside one of them. Its place and size are those of the first ability that uses it.
                  </p>
                  <button onClick={() => (raw == null ? editCall<string>("vfx_raw", { path: file }).then(setRaw).catch((e) => setRaw(String(e))) : setRaw(null))}>
                    {raw == null ? "Show raw data" : "Hide raw data"}
                  </button>
                  {raw != null && <pre className="vfx-raw">{raw}</pre>}
                </details>
              </>
            )}
          </>
        )}

        {view === "all" && (
          <>
            {controls}
            <div className="vfx-pager">
              <button disabled={page === 0} onClick={() => setPage(page - 1)}>‹ Prev</button>
              <span className="muted small">page {page + 1} of {pages}</span>
              <button disabled={page + 1 >= pages} onClick={() => setPage(page + 1)}>Next ›</button>
              <span className="muted small">Hover a picture to play it, click to edit it.</span>
            </div>
            <Suspense fallback={null}>
            <div className="vfx-grid">
              {active && tiles.map((f) => (
                <EffectTile key={f.path} path={f.path} name={prettyName(f.path)} recolor={thumbRecolor} edits={saved} version={version} onOpen={() => (void open(f.path), setView("edit"))} />
              ))}
            </div>
            </Suspense>
          </>
        )}
      </section>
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
function prettyName(p: string) {
  return (p.split("/").pop() ?? p).replace(/\.vpcf_c$/, "").replace(/_/g, " ");
}

/** A palette like a paint tool's: color bars (click to change), how many, and how "hot" is judged. */
function PaletteEditor({ colors, onChange, by, onBy, keep, onKeep }: { colors: Rgb[]; onChange: (c: Rgb[]) => void; by: HeatBy; onBy: (b: HeatBy) => void; keep: boolean; onKeep: (k: boolean) => void }) {
  const setCount = (n: number) => {
    if (n === colors.length) return;
    if (n < colors.length) return onChange(colors.slice(0, n));
    // New bars continue the palette: a blend toward the last color.
    const out = [...colors];
    while (out.length < n) {
      const last = out[out.length - 1] ?? [255, 255, 255];
      out.push(last.map((x) => Math.round(x * 0.6)) as Rgb);
    }
    onChange(out);
  };
  return (
    <div className="pal">
      <div className="pal-bars">
        {colors.map((c, i) => (
          <label key={i} className="pal-bar" style={{ background: css(c) }} title={i === 0 ? "Hottest parts" : i === colors.length - 1 ? "Coldest parts" : "In between"}>
            <input type="color" value={toHex(c)} onChange={(e) => onChange(colors.map((x, j) => (j === i ? (parseHex(e.target.value) ?? x) : x)))} />
          </label>
        ))}
      </div>
      <div className="pal-ends muted small">
        <span>hot</span>
        <span>cold</span>
      </div>
      <div className="pal-row">
        <span className="pal-count">Colors: {colors.length}</span>
        <input type="range" min={1} max={8} step={1} value={colors.length} onChange={(e) => setCount(+e.target.value)} />
        <select value={by} onChange={(e) => onBy(e.target.value as HeatBy)} title="How the effect's colors are judged hot or cold">
          <option value="bright">Hot = bright</option>
          <option value="warm">Hot = warm (red, orange)</option>
        </select>
        <button className="ghost small" onClick={() => onChange([...colors].reverse())} title="Swap hot and cold">
          Reverse
        </button>
      </div>
      <div className="pal-presets">
        {PALETTES.map((p) => (
          <button key={p.name} className="chip" onClick={() => onChange(p.colors)}>
            <span className="pal-swatch" style={{ background: `linear-gradient(90deg, ${p.colors.map(css).join(", ")})` }} />
            {p.name}
          </button>
        ))}
      </div>
      <label className="vfx-check">
        <input type="checkbox" checked={keep} onChange={(e) => onKeep(e.target.checked)} /> keep each color's own brightness
      </label>
    </div>
  );
}
