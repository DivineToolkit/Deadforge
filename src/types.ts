// Shapes sent by the Rust backend (see crates/dl-preview/src/session.rs).

export type ModelStats = {
  vertices: number;
  triangles: number;
  bones: number;
  materials: number;
  clips: number;
};

export type ClipInfo = {
  index: number;
  name: string;
  kind: "embedded" | "loose";
  /** Loose clips only have these once they have been played. */
  frames: number | null;
  fps: number | null;
  duration: number | null;
  looping: boolean | null;
  additive: boolean | null;
};

export type TextureRef = {
  slot: string;
  path: string;
  /** Compiled file inside the game; pass to `preview_texture`. */
  file: string;
  found: boolean;
};

export type MaterialInfo = {
  path: string;
  file: string;
  found: boolean;
  shader: string;
  features: string[];
  /** Those that the game turns off, and why. */
  off?: Record<string, string>;
  /** Values only the running game sets, and the names it sets them by. */
  by_game?: Record<string, string[]>;
  /** Values that change over time in the game only; true where their average counts here, else what is stored. */
  over_time?: Record<string, boolean>;
  textures: TextureRef[];
};

export type SessionSummary = {
  stats: ModelStats;
  clips: ClipInfo[];
  materials: MaterialInfo[];
  /** Bones that copy other bones in game (custom models skinned to `*_fit` bones). */
  constraints?: BoneConstraint[];
  /** The clip the hero select shows this model in; `index` is null when its file is not there. */
  opening?: { file: string; looping: boolean; index: number | null } | null;
};

export type BoneConstraint = {
  kind: "orient" | "point" | "parent";
  slave: string;
  target: string;
  q_offset: [number, number, number, number];
  v_offset: [number, number, number];
};

/** One sprite-sheet sequence: its frames as [u0, v0, u1, v1] in 0..1, and where in a pass (0..1) each one starts. */
export type SheetSequence = {
  total_time: number;
  /** Stops on its last frame instead of starting over. */
  clamp: boolean;
  starts: number[];
  frames: [number, number, number, number][];
};

export type TexturePreview = {
  width: number;
  height: number;
  source_width: number;
  source_height: number;
  data_url: string;
  sheet?: SheetSequence[] | null;
};

// ---- voicelines (crates/dl-voice) ----

export type VoiceLine = {
  event: string;
  hero: string | null;
  label: string;
  perspective: string;
  category: string;
  /** "power1".."power4" for ability lines, else the same as category. */
  group: string;
  /** Subtree inside the group (pings: abilities, items, lanes, ...), or "". */
  sub: string;
  /** Label without take numbers; lines with the same topic are the same kind of line. */
  topic: string;
  clips: string[];
  duration: number | null;
  source: string;
  /** "mod" = in the opened VPK, "game" = filled in from the game VPK. */
  origin: string;
};

export type VoiceFilter = {
  hero: string | null;
  category: string | null;
  perspective: string | null;
  group: string | null;
  sub: string | null;
  topic: string | null;
  /** Only lines with an edit: "any", "replaced" or "muted". */
  edited: string | null;
  origin: string | null;
  text: string;
  /** What else a word of the text may stand for: a hero's code name. */
  spellings?: Record<string, string[]>;
  min_duration: number | null;
  max_duration: number | null;
  only_with_clips: boolean;
};

export type Facet = { id: string; count: number };

export type VoiceFacets = {
  total: number;
  heroes: Facet[];
  categories: Facet[];
  /** power1..powerN first, then the other kinds. */
  groups: Facet[];
  perspectives: Facet[];
  origins: Facet[];
  max_duration: number;
};

export type VoiceInfo = {
  facets: VoiceFacets;
  all_heroes: Facet[];
  /** Speakers that are no playable hero. */
  others: Facet[];
  /** Heroes shown; null = all (the opened VPK is the game itself). */
  scope: string[] | null;
  /** Heroes found from the opened VPK's own files. */
  detected: string[];
};

export type VoicePage = { matches: number; rows: VoiceLine[] };

/** One branch of the voiceline tree: a group and the topics inside it. */
export type VoiceTreeSub = { id: string; count: number; topics: Facet[] };
/** Subs with an empty id mean the group has no subtrees. */
export type VoiceTreeGroup = { id: string; count: number; subs: VoiceTreeSub[] };

export type VoiceEdit = { clip: string; muted: boolean };

// ---- layered VPK (opened VPK over the game VPK) ----

export type LayerInfo = {
  mod_path: string;
  mod_files: number;
  game_path: string | null;
  /** Files only the game VPK has, i.e. what is filled in. */
  game_files: number;
};

// ---- particle colors (crates/dl-vfx) ----

export type ColorSlot = {
  /** JSON pointer into the particle data, e.g. /m_Initializers/3/m_ColorMin */
  path: string;
  class: string | null;
  field: string;
  rgb: [number, number, number];
  scale: "bytes" | "unit";
};
