// What the backend says about an effect, and what the page makes of it. Shapes of `crates/dl-effect/src/info.rs`.

export type PartState = "exact" | "about" | "missing" | "off";
export type Part = { class: string; state: PartState; reasons: string[] };
export type PartList = { name: string; parts: Part[] };
export type Child = { path: string; found: boolean; disabled: boolean; end_cap: boolean; delay: number };
export type TextureUse = {
  /** Index into `EffectInfo.textures`; null draws nothing for this entry. */
  texture: number | null;
  channels: number;
  blend_mode: number;
  scatter: boolean;
  clamp: boolean;
};
export type RendererInfo = {
  index: number;
  blend: "alpha" | "add" | "blend_add" | "half_blend_add" | "neg_half_blend_add" | "mod2x" | "lighten";
  orientation: number;
  /** Far to near, else as stored. */
  sorted: boolean;
  gamma_colors: boolean;
  animation_rate: number;
  animate_in_fps: boolean;
  blend_frames: boolean;
  fade_dot: [number, number];
  textures: TextureUse[];
};
/** The random numbers: read from the game, from a changed game, or not found. */
export type Table = { state: "verified" | "new_build" | "missing"; why: string | null };
export type Probe = {
  /** Seconds after which nothing lives or comes any more. */
  ends: number | null;
  most_alive: number;
  most_drawn: number;
  /** Inches: how far from the centre anything reaches, and how far the camera must be to see it whole. */
  reach: number;
  distance: number;
  /** A sprite is lit by the map in the game. */
  lit: boolean;
};
export type EffectInfo = {
  path: string;
  /** Null when it cannot play: the random numbers were not found. */
  session: number | null;
  table: Table;
  exact: boolean;
  lists: PartList[];
  /** What the system itself asks for and does not get. */
  system: string[];
  children: Child[];
  /** Control points past 0 it reads. The game sets them; here they are zero. */
  points: number[];
  textures: { name: string; error: string | null }[];
  renderers: RendererInfo[];
  max_particles: number;
  probe: Probe | null;
};

export type Counts = Record<PartState, number>;

export function countParts(info: Pick<EffectInfo, "lists">): Counts {
  const n: Counts = { exact: 0, about: 0, missing: 0, off: 0 };
  for (const l of info.lists) for (const p of l.parts) n[p.state]++;
  return n;
}

/** "7 parts run as in the game, 1 about right, 2 missing." */
export function countText(n: Counts): string {
  const all = n.exact + n.about + n.missing;
  if (!all) return "This file has no parts that run.";
  if (!n.about && !n.missing) return `${all === 1 ? "Its one part runs" : `All ${all} parts run`} as in the game.`;
  return [`${n.exact} of ${all} parts run as in the game`, n.about && `${n.about} about right`, n.missing && `${n.missing} missing`].filter(Boolean).join(", ") + ".";
}

const pointNames = (p: number[]) => `control point${p.length > 1 ? "s" : ""} ${words(p.map(String))}`;

/** What keeps the preview from being the game's effect, the parts of the lists aside. */
export function differences(info: EffectInfo): string[] {
  const out: string[] = [];
  const kids = info.children.filter((c) => !c.disabled).length;
  if (info.table.state === "missing") out.push(info.session == null ? "The game's random number table was not found, so it does not play." : "The game's random number table was not found. It plays with other numbers, so sizes, places and times differ.");
  if (info.table.state === "new_build") out.push("The game was updated: its random numbers were found, but the rules were checked with the version before.");
  if (kids) out.push(kids === 1 ? "Its child effect is not played with it." : `Its ${kids} child effects are not played with it.`);
  if (info.points.length) out.push(`It reads ${pointNames(info.points)}, which the game sets while the ability runs, such as a place or a radius. Here ${info.points.length > 1 ? "they are" : "it is"} zero.`);
  if (info.probe?.lit) out.push("The map lights it in the game. Here the light is white from all sides.");
  return [...out, ...info.system];
}

/** A class without what every class of its kind starts with. */
export function className(c: string): string {
  return c.replace(/^C_(OP|INIT)_/, "");
}

/** The effect only darkens or brightens what is behind it, so it needs a background to work on. */
export const needsBackdrop = (info: EffectInfo) => info.renderers.length > 0 && info.renderers.every((r) => r.blend === "mod2x");

/** Why there is nothing to see, or null when something is drawn. */
export function nothingSeen(info: EffectInfo): string | null {
  if (info.session == null) return "The game's random number table was not found, so the effect does not play. You can play it with other numbers: see the right side.";
  if (info.probe && info.probe.most_drawn > 0) return null;
  const parts = (name: string) => (info.lists.find((l) => l.name === name)?.parts ?? []).filter((p) => p.state !== "off");
  const lacks = (name: string) => parts(name).filter((p) => p.state === "missing").map((p) => className(p.class));
  const [emitters, renderers] = [parts("Emitters"), parts("Renderers")];
  const kids = info.children.length ? " Its child effects do: open one on the right." : "";
  if (!renderers.length) return `This file draws nothing itself.${kids}`;
  if (lacks("Renderers").length === renderers.length) return `The preview cannot draw ${words(lacks("Renderers"))} yet, and this effect draws with nothing else.${kids}`;
  if (!emitters.length) return `This file has no emitter that runs, so no particles are made.${kids}`;
  if (lacks("Emitters").length === emitters.length) return `The preview cannot run ${words(lacks("Emitters"))} yet, so no particles are made.${kids}`;
  if (!info.probe) return null;
  if (info.probe.most_alive > 0 && info.points.length) return `Particles live, but nothing is drawn: sizes or other values come from ${pointNames(info.points)}, which the game sets while the ability runs.${kids}`;
  return info.probe.most_alive > 0 ? `Particles live, but nothing is drawn in the first seconds.${kids}` : `No particles are made in the first seconds.${kids}`;
}

function words(names: string[]): string {
  const all = [...new Set(names)];
  return all.length > 1 ? `${all.slice(0, -1).join(", ")} and ${all[all.length - 1]}` : all.join("");
}
