// What the backend says about an effect, and what the page makes of it. Shapes of `crates/dl-effect/src/info.rs`.
import { className, plainName } from "./classes.ts";
import { brokenText, pointNames, words } from "./remarks.ts";
import type { Setting } from "./settings";
import type { Known } from "./tree";

export { brokenText, verdict } from "./remarks.ts";

/** `unsure`: it runs, by a rule that nobody proved. */
export type PartState = "exact" | "about" | "unsure" | "missing" | "off";
/** When it runs, seen from the moment the effect is told to end. */
export type Runs = "always" | "before" | "after";
/** `index` is its position in the file's list. */
export type Part = {
  index: number;
  class: string;
  state: PartState;
  reasons: string[];
  runs: Runs;
  settings: Setting[];
};
/** `key` is the member of the file that holds the list. */
export type PartList = { key: string; name: string; parts: Part[] };
export type Child = { path: string; found: boolean; disabled: boolean; end_cap: boolean; delay: number };
export type TextureUse = {
  /** Index into `EffectInfo.textures`; null draws nothing for this entry. */
  texture: number | null;
  /** 1 grows, 2 is a table of colours, 3 bends the entry before it, 4 does both 1 and 3. */
  kind: number;
  channels: number;
  blend_mode: number;
  scatter: boolean;
  clamp: boolean;
  /** Which value of the particle multiplies strength, scale, offset u and v, rotation, zoom and bend; 0 is none. */
  by: number[];
  /** What the particle's random number is multiplied with for each of these, for the rate of a sheet, and for `scatter`. */
  seeds: number[];
};
/** A map of normals: it bends the light on a sprite. */
export type Relief = { texture: number; strength: number };
/** Between two frames of a sheet it moves the first two textures; `reach` is how far at most, in widths and heights of the first. */
export type Motion = { texture: number; reach: [number, number] };
/** It shows what is behind it, shifted by its textures; `solid` covers that wholly. */
export type Refract = { solid: boolean };
/** A band of the texture's alpha in one colour, linear; it comes in from `start0` to `start1` and goes from `end0` to `end1`. */
export type Outline = { color: [number, number, number]; alpha: number; start0: number; start1: number; end0: number; end1: number };
/** The alpha becomes a step from `end` up to `start`. */
export type SoftEdges = { start: number; end: number };
/** Cuts a texture by its alpha where a value of the particle says. */
export type Cut = { by: number; window: number; opaque_texture: boolean; opaque_particle: boolean };
/** What only ropes and trails have. */
export type StripInfo = {
  limited: boolean;
  clamp_v: boolean;
  /** The texture runs over the whole rope. */
  along: boolean;
  steps: [number, number];
  step_scale: number;
};
export type RendererInfo = {
  /** The number its batches carry. */
  index: number;
  /** Which of the systems that play together it belongs to. */
  system: number;
  /** When its sprites are drawn among all. */
  turn: number;
  blend: "alpha" | "add" | "blend_add" | "half_blend_add" | "neg_half_blend_add" | "mod2x" | "lighten";
  orientation: number;
  /** Far to near, else as stored. */
  sorted: boolean;
  /** How far its sprites move towards the camera. */
  pull: number;
  gamma_colors: boolean;
  /** Seen as a glow alone, never sharp. */
  glow: boolean;
  cut: Cut | null;
  /** Null for sprites. */
  strip: StripInfo | null;
  /** The light of the map falls on it in the game. */
  lit: boolean;
  animation_rate: number;
  animate_in_fps: boolean;
  blend_frames: boolean;
  /** The quad is as small as what the first texture's frame holds. */
  crops: boolean;
  fade_dot: [number, number];
  textures: TextureUse[];
  /** With it no colour is added of the sprite itself. */
  relief: Relief | null;
  /** Null where the first texture has no sheet or is not a plain one. */
  motion: Motion | null;
  refract: Refract | null;
  /** Its textures are read as they are stored, never as sRGB. */
  as_stored: boolean;
  outline: Outline | null;
  soft_edges: SoftEdges | null;
  draws: "sprites" | "strips" | "models" | "cables" | "lights" | "decals";
  /** Models before it hide it. */
  depth_test: boolean;
  /** It shows only where something solid stands before it. */
  behind: boolean;
  /** Of cables: an index into the surfaces, and the corners round the tube when they are set. */
  surface: number | null;
  sides: number | null;
};
/** The material of models and cables; what can change comes with each frame. */
export type Surface = {
  name: string;
  /** Indices into the textures: colour, second alpha, where the tint takes hold, where it glows, how wide its outline is, its
   *  details, where they show, where it shakes. */
  textures: (number | null)[];
  /** Which of them lie by the second set of texture coordinates; of the colour's that is only its alpha. */
  second_uv: boolean[];
  /** The mean of its colour texture, linear. */
  mean: [number, number, number];
  alpha: "none" | "cut" | "blend";
  additive: boolean;
  both_sides: boolean;
  /** It hides nothing that is drawn later. */
  keeps_depth: boolean;
  /** Its own front hides its back. */
  depth_first: boolean;
  lit: boolean;
  glows: boolean;
  /** How the second alpha is taken: 0 times, 1 plus, 2 minus. */
  two_alphas: number | null;
  masks_tint: boolean;
  masks_particle: boolean;
  particle_first: boolean;
  /** The colours of the vertices count. */
  painted: boolean;
  /** Contrast, saturation or brightness change it. */
  levels: boolean;
  /** How its details are taken: 0 added, 1 added to the glow, 2 times two. */
  details: number | null;
  outline: SurfaceOutline | null;
  jitter: Jitter | null;
  left_out: string[];
};
/** A model's back, drawn wider by `width` inches. `solid`: of one linear colour, multiplied onto what is behind it. */
export type SurfaceOutline = { solid: boolean; width: number; tint: Vec3; painted: number };
/** How a surface shakes, by its place in the world or in the model; `every` and `steps` are 0 for none. */
export type Jitter = { in_world: boolean; every: number; steps: number; added: Vec3; waves: { often: Vec3; speed: number; far: [Vec3, Vec3, Vec3] }[] };
/** A material that is laid on the floor. */
export type Decal = {
  name: string;
  /** Indices into the textures: colour, and where it glows. */
  textures: (number | null)[];
  /** The picture is not turned upside down. */
  upright: boolean;
  /** Its colour is multiplied onto the floor's. */
  multiplies: boolean;
  /** How far the picture goes before it repeats, in the world; 0: as far as its box. */
  tile: [number, number];
  left_out: string[];
};
/** The random numbers: read from the game the rules were checked with, from a changed one, or not found. */
export type Table = { state: "verified" | "new_build" | "missing"; why: string | null };
export type Probe = {
  /** Seconds after which nothing lives or comes any more. */
  ends: number | null;
  most_alive: number;
  most_drawn: number;
  /** Inches: how far from the centre anything reaches, and how far the camera must be to see it whole. */
  reach: number;
  /** What its size asks for; `distance` is more when it cannot be seen from there. */
  fits: number;
  distance: number;
  /** A sprite is lit by the map in the game. */
  lit: boolean;
  /** A sprite was left out: its colour, place or direction is no number. */
  broken: boolean;
  /** The frame that shows the most. */
  best: number;
};
export type Vec3 = [number, number, number];
/** Who says where a control point begins: the effect's file, the file of a system it starts, the code of the ability, or
 *  nobody. */
export type Origin = "file" | "child" | "code" | "open";
/** A control point the effect reads. */
export type PointUse = {
  point: number;
  /** Read as a place, and as a number or colour. */
  is_place: boolean;
  is_value: boolean;
  /** Who reads it; of point 0 only who does so while particles live. */
  classes: string[];
  start: Vec3;
  from: Origin;
  /** What the file has, when the ability's code counts over it. */
  filed: Vec3 | null;
  /** What the code puts there; `sure`: read in that ability's own code; `known`: with all of its numbers;
   *  `enough`: with all of them that the effect reads. */
  code: { what: string; sure: boolean; known: boolean; enough: boolean; chosen: boolean } | null;
  /** Numbers that may show something, for one that nothing places. */
  hint: Vec3 | null;
  /** What the game attaches it to, such as "follows the origin of the hero". */
  attach: string | null;
  /** It goes on moving with that. */
  follows: boolean;
};
export type TextureInfo = { name: string; error: string | null; width: number; height: number; sequences: number; frames: number };
/** `stands_in`: nobody chose it. `idles`: else it stands as it was built. */
export type OnHero = { code: string; model: string; fault: string | null; stands_in?: boolean; idles?: boolean };
/** What the viewport needs, for one system or for several that play together. */
export type Playable = {
  /** Null when it cannot play: the random numbers were not found. */
  session: number | null;
  /** It changes with the place it is looked at from. */
  watches: boolean;
  /** No starter was found for it in the game's data and code, and no ability is chosen. */
  unstarted: boolean;
  /** What the hero plays instead of standing idle, as the author of the effect had it. */
  pose: string | null;
  table: Table;
  points: PointUse[];
  /** Point 0: where the effect stands. */
  stand: PointUse;
  /** It plays on a hero: on the hitboxes, the bones or an attachment. */
  on_hero: boolean;
  /** Who stands there, and why nobody does all the same. */
  hero: OnHero | null;
  textures: TextureInfo[];
  renderers: RendererInfo[];
  /** Files of the models that particles are drawn as. */
  models: string[];
  surfaces: Surface[];
  decals: Decal[];
  probe: Probe | null;
};
export type EffectInfo = Playable & {
  path: string;
  exact: boolean;
  lists: PartList[];
  /** What the system itself asks for and does not get. */
  system: string[];
  children: Child[];
  max_particles: number;
};
export type JointInfo = Playable & {
  /** The `place` of the one member that is shown with what it starts, while all play; every one when empty. */
  part: number[];
  exact: boolean;
  /** The parts of all systems that are shown. */
  counts: Counts;
  /** Why some of those parts are not as in the game. */
  lowered: { class: string; state: PartState; reason: string; parts: number }[];
  /** Rules nobody proved that decide how the systems look together. */
  unproven: string[];
  /** Files it starts that are not there. */
  missing: string[];
  /** What its systems ask for and do not get. */
  system: string[];
  /** `place`: positions in the lists of children from the effect down. `delay`: seconds after the one above it.
   *  `at_end`: it begins only when that one is told to end. `lists`: its own parts, as in `EffectInfo`. */
  members: { path: string; place: number[]; delay: number; at_end: boolean; lists: PartList[] }[];
};

/** Whether both are made of the same parts in the same places: then what is turned off or left out still means the same. */
export function madeAlike(a: EffectInfo | JointInfo, b: EffectInfo | JointInfo): boolean {
  const lists = (l: PartList[]) => l.map((l) => [l.key, l.parts.map((p) => [p.index, p.class])]);
  const made = (i: EffectInfo | JointInfo) => JSON.stringify("members" in i ? i.members.map((m) => [m.path, m.place, lists(m.lists)]) : [i.path, lists(i.lists)]);
  return made(a) === made(b);
}

export type Counts = Record<PartState, number>;

export function countParts(info: Pick<EffectInfo, "lists">): Counts {
  const n: Counts = { exact: 0, about: 0, unsure: 0, missing: 0, off: 0 };
  for (const l of info.lists) for (const p of l.parts) n[p.state]++;
  return n;
}

/** "7 parts run as in the game, 1 about right, 2 missing." */
export function countText(n: Counts): string {
  const all = n.exact + n.about + n.unsure + n.missing;
  if (!all) return "This file has no parts that run.";
  if (n.exact === all) return `${all === 1 ? "Its one part runs" : `All ${all} parts run`} as in the game.`;
  return [`${n.exact} of ${all} parts run as in the game`, n.about && `${n.about} about right`, n.unsure && `${n.unsure} not compared with it`, n.missing && `${n.missing} missing`].filter(Boolean).join(", ") + ".";
}

export type Verdict = "exact" | "seeded" | "close" | "not" | "sound" | "unused" | "edited";

/** What an effect that is carried around does otherwise in the game: said even when all of it is exact. */
export const standText = ({ stand }: Pick<Playable, "stand">): string | null =>
  stand.follows && stand.classes.length ? "In the game it moves with what it is attached to. Here it stands still, so trails and spread can look different." : null;

/** Why an effect is hardly more than a dot, when a number the ability sets may be the reason. */
export function tinyText({ probe, points }: Playable): string | null {
  const values = points.filter((p) => p.is_value);
  if (!probe?.most_drawn || probe.reach > 3 || !values.length) return null;
  return `It is tiny here. Its size may come from ${pointNames(values)}, a number the game sets, such as a radius. Try a greater one on the right, such as 100.`;
}

/** How many times farther than its size asks a view leaves of it hardly more than a dot. */
const SPECK = 12;
/** Its look cannot be judged from where the game shows it. */
export const isSpeck = ({ probe }: Pick<Playable, "probe">) => !!probe?.most_drawn && probe.distance > SPECK * probe.fits;

/** Why the view stands much farther away than its size asks. */
export function farText({ probe }: Pick<Playable, "probe">): string | null {
  if (!probe?.most_drawn || (probe.distance <= 4 * probe.fits && probe.distance <= 4000)) return null;
  const metres = probe.distance * 0.0254;
  return `The game fades it or cuts it off close up. It is seen from about ${metres < 10 ? metres.toFixed(1) : Math.round(metres)} m, so the view starts there.${isSpeck({ probe }) ? " It is only a speck from there." : ""}`;
}

/** Why an effect that was told to end still runs. */
export function whyNotOver(info: EffectInfo | null, alive: number): string {
  if (!alive) return "No particles are left, but it waits for an emission that never comes.";
  if (!info) return "Particles are still alive: the tree on the right shows in which systems.";
  const parts = info.lists.flatMap((l) => l.parts).filter((p) => p.state !== "off");
  const missing = parts.filter((p) => p.state === "missing").map((p) => plainName(p.class));
  if (missing.length) return `The preview does not run ${words(missing)} yet, which may be what removes its particles in the game.`;
  if (!parts.some((p) => /Decay|Kill|Cull/.test(p.class))) return "Nothing in this file removes its particles.";
  return "Its particles live longer than that.";
}

/** The effect only darkens or brightens what is behind it, so it needs a background to work on. */
export const needsBackdrop = (info: Playable) => info.renderers.length > 0 && info.renderers.every((r) => r.blend === "mod2x");

/** An effect that shows nothing may only want somebody to stand on. */
export const wantsHero = (info: Playable): string | null =>
  info.on_hero && !info.hero && !info.probe?.most_drawn ? "This effect plays on a hero, and nobody stands here. Pick a hero on the right to see it." : null;

/** Everything that would draw in it plays a sound instead. */
export function onlySound(info: EffectInfo | JointInfo): boolean {
  if ("members" in info && info.missing.length) return false;
  const lists = "members" in info ? shownMembers(info).flatMap((m) => m.lists) : info.lists;
  const parts = lists.filter((l) => l.name === "Renderers").flatMap((l) => running([l], l.name));
  return parts.length > 0 && parts.every(sounds);
}
const sounds = (p: Part) => p.reasons.some((r) => /plays a sound at its particles/.test(r));
/** One layer of several: it starts effects that do not play with it here. */
export const isLayer = (info: EffectInfo | JointInfo) => !("members" in info) && info.children.some((c) => !c.disabled);
/** What is said of it then. */
export function soundText(info: EffectInfo | JointInfo): string {
  if (!isLayer(info)) return "It is only a sound: there is nothing to see in the game either. The sound is not played here.";
  return "Alone it is only a sound, which is not played here. Its child effects may draw: play them together, or open one on the right.";
}

/** A part that runs would draw in the game and does not here. */
export function lacksDrawing(info: EffectInfo | JointInfo): boolean {
  const lists = "members" in info ? shownMembers(info).flatMap((m) => m.lists) : info.lists;
  return lists.some((l) => l.name === "Renderers" && running([l], l.name).some((p) => p.state === "missing" && !sounds(p)));
}
/** After its end here the game may still show some of it: a part does not run here, or what it starts is not played. */
export function mayGoOn(info: EffectInfo | JointInfo): boolean {
  if (isLayer(info) || ("members" in info && info.missing.length > 0)) return true;
  const lists = "members" in info ? shownMembers(info).flatMap((m) => m.lists) : info.lists;
  return lists.some((l) => running([l], l.name).some((p) => p.state === "missing" && !sounds(p)));
}
/** Whether the game is known to play it. `known`: what the index says of it, if it is read. */
export const isPlayed = (info: Pick<EffectInfo, "unstarted">, known: Pick<Known, "unnamed"> | undefined) => !info.unstarted && known?.unnamed === false;
/** What is said once it has ended. `byYou`: it was told to end. `unsure`: it was changed by hand, or the game may go on or never play it. */
export function endedText({ seconds, byYou, unsure }: { seconds: number; byYou: boolean; unsure: boolean }): string {
  const after = `after ${seconds.toFixed(2)} s`;
  if (byYou) return `You ended it, and the preview is over ${after}.`;
  return unsure ? `The preview has ended, ${after}.` : `It has ended, ${after}. The game shows nothing more of it either.`;
}

/** What is said while nothing of an effect is drawn that draws at other moments. `best`: the second that shows most, if known.
 *  `lacks`: the game may draw now what is missing here. `changed`: parts are off or points moved, so it may never show. */
export function quietText({ best, playing, lacks, changed }: { best: number | null; playing: boolean; lacks: boolean; changed: boolean }): string {
  const now = `Nothing is drawn ${lacks ? "here " : ""}at this moment.`;
  if (changed) return now;
  return `${now}${best && best >= 0.1 ? ` It shows most at about ${best.toFixed(1)} s.` : ""} ${playing ? "Start it over" : "Play it"} or drag the time slider to see it.`;
}

/** Why there is nothing to see, or null when something is drawn. */
export function nothingSeen(info: EffectInfo): string | null {
  if (info.session == null) return "The game's random number table was not found, so the effect does not play. You can play it with other numbers: see the right side.";
  if (info.probe && info.probe.most_drawn > 0) return null;
  if (info.probe?.broken) return brokenText(info.points.length > 0);
  const parts = (name: string) => (info.lists.find((l) => l.name === name)?.parts ?? []).filter((p) => p.state !== "off");
  const lacks = (name: string) => parts(name).filter((p) => p.state === "missing").map((p) => className(p.class));
  const [emitters, renderers] = [parts("Emitters"), parts("Renderers")];
  const kids = info.children.length ? " Its child effects may: play them together, or open one on the right." : "";
  if (onlySound(info)) return soundText(info);
  if (!renderers.length) return `This file draws nothing itself.${kids}`;
  if (lacks("Renderers").length === renderers.length) return `The preview cannot draw ${words(lacks("Renderers"))} yet, and this effect draws with nothing else.${kids}`;
  if (!emitters.length) return `This file has no emitter that runs, so no particles are made.${kids}`;
  if (lacks("Emitters").length === emitters.length) return `The preview cannot run ${words(lacks("Emitters"))} yet, so no particles are made.${kids}`;
  if (!info.probe) return null;
  if (wantsHero(info)) return wantsHero(info);
  if (info.probe.most_alive > 0 && info.points.length) return `Particles live, but nothing is drawn: sizes or other values come from ${pointNames(info.points)}, which the game sets while the ability runs. Try other values on the right.${kids}`;
  return `${info.probe.most_alive > 0 ? "Particles live, but nothing is drawn" : "No particles are made"} in the first seconds. ${firstStart(info.lists) ?? UNKNOWN}${kids}`;
}

const UNKNOWN = "The reason is not known here. Try it in the game.";
const running = (lists: PartList[], name: string) => (lists.find((l) => l.name === name)?.parts ?? []).filter((p) => p.state !== "off");
const LATE = 5;
const late = (from: number) => `It begins only after ${Math.round(from * 10) / 10} s: let it play, or drag the time slider there.`;

/** When its particles come only after the seconds that were looked at. */
function firstStart(lists: PartList[]): string | null {
  const starts = running(lists, "Emitters").map((p) => p.settings.find((s) => s.field === "m_flStartTime")?.value);
  const from = Math.min(...starts.map((s) => (s?.kind === "number" ? s.value : 0)));
  return Number.isFinite(from) && from >= LATE ? late(from) : null;
}

/** The members that are shown. */
export const shownMembers = ({ members, part }: Pick<JointInfo, "members" | "part">) => members.filter((m) => part.every((n, i) => m.place[i] === n));

/** The same for an effect with everything it starts. */
export function nothingTogether(info: JointInfo): string | null {
  if (info.session == null) return "The game's random number table was not found, so nothing plays.";
  if (info.probe?.most_drawn) return null;
  if (onlySound(info)) return soundText(info);
  if (wantsHero(info)) return wantsHero(info);
  if (info.probe?.broken) return brokenText(info.points.length > 0);
  const drawing = shownMembers(info).filter((m) => running(m.lists, "Renderers").length);
  if (!drawing.length) return "None of its systems draws anything: it may only play a sound, shake the view or start something else.";
  const drawn = drawing.flatMap((m) => running(m.lists, "Renderers"));
  if (drawn.every((p) => p.state === "missing")) return `The preview cannot draw ${words(drawn.map((p) => plainName(p.class)))} yet, and this effect draws with nothing else.`;
  if (drawing.every((m) => !running(m.lists, "Emitters").length)) return "None of the systems that draw makes particles.";
  // What starts with the end does not start before it, nor does what that one starts.
  const above = (m: JointInfo["members"][number]) => info.members.filter((a) => a.place.every((n, i) => m.place[i] === n));
  if (drawing.every((m) => above(m).some((a) => a.at_end))) return "What it draws belongs to its ending. Press “End it now” to see it.";
  const from = Math.min(...drawing.map((m) => above(m).reduce((n, a) => n + a.delay, 0)));
  if (from >= LATE) return late(from);
  const open = info.points.filter((p) => p.from === "open" || p.from === "child");
  if (open.length) return `It seems to wait for the ability, which sets ${pointNames(open)} while it runs. Give ${open.length > 1 ? "them" : "it"} other places or values under Control points on the right.`;
  return `Nothing is drawn in the first seconds. ${UNKNOWN}`;
}
