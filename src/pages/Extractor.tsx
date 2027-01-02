import { copyText } from "../lib/copyText";
import { modelsToVpk } from "../lib/extract";
import { useEffect, useMemo, useRef, useState } from "react";
import { call } from "../lib/call";
import { noted } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import type { ExtractResult as Result, HeroNames, ModelEntry } from "../lib/commands.gen";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, Copy, Download, FolderOpen, Image as ImageIcon, Loader2, MoreHorizontal, PackagePlus, TriangleAlert, X } from "lucide-react";
import { heroCode, heroNames, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { folderHero, heroRank, modelTitle, tellApart } from "../lib/modelHeroes";
import { outsideText, searchModels } from "../lib/modelSearch";
import { fetchOpening } from "../lib/backend";
import type { BoneConstraint } from "../types";
import { howOf, NOTHING, pick, reached, step, tick, type Picks } from "../lib/pick";
import { toast } from "../lib/toast";
import { openMenu } from "../components/ContextMenu";
import FindBox from "../components/FindBox";
import HeroFace from "../components/HeroFace";
import HeroPick from "../components/HeroPick";
import ModelPreview from "../components/ModelPreview";
import { usePane } from "../components/PaneGrip";
import Popover from "../components/Popover";
import Thumb from "../components/Thumb";
import { slotName } from "../viewer/features";
import { grouped } from "../lib/numbers";
import "./extractor.css";

type TexRef = { slot: string; path: string; file: string; found: boolean };
type Summary = {
  stats: { vertices: number; triangles: number; bones: number; materials: number; clips: number };
  clips: { name: string }[];
  materials: { path: string; file: string; found: boolean; shader: string; textures: TexRef[] }[];
  constraints?: BoneConstraint[];
};

const GROUPS = [
  { id: "heroes", label: "Heroes", test: (p: string) => /^models\/heroes(_staging|_wip)?\//.test(p) },
  { id: "abilities", label: "Abilities", test: (p: string) => /^models\/(abilities|particle)\//.test(p) },
  { id: "weapons", label: "Weapons", test: (p: string) => /weapon|\/guns?\//.test(p) },
  { id: "npcs", label: "NPCs", test: (p: string) => /^models\/npc/.test(p) },
  { id: "items", label: "Items", test: (p: string) => /^models\/(items|props_gameplay)\//.test(p) },
  { id: "props", label: "Props", test: (p: string) => /^models\/props/.test(p) },
  { id: "world", label: "World", test: (p: string) => /^models\/(architecture|hideout|factory|park|foliage|railings)\//.test(p) },
  { id: "all", label: "Everything", test: () => true },
] as const;
type GroupId = (typeof GROUPS)[number]["id"];

const KEY = "df.extractor";
const saved = (): { pak?: string; out?: string; glb?: boolean; raw?: boolean } => {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
};
const save = (p: object) => localStorage.setItem(KEY, JSON.stringify({ ...saved(), ...p }));

/** The hero folder a model lies in: models/heroes_staging/<hero>/... */
const heroOf = (p: string) => /^models\/heroes[^/]*\/([^/_][^/]*)\//.exec(p)?.[1] ?? null;
const modelHero = (p: string, names: HeroNames) => {
  const folder = heroOf(p);
  return folder ? folderHero(folder, names, heroCode) : null;
};
const fmt = (b: number) => (b > 1048576 ? (b / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(b / 1024)) + " KB");
const count = (n: number) => `${grouped(n)} model${n === 1 ? "" : "s"}`;
const stem = (p: string) => p.slice(p.lastIndexOf("/") + 1).replace(/\.vmdl_c$/, "");
const img = (path: string, max = 128) => call("extractor_image", { path, max });
/** This page works without a mod, so the heroes' faces come from the game's files. */
const FACES = { id: "ex", load: (path: string) => img(path, 96) };
const MORE = 500;

/** Get game models out as .glb (opens in Blender) or as their raw compiled files, with a live preview. */
export default function Extractor({ active }: { active: boolean }) {
  const [pak, setPak] = useState<string | null>(null);
  const [models, setModels] = useState<ModelEntry[] | null>(null);
  const [lost, setLost] = useState(false); // the game was not found
  const [err, setErr] = useState("");
  const [group, setGroup] = useState<GroupId>("heroes");
  const [hero, setHero] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState<Picks>(NOTHING);
  const [most, setMost] = useState(MORE);
  const [out, setOut] = useState(saved().out ?? "");
  const [glb, setGlb] = useState(saved().glb ?? true);
  const [raw, setRaw] = useState(saved().raw ?? false);
  const [busy, setBusy] = useState(false);
  const said = useSaidHere(active);
  useEffect(() => {
    said.showing("extract", err);
  }, [err]);
  const [stopped, setStopped] = useState("");
  const [results, setResults] = useState<Result[] | null>(null);
  const names = useHeroNames();
  const listRef = useRef<HTMLDivElement>(null);
  const { pane, grip } = usePane("extractor", [240, 560]);

  const openPak = async (path?: string | null) => {
    setErr("");
    setLost(false);
    try {
      const r = await call("extractor_open", { path: path ?? null });
      setPak(r.path);
      save({ pak: r.path });
      const found = await call("extractor_models");
      setModels(found);
      const known = await heroNames();
      setHero((cur) => cur ?? rememberedHero(found.flatMap((m) => modelHero(m.path, known)?.key ?? []), [], known));
      return true;
    } catch (e) {
      setErr(String(e));
      setLost(true);
      return false;
    }
  };
  useEffect(() => {
    if (!active || pak) return;
    const last = saved().pak;
    // The game may have moved since: then it is looked for as the first time.
    void openPak(last).then((ok) => void (!ok && last && openPak()));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);
  async function choosePak() {
    const p = await open({ multiple: false, title: "Deadlock's game/citadel/pak01_dir.vpk", filters: [{ name: "VPK", extensions: ["vpk"] }] });
    if (typeof p === "string") void openPak(p);
  }

  // Heroes with models, by name.
  const heroes = useMemo(() => {
    const m = new Map<string, { name: string; n: number }>();
    for (const x of models ?? []) {
      const h = modelHero(x.path, names);
      if (h) m.set(h.key, { name: h.name, n: (m.get(h.key)?.n ?? 0) + 1 });
    }
    return [...m.entries()].sort((a, b) => a[1].name.localeCompare(b[1].name));
  }, [models, names]);

  // Heroes by name, each one's own model first; then what belongs to none.
  const sorted = useMemo(() => {
    const keys = new Map((models ?? []).map((m) => [m.path, `${heroRank(m.path, names, heroCode) === 2 ? 1 : 0}${modelHero(m.path, names)?.name ?? "~"}\n${heroRank(m.path, names, heroCode)}`]));
    return [...(models ?? [])].sort((a, b) => keys.get(a.path)!.localeCompare(keys.get(b.path)!) || a.path.localeCompare(b.path));
  }, [models, names]);
  const { shown, outside, per } = useMemo(() => {
    const inGroup = (id: GroupId) => {
      const g = GROUPS.find((x) => x.id === id)!;
      return (m: ModelEntry) => g.test(m.path) && (id !== "heroes" || !hero || modelHero(m.path, names)?.key === hero);
    };
    // A renamed hero is found by the game's name too.
    const called = (h: ReturnType<typeof modelHero>) => (h ? `${h.name} ${names.game[h.key] ?? ""}` : "");
    const found = searchModels(sorted, q, (m) => m.path + " " + called(modelHero(m.path, names)), inGroup("all")).shown;
    const shown = found.filter(inGroup(group));
    return { shown, outside: q.trim() ? found.length - shown.length : 0, per: new Map(GROUPS.map((g) => [g.id, found.filter(inGroup(g.id)).length])) };
  }, [sorted, group, hero, q, names]);
  useEffect(() => void setMost(MORE), [group, hero, q]);
  const rows = shown.slice(0, most);
  const order = rows.map((r) => r.path);
  const only = (group === "heroes" && heroes.find(([h]) => h === hero)?.[1].name) || GROUPS.find((x) => x.id === group)!.label;
  const picked = [...sel.set];
  const at = sel.at && sel.set.has(sel.at) ? sel.at : (picked[picked.length - 1] ?? null);
  const bytes = useMemo(() => (models ?? []).reduce((n, m) => (sel.set.has(m.path) ? n + m.size : n), 0), [models, sel]);
  const queued = tellApart(picked, stem);
  const ended = tellApart(results?.map((r) => r.path) ?? [], stem);

  // Something to look at straight away; several picked models stay picked while you look elsewhere.
  useEffect(() => {
    if (!rows.length || sel.set.size > 1 || (at && shown.some((m) => m.path === at))) return;
    const first = (rows.find((r) => !r.path.includes("/_")) ?? rows[0]).path;
    setSel({ set: new Set([first]), at: first });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown]);

  const onKey = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      return setSel((s) => ({ set: new Set(order), at: s.at }));
    }
    const from = e.shiftKey ? reached(sel, order, true) : at;
    const to = e.key === "ArrowDown" ? step(order, from, 1) : e.key === "ArrowUp" ? step(order, from, -1) : null;
    if (!to) return;
    e.preventDefault();
    setSel((s) => pick(s, order, to, { shift: e.shiftKey }));
    listRef.current?.querySelector(`[data-p="${CSS.escape(to)}"]`)?.scrollIntoView({ block: "nearest" });
  };

  async function pickOut() {
    const d = await open({ directory: true, title: "Where to put the extracted models" });
    if (typeof d === "string") {
      setOut(d);
      save({ out: d });
      return d;
    }
    return null;
  }
  async function extract(paths: string[]) {
    const dir = out || (await pickOut());
    if (!dir || !paths.length) return;
    setResults(null);
    setErr("");
    setStopped("");
    setBusy(true);
    try {
      const r = await call("extractor_export", { paths, outDir: dir, glb, raw });
      // Only what did not go as asked stays on the page.
      if (r.every((x) => x.ok && !x.saved_as)) toast(`Extracted ${r.length === 1 ? stem(r[0].path) : count(r.length)} to ${dir}`);
      else setResults(r);
    } catch (e) {
      // It says how many are done.
      if (!String(e).startsWith("Cancelled.")) return said.ended("extract", e), setErr(String(e));
      noted("extract", "cancelled", e);
      setStopped(String(e));
    } finally {
      setBusy(false);
    }
  }
  const toVpk = (paths: string[]) => void modelsToVpk(paths.length === 1 ? stem(paths[0]) : "models", paths);

  const rowMenu = (e: React.MouseEvent, path: string) => {
    const these = sel.set.has(path) ? picked : [path];
    if (!sel.set.has(path)) setSel({ set: new Set(these), at: path });
    openMenu(e, [
      { title: these.length === 1 ? stem(path) : count(these.length) },
      { label: "Extract", icon: Download, off: busy || (!glb && !raw), run: () => void extract(these) },
      { label: "Save as a VPK…", icon: PackagePlus, off: busy, run: () => toVpk(these) },
      "line",
      { label: "Copy path", icon: Copy, run: () => void copyText(these.join("\n")) },
    ]);
  };

  if (!models)
    return (
      <div className="ip">
        <div className="lib-none xt-none" role={lost ? "alert" : "status"}>
          {lost ? <TriangleAlert size={32} strokeWidth={1.5} /> : <Loader2 size={28} className="spin" />}
          <b>{lost ? "Deadlock's files were not found" : "Reading the game's models"}</b>
          {lost && (
            <>
              <p>{err}</p>
              <button className="primary" onClick={() => void choosePak()}>
                Find pak01_dir.vpk…
              </button>
            </>
          )}
        </div>
      </div>
    );

  const as = [glb && ".glb", raw && "game files"].filter(Boolean).join(" and ");
  return (
    <div className="ip xt">
      <aside {...pane} className={"xt-list " + pane.className}>
        <div className="xt-top">
          {heroes.length > 0 && <HeroPick heroes={heroes.map(([id, h]) => ({ id, note: count(h.n) }))} value={group === "heroes" ? hero : null} all="All heroes" from={FACES} onPick={(h) => (setGroup("heroes"), setHero(h), h && rememberHero(h, names))} />}
          <button
            className="icon-btn"
            title="More"
            aria-label="More"
            onClick={(e) => openMenu(e, [{ title: pak ?? "" }, { label: "Read another game folder…", icon: FolderOpen, run: () => void choosePak() }, { label: "Pick everything shown", icon: Check, keys: "Ctrl+A", off: !order.length, run: () => setSel((s) => ({ set: new Set(order), at: s.at })) }])}
          >
            <MoreHorizontal size={16} />
          </button>
        </div>
        <FindBox value={q} onChange={setQ} label="Search models" placeholder="Search models" title="By name, folder or hero" shortcut />
        <div className="chips">
          {GROUPS.filter((g) => per.get(g.id) || g.id === group).map((g) => (
            <button key={g.id} className={"chip" + (g.id === group ? " on" : "")} aria-pressed={g.id === group} onClick={() => (setGroup(g.id), g.id !== "heroes" && setHero(null))}>
              {g.label} <small>{grouped(per.get(g.id) ?? 0)}</small>
            </button>
          ))}
        </div>
        <div className="xt-rows" ref={listRef} tabIndex={0} role="listbox" aria-multiselectable aria-label="Models" onKeyDown={onKey}>
          {outside > 0 && (
            <div className="xt-outside">
              <span>{outsideText(only, shown.length, outside)}</span>
              <button className="small-btn" onClick={() => (setGroup("all"), setHero(null))}>
                Search everything
              </button>
            </div>
          )}
          {rows.map((m) => {
            const h = hero ? null : modelHero(m.path, names);
            const folder = m.path.slice(7, m.path.lastIndexOf("/"));
            const on = sel.set.has(m.path);
            return (
              <div
                key={m.path}
                data-p={m.path}
                role="option"
                aria-selected={on}
                className={"xt-row" + (on ? " on" : "")}
                title={m.path}
                onClick={(e) => setSel((s) => pick(s, order, m.path, howOf(e)))}
                onContextMenu={(e) => rowMenu(e, m.path)}
              >
                <input type="checkbox" tabIndex={-1} aria-label={`Pick ${stem(m.path)}`} checked={on} onChange={() => {}} onClick={(e) => (e.stopPropagation(), setSel((s) => tick(s, order, m.path, howOf(e))))} />
                {h && <HeroFace hero={h.key} size={28} from={FACES} />}
                <span className="xt-name">
                  <b>{modelTitle(m.path, names, heroCode)}</b>
                  <small>{`${folder}/${stem(m.path)}`}</small>
                </span>
                <span className="xt-size">{fmt(m.size)}</span>
              </div>
            );
          })}
          {!shown.length && !outside && <p className="xt-empty">Nothing matches.</p>}
          {shown.length > rows.length && (
            <button className="fb-rest" onClick={() => setMost((n) => n + MORE)}>
              Show {grouped(Math.min(MORE, shown.length - rows.length))} more of {grouped(shown.length)}
            </button>
          )}
        </div>
        {grip}
      </aside>

      <section className="xt-main">
        {err && (
          <div className="lib-note bad" role="alert">
            <TriangleAlert size={15} />
            <span>{err}</span>
            <button className="icon-btn" title="Close" aria-label="Close" onClick={() => setErr("")}>
              <X size={15} />
            </button>
          </div>
        )}
        {stopped && <p className="lib-note" role="status"><span>{stopped}</span></p>}
        {results && (
          <div className="lib-note" role="status">
            <div className="xt-results">
              <p>
                {grouped(results.filter((r) => r.ok).length)} of {count(results.length)} extracted to <span className="mono">{out}</span>
              </p>
              {results
                .filter((r) => !r.ok)
                .map((r) => (
                  <p key={r.path} className="bad">
                    {ended.get(r.path)}: {r.error}
                  </p>
                ))}
              {results
                .filter((r) => r.saved_as)
                .map((r) => (
                  <p key={r.path} className="muted">
                    {stem(r.path)} was saved as <span className="mono">{r.saved_as}</span>, so that nothing with its name was replaced.
                  </p>
                ))}
            </div>
            <button className="icon-btn" title="Close" aria-label="Close" onClick={() => setResults(null)}>
              <X size={15} />
            </button>
          </div>
        )}
        {at ? <Look key={at} path={at} name={modelTitle(at, names, heroCode)} /> : <p className="xt-pick">Pick a model to see it here.</p>}
        <footer className="xt-bar">
          {picked.length > 1 && (
            <Popover label={count(picked.length)} title="The models you picked" panel="xt-queue">
              <div className="pop-h">{fmt(bytes)} together</div>
              {picked.map((p) => (
                <div key={p} title={p}>
                  <button className="link" onClick={() => setSel((s) => ({ ...s, at: p }))}>
                    {queued.get(p)}
                  </button>
                  <button className="icon-btn" title="Take it off the list" aria-label={`Take ${stem(p)} off the list`} onClick={() => setSel((s) => tick(s, [], p))}>
                    <X size={14} />
                  </button>
                </div>
              ))}
            </Popover>
          )}
          <Popover label={as ? `As ${as}` : "Choose what to save"} title="What to save, and where" panel="xt-as">
            <label>
              <input type="checkbox" checked={glb} onChange={(e) => (setGlb(e.target.checked), save({ glb: e.target.checked }))} />
              <span>
                <b>.glb</b>
                <small>With textures and skeleton. Opens in Blender.</small>
              </span>
            </label>
            <label>
              <input type="checkbox" checked={raw} onChange={(e) => (setRaw(e.target.checked), save({ raw: e.target.checked }))} />
              <span>
                <b>Game files</b>
                <small>The model, its materials and textures as they are in the game.</small>
              </span>
            </label>
            <div className="xt-out">
              <span title={out}>{out ? `To ${out}` : "You pick a folder the first time."}</span>
              <button className="small-btn" onClick={() => void pickOut()}>
                {out ? "Change…" : "Pick a folder…"}
              </button>
            </div>
          </Popover>
          <span className="xt-grow" />
          <button disabled={!picked.length || busy} onClick={() => toVpk(picked)} title="With every material, texture and file it uses, in one VPK">
            Save as a VPK…
          </button>
          <button className="primary" disabled={!picked.length || !as || busy} onClick={() => void extract(picked)}>
            {busy ? <Loader2 size={15} className="spin" /> : <Download size={15} />} {busy ? "Extracting…" : picked.length > 1 ? `Extract ${grouped(picked.length)}` : "Extract"}
          </button>
        </footer>
      </section>
    </div>
  );
}

/** One model over the whole space, with its name and what it is made of on it. */
function Look({ path, name }: { path: string; name: string }) {
  const [sum, setSum] = useState<Summary | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    let live = true;
    call("extractor_preview", { path })
      .then((s) => live && setSum(s as Summary))
      .catch((e) => live && setErr(String(e)));
    return () => {
      live = false;
    };
  }, [path]);
  const textures = sum?.materials.flatMap((m) => m.textures.filter((t) => t.found && !t.path.startsWith("materials/default/"))) ?? [];
  const uniq = [...new Map(textures.map((t) => [t.file, t])).values()];
  return (
    <div className="xt-look">
      <header>
        <h2 title={path}>{name}</h2>
        <p title={path}>{path.replace(/\.vmdl_c$/, "")}</p>
        {err && <p className="bad">{err}</p>}
        {sum && (
          <>
            <p>
              {grouped(sum.stats.triangles)} triangles, {grouped(sum.stats.bones)} bones, {sum.materials.length} material{sum.materials.length === 1 ? "" : "s"}
            </p>
            <div>
              {uniq.length > 0 && (
                <Popover label={`${uniq.length} texture${uniq.length === 1 ? "" : "s"}`} panel="xt-tex">
                  {uniq.map((t) => (
                    <figure key={t.file} title={t.path}>
                      <Thumb id={"ex:" + t.file} className="checker" load={() => img(t.file, 192)} fallback={<ImageIcon size={16} />} />
                      <figcaption>{slotName(t.slot)}</figcaption>
                    </figure>
                  ))}
                </Popover>
              )}
              {sum.clips.length > 0 && (
                <Popover label={`${grouped(sum.clips.length)} animation${sum.clips.length === 1 ? "" : "s"}`} panel="xt-clips">
                  {sum.clips.map((c, i) => (
                    <p key={i}>{c.name}</p>
                  ))}
                </Popover>
              )}
            </div>
          </>
        )}
      </header>
      <ModelPreview id={path} load={() => call("extractor_glb", { path })} opening={() => fetchOpening(path, true)} constraints={sum?.constraints} height="100%" />
    </div>
  );
}
