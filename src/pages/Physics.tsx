import { filesToVpk } from "../lib/extract";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { call } from "../lib/call";
import { Check, ChevronDown, ChevronRight, Eye, Gauge, Home, Loader2, MoreHorizontal, PackagePlus, Pause, Play, Plus, RotateCcw, Save, Trash2, Undo2, Wind } from "lucide-react";
import type { BoneConstraint, ClipInfo } from "../types";
import { useExternalEdits, useModelSwaps, usePending } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { notPut } from "../lib/pending";
import { toast } from "../lib/toast";
import { ask } from "../lib/ask";
import type { HeroNames } from "../lib/commands.gen";
import { heroCode, useHeroNames } from "../lib/heroes";
import { listRank, modelTitle, tellApart } from "../lib/modelHeroes";
import { decideLeave } from "../lib/leave";
import { useUndoable } from "../lib/undo";
import { AddPhysicsList, chainsOf, hasOwnCloth, JiggleEditor, JigglePresets, looseBody, suits, type AddInfo } from "../components/AddPhysics";
import ClothParams from "../components/ClothParams";
import { openMenu } from "../components/ContextMenu";
import JointTable, { type TablePart } from "../components/JointTable";
import PresetMenu from "../components/PresetMenu";
import Popover from "../components/Popover";
import ShaderToggle from "../components/ShaderToggle";
import { usePane } from "../components/PaneGrip";
import FindBox from "../components/FindBox";
import GroupList, { type ListItem } from "../components/GroupList";
import PhysSlider from "../components/PhysSlider";
import { asMade, groupsAsJoints, modelOf, putJoints, type JointKey } from "../lib/joints";
import { howOf, NOTHING, pick, type Picks } from "../lib/pick";
import { clipLabel, families, inFamily, namesMatch, PART_GROUPS, partGroup, partName } from "../lib/physParts";
import { feelValues, kindGuess, kindValues, profileOf, profileValues, type JointValues, type KindPreset } from "../components/physPresets";
import type { AddChain, PhysicsClip, PhysicsViewerHandle, PhysInfo, PhysSettings } from "../components/PhysicsViewer";
import "./physics.css";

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

const emptySettings = (): PhysSettings => ({ groups: {}, joints: {}, model: {}, colliders: {}, added: [], added_body: [], loose: 0 });
/** Settings with every part present (older saves lack some). */
const whole = (s: Partial<PhysSettings>): PhysSettings => ({ ...emptySettings(), ...s });
const addedKey = (s: PhysSettings) => JSON.stringify([s.added, s.added_body, s.loose]);

const modelName = (p: string) => p.split("/").pop()!.replace(".vmdl_c", "");
const modelLabel = (path: string, names: HeroNames) => modelTitle(path, names, heroCode);
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
/** Settings to send: without what is as the model has it. */
const clean = (s: PhysSettings): PhysSettings => ({
  ...s,
  joints: Object.fromEntries(Object.entries(s.joints).filter(([, j]) => Object.keys(j).length)),
  colliders: Object.fromEntries(Object.entries(s.colliders).filter(([, m]) => Math.abs(m - 1) > 1e-6)),
});
/** The same however it was put together. */
const sameAs = (a: PhysSettings, b: PhysSettings) => sorted(clean(a)) === sorted(clean(b));
const sorted = (s: unknown): string => JSON.stringify(s, (_, v) => (v && typeof v === "object" && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1))) : v));

type Shown = { joints: "all" | "picked" | "none"; colliders: boolean };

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
  /** The picked parts of the list: groups by their id, colliders by theirs, added bones as "add:<first bone>". */
  const [sel, setSel] = useState<Picks>(NOTHING);
  const [hot, setHot] = useState<ReadonlySet<number>>(new Set());
  const { pane, grip } = usePane("physics", [210, 480]);
  const { pane: low, grip: lowGrip } = usePane("physics-joints", [150, 620], true);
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
  const [seen, setSeen] = useState<Shown>({ joints: "picked", colliders: false });
  const [busy, setBusy] = useState("");
  const [err, setErr] = useState("");
  const [note, setNote] = useState("");
  const viewer = useRef<PhysicsViewerHandle>(null);
  /** The list of models is open while a model is. */
  const [choosing, setChoosing] = useState(false);
  /** Families of parts that were opened or folded by hand. */
  const [folded, setFolded] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [modelFind, setModelFind] = useState("");
  const [partFind, setPartFind] = useState("");

  /** What `models` was read for: reading every hero of the game takes a while. */
  const listedFor = useRef("");
  const loadModels = (game = withGame) => {
    const key = `${epoch} ${game}`;
    listedFor.current = key;
    call("phys_models", { game })
      .then((l) => {
        if (listedFor.current !== key) return;
        const list = l as PhysModel[];
        // A mod without a model of its own: the heroes of the game are what there is to pick from.
        if (!game && !list.length) return setWithGame(true);
        setModels(list);
      })
      .catch((e) => listedFor.current === key && (setErr(String(e)), setModels([])));
  };
  useEffect(() => {
    if (!active || listedFor.current === `${epoch} ${withGame}`) return;
    setModels(null);
    // The next mod is looked at first, not the heroes of the game.
    if (withGame && listedFor.current && !listedFor.current.startsWith(`${epoch} `)) {
      listedFor.current = "";
      return void setWithGame(false);
    }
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
    return q ? clips.filter((c) => namesMatch(q, [c.name, clipLabel(c.name)])) : clips;
  }, [clips, clipFilter]);

  // Heroes first: the props outnumber them.
  const listed = useMemo(
    () =>
      models &&
      [...models].sort((a, b) => listRank(a, names, heroCode) - listRank(b, names, heroCode) || modelLabel(a.path, names).localeCompare(modelLabel(b.path, names))),
    [models, names],
  );
  const labels = useMemo(() => tellApart((models ?? []).map((m) => m.path), (p) => modelLabel(p, names)), [models, names]);

  const dirty = useMemo(() => !sameAs(settings, whole(JSON.parse(saved || "{}"))), [settings, saved]);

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
    setChoosing(false);
    setPartFind("");
    setErr("");
    setBonesErr("");
    setNote("");
    setSel(NOTHING);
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
    if (p === path) return setChoosing(false);
    if (dirty && ( !(await mayLeave()))) return;
    clear(p);
    const request = modelRequest.current;
    setBusy("Reading the physics…");
    try {
      const inf = (await call("phys_read", { path: p })) as PhysInfo;
      if (request !== modelRequest.current) return;
      const s = tidied(inf);
      builtFor.current = addedKey(s);
      setInfo(inf);
      // The first as the list has them: hair before clothes.
      const kinds = inf.groups.map((g) => partGroup(g.label, g.nodes.map((i) => inf.nodes[i]?.name ?? "")));
      const first = PART_GROUPS.flatMap((kind) => inf.groups.filter((_, i) => kinds[i] === kind))[0];
      if (first) setSel({ set: new Set([first.id]), at: first.id });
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
      const clip = defaultClip(sum.clips);
      if (clip) await pickClip(p, clip.index);
    } catch (e) {
      if (request === modelRequest.current) setErr(String(e));
    } finally {
      if (request === modelRequest.current) setBusy("");
    }
  };
  // The only model there is needs no picking.
  useEffect(() => {
    if (active && !withGame && !path && models?.length === 1 && !models[0].error) void openModel(models[0].path);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, models]);
  /** What a model was given, with older settings of whole parts as values of their joints. */
  const tidied = (inf: PhysInfo) => {
    const s = whole(inf.settings);
    return Object.keys(s.groups).length ? groupsAsJoints(modelOf(inf, s.added), s) : s;
  };
  /** Reads the model's saved tuning again. Changes not saved yet stay on the page. */
  const reread = () => {
    if (!path) return;
    (call("phys_read", { path }) as Promise<PhysInfo>)
      .then((inf) => {
        const s = tidied(inf);
        const json = JSON.stringify(s);
        setInfo((i) => (i ? { ...i, edited: inf.edited } : inf));
        if (sameAs(whole(JSON.parse(saved || "{}")), s)) return;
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
    setErr("");
    try {
      await editCall("phys_revert", { path });
    } catch (e) {
      return setErr(String(e));
    }
    // One step to undo: what was tried on the page before goes with it.
    const s = emptySettings();
    resetSettings(s);
    setSaved(JSON.stringify(s));
    setInfo((i) => (i ? { ...i, edited: false } : i));
    setNote("Back to the model's own physics.");
  };

  const m = useMemo(() => info && modelOf(info, settings.added), [info, settings.added]);
  // Parts made only of added bones are listed as what was added.
  const addedBones = new Set(settings.added.flatMap((c) => c.bones));
  const groups = (info?.groups ?? []).filter((g) => !g.nodes.every((i) => addedBones.has(info!.nodes[i]?.name)));
  const bonesOf = (g: PhysInfo["groups"][number]) => g.nodes.map((i) => info!.nodes[i]?.name ?? "");
  const addId = (c: AddChain) => `add:${c.bones[0]}`;
  /** The joints of an added chain; none until the model is built with it. */
  const jointsOf = (c: AddChain) => {
    const mine = new Set(c.bones);
    return (info?.nodes ?? []).flatMap((n, i) => (mine.has(n.name) && !n.pinned ? [i] : []));
  };
  const setAdd = (c: AddChain, to: AddChain | null) =>
    setSettings((s) => ({
      ...s,
      added: s.added.flatMap((x) => (x.bones[0] !== c.bones[0] ? [x] : to ? [to] : [])),
      joints: to ? s.joints : Object.fromEntries(Object.entries(s.joints).filter(([name]) => !c.bones.includes(name))),
    }));
  const colliderName = (c: { id: string; node: number; kind: string }) => partName(info!.nodes[c.node]?.name ?? "?");
  const groupOf = (g: PhysInfo["groups"][number]) => partGroup(g.label, bonesOf(g));
  const find = partFind.trim();
  const partGroups = PART_GROUPS.map((name) => ({ name, parts: groups.filter((g) => groupOf(g) === name && namesMatch(find, [name, g.label, partName(g.label), ...bonesOf(g)])) })).filter((g) => g.parts.length);
  const addedParts = settings.added.filter((c) => namesMatch(find, ["added", partName(c.bones[0]), ...c.bones]));
  const bodyParts = (info?.colliders ?? []).filter((c) => namesMatch(find, ["body collision", colliderName(c), info!.nodes[c.node]?.name ?? ""]));

  const chains = settings.added.filter((c) => sel.set.has(addId(c)));
  const jiggle = chains.length === 1 && chains[0].bones.length === 1 ? chains[0] : null;
  const collider = sel.set.size === 1 ? info?.colliders.find((c) => sel.set.has(c.id)) : undefined;
  /** The parts whose joints are in the table. */
  const parts = useMemo<TablePart[]>(() => {
    if (!info) return [];
    return [
      ...groups.filter((g) => sel.set.has(g.id)).map((g) => ({ id: g.id, label: partName(g.label), anchor: g.anchor, nodes: g.nodes })),
      ...chains.filter((c) => c.bones.length > 1).map((c) => ({ id: addId(c), label: partName(c.bones[0]), anchor: c.bones[0], nodes: jointsOf(c) })),
    ].filter((p) => p.nodes.length);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [info, sel, settings.added]);
  const isOn = (nodes: number[]) => nodes.some((i) => (settings.joints[info!.nodes[i].name]?.simulate ?? (m ? asMade(m, i, "simulate") : true)) !== false);
  const isChanged = (nodes: number[]) => nodes.some((i) => settings.joints[info!.nodes[i].name]);
  const put = (set: JointValues | [number, JointKey, boolean | undefined][]) => setSettings((s) => putJoints(info!, s, set));
  const turn = (nodes: number[], on: boolean) => put(nodes.map((i) => [i, "simulate", on]));
  /** Joints back to what the model has. */
  const forget = (nodes: number[]) => setSettings((s) => ({ ...s, joints: Object.fromEntries(Object.entries(s.joints).filter(([name]) => !nodes.some((i) => info!.nodes[i].name === name))) }));
  /** Values for each picked part on its own: top and tip are those of the part. */
  const eachPart = (of: (nodes: number[]) => JointValues) => put(parts.flatMap((p) => of(p.nodes)));

  /** A kind's numbers: added chains are built with them, the model's own joints get them as values. */
  const applyKind = (k: KindPreset) =>
    setSettings((s) => {
      const mine = parts.filter((p) => p.id.startsWith("add:"));
      const bones = new Set(mine.flatMap((p) => s.added.find((c) => addId(c) === p.id)?.bones ?? []));
      const next: PhysSettings = {
        ...s,
        added: s.added.map((c) => (mine.some((p) => p.id === addId(c)) ? { ...c, ...k.set, radius_tip: k.set.radius_tip ?? k.set.radius, torsion: 0 } : c)),
        joints: Object.fromEntries(Object.entries(s.joints).filter(([name]) => !bones.has(name))),
      };
      return putJoints(info!, next, parts.filter((p) => !mine.includes(p)).flatMap((p) => kindValues(m!, p.nodes, k)));
    });
  const loosen = (by: number) => {
    const body = looseBody(offer!);
    setSettings((s) => ({ ...s, loose: by, added_body: by ? [...new Set([...s.added_body, ...body])] : s.added.length ? s.added_body : s.added_body.filter((b) => !body.includes(b)) }));
  };

  const order = [...partGroups.flatMap((g) => g.parts.map((p) => p.id)), ...addedParts.map(addId)];
  const choose = (id: string, e?: React.MouseEvent) => setSel((p) => pick(p, order, id, e ? howOf(e) : {}));
  /** A part clicked on the model; one made of added bones is edited as such. */
  const pickOnModel = (id: string, more = false) => {
    const bones = new Set(info?.groups.find((g) => g.id === id)?.nodes.map((i) => info.nodes[i]?.name));
    const mine = groups.some((g) => g.id === id) ? undefined : settings.added.find((c) => c.bones.some((b) => bones.has(b)));
    setPartFind("");
    setSel((p) => pick(p, order, mine ? addId(mine) : id, { ctrl: more }));
  };
  /** The picked parts as the preview knows them. */
  const lit = useMemo(() => {
    const out = new Set(sel.set);
    const bones = new Set(settings.added.filter((c) => sel.set.has(addId(c))).flatMap((c) => c.bones));
    if (bones.size) for (const g of info?.groups ?? []) if (g.nodes.some((i) => bones.has(info!.nodes[i].name))) out.add(g.id);
    return out;
  }, [sel, settings.added, info]);
  const modelItems = useMemo(
    () =>
      (listed ?? [])
        .map((m) => ({ m, name: labels.get(m.path) ?? modelLabel(m.path, names) }))
        .filter(({ m, name }) => namesMatch(modelFind.trim(), [name, m.path]))
        .map(
          ({ m, name }): ListItem => ({
            id: m.path,
            name,
            title: m.path,
            group: m.origin === "mod" ? "In my mod" : "Models of the game",
            sub: `${m.dynamic ? count(m.dynamic, "moving point") : "no physics yet"} · ${modelName(m.path)}`,
            tags: (
              <>
                {m.not_main && <span className="tag" title="The game's hero data names another file as this hero's model, or no hero has this one. It can be an older model, or a form a hero takes.">not a main model</span>}
                {m.error && <span className="tag bad" title={m.error}>!</span>}
              </>
            ),
          }),
        ),
    [listed, labels, modelFind, names],
  );
  // The picked part is brought into view in the list.
  useEffect(() => {
    document.querySelector(".pl-parts .pl-row.on")?.scrollIntoView({ block: "nearest" });
  }, [sel]);
  const label = path ? (labels.get(path) ?? modelLabel(path, names)) : "";
  const clip = clips.find((c) => c.index === clipIdx);
  const kin = families(groups.filter((g) => sel.set.has(g.id)), 2);
  const title = parts.length > 1 ? `${kin.length === 1 && kin[0].name && !chains.length ? `${kin[0].name}, ` : ""}${parts.length} parts` : (parts[0]?.label ?? (jiggle ? partName(jiggle.bones[0]) : collider ? colliderName(collider) : chains[0] ? partName(chains[0].bones[0]) : ""));
  const modelMenu = (e: React.MouseEvent) =>
    openMenu(e, [
      { label: "Use the model's own physics", icon: Undo2, off: !info?.edited || !!busy, run: () => void revert() },
      { label: "Save this model as its own VPK…", icon: PackagePlus, off: !path || dirty || !!busy, run: () => path && void filesToVpk(path.split("/").pop()!.replace(".vmdl_c", "_physics"), { paths: [path] }) },
    ]);
  const partMenu = (e: React.MouseEvent, id: string, nodes: number[], c?: AddChain) => {
    if (!sel.set.has(id)) choose(id);
    openMenu(e, [
      { label: isOn(nodes) ? "Turn its physics off" : "Turn its physics on", run: () => turn(nodes, !isOn(nodes)) },
      { label: "Back to the original", icon: RotateCcw, off: !isChanged(nodes), run: () => forget(nodes) },
      ...(c ? (["line", { label: "Remove this physics", icon: Trash2, danger: true, run: () => remove(c) }] as const) : []),
    ]);
  };
  const remove = (c: AddChain) => {
    setSel(NOTHING);
    setAdd(c, null);
  };
  const partRow = (id: string, name: string, note: string, nodes: number[], c?: AddChain, full = name) => {
    const on = !nodes.length || isOn(nodes);
    return (
      <div key={id} className={`pl-row${sel.set.has(id) ? " on" : ""}${on ? "" : " off"}`} onContextMenu={(e) => partMenu(e, id, nodes, c)}>
        <button className="pl-name" aria-pressed={sel.set.has(id)} aria-label={full} title={c ? c.bones.join(" → ") : [full, ...nodes.map((i) => info!.nodes[i].name)].join("\n")} onClick={(e) => choose(id, e)}>
          <span>{name}</span>
          {isChanged(nodes) && <i className="pl-dot" role="img" aria-label="changed" title="Changed" />}
          <small>{note}</small>
        </button>
        {nodes.length > 0 && <Toggle on={on} label={`Physics of ${full}`} set={(to) => turn(nodes, to)} />}
      </div>
    );
  };

  const oneRow = (g: PhysInfo["groups"][number], family?: string) => partRow(g.id, family ? inFamily(family, g.label) : partName(g.label), g.nodes.length > 1 ? String(g.nodes.length) : "", g.nodes, undefined, partName(g.label));
  /** Many parts of one kind as one row, which picks them all. */
  const familyRow = (name: string, parts: PhysInfo["groups"]) => {
    const ids = parts.map((g) => g.id);
    const on = ids.every((id) => sel.set.has(id));
    const shown = folded.get(name) ?? (!on && ids.some((id) => sel.set.has(id)));
    const nodes = parts.flatMap((g) => g.nodes);
    return (
      <div key={`family ${name}`} className="pl-family">
        <div className={`pl-row${on ? " on" : ""}${isOn(nodes) ? "" : " off"}`} onContextMenu={(e) => (partMenu(e, ids[0], nodes), setSel({ set: new Set(ids), at: ids[0] }))}>
          <button className="pl-fold" aria-expanded={shown} aria-label={`The parts of ${name}`} title={shown ? "Fold" : "Show each part"} onClick={() => setFolded((f) => new Map(f).set(name, !shown))}>
            <ChevronRight size={13} className={shown ? "open" : ""} />
          </button>
          <button className="pl-name" aria-pressed={on} title={`${name}: all ${parts.length} parts`} onClick={(e) => setSel((p) => ({ set: new Set([...(howOf(e).ctrl ? p.set : []), ...ids]), at: ids[0] }))}>
            <span>{name}</span>
            {isChanged(nodes) && <i className="pl-dot" role="img" aria-label="changed" title="Changed" />}
            <small>{parts.length} parts</small>
          </button>
          <Toggle on={isOn(nodes)} label={`Physics of ${name}`} set={(to) => turn(nodes, to)} />
        </div>
        {shown && parts.map((g) => oneRow(g, name))}
      </div>
    );
  };

  return (
    <div className="phys">
      <aside className={"phys-list " + pane.className} style={pane.style}>
        {path && !choosing ? (
          <button className="pl-model" title={`${path}\nClick for another model`} onClick={() => setChoosing(true)}>
            <b>{label}</b>
            <ChevronDown size={15} />
          </button>
        ) : (
          <div className="phys-choose">
            <div className="pl-choose-head">
              <div className="seg" role="group" aria-label="Which models">
                <button className={withGame ? "" : "on"} aria-pressed={!withGame} onClick={() => setWithGame(false)}>
                  My mod
                </button>
                <button className={withGame ? "on" : ""} aria-pressed={withGame} onClick={() => setWithGame(true)}>
                  All heroes
                </button>
              </div>
              {path && (
                <button className="small-btn" onClick={() => setChoosing(false)}>
                  Cancel
                </button>
              )}
            </div>
            <FindBox shortcut={choosing || !path} label="Search models" placeholder="Search models" value={modelFind} onChange={setModelFind} />
            {models === null ? (
              <p className="muted small pl-wait">
                <Loader2 size={13} className="spin" /> Looking for models…
              </p>
            ) : (
              <GroupList label="Models" items={modelItems} picked={path} onPick={(p) => void openModel(p)} byEnter openAll first={["In my mod"]} empty={<p className="muted small gl-none">{models.length ? "No model has that name." : "No model in this mod. Look under “All heroes”."}</p>} />
            )}
          </div>
        )}

        {info && !choosing && (
          <>
            <div className="pl-tools">
              <FindBox shortcut label="Search parts" placeholder="Search parts" value={partFind} onChange={setPartFind} />
              {offer && (
                <Popover bare className="icon-btn" panel="pa-add" title="Give physics to bones that have none" label={<Plus size={17} aria-label="Add physics" />}>
                  <AddPhysicsList offer={offer} settings={settings} onChange={setSettings} onSel={(id) => setSel({ set: new Set([id]), at: id })} />
                </Popover>
              )}
            </div>
            <div className="pl-parts">
              {partGroups.map(({ name, parts }) => (
                <PartSection key={name} name={name} count={parts.length} find={find}>
                  {(find ? parts.map((g) => ({ name: null, parts: [g] })) : families(parts)).map((f) => (f.name === null ? oneRow(f.parts[0]) : familyRow(f.name, f.parts)))}
                </PartSection>
              ))}
              {addedParts.length > 0 && (
                <PartSection name="Added" count={addedParts.length} find={find}>
                  {addedParts.map((c) => partRow(addId(c), partName(c.bones[0]), c.bones.length > 1 ? String(c.bones.length) : "jiggle", c.bones.length > 1 ? jointsOf(c) : [], c))}
                </PartSection>
              )}
              {bodyParts.length > 0 && (
                <PartSection name="Body collision" count={bodyParts.length} find={find} closed>
                  {bodyParts.map((c) => (
                    <div key={c.id} className={`pl-row${sel.set.has(c.id) ? " on" : ""}`}>
                      <button className="pl-name" aria-pressed={sel.set.has(c.id)} onClick={() => setSel({ set: new Set([c.id]), at: c.id })}>
                        <span>{colliderName(c)}</span>
                        {Math.abs((settings.colliders[c.id] ?? 1) - 1) > 1e-6 && <i className="pl-dot" role="img" aria-label="changed" title="Changed" />}
                      </button>
                    </div>
                  ))}
                </PartSection>
              )}
              {find && !partGroups.length && !bodyParts.length && !addedParts.length && <p className="muted small pl-none">No part with physics has that name.{offer && " Bones without physics are under +."}</p>}
              {!find && !groups.length && !settings.added.length && <p className="muted small pl-none">This model has no physics of its own.{offer && " Click + to give it some."}</p>}
              {bonesErr && (
                <p className="vfx-err small pl-none" title={bonesErr}>
                  This model's bones can't be read, so no physics can be added to it.
                </p>
              )}
            </div>
            {(dirty || info.edited) && (
              <div className="pl-foot">
                {dirty ? (
                  <button className="primary" disabled={!!busy} title="Saving the mod does this too" onClick={() => void apply().catch(() => {})}>
                    <Save size={15} /> Put into the mod
                  </button>
                ) : (
                  <span className="pl-in">
                    <Check size={15} /> In the mod
                  </span>
                )}
                <button className="icon-btn" title="More" aria-label="More for this model" aria-haspopup="menu" onClick={modelMenu}>
                  <MoreHorizontal size={16} />
                </button>
              </div>
            )}
          </>
        )}
        {grip}
      </aside>

      <section className="phys-main">
        {!path && (
          <div className="empty-page">
            <div className="empty-card">
              <Wind size={34} />
              <h1>Physics</h1>
              <p>Change how hair, skirts, coats and earrings swing, joint by joint, and see it live on the model. Pick a model on the left.</p>
            </div>
          </div>
        )}
        {path && (
          <>
            <div className="phys-stage">
              {glb && info && (
                <Suspense fallback={null}>
                  <PhysicsViewer ref={viewer} glb={glb} info={info} settings={settings} clip={clipGlb} constraints={constraints} playing={playing} inPlace={inPlace} speed={speed} wind={wind} windAngle={windAngle} joints={seen.joints} showColliders={seen.colliders} picked={lit} hot={hot} onPick={pickOnModel} />
                </Suspense>
              )}
              {busy && (
                <div className="mp-busy">
                  <Loader2 size={22} className="spin" />
                  <span>{busy}</span>
                </div>
              )}
              {(err || clipErr) && !busy && <p className="vfx-err ph-err">{err || `Animation: ${clipErr}`}</p>}
              {note && !dirty && !err && <p className="ph-note">{note}</p>}
            </div>
            <div className="ph-bar">
              <button className="icon-btn" title={playing ? "Pause" : "Play"} aria-label={playing ? "Pause" : "Play"} disabled={!glb} onClick={() => setPlaying(!playing)}>
                {playing ? <Pause size={16} /> : <Play size={16} />}
              </button>
              <Popover className="ph-clip" panel="ph-clips" disabled={!clips.length} title="The animation it plays" label={<span title={clip?.name}>{clip ? clipLabel(clip.name) : "No animation"}</span>}>
                {(close) => (
                  <>
                    <FindBox label="Find an animation" placeholder="Find an animation" value={clipFilter} onChange={setClipFilter} />
                    <div className="pa-list">
                      {!clipFilter.trim() && (
                        <button className="pick-row" aria-pressed={clipIdx === null} onClick={() => (void pickClip(path, null), close())}>
                          <span className="pick-tick">{clipIdx === null && <Check size={15} />}</span>
                          <span>No animation</span>
                        </button>
                      )}
                      {shownClips.map((c) => (
                        <button key={c.index} className="pick-row" aria-pressed={c.index === clipIdx} title={c.name} onClick={() => (void pickClip(path, c.index), close())}>
                          <span className="pick-tick">{c.index === clipIdx && <Check size={15} />}</span>
                          <span>{clipLabel(c.name)}</span>
                        </button>
                      ))}
                      {!shownClips.length && <p className="muted small">No animation has that name.</p>}
                    </div>
                  </>
                )}
              </Popover>
              {clipGlb?.additive && <span className="tag" title="This animation is made to be added to another one. Here it is added to the pose the model was built in.">additive</span>}
              <span className="tb-space" />
              <Popover bare className="icon-text" title="Speed of the preview" label={<><Gauge size={16} /> {speed}×</>}>
                <PhysSlider label="Speed" unit="×" min={0.1} max={2} step={0.05} own={1} value={speed} onChange={setSpeed} />
              </Popover>
              <Popover bare className="icon-text" title="Wind, only in the preview" label={<><Wind size={16} /> {wind ? `${wind * 5}%` : "Off"}</>}>
                <PhysSlider label="Wind" unit="%" min={0} max={100} step={5} value={wind * 5} onChange={(v) => setWind(v / 5)} />
                <div className="seg" role="group" aria-label="Wind direction">
                  {([["From behind", 0], ["Front", 180], ["Left", 90], ["Right", 270]] as const).map(([name, deg]) => (
                    <button key={deg} className={windAngle === deg ? "on" : ""} aria-pressed={windAngle === deg} disabled={!wind} onClick={() => setWindAngle(deg)}>
                      {name}
                    </button>
                  ))}
                </div>
              </Popover>
              <Popover bare className="icon-text" title="What the preview shows" label={<><Eye size={16} /> Show</>}>
                <h4 className="pop-h">Joints</h4>
                <div className="seg" role="group" aria-label="Joints">
                  {([["Picked", "picked"], ["All", "all"], ["None", "none"]] as const).map(([name, joints]) => (
                    <button key={joints} className={seen.joints === joints ? "on" : ""} aria-pressed={seen.joints === joints} onClick={() => setSeen((s) => ({ ...s, joints }))}>
                      {name}
                    </button>
                  ))}
                </div>
                <label className="vfx-check">
                  <input type="checkbox" checked={seen.colliders} onChange={(e) => setSeen((s) => ({ ...s, colliders: e.target.checked }))} /> Body collision
                </label>
                <label className="vfx-check" title="Keep the model on the spot when the animation moves it forward">
                  <input type="checkbox" checked={inPlace} onChange={(e) => setInPlace(e.target.checked)} /> Stay in place
                </label>
                <ShaderToggle />
              </Popover>
              <button className="icon-btn" title="Let the physics start over" aria-label="Let the physics start over" onClick={() => viewer.current?.reset()}>
                <RotateCcw size={15} />
              </button>
              <button className="icon-btn" title="Bring the model back into view" aria-label="Bring the model back into view" onClick={() => viewer.current?.resetView()}>
                <Home size={15} />
              </button>
            </div>
            {info && title && (
              <div className={"ph-low " + (parts.length ? low.className : "")} style={parts.length ? low.style : undefined}>
                {parts.length > 0 && lowGrip}
                <div className="ph-head">
                  <h2 title={parts.map((p) => p.label).join("\n") || undefined}>{title}</h2>
                  {chains.length === 1 && !parts.some((p) => !p.id.startsWith("add:")) && <ChainEnd offer={offer} chain={chains[0]} onChange={(c) => setAdd(chains[0], c)} />}
                  {collider && <span className="muted small">What hair and cloth bounce off</span>}
                  <span className="tb-space" />
                  {jiggle && <JigglePresets chain={jiggle} onChange={(c) => setAdd(jiggle, c)} />}
                  {parts.length > 0 && m && (
                    <PresetMenu
                      suggested={kindGuess(parts[0].nodes.map((i) => info.nodes[i].name).concat(parts[0].anchor.includes(",") ? [] : [parts[0].label]))?.id}
                      current={() => ({ profile: profileOf(m, settings.joints, parts[0].nodes) })}
                      onFeel={(f) => eachPart((nodes) => feelValues(m, nodes, f))}
                      onMine={(p) => ("profile" in p ? eachPart((nodes) => profileValues(m, nodes, p.profile)) : "feel" in p ? eachPart((nodes) => feelValues(m, nodes, p.feel)) : applyKind({ id: "", name: p.name, hint: "", cat: "Hair", match: /$^/, set: p.chain }))}
                      onKind={(k) => applyKind(k)}
                    />
                  )}
                  <ClothParams info={info} settings={settings} onChange={setSettings} loosen={offer && hasOwnCloth(offer) ? loosen : null} />
                  {chains.length > 0 && parts.length + (jiggle ? 1 : 0) === chains.length && (
                    <button className="icon-btn" title="Remove this physics" aria-label="Remove this physics" onClick={() => (setSel(NOTHING), chains.forEach((c) => setAdd(c, null)))}>
                      <Trash2 size={15} />
                    </button>
                  )}
                </div>
                {parts.length > 0 && <JointTable info={info} settings={settings} parts={parts} onChange={setSettings} onHot={setHot} />}
                {jiggle && <JiggleEditor chain={jiggle} onChange={(c) => setAdd(jiggle, c)} />}
                {collider && (
                  <div className="pj">
                    <div className="pj-grid">
                      <PhysSlider key={collider.id} label="Size" min={0} max={3} step={0.05} unit="×" own={1} value={settings.colliders[collider.id] ?? 1} onChange={(v) => setSettings((s) => ({ ...s, colliders: { ...s.colliders, [collider.id]: v } }))} />
                    </div>
                  </div>
                )}
              </div>
            )}
          </>
        )}
      </section>
    </div>
  );
}

/** Where an added chain ends, and whether it bounces off the body. */
function ChainEnd({ offer, chain, onChange }: { offer: AddInfo | null; chain: AddChain; onChange: (c: AddChain) => void }) {
  const full = (offer && chainsOf(offer.bones).find((c) => c[0] === chain.bones[0])) || chain.bones;
  const jiggle = chain.bones.length === 1;
  return (
    <>
      {full.length > 1 && (
        <label className="ph-end">
          <span className="muted">ends at</span>
          <select
            value={chain.bones[chain.bones.length - 1]}
            onChange={(e) => {
              const bones = full.slice(0, full.indexOf(e.target.value) + 1);
              const next = { ...chain, bones };
              // Between a chain and a single bone the numbers mean other things.
              onChange(bones.length > 1 === jiggle ? suits(next) : next);
            }}
          >
            {full.map((b, i) => (
              <option key={b} value={b}>
                {b}
                {i === 0 ? " (only this bone, jiggling)" : ""}
              </option>
            ))}
          </select>
        </label>
      )}
      {!jiggle && (
        <label className="vfx-check" title="Off: it goes through the body">
          <input type="checkbox" checked={chain.collision ?? true} onChange={(e) => onChange({ ...chain, collision: e.target.checked })} /> Body collision
        </label>
      )}
    </>
  );
}

function Toggle({ on, label, set }: { on: boolean; label: string; set: (on: boolean) => void }) {
  return (
    <button className={"pp-switch" + (on ? " on" : "")} role="switch" aria-checked={on} aria-label={label} title={on ? "Physics is on. Click to make it follow the animation exactly." : "Physics is off. Click to let it move again."} onClick={() => set(!on)}>
      <i />
    </button>
  );
}

/** Parts of one sort, to open and close. A search opens it. */
function PartSection({ name, count, find, closed = false, children }: { name: string; count: number; find: string; closed?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(!closed);
  const shown = open || !!find;
  return (
    <section>
      <button className="pl-head" aria-expanded={shown} onClick={() => setOpen(!shown)}>
        <ChevronRight size={14} className={shown ? "open" : ""} />
        <span>{name}</span>
        <small>{count}</small>
      </button>
      {shown && children}
    </section>
  );
}
