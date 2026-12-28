import { modelsToVpk } from "../lib/extract";
import { useEffect, useMemo, useRef, useState } from "react";
import { call } from "../lib/call";
import { noted } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import type { ExtractResult as Result, HeroNames, ModelEntry } from "../lib/commands.gen";
import { open } from "@tauri-apps/plugin-dialog";
import { Bone, Boxes, Check, Clapperboard, Download, FolderOpen, Image as ImageIcon, Layers, Plus, Search, Triangle, Users, X, PackagePlus } from "lucide-react";
import { heroCode, heroFace, heroNames, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { folderHero, tellApart } from "../lib/modelHeroes";
import { outsideText, searchModels } from "../lib/modelSearch";
import { fetchOpening } from "../lib/backend";
import type { BoneConstraint } from "../types";
import ModelPreview from "../components/ModelPreview";
import Thumb from "../components/Thumb";
import { grouped } from "../lib/numbers";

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
/** Its portrait: panorama/images/heroes/<hero>_sm_psd (without _v2 and the like). */
const portrait = (hero: string) => `panorama/images/heroes/${heroFace(hero)}_sm_psd.vtex_c`;
const modelHero = (p: string, names: HeroNames) => {
  const folder = heroOf(p);
  return folder ? folderHero(folder, names, heroCode) : null;
};
const fmt = (b: number) => (b > 1048576 ? (b / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(b / 1024)) + " KB");
const count = (n: number) => `${grouped(n)} model${n === 1 ? "" : "s"}`;
const stem = (p: string) => p.slice(p.lastIndexOf("/") + 1).replace(/\.vmdl_c$/, "");
const img = (path: string, max = 128) => call("extractor_image", { path, max });

/** Get game models out as .glb (opens in Blender) or as their raw compiled files, with a live preview. */
export default function Extractor({ active }: { active: boolean }) {
  const [pak, setPak] = useState<string | null>(null);
  const [models, setModels] = useState<ModelEntry[] | null>(null);
  const [err, setErr] = useState("");
  const [group, setGroup] = useState<GroupId>("heroes");
  const [hero, setHero] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [focus, setFocus] = useState<string | null>(null);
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
  const stripRef = useRef<HTMLDivElement>(null);

  const openPak = async (path?: string | null) => {
    setErr("");
    try {
      const r = await call("extractor_open", { path: path ?? null });
      setPak(r.path);
      save({ pak: r.path });
      const found = await call("extractor_models");
      setModels(found);
      const known = await heroNames();
      setHero((cur) => cur ?? rememberedHero(found.flatMap((m) => modelHero(m.path, known)?.key ?? []), [], known));
    } catch (e) {
      setErr(String(e));
    }
  };
  useEffect(() => {
    if (active && !pak) void openPak(saved().pak);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  // Heroes with models, by name.
  const heroes = useMemo(() => {
    const m = new Map<string, { name: string; n: number }>();
    for (const x of models ?? []) {
      const h = modelHero(x.path, names);
      if (h) m.set(h.key, { name: h.name, n: (m.get(h.key)?.n ?? 0) + 1 });
    }
    return [...m.entries()].sort((a, b) => a[1].name.localeCompare(b[1].name));
  }, [models, names]);

  // The chosen hero is often far along the strip.
  useEffect(() => {
    const strip = stripRef.current;
    const on = strip?.querySelector(".ex2-hero.on");
    if (!strip || !on) return;
    const [a, b] = [on.getBoundingClientRect(), strip.getBoundingClientRect()];
    if (a.left < b.left || a.right > b.right) on.scrollIntoView({ block: "nearest", inline: "center" });
  }, [active, group, hero, heroes]);

  const { shown, outside } = useMemo(() => {
    const g = GROUPS.find((x) => x.id === group)!;
    const inFilter = (m: ModelEntry) => g.test(m.path) && (group !== "heroes" || !hero || modelHero(m.path, names)?.key === hero);
    // A renamed hero is found by the game's name too.
    const called = (h: ReturnType<typeof modelHero>) => (h ? `${h.name} ${names.game[h.key] ?? ""}` : "");
    return searchModels(models ?? [], q, (m) => m.path + " " + called(modelHero(m.path, names)), inFilter);
  }, [models, group, hero, q, names]);
  const rows = shown.slice(0, 500);
  const only = (group === "heroes" && heroes.find(([h]) => h === hero)?.[1].name) || GROUPS.find((x) => x.id === group)!.label;
  const queued = tellApart([...picked], stem);
  const ended = tellApart(results?.map((r) => r.path) ?? [], stem);

  // Something to look at straight away.
  useEffect(() => {
    if (rows.length && (!focus || !shown.some((m) => m.path === focus))) setFocus((rows.find((r) => !r.path.includes("/_")) ?? rows[0]).path);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown]);

  const toggle = (p: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (n.has(p)) n.delete(p);
      else n.add(p);
      return n;
    });

  const onKey = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== " ") return;
    e.preventDefault();
    if (e.key === " ") {
      if (focus) toggle(focus);
      return;
    }
    const i = rows.findIndex((r) => r.path === focus);
    const next = rows[Math.max(0, Math.min(rows.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (next) {
      setFocus(next.path);
      listRef.current?.querySelector(`[data-p="${CSS.escape(next.path)}"]`)?.scrollIntoView({ block: "nearest" });
    }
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
      setResults(await call("extractor_export", { paths, outDir: dir, glb, raw }));
    } catch (e) {
      // It says how many are done.
      if (!String(e).startsWith("Cancelled.")) return said.ended("extract", e), setErr(String(e));
      noted("extract", "cancelled", e);
      setStopped(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="ex2">
      <header className="ex2-top">
        <div className="seg">
          {GROUPS.map((g) => (
            <button key={g.id} className={g.id === group ? "on" : ""} onClick={() => (setGroup(g.id), setHero(null))}>
              {g.label}
            </button>
          ))}
        </div>
        <label className="img-search">
          <Search size={14} />
          <input placeholder="Model or hero name…" title="Search models by their name, folder or hero" aria-label="Search models" value={q} onChange={(e) => setQ(e.target.value)} />
          {q && (
            <button className="search-clear" onClick={() => setQ("")}>
              <X size={13} />
            </button>
          )}
        </label>
        <span className="muted small">{models ? count(shown.length) : pak ? "Reading the list of models from the game files…" : ""}</span>
        <span className="ex2-src muted small" title={pak ?? ""}>
          <FolderOpen size={13} /> {pak ? pak.split(/[\\/]/).slice(-3).join("/") : "game files not found"}
          <button
            className="small-btn ghost"
            onClick={async () => {
              const p = await open({ multiple: false, title: "Deadlock's game/citadel/pak01_dir.vpk", filters: [{ name: "VPK", extensions: ["vpk"] }] });
              if (typeof p === "string") void openPak(p);
            }}
          >
            Change…
          </button>
        </span>
      </header>

      {group === "heroes" && heroes.length > 0 && (
        <div className="ex2-heroes" ref={stripRef}>
          <button className={"ex2-hero all" + (!hero ? " on" : "")} onClick={() => setHero(null)}>
            <span className="ex2-portrait">
              <Users size={20} />
            </span>
            <span className="ex2-hname">All heroes</span>
          </button>
          {heroes.map(([h, { name, n }]) => (
            <button key={h} className={"ex2-hero" + (hero === h ? " on" : "")} onClick={() => (setHero(hero === h ? null : h), rememberHero(h, names))} title={`${name}: ${count(n)}`}>
              <Thumb id={"ex:" + portrait(h)} className="ex2-portrait" load={() => img(portrait(h), 96)} fallback={<span>{name.slice(0, 1)}</span>} />
              <span className="ex2-hname">{name}</span>
              <span className="ex2-hcount">{n}</span>
            </button>
          ))}
        </div>
      )}

      {err && <p className="vfx-err small">{err}</p>}

      <div className="ex2-body">
        <div className="ex2-list" ref={listRef} tabIndex={0} onKeyDown={onKey}>
          {outside > 0 && (
            <div className="ex2-outside small">
              <span>{outsideText(only, shown.length, outside)}</span>
              <button className="small-btn" onClick={() => (setGroup("all"), setHero(null))}>
                Search everything
              </button>
            </div>
          )}
          {rows.map((m) => {
            const h = modelHero(m.path, names);
            const folder = m.path.slice(7, m.path.lastIndexOf("/"));
            return (
              <div key={m.path} data-p={m.path} className={"ex2-row" + (focus === m.path ? " focus" : "") + (picked.has(m.path) ? " on" : "")} onClick={() => setFocus(m.path)} title={m.path}>
                <input type="checkbox" checked={picked.has(m.path)} onClick={(e) => e.stopPropagation()} onChange={() => toggle(m.path)} />
                {h ? (
                  <Thumb id={"ex:" + portrait(h.key)} className="ex2-mini" load={() => img(portrait(h.key), 96)} fallback={<Boxes size={14} />} />
                ) : (
                  <span className="ex2-mini">
                    <Boxes size={14} />
                  </span>
                )}
                <span className="ex2-rname">
                  <b>{stem(m.path)}</b>
                  <span className="muted small">{h && names.shown[h.key] ? `${h.name} · ${folder}` : folder}</span>
                </span>
                <span className="muted small ex2-size">{fmt(m.size)}</span>
              </div>
            );
          })}
          {models && !shown.length && !outside && <p className="muted small ex2-empty">Nothing matches.</p>}
          {shown.length > rows.length && <p className="muted small ex2-empty">Showing 500 of {grouped(shown.length)}. Search to narrow it down.</p>}
        </div>

        <section className="ex2-preview">
          {focus ? (
            <FocusCard key={focus} path={focus} names={names} picked={picked.has(focus)} onPick={() => toggle(focus)} onExtract={() => extract([focus])} onVpk={() => void modelsToVpk(stem(focus), [focus])} busy={busy} />
          ) : (
            <div className="details-empty">
              <Boxes size={30} />
              <p>Pick a model to see it here.</p>
            </div>
          )}
        </section>

        <aside className="ex2-side">
          <div className="sec-title">Extract list</div>
          {picked.size === 0 ? (
            <p className="muted small">Tick models (or press Space on one) to collect them here, then extract them all at once.</p>
          ) : (
            <div className="ex2-queue">
              {[...picked].map((p) => (
                <div key={p} className="ex2-qrow" title={p}>
                  <span onClick={() => setFocus(p)}>{queued.get(p)}</span>
                  <button className="ghost small-btn" onClick={() => toggle(p)} title="Take it off the list">
                    <X size={12} />
                  </button>
                </div>
              ))}
              <button className="small-btn ghost" onClick={() => setPicked(new Set())}>
                Clear all
              </button>
            </div>
          )}
          <div className="sec-title">As</div>
          <label className="alpha-opt">
            <input type="checkbox" checked={glb} onChange={(e) => (setGlb(e.target.checked), save({ glb: e.target.checked }))} /> <b>.glb</b> with textures and skeleton (opens in Blender)
          </label>
          <label className="alpha-opt">
            <input type="checkbox" checked={raw} onChange={(e) => (setRaw(e.target.checked), save({ raw: e.target.checked }))} /> <b>Raw game files</b> (model, materials, textures)
          </label>
          <div className="ex-out">
            <span className="muted small">Save to</span>
            <span className="mono small" title={out}>
              {out || "pick a folder"}
            </span>
            <button className="small-btn ghost" onClick={pickOut}>
              <FolderOpen size={13} /> Folder…
            </button>
          </div>
          <button className="primary" disabled={!picked.size || (!glb && !raw) || busy} onClick={() => extract([...picked])}>
            <Download size={14} /> {busy ? "Extracting…" : `Extract ${picked.size || ""}`}
          </button>
          <button disabled={!picked.size || busy} onClick={() => void modelsToVpk(picked.size === 1 ? stem([...picked][0]) : "models", [...picked])} title="The models with every material, texture and file they use, in one VPK">
            <PackagePlus size={14} /> Extract to VPK…
          </button>
          {stopped && <p className="ex2-stopped small">{stopped}</p>}
          {results && (
            <div className="ex-results small">
              <p className="ok-text">
                <Check size={13} /> {results.filter((r) => r.ok).length} of {results.length} extracted to <span className="mono">{out}</span>
              </p>
              {results
                .filter((r) => !r.ok)
                .map((r) => (
                  <p key={r.path} className="vfx-err">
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
          )}
        </aside>
      </div>
    </div>
  );
}

function FocusCard({
  path,
  names,
  picked,
  onPick,
  onExtract,
  onVpk,
  busy,
}: {
  path: string;
  names: HeroNames;
  picked: boolean;
  onPick: () => void;
  onExtract: () => void;
  onVpk: () => void;
  busy: boolean;
}) {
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
  const h = modelHero(path, names);
  const textures = sum?.materials.flatMap((m) => m.textures.filter((t) => t.found && !t.path.startsWith("materials/default/"))) ?? [];
  const uniq = [...new Map(textures.map((t) => [t.file, t])).values()];
  return (
    <div className="ex2-focus">
      <div className="ex2-fhead">
        <div>
          <div className="ex2-fname">{stem(path)}</div>
          <div className="muted small mono">{path}</div>
        </div>
        {h && <span className="tbadge ft-purple">{h.name}</span>}
      </div>
      <div className="ex2-actions">
        <button className={picked ? "" : "primary"} onClick={onPick}>
          {picked ? <Check size={14} /> : <Plus size={14} />} {picked ? "On the extract list" : "Add to extract list"}
        </button>
        <button onClick={onExtract} disabled={busy}>
          <Download size={14} /> Extract just this
        </button>
        <button onClick={onVpk} disabled={busy} title="This model and every file it uses, in a VPK">
          <PackagePlus size={14} /> To VPK…
        </button>
      </div>
      <ModelPreview
        id={path}
        load={() => call("extractor_glb", { path })}
        opening={() => fetchOpening(path, true)}
        constraints={sum?.constraints}
        height={360}
      />
      {err && <p className="vfx-err small">{err}</p>}
      {sum && (
        <div className="ex2-stats">
          <span>
            <Triangle size={13} /> {grouped(sum.stats.triangles)} triangles
          </span>
          <span>
            <Bone size={13} /> {sum.stats.bones} bones
          </span>
          <span>
            <Layers size={13} /> {sum.materials.length} material{sum.materials.length === 1 ? "" : "s"}
          </span>
          <span>
            <Clapperboard size={13} /> {sum.stats.clips} animation{sum.stats.clips === 1 ? "" : "s"}
          </span>
          <span>
            <ImageIcon size={13} /> {uniq.length} texture{uniq.length === 1 ? "" : "s"}
          </span>
        </div>
      )}
      {uniq.length > 0 && (
        <>
          <div className="sec-title">Textures</div>
          <div className="ex2-texgrid">
            {uniq.map((t) => (
              <div key={t.file} className="ex2-tex" title={t.path}>
                <Thumb id={"ex:" + t.file} className="checker" load={() => img(t.file, 192)} fallback={<ImageIcon size={16} />} />
                <span className="small muted">{t.slot.replace(/^g_t/, "")}</span>
              </div>
            ))}
          </div>
        </>
      )}
      {sum && sum.clips.length > 0 && (
        <>
          <div className="sec-title">Animations ({sum.clips.length})</div>
          <div className="ex2-clips">
            {sum.clips.slice(0, 60).map((c, i) => (
              <span key={i} className="tag">
                {c.name}
              </span>
            ))}
            {sum.clips.length > 60 && <span className="muted small">and {sum.clips.length - 60} more</span>}
          </div>
        </>
      )}
    </div>
  );
}
