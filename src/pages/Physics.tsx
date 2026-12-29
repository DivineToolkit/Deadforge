import { filesToVpk } from "../lib/extract";
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../lib/call";
import { Loader2, Pause, Play, RotateCcw, Save, Undo2, Wind, PackagePlus } from "lucide-react";
import type { BoneConstraint, ClipInfo } from "../types";
import { useExternalEdits, useModelSwaps, usePending } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { notPut } from "../lib/pending";
import { toast } from "../lib/toast";
import { ask } from "../lib/ask";
import type { HeroNames } from "../lib/commands.gen";
import { heroCode, useHeroNames } from "../lib/heroes";
import { listRank, tellApart } from "../lib/modelHeroes";
import { decideLeave } from "../lib/leave";
import { useUndoable } from "../lib/undo";
import { AddedPhysics, AddPhysicsEditor, AddPhysicsList, chainsOf, hasOwnCloth, looseBody, type AddInfo } from "../components/AddPhysics";
import ShaderToggle from "../components/ShaderToggle";
import KindPicker from "../components/KindPicker";
import { asKind, FEELS, KINDS, kindGuess } from "../components/physPresets";
import { DEFAULT_GROUP, type PhysicsClip, type AddChain, type GroupSetting, type PhysInfo, type PhysicsViewerHandle, type PhysSettings } from "../components/PhysicsViewer";

// three.js is big: only load it when this page shows a model.
const PhysicsViewer = lazy(() => import("../components/PhysicsViewer"));

type PhysModel = { path: string; dynamic: number; origin: "mod" | "game"; not_main?: boolean; error?: string };

type Summary = { clips: ClipInfo[]; constraints?: BoneConstraint[] };

/** The clip to start with: an upright run or walk forward, else an idle, else the first. */
function defaultClip(clips: ClipInfo[]): ClipInfo | undefined {
  const ok = clips.filter((c) => !c.additive);
  const by = (re: RegExp) => ok.find((c) => re.test(c.name));
  return by(/^primary_run_n$/i) ?? by(/^(?!.*crouch)(.*_)?run_n$/i) ?? by(/^run_?f(orward|wd)?$/i) ?? by(/run.*f(orward|wd)/i) ?? by(/^run/i) ?? by(/run/i) ?? by(/walk/i) ?? by(/idle/i) ?? ok[0];
}

/** One game clip of `path`: `u32 LE json_len`, info JSON, then a bones-only glb. */
async function fetchPhysClip(path: string, index: number): Promise<PhysicsClip> {
  const buf = await call("phys_clip_glb", { path, index });
  const jsonLen = new DataView(buf).getUint32(0, true);
  const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 4, jsonLen)));
  return { glb: buf.slice(4 + jsonLen), motion: meta.root_motion, looping: !!meta.looping, additive: !!meta.additive };
}

const SLIDERS: { key: keyof Omit<GroupSetting, "on">; label: string; hint: string; min: number; max: number }[] = [
  { key: "stiffness", label: "Stiffness", hint: "How strongly it holds its animated shape. Low = loose and floppy.", min: 0, max: 4 },
  { key: "gravity", label: "Gravity", hint: "How much it hangs down.", min: 0, max: 3 },
  { key: "weight", label: "Weight", hint: "Scales point mass in the model. Rods retain their compiled weights.", min: 0.25, max: 4 },
  { key: "radius", label: "Collision size", hint: "How thick each point is when it hits the body.", min: 0, max: 4 },
  { key: "friction", label: "Friction", hint: "How much it slides when it rubs on the body.", min: 0, max: 3 },
];

const emptySettings = (): PhysSettings => ({ groups: {}, colliders: {}, added: [], added_body: [], loose: 0 });
/** Settings with every part present (older saves have no added physics). */
const whole = (s: Partial<PhysSettings>): PhysSettings => ({ groups: s.groups ?? {}, colliders: s.colliders ?? {}, added: s.added ?? [], added_body: s.added_body ?? [], loose: s.loose ?? 0 });
const addedKey = (s: PhysSettings) => JSON.stringify([s.added, s.added_body, s.loose]);

const modelName = (p: string) => p.split("/").pop()!.replace(".vmdl_c", "");
/** "Geist (geist)" for a hero's main model, "Geist: hat" for another file of the hero, else the file's name. */
function modelLabel(path: string, names: HeroNames): string {
  const file = modelName(path);
  const folder = path.match(/^models\/heroes[^/]*\/([^/]+)\//)?.[1];
  const hero = folder && names.shown[heroCode(folder, names)];
  if (!hero) return file;
  return file === folder || heroCode(file, names) === heroCode(folder, names) ? `${hero} (${file})` : `${hero}: ${file}`;
}
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const isDefault = (g: GroupSetting) => g.on && SLIDERS.every((s) => Math.abs(g[s.key] - 1) < 1e-6);

// Settings to send: drop groups and colliders left at their defaults.
const clean = (s: PhysSettings): PhysSettings => ({
  ...s,
  groups: Object.fromEntries(Object.entries(s.groups).filter(([, g]) => !isDefault(g))),
  colliders: Object.fromEntries(Object.entries(s.colliders).filter(([, m]) => Math.abs(m - 1) > 1e-6)),
});

export default function Physics({ active, epoch }: { active: boolean; epoch: number }) {
  const [models, setModels] = useState<PhysModel[] | null>(null);
  const [withGame, setWithGame] = useState(false);
  const [path, setPath] = useState<string | null>(null);
  const [info, setInfo] = useState<PhysInfo | null>(null);
  const [glb, setGlb] = useState<ArrayBuffer | null>(null);
  const [settings, setSettings, resetSettings] = useUndoable<PhysSettings>(emptySettings, "physics change");
  const [offer, setOffer] = useState<AddInfo | null>(null);
  const [bonesErr, setBonesErr] = useState(""); // why nothing can be added
  const names = useHeroNames();
  const builtFor = useRef(""); // added physics that `info` was built with
  const [saved, setSaved] = useState<string>(""); // settings JSON as last saved
  const [sel, setSel] = useState<string | null>(null);
  const [clips, setClips] = useState<ClipInfo[]>([]);
  const [constraints, setConstraints] = useState<BoneConstraint[]>([]);
  const [clipIdx, setClipIdx] = useState<number | null>(null);
  const [clipGlb, setClipGlb] = useState<PhysicsClip | null>(null);
  const clipRequest = useRef(0);
  const [clipFilter, setClipFilter] = useState("");
  const [playing, setPlaying] = useState(true);
  const [inPlace, setInPlace] = useState(true);
  const [clipErr, setClipErr] = useState("");
  const [wind, setWind] = useState(4);
  const [windAngle, setWindAngle] = useState(0);
  const [speed, setSpeed] = useState(1);
  const [showPoints, setShowPoints] = useState(false);
  const [showColliders, setShowColliders] = useState(false);
  const [busy, setBusy] = useState("");
  const [err, setErr] = useState("");
  const [note, setNote] = useState("");
  const viewer = useRef<PhysicsViewerHandle>(null);

  const loadModels = () => {
    call("phys_models", { game: withGame })
      .then((l) => setModels(l as PhysModel[]))
      .catch((e) => (setErr(String(e)), setModels([])));
  };
  useEffect(() => {
    if (!active) return;
    setModels(null);
    loadModels();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, epoch, withGame]);

  const pickClip = async (p: string, index: number | null) => {
    const request = ++clipRequest.current;
    setClipIdx(index);
    setClipErr("");
    if (index === null) return setClipGlb(null);
    try {
      const clip = await fetchPhysClip(p, index);
      if (request !== clipRequest.current) return;
      setClipGlb(clip);
      setPlaying(true);
    } catch (e) {
      if (request !== clipRequest.current) return;
      setClipErr(String(e));
      setClipGlb(null);
    }
  };
  const shownClips = useMemo(() => {
    const q = clipFilter.trim().toLowerCase();
    const list = clips;
    return q ? list.filter((c) => c.name.toLowerCase().includes(q) || c.index === clipIdx) : list;
  }, [clips, clipFilter, clipIdx]);

  // Heroes first: the props outnumber them.
  const listed = useMemo(
    () =>
      models &&
      [...models].sort((a, b) => listRank(a, names, heroCode) - listRank(b, names, heroCode) || modelLabel(a.path, names).localeCompare(modelLabel(b.path, names))),
    [models, names],
  );
  const labels = useMemo(() => tellApart((models ?? []).map((m) => m.path), (p) => modelLabel(p, names)), [models, names]);

  const dirty = JSON.stringify(clean(settings)) !== JSON.stringify(clean(whole(JSON.parse(saved || "{}"))));

  const modelRequest = useRef(0);
  /** Show no model, or another one. */
  const clear = (p: string | null) => {
    modelRequest.current++;
    clipRequest.current++;
    setClips([]);
    setClipIdx(null);
    setClipErr("");
    setConstraints([]);
    setClipGlb(null);
    setPath(p);
    setErr("");
    setBonesErr("");
    setNote("");
    setSel(null);
    setInfo(null);
    setOffer(null);
    resetSettings(emptySettings());
    setSaved("");
    setGlb(null);
    setBusy("");
  };
  // Another mod was opened: its files may differ, and changes for the last one were asked about.
  const shownEpoch = useRef(epoch);
  useEffect(() => {
    if (shownEpoch.current === epoch) return;
    shownEpoch.current = epoch;
    clear(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [epoch]);
  /** Before the model's changes are left behind: false = stay. */
  const mayLeave = async () => {
    const leave = await decideLeave({
      unsaved: async () => dirty,
      ask: () =>
        ask({
          title: "Keep the physics you changed?",
          text: `You changed the physics of ${modelLabel(path!, names)} and did not put it into the mod.`,
          choices: [
            { id: "save", label: "Put into the mod", primary: true },
            { id: "discard", label: "Discard changes" },
            { id: "cancel", label: "Stay here" },
          ],
        }),
      save: apply,
    }).catch(() => "stay"); // `apply` shows why
    return leave !== "stay";
  };
  const openModel = async (p: string) => {
    if (dirty && (p === path || !(await mayLeave()))) return;
    clear(p);
    const request = modelRequest.current;
    setBusy("Reading the physics…");
    try {
      const inf = (await call("phys_read", { path: p })) as PhysInfo;
      if (request !== modelRequest.current) return;
      const s = whole(inf.settings);
      builtFor.current = addedKey(s);
      setInfo(inf);
      const bones = await (call("phys_bones", { path: p }) as Promise<AddInfo>).catch((e) => {
        if (request === modelRequest.current) setBonesErr(String(e));
        return null;
      });
      if (request !== modelRequest.current) return;
      setOffer(bones);
      resetSettings(s);
      setSaved(JSON.stringify(s));
      setBusy("Building the model…");
      const model = await call("model_preview_glb", { path: p });
      if (request !== modelRequest.current) return;
      setGlb(model);
      setBusy("Finding the animations…");
      const sum = await (call("phys_clips", { path: p }) as Promise<Summary>).catch(() => ({ clips: [] }) as Summary);
      if (request !== modelRequest.current) return;
      setClips(sum.clips);
      setConstraints(sum.constraints ?? []);
      const first = defaultClip(sum.clips);
      if (first) await pickClip(p, first.index);
    } catch (e) {
      if (request === modelRequest.current) setErr(String(e));
    } finally {
      if (request === modelRequest.current) setBusy("");
    }
  };
  /** Reads the model's saved tuning again. Changes not saved yet stay on the page. */
  const reread = () => {
    if (!path) return;
    (call("phys_read", { path }) as Promise<PhysInfo>)
      .then((inf) => {
        const s = whole(inf.settings);
        const json = JSON.stringify(s);
        setInfo((i) => (i ? { ...i, edited: inf.edited } : inf));
        if (JSON.stringify(clean(whole(JSON.parse(saved || "{}")))) === JSON.stringify(clean(s))) return;
        setSaved(json);
        // Else an undone or dropped change would go back in with the next Save.
        if (!dirty) resetSettings(s);
      })
      .catch(() => {});
  };
  useExternalEdits(() => {
    setNote("");
    reread();
  });
  // A camera repair on another page may have dropped the model's physics.
  useEffect(() => {
    if (active) reread();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  // Physics added or taken away: build it, so the preview shows it.
  const wanted = addedKey(settings);
  useEffect(() => {
    if (!path || !info || wanted === builtFor.current) return;
    let stale = false;
    const t = setTimeout(() => {
      (call("phys_preview", { path, settings }) as Promise<PhysInfo>)
        .then((inf) => {
          if (stale) return;
          builtFor.current = wanted;
          setErr("");
          setInfo((i) => ({ ...inf, edited: i?.edited ?? inf.edited }));
        })
        .catch((e) => !stale && setErr(`Can't add that physics: ${e}`));
    }, 300);
    return () => {
      stale = true;
      clearTimeout(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wanted, path, info === null]);

  const group = (id: string): GroupSetting => settings.groups[id] ?? DEFAULT_GROUP;
  const setGroup = (id: string, g: GroupSetting) => setSettings((s) => ({ ...s, groups: { ...s.groups, [id]: g } }));
  const setCollider = (id: string, m: number) => setSettings((s) => ({ ...s, colliders: { ...s.colliders, [id]: m } }));

  /** Puts the changes into the mod; throws when it can't, after showing why. */
  const apply = async () => {
    if (!path) return;
    setBusy("Putting the physics into the mod…");
    setErr("");
    try {
      const c = clean(settings);
      const r = await editCall("phys_apply", { path, settings: c });
      setSaved(JSON.stringify(c));
      setInfo((i) => (i ? { ...i, edited: r.changed > 0 } : i));
      setNote(
        r.changed === 0
          ? "Back to the model's own physics."
          : "Physics put into the mod. Save at the top writes it to disk." + (r.skipped ? " Some values can't change in this model and stay as they were." : ""),
      );
      loadModels();
    } catch (e) {
      setErr(String(e));
      throw e;
    } finally {
      setBusy("");
    }
  };
  usePending(dirty && !!path, () =>
    apply().catch((e) => {
      throw notPut("Physics", `The physics of ${modelLabel(path!, names)}`, String(e));
    }),
  );
  // The changes were made for the model that was there before.
  useModelSwaps((targets) => {
    if (!path || (targets && !targets.includes(path))) return;
    if (dirty) toast(`The physics changes you had not put into the mod for ${modelLabel(path, names)} were dropped: its model was replaced.`);
    clear(null);
  });
  const revert = async () => {
    if (!path) return;
    await editCall("phys_revert", { path }).catch((e) => setErr(String(e)));
    const s = emptySettings();
    setSel(null);
    setSettings(s);
    setSaved(JSON.stringify(s));
    setInfo((i) => (i ? { ...i, edited: false } : i));
    setNote("Back to the model's own physics.");
  };

  // Parts made only of added bones are edited in "Add physics" instead.
  const addedBones = new Set(settings.added.flatMap((c) => c.bones));
  const groups = (info?.groups ?? []).filter((g) => !g.nodes.every((i) => addedBones.has(info!.nodes[i]?.name)));
  const selAdd = sel?.startsWith("add:") ? settings.added.findIndex((c) => `add:${c.bones[0]}` === sel) : -1;
  const setAdd = (k: number, c: AddChain | null) => setSettings((s) => ({ ...s, added: c ? s.added.map((x, i) => (i === k ? c : x)) : s.added.filter((_, i) => i !== k) }));
  const focus = selAdd >= 0 ? (info?.groups.find((g) => g.nodes.some((i) => info.nodes[i].name === settings.added[selAdd].bones[1]))?.id ?? null) : sel;
  const selGroup = groups.find((g) => g.id === sel);
  const selCollider = info?.colliders.find((c) => c.id === sel);
  const colliderName = (c: { id: string; node: number; kind: string }) => `${c.kind === "capsule" ? "Capsule" : "Sphere"} on ${info!.nodes[c.node]?.name ?? "?"}`;
  const stats = useMemo(() => {
    if (!info) return null;
    const dyn = info.nodes.filter((n) => !n.pinned).length;
    return { dyn, rods: info.rods.length, colliders: info.colliders.length };
  }, [info]);

  return (
    <div className="phys">
      <aside className="phys-list">
        <div className="step-head">
          <span className="step-n">1</span> Pick a model
        </div>
        <label className="vfx-check">
          <input type="checkbox" checked={withGame} onChange={(e) => setWithGame(e.target.checked)} /> include the heroes from the game
        </label>
        {models === null && (
          <p className="muted small">
            <Loader2 size={13} className="spin" /> Looking for models with physics…
          </p>
        )}
        {models?.length === 0 && <p className="muted small">No model in this mod. Tick "include the heroes from the game" to change a hero's own hair and cloth.</p>}
        <div className="phys-models">
          {listed?.map((m) => (
            <button key={m.path} className={`phys-model${m.path === path ? " on" : ""}`} onClick={() => openModel(m.path)} title={m.path}>
              <span className="phys-model-name">{labels.get(m.path)}</span>
              <span className="muted small">{m.dynamic ? count(m.dynamic, "moving point") : "no physics yet"}</span>
              {m.origin === "mod" && <span className="tag">mod</span>}
              {m.not_main && <span className="tag" title="The game's hero data names another file as this hero's model, or no hero has this one. It can be an older model, or a form a hero takes.">not a main model</span>}
              {m.error && <span className="tag bad" title={m.error}>!</span>}
            </button>
          ))}
        </div>

        {info && (
          <>
            <div className="step-head">
              <span className="step-n">2</span> Pick what to change
            </div>
            {offer && hasOwnCloth(offer) && (
              <>
                <label className="vfx-check" title="Weaker pull to the animation, no limit on how far it may swing, and better collision with the hips and legs">
                  <input
                    type="checkbox"
                    checked={settings.loose > 0}
                    onChange={(e) => {
                      const on = e.target.checked;
                      const parts = looseBody(offer);
                      setSettings((s) => ({ ...s, loose: on ? 0.5 : 0, added_body: on ? [...new Set([...s.added_body, ...parts])] : s.added.length ? s.added_body : s.added_body.filter((b) => !parts.includes(b)) }));
                    }}
                  />
                  Loosen the hair and skirt
                </label>
                {settings.loose > 0 && (
                  <div className="phys-slider" title="How freely it swings">
                    <span>Looseness</span>
                    <input type="range" min={0.05} max={1} step={0.05} value={settings.loose} onChange={(e) => setSettings((s) => ({ ...s, loose: +e.target.value }))} />
                    <span className="phys-val">{settings.loose.toFixed(2)}</span>
                  </div>
                )}
              </>
            )}
            {groups.length === 0 && info.colliders.length === 0 && <p className="muted small">This model has no physics of its own.</p>}
            <div className="phys-groups">
              {groups.map((g) => {
                const gs = group(g.id);
                return (
                  <div key={g.id} className={`phys-group${sel === g.id ? " on" : ""}`} onClick={() => setSel(g.id)}>
                    <input
                      type="checkbox"
                      title={gs.on ? "Has physics. Untick to make it follow the animation exactly." : "No physics. Tick to let it move again."}
                      checked={gs.on}
                      onClick={(e) => e.stopPropagation()}
                      onChange={(e) => setGroup(g.id, { ...gs, on: e.target.checked })}
                    />
                    <span className="phys-group-name">{g.label}</span>
                    <span className="muted small">{count(g.nodes.length, g.kind === "cloth" ? "point" : "bone")}</span>
                    {!isDefault(gs) && <span className="tag ok">changed</span>}
                  </div>
                );
              })}
            </div>
            {info.colliders.length > 0 && (
              <>
                <div className="muted small phys-sub">Body collision ({info.colliders.length})</div>
                <div className="phys-groups">
                  {info.colliders.map((c) => (
                    <div key={c.id} className={`phys-group${sel === c.id ? " on" : ""}`} onClick={() => setSel(c.id)}>
                      <span className="phys-dot" />
                      <span className="phys-group-name">{colliderName(c)}</span>
                      {Math.abs((settings.colliders[c.id] ?? 1) - 1) > 1e-6 && <span className="tag ok">changed</span>}
                    </div>
                  ))}
                </div>
              </>
            )}
            {(offer || bonesErr) && (
              <>
                <div className="step-head">
                  <span className="step-n">3</span> Add physics to more bones
                </div>
                {offer ? (
                  <AddPhysicsList offer={offer} settings={settings} onChange={setSettings} sel={sel} onSel={setSel} />
                ) : (
                  <>
                    <AddedPhysics settings={settings} onChange={setSettings} sel={sel} onSel={setSel} />
                    <p className="vfx-err small" title={bonesErr}>
                      This model's bones can't be read, so no physics can be added to it.
                    </p>
                  </>
                )}
              </>
            )}
          </>
        )}
      </aside>

      <section className="phys-main">
        {!path && (
          <div className="phys-empty">
            <Wind size={30} />
            <h2>Physics</h2>
            <p className="muted">
              Tune how hair, earrings, skirts, coats and other cloth move: which parts swing, how stiff and heavy they are, how far they hang and how they hit the body. The preview runs the
              physics live while the model plays any of its own game animations.
            </p>
            <p className="muted small">You can also give physics to bones that have none: hair, tails, skirts, ears. It is built into the model the way Valve's own tools (CSDK) do it.</p>
          </div>
        )}
        {path && (
          <>
            <div className="phys-head">
              <strong>{labels.get(path) ?? modelLabel(path, names)}</strong>
              <ShaderToggle />
              <span className="muted small" title={path}>
                {path.split("/").slice(0, -1).join("/")}
              </span>
              {stats && (
                <span className="muted small">
                  {count(stats.dyn, "moving point")} · {count(stats.rods, "link")} · {count(stats.colliders, "collider")}
                </span>
              )}
              {clipGlb?.additive && <span className="muted small">Additive clip over bind pose</span>}
              {info?.edited && !dirty && <span className="tag ok">physics in the mod</span>}
            </div>
            <div className="phys-stage">
              {glb && info && (
                <Suspense fallback={null}>
                  <PhysicsViewer ref={viewer} glb={glb} info={info} settings={settings} clip={clipGlb} constraints={constraints} playing={playing} inPlace={inPlace} speed={speed} wind={wind} windAngle={windAngle} showPoints={showPoints} showColliders={showColliders} focus={focus} />
                </Suspense>
              )}
              {busy && (
                <div className="mp-busy">
                  <Loader2 size={22} className="spin" />
                  <span>{busy}</span>
                </div>
              )}
              <div className="phys-wind" title="Wind affects only the preview">
                <label><Wind size={15} /> Wind
                  <input type="range" min={0} max={20} step={1} value={wind} onChange={e => setWind(+e.target.value)} />
                  <span>{wind ? wind * 5 + "%" : "Off"}</span>
                </label>
                <select aria-label="Wind direction" disabled={!wind} value={windAngle} onChange={e => setWindAngle(+e.target.value)}>
                  <option value={0}>+X</option>
                  <option value={180}>−X</option>
                  <option value={90}>+Z</option>
                  <option value={270}>−Z</option>
                </select>
              </div>
              <div className="phys-toolbar">
                <button className="icon-btn" title={playing ? "Pause" : "Play"} disabled={!glb} onClick={() => setPlaying(!playing)}>
                  {playing ? <Pause size={15} /> : <Play size={15} />}
                </button>
                <input className="phys-clip-find" placeholder={`Find animation…`} value={clipFilter} onChange={(e) => setClipFilter(e.target.value)} />
                <select className="phys-clip" value={clipIdx ?? ""} onChange={(e) => path && pickClip(path, e.target.value === "" ? null : +e.target.value)}>
                  <option value="">Bind pose (no animation)</option>
                  {shownClips.map((c) => (
                    <option key={c.index} value={c.index}>
                      {c.name}
                    </option>
                  ))}
                </select>
                <label className="vfx-check small" title="Keep the model on the spot when the animation moves it forward">
                  <input type="checkbox" checked={inPlace} onChange={(e) => setInPlace(e.target.checked)} /> in place
                </label>
                <label className="small" title="Preview speed">
                  speed
                  <input type="range" min={0.1} max={2} step={0.05} value={speed} onChange={(e) => setSpeed(+e.target.value)} />
                </label>
                <label className="vfx-check small">
                  <input type="checkbox" checked={showPoints} onChange={(e) => setShowPoints(e.target.checked)} /> points
                </label>
                <label className="vfx-check small">
                  <input type="checkbox" checked={showColliders} onChange={(e) => setShowColliders(e.target.checked)} /> colliders
                </label>
                <button className="icon-btn" title="Drop the physics back to rest" onClick={() => viewer.current?.reset()}>
                  <RotateCcw size={15} />
                </button>
              </div>
            </div>
            {err && <p className="vfx-err">{err}</p>}
            {clipErr && <p className="vfx-err">Animation: {clipErr}</p>}

            <div className="vfx-card phys-edit">
              {!sel && <p className="muted">Pick a part on the left (pink = bones, blue = cloth points, green = body collision) to tune it. Untick a part to turn its physics off.</p>}
              {selAdd >= 0 && (
                <AddPhysicsEditor
                  chain={settings.added[selAdd]}
                  full={(offer && chainsOf(offer.bones).find((c) => c[0] === settings.added[selAdd].bones[0])) || settings.added[selAdd].bones}
                  onChange={(c) => setAdd(selAdd, c)}
                  onRemove={() => {
                    setSel(null);
                    setAdd(selAdd, null);
                  }}
                />
              )}
              {selGroup && (
                <>
                  <div className="phys-edit-head">
                    <strong>{selGroup.label}</strong>
                    <span className="muted small">
                      {selGroup.kind === "cloth" ? "cloth" : "bones"} · hangs from {selGroup.anchor}
                    </span>
                    <label className="vfx-check">
                      <input type="checkbox" checked={group(selGroup.id).on} onChange={(e) => setGroup(selGroup.id, { ...group(selGroup.id), on: e.target.checked })} /> physics on
                    </label>
                    <button className="ghost small" onClick={() => setGroup(selGroup.id, { ...DEFAULT_GROUP })}>
                      reset
                    </button>
                  </div>
                  {(() => {
                    const nodes = selGroup.nodes.map((i) => info!.nodes[i]);
                    const { on, ...current } = group(selGroup.id);
                    const feels = FEELS.map(f => ({ ...f, cat: "Feel", set: { ...f.set, radius: f.id === "own" ? 1 : current.radius } }));
                    const kinds = KINDS.map(p => {
                      const { on, ...set } = asKind(p, nodes);
                      return { ...p, set };
                    });
                    return <KindPicker key={selGroup.id} scope="group" disabled={!on} current={current}
                      options={[...feels, ...kinds]} suggested={kindGuess([selGroup.label, ...nodes.map(n => n.name)])?.id}
                      onPick={set => setGroup(selGroup.id, { on, ...set })} />;
                  })()}
                  {SLIDERS.map((s) => {
                    const g = group(selGroup.id);
                    return (
                      <div key={s.key} className="phys-slider" title={s.hint}>
                        <span>{s.label}</span>
                        <input
                          type="range"
                          min={s.min}
                          max={s.max}
                          step={0.05}
                          disabled={!g.on}
                          value={g[s.key]}
                          onChange={(e) => setGroup(selGroup.id, { ...g, [s.key]: +e.target.value })}
                          onDoubleClick={() => setGroup(selGroup.id, { ...g, [s.key]: 1 })}
                        />
                        <span className="phys-val">{g[s.key].toFixed(2)}×</span>
                      </div>
                    );
                  })}
                  <p className="muted small">Values are multipliers on the model's own physics (1× = unchanged). Double-click a slider to reset it.</p>
                </>
              )}
              {selCollider && (
                <>
                  <div className="phys-edit-head">
                    <strong>{colliderName(selCollider)}</strong>
                    <span className="muted small">the body shape cloth and hair bounce off</span>
                  </div>
                  <div className="phys-slider">
                    <span>Size</span>
                    <input
                      type="range"
                      min={0}
                      max={3}
                      step={0.05}
                      value={settings.colliders[selCollider.id] ?? 1}
                      onChange={(e) => setCollider(selCollider.id, +e.target.value)}
                      onDoubleClick={() => setCollider(selCollider.id, 1)}
                    />
                    <span className="phys-val">{(settings.colliders[selCollider.id] ?? 1).toFixed(2)}×</span>
                  </div>
                </>
              )}
            </div>

            <div className="phys-actions">
              <button className="primary" disabled={!dirty || !!busy} onClick={() => void apply().catch(() => {})}>
                <Save size={15} /> Put physics into the mod
              </button>
              <button className="ghost" disabled={!info?.edited || !!busy} onClick={revert} title="Remove this model's physics changes">
                <Undo2 size={15} /> Use the model's own physics
              </button>
              <button className="ghost" disabled={!path || dirty || !!busy} onClick={() => path && filesToVpk(path.split("/").pop()!.replace(".vmdl_c", "_physics"), { paths: [path] })} title="This model, with its physics, in a VPK of its own">
                <PackagePlus size={15} /> Extract to VPK…
              </button>
              {dirty && <span className="muted small">Not in the mod yet: the preview shows your changes.</span>}
              {note && !dirty && <span className="muted small">{note}</span>}
            </div>
          </>
        )}
      </section>
    </div>
  );
}
