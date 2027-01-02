// Written by scripts/commands.mjs from the Rust sources: do not edit.
// A number that is not finite arrives as null.

/** Bytes sent as they are; what else is needed goes in headers. */
export type RawBody = ArrayBuffer | Uint8Array | number[];

export type Ability = { code: string; name: string | null; heroes: string[]; effects: string[] };
export type AbilityDataSet = { path: string; notes: string[] };
export type AddBody = { bone: string; used: boolean };
export type AddBone = {
  name: string;
  parent: number;
  pos: [number, number, number];
  cloth: string | null;
  body: boolean;
  skinned: boolean;
  hidden?: string;
};
export type AddChain = {
  bones: string[];
  stiff_top: number;
  stiff_tip: number;
  gravity: number;
  collision: boolean;
  radius: number;
  radius_tip: number | null;
  bend: number;
  torsion?: number;
  friction: number;
  spring: number;
  damping: number;
  angle: number;
  spring2: number | null;
  damping2: number | null;
  sag: number;
  bounce: number;
  bounce_damping: number;
  bounce_max: number;
};
export type AddChainArg = {
  bones: string[];
  stiff_top?: number;
  stiff_tip?: number;
  gravity?: number;
  collision?: boolean;
  radius?: number;
  radius_tip?: number | null;
  bend?: number;
  torsion?: number;
  friction?: number;
  spring?: number;
  damping?: number;
  angle?: number;
  spring2?: number | null;
  damping2?: number | null;
  sag?: number;
  bounce?: number;
  bounce_damping?: number;
  bounce_max?: number;
};
export type AddInfo = { bones: AddBone[]; body: AddBody[] };
export type AddReport = { added: Added[]; refused: string[] };
export type Added = { id: string; from: string; note: string | null };
export type AddonPak = { name: string; bytes: number; mine?: boolean; held?: boolean };
export type AddonsInfo = {
  dir: string | null;
  enabled: boolean;
  paks: AddonPak[];
  backups?: Record<string, Backup[]>;
  lost?: string[];
  for_saves?: ForSaves;
  asides?: Aside[];
  opened: string | null;
  vpk: string;
  game: boolean;
  free: string | null;
  running: boolean;
} & EditCounts;
export type Alpha = "none" | "cut" | "blend";
export type AlsoTouched = { speaker: string; label: string };
export type AnimClip = {
  clip: string;
  name: string;
  duration: number;
  frames: number;
  additive: boolean;
  head_turn: number | null;
  softened: boolean;
  embedded: string | null;
  viewable: boolean;
};
export type AnimGraphRow = { path: string; name: string; edited: number; roles: string[]; helper: boolean; shared: string[] };
export type AnimGraphView = {
  info: GraphInfo;
  swaps: Record<string, string>;
  loops: Record<string, boolean>;
  own_pose: number[];
  model: string | null;
};
export type AnimHero = {
  variation: string;
  skeleton: string;
  model: string | null;
  in_mod: boolean;
  cameras?: CameraReport;
  physics_dropped?: string[];
  unread?: UnreadGraph[];
};
export type Applied = { effect: Edited; changed: boolean; notes: string[] };
export type Aside = { name: string; at: number; edits?: number };
export type At = { path: Step[] } & On;
export type Backup = { name: string; bytes: number; ours: boolean; from?: string; at: number; base?: boolean };
export type Before = { of_mod: boolean } & CopyPlan;
export type Bias = { shape: Choice; parameter: number };
export type Blend = "alpha" | "add" | "blend_add" | "half_blend_add" | "neg_half_blend_add" | "mod2x" | "lighten";
export type BoneConstraint = {
  kind: string;
  slave: string;
  target: string;
  q_offset: [number, number, number, number];
  v_offset: [number, number, number];
};
export type CacheInfo = {
  mode: CacheMode | null;
  folder: string;
  bytes: number;
  free: number | null;
  game: boolean;
  running: boolean;
  done: number;
  total: number;
  time: TimeLeft | null;
  a_minute: Rate | null;
  busy: boolean;
  error: string | null;
};
export type CacheMode = "off" | "pictures" | "all";
export type Camera = {
  eye: [number, number, number];
  forward: [number, number, number];
  up: [number, number, number];
  wide: [number, number];
};
export type CameraReport = {
  changed: string[];
  skipped: string[];
  unread?: string[];
  error: string | null;
  waiting?: boolean;
};
export type Change = { was?: Original; part_class?: string } & Op;
export type ChangeArg = {
  rate?: number | null;
  cast?: number | null;
  seeded: boolean;
  points?: Placed[] | null;
  off?: Off[] | null;
  shown?: number | null;
};
export type Changed = { generation: number; tick: number; caught_up: boolean };
export type Child = { path: string; found: boolean; disabled: boolean; end_cap: boolean; delay: number };
export type ChildView = { index: number; name: string; enabled: boolean; delay: number; end_cap: boolean };
export type Choice = string | number;
export type Clash = { id: string; files: number };
export type ClipInfo = {
  index: number;
  name: string;
  kind: ClipKind;
  frames: number | null;
  fps: number | null;
  duration: number | null;
  looping: boolean | null;
  additive: boolean | null;
  root_motion?: [number, number, number, number][];
};
export type ClipKind = "embedded" | "loose";
export type Code = { what: string; sure: boolean; known: boolean; enough: boolean; chosen: boolean };
export type Colors = "now" | "before" | { with: Recolor };
export type CopyNeed = {
  point: number;
  is_value: boolean;
  is_color: boolean;
  reads: [boolean, boolean, boolean];
  code: string | null;
  by: [string, string][];
  host: Has | null;
  clash: boolean;
  was_set: boolean;
  others: number[];
  fixed: [number, number, number] | null;
  filed: boolean;
  ends: number[];
  flies: boolean;
  best: Fix;
};
export type CopyPlan = {
  files: string[];
  uses: string[];
  gone: string[];
  delay: number;
  end_cap: boolean;
  host_ends: number | null;
  host_known: boolean;
  lasts: boolean;
  ends: number | null;
  end: End | null;
  end_fault?: Refusal;
  needs: CopyNeed[];
  reads_parent: boolean;
  on_model: boolean;
  draws_nothing: boolean;
};
export type Counts = {
  exact: number;
  about: number;
  unsure: number;
  missing: number;
  off: number;
  before_end: number;
  after_end: number;
};
export type Curve = { keys: Key[]; tangents: [string, string][]; min: [number, number]; max: [number, number] };
export type Cut = { by: number; window: number; opaque_texture: boolean; opaque_particle: boolean };
export type Decal = {
  name: string;
  textures: [number | null, number | null];
  upright: boolean;
  multiplies: boolean;
  tile: [number, number];
  left_out: string[];
};
export type DirResult = { folders: FolderRow[]; files: EntryInfo[] };
export type DlVfxSlot = { path: string; class: string | null; field: string; rgb: [number, number, number]; scale: Scale };
export type DmmExport = {
  path: string;
  files: number;
  edited: number;
  bytes: number;
  left_out?: number;
  unplayed?: number;
  other_data?: boolean;
};
export type Doc = {
  path: string;
  changes: Change[];
  behavior_version: number;
  lists: ListView[];
  children: ChildView[];
  points: PointView[];
  places: PlacesView;
};
export type Drawn = "sprites" | "ropes" | "trails" | "models" | "decals" | "lights" | "look";
export type Draws = "sprites" | "strips" | "models" | "cables" | "lights" | "decals";
export type DrivingSet = {
  point: number;
  at: [number | null, number | null, number | null];
  on: string | null;
  what: string;
  sure: boolean;
  over: boolean;
  written: boolean;
  chosen: boolean;
  loose: boolean;
};
export type DrivingSetArg = {
  point: number;
  at: [number | null, number | null, number | null];
  on?: string | null;
  what: string;
  sure: boolean;
  over: boolean;
  written?: boolean;
  chosen?: boolean;
  loose?: boolean;
};
export type Dropped = { kind: string; path: string };
export type EditCounts = {
  voice_edits: number;
  vfx_edits: number;
  tex_edits: number;
  anim_edits: number;
  clip_edits: number;
  camera_edits: number;
  model_edits: number;
  phys_edits: number;
  data_edits: number;
};
export type EditInfo = { clip: string; muted: boolean };
export type EditState = {
  edits: number;
  counts?: EditCounts;
  dirty: boolean;
  undo: string | null;
  redo: string | null;
  saved: boolean;
  unloaded_save?: boolean;
  other_mod?: boolean;
  own_pack?: OwnPack;
  start_here?: boolean;
};
export type Edited = {
  other_start: boolean;
  unlisted: boolean;
  recolored: boolean;
  hidden: boolean;
  problems: ProblemView[];
  needs: NeedView[];
  snapshots: SnapshotView[];
} & Doc;
export type EffectBuildSlot = {
  path: string;
  use: Use;
  others: string[];
  elsewhere: string[];
  alone: Place[];
  now: string | null;
  missing: boolean;
};
export type EffectInfo = {
  watches: boolean;
  unstarted: boolean;
  pose: string | null;
  path: string;
  table: Table;
  exact: boolean;
  lists: PartList[];
  system: string[];
  children: Child[];
  points: PointUse[];
  stand: PointUse;
  on_hero: boolean;
  textures: Texture[];
  models: string[];
  surfaces: Surface[];
  decals: Decal[];
  renderers: Renderer[];
  max_particles: number;
  probe: Probe | null;
};
export type EffectList = { mod_files: string[]; changed: string[]; game_files: string[]; heroes: Record<string, string> };
export type End = { seconds: number; way: Way };
export type Ending = "full" | "plain" | "gone";
export type Ends = "alone" | "full" | "gone" | "unknown";
export type EntryInfo = { path: string; size: number; ext: string; origin: string };
export type ExtractResult = { path: string; ok: boolean; files: string[]; error: string | null; saved_as?: string };
export type ExtractorInfo = { path: string; models: number };
export type Facet = { id: string; count: number };
export type Facets = {
  total: number;
  heroes: Facet[];
  categories: Facet[];
  groups: Facet[];
  perspectives: Facet[];
  origins: Facet[];
  max_duration: number;
};
export type Field =
  | { kind: "bool"; on: boolean }
  | { kind: "int"; value: number }
  | { kind: "float"; value: number }
  | { kind: "choice"; choice: Choice }
  | { kind: "vector"; value: [number, number, number] }
  | { kind: "color"; color: number[] }
  | { kind: "text"; text: string }
  | { kind: "file"; name: string }
  | { kind: "float_input" } & FloatIn
  | { kind: "vec_input"; input: VecIn }
  | { kind: "transform"; type: Choice; point: number; use_orientation: boolean; range_max: number; growth_time: number; name: string }
  | { kind: "model"; type: Choice; point: number }
  | { kind: "curve" } & Curve
  | { kind: "gradient"; stops: FieldStop[] }
  | { kind: "list"; items: Field[] }
  | { kind: "object"; class: string; fields: Record<string, Field> }
  | { kind: "null" };
export type FieldArg =
  | { kind: "bool"; on: boolean }
  | { kind: "int"; value: number }
  | { kind: "float"; value: number }
  | { kind: "choice"; choice: Choice }
  | { kind: "vector"; value: [number, number, number] }
  | { kind: "color"; color: number[] }
  | { kind: "text"; text: string }
  | { kind: "file"; name: string }
  | { kind: "float_input" } & FloatInArg
  | { kind: "vec_input"; input: VecInArg }
  | { kind: "transform"; type: Choice; point: number; use_orientation: boolean; range_max: number; growth_time: number; name: string }
  | { kind: "model"; type: Choice; point: number }
  | { kind: "curve" } & Curve
  | { kind: "gradient"; stops: FieldStop[] }
  | { kind: "list"; items: FieldArg[] }
  | { kind: "object"; class: string; fields: Record<string, FieldArg> }
  | { kind: "null" };
export type FieldStop = { position: number; color: number[] };
export type FieldView = {
  field: string;
  name: string;
  takes: Takes;
  items?: Takes;
  ending?: string;
  per_particle: boolean;
  state: ValueState;
  value: Field | null;
  choices?: string[];
};
export type FilesOut = { path: string; files: number };
export type Fix =
  | { fix: "same" }
  | { fix: "renumber"; to: number }
  | { fix: "fixed"; value: [number, number, number] };
export type FloatIn = { source: Source; map: Map };
export type FloatInArg = { source: Source; map?: Map };
export type FolderRow = { name: string; file_count: number };
export type Font = { name: string; path: string; index: number };
export type ForSaves = { packs: number; bytes: number };
export type Frame = {
  x: number;
  y: number;
  width: number;
  height: number;
  fill?: [number, number, number] | null;
  sharpen?: boolean;
};
export type Freed = { deleted: string[]; left?: string[] };
export type GivenAs = "fits" | "other" | "nothing";
export type GraphInfo = { variation: string; skeleton: string; slots: GraphSlot[] };
export type GraphSlot = { index: number; clip: string; used_by: string[]; looping: boolean; linked: number[] };
export type GroupSetting = {
  on: boolean;
  stiffness: number;
  gravity: number;
  radius: number;
  weight: number;
  friction: number;
};
export type GroupSettingArg = {
  on?: boolean;
  stiffness?: number;
  gravity?: number;
  radius?: number;
  weight?: number;
  friction?: number;
};
export type Has = "set" | "given";
export type HeatStop = { pos: number; rgb: [number, number, number] };
export type Hero = { code: string; in_mod: boolean; titles: string[]; pictures: Picture[]; model: string | null };
export type HeroNames = { game: Record<string, string>; shown: Record<string, string> };
export type HeroText = { title: string | null; name: string | null; title_edited: boolean; name_edited: boolean };
export type ImageEntry = { path: string; size: number; origin: string; edited: boolean };
export type Imported = { added: number; refused?: string[] };
export type Index = { classes: string[]; uses: string[]; files: Row[] };
export type Jiggle = {
  node: number;
  spring: number;
  damping: number;
  spring2: number;
  damping2: number;
  angle: number;
  len: number;
  sag: number;
  bounce: number;
  bounce_damping: number;
  base_limits: [[number, number], [number, number], [number, number]];
  swing_limits: [[number, number], [number, number]] | null;
};
export type Jitter = {
  in_world: boolean;
  every: number;
  steps: number;
  added: [number, number, number];
  waves: [Wave, Wave];
};
export type JointInfo = {
  watches: boolean;
  unstarted: boolean;
  pose: string | null;
  table: Table;
  part: number[];
  exact: boolean;
  members: Member[];
  counts: Counts;
  lowered: Lowered[];
  unproven: string[];
  missing: string[];
  system: string[];
  points: PointUse[];
  stand: PointUse;
  on_hero: boolean;
  textures: Texture[];
  models: string[];
  surfaces: Surface[];
  decals: Decal[];
  renderers: Renderer[];
  probe: Probe | null;
};
export type JointSetting = {
  simulate?: boolean;
  goal_strength?: number;
  goal_damping?: number;
  gravity?: number;
  mass?: number;
  radius?: number;
  friction?: number;
  stretch?: number;
  bend?: number;
  torsion?: number;
  stray?: number;
};
export type JointSettingArg = {
  simulate?: boolean | null;
  goal_strength?: number | null;
  goal_damping?: number | null;
  gravity?: number | null;
  mass?: number | null;
  radius?: number | null;
  friction?: number | null;
  stretch?: number | null;
  bend?: number | null;
  torsion?: number | null;
  stray?: number | null;
};
export type Key = { x: number; y: number; slope_in: number; slope_out: number };
export type Kind =
  | "modifier"
  | "screen"
  | "muzzle"
  | "cast_event"
  | "carried"
  | "cast"
  | "shot"
  | "melee"
  | "projectile"
  | "tracer"
  | "bullet_impact"
  | "hit"
  | "impact"
  | "explosion"
  | "ground"
  | "beam"
  | "tether"
  | "preview"
  | "clip"
  | "model"
  | "map"
  | "panel"
  | "code"
  | "other";
export type KindStat = { ext: string; count: number; bytes: number };
export type Lasts = "alike" | "longer" | "shorter" | "unknown";
export type LayerInfo = { mod_path: string; mod_files: number; game_path: string | null; game_files: number };
export type LibraryInfo = { dir: string | null; paks: LibraryPak[] };
export type LibraryPak = { id: string; enabled: boolean; name: string; bytes: number; modified: number; torn?: Torn };
export type LineTakes = { event: string; source: string; clips: string[] };
export type ListView = { list: string; name: string; parts: PartView[] };
export type Loaded = { notes?: string[] } & EditState;
export type Look = {
  kinds: Drawn[];
  glows: boolean;
  burst: boolean;
  stream: boolean;
  endless: boolean;
  moves: boolean;
  life: [number, number] | null;
  uses: string[];
  points: number[];
};
export type Lost = { change: Change; why: Refusal };
export type Lowered = { class: string; state: PartState; reason: string; parts: number };
export type Made = { path: string; notes: string[] };
export type Making = "pictures" | "models" | "drawings";
export type Map =
  | { map: "direct" }
  | { map: "times"; factor: number }
  | { map: "remap"; input: [number, number]; output: [number, number]; mode: Choice }
  | { map: "remap_biased"; input: [number, number]; output: [number, number]; mode: Choice; bias: Bias }
  | { map: "curve"; curve: Curve; mode: Choice }
  | { map: "notched"; range: [number, number]; outside: number; inside: number }
  | { map: "round"; how: Choice }
  | { map: "mod"; divisor: number }
  | { map: "other"; choice: Choice };
export type MaterialInfo = {
  path: string;
  file: string;
  found: boolean;
  shader: string;
  features: string[];
  off?: Record<string, string>;
  by_game?: Record<string, string[]>;
  over_time?: Record<string, boolean>;
  textures: TextureRef[];
};
export type Member = { path: string; place: number[]; delay: number; at_end: boolean; lists: PartList[] };
export type ModLooks = {
  id: string;
  heroes: string[];
  files: number;
  kinds: Record<string, number>;
  clashes: Clash[];
  cut: boolean;
  gone: string[];
};
export type ModelEditInfo = { target: string; source: string; model: string; files: number; bytes: number; missing: string[] };
export type ModelEntry = { path: string; size: number };
export type ModelOutline = { solid: boolean; width: number; tint: [number, number, number]; painted: number };
export type ModelReplaced = { dropped: Dropped[] } & ModelEditInfo;
export type ModelStats = { vertices: number; triangles: number; bones: number; materials: number; clips: number };
export type Motion = { texture: number; reach: [number, number] };
export type NeedView = {
  point: number;
  is_open: boolean;
  is_value: boolean;
  is_place: boolean;
  is_snapshot: boolean;
  no_snapshot: boolean;
  code: string | null;
  classes: string[];
};
export type NewPart = { class: string; name: string; is_common: boolean; part: string };
export type Node = { counts: Counts; draws: string[]; look: Look; plays: Plays; children: Node[] } & Child;
export type Noise = {
  position_attribute: number;
  point: number;
  output: [number, number];
  scale: number;
  offset_rate: [number, number, number];
  offset: number;
  octaves: number;
  turbulence: Choice;
  turbulence_scale: number;
  turbulence_mix: number;
  shape: Choice;
  modifier: Choice;
};
export type Off = { system: number; list: string; index: number };
export type On =
  | { on: "system" }
  | { on: "part"; list: string; index: number; class: string }
  | { on: "child"; index: number; name: string };
export type OnHero = { code: string; model: string; fault: string | null; stands_in: boolean; idles: boolean };
export type Op =
  | { op: "set"; at: At; value: Field }
  | { op: "reset"; at: At }
  | { op: "turn"; target: On; enabled: boolean }
  | { op: "insert"; list: string; index: number; part: string }
  | { op: "insert_child"; index: number; child: string }
  | { op: "add_child"; index: number; name: string }
  | { op: "duplicate"; target: On }
  | { op: "remove"; target: On }
  | { op: "move"; target: On; to: number }
  | { op: "add_item"; at: At; index: number; item: string | null }
  | { op: "remove_item"; at: At; index: number }
  | { op: "move_item"; at: At; index: number; to: number }
  | { op: "renumber"; points: [number, number][] }
  | { op: "replace"; name: string; file: string };
export type OpArg =
  | { op: "set"; at: At; value: FieldArg }
  | { op: "reset"; at: At }
  | { op: "turn"; target: On; enabled: boolean }
  | { op: "insert"; list: string; index: number; part: string }
  | { op: "insert_child"; index: number; child: string }
  | { op: "add_child"; index: number; name: string }
  | { op: "duplicate"; target: On }
  | { op: "remove"; target: On }
  | { op: "move"; target: On; to: number }
  | { op: "add_item"; at: At; index: number; item?: string | null }
  | { op: "remove_item"; at: At; index: number }
  | { op: "move_item"; at: At; index: number; to: number }
  | { op: "renumber"; points: [number, number][] }
  | { op: "replace"; name: string; file: string };
export type Opened<T> = { session: number | null; hero: OnHero | null } & T;
export type Opening = { file: string; looping: boolean; index: number | null };
export type Origin = "file" | "child" | "code" | "open";
export type Original = { state: "unset" } | { state: "stored"; value: Field } | { state: "unreadable" };
export type Outline = {
  color: [number, number, number];
  alpha: number;
  start0: number;
  start1: number;
  end0: number;
  end1: number;
};
export type OwnPack = {
  at?: number;
  from?: string;
  has_saved: boolean;
  emptied?: boolean;
  base: boolean;
  parts?: boolean;
  newer: boolean;
};
export type PackResult = {
  path: string;
  files: number;
  edited: number;
  bytes: number;
  left_out?: number;
  unplayed?: number;
  other_data?: boolean;
};
export type Part = {
  index: number;
  class: string;
  state: PartState;
  reasons: string[];
  runs: Runs;
  settings: Setting[];
};
export type PartList = { key: string; name: string; parts: Part[] };
export type PartState = "exact" | "about" | "unsure" | "missing" | "off";
export type PartView = {
  index: number;
  class: string;
  name: string;
  enabled: boolean;
  writes: number | null;
  texture: string | null;
};
export type PhysApplied = { changed: number; skipped: number };
export type PhysCollider = {
  id: string;
  kind: string;
  node: number;
  spheres: [number, number, number, number][];
  mask: number;
};
export type PhysGroup = { id: string; label: string; kind: string; anchor: string; nodes: number[] };
export type PhysInfo = {
  path: string;
  nodes: PhysNode[];
  rods: [number, number, number, number, number, number][];
  strays: [number, number, number][];
  reverse_offsets: [number, number, [number, number, number]][];
  twists: [number, number, number, number][];
  extra_iterations: number;
  bases: [number, number, number, number, number, [number, number, number, number]][];
  groups: PhysGroup[];
  jiggles: Jiggle[];
  colliders: PhysCollider[];
  gravity_scale: number;
  params: Record<string, number>;
  settings: PhysSettings;
  edited: boolean;
  skipped: number;
};
export type PhysModel = { path: string; dynamic: number; origin: string; not_main?: boolean; error?: string };
export type PhysNode = {
  name: string;
  pinned: boolean;
  turns: boolean;
  parent: number;
  pos: [number, number, number];
  rot: [number, number, number, number];
  inv_mass: number;
  gravity: number;
  damping: number;
  anim_force: number;
  anim_vertex: number;
  radius: number;
  friction: number;
  mask: number;
};
export type PhysSettings = {
  groups: Record<string, GroupSetting>;
  colliders: Record<string, number>;
  added: AddChain[];
  added_body: string[];
  loose: number;
  joints?: Record<string, JointSetting>;
  model?: Record<string, number>;
};
export type PhysSettingsArg = {
  groups?: Record<string, GroupSettingArg>;
  colliders?: Record<string, number>;
  added?: AddChainArg[];
  added_body?: string[];
  loose?: number;
  joints?: Record<string, JointSettingArg>;
  model?: Record<string, number>;
};
export type Picture = { role: string; path: string; ability: string | null };
export type Piece = {
  id: string;
  name: string;
  at: number;
  picture: string | null;
  files: string[];
  fault: string | null;
};
export type Place = { field: string; class: string };
export type PlaceView = { part: [string, number] | null; path: string; stored: boolean; is_start: boolean };
export type Placed = { point: number; at: [number, number, number] };
export type Places = { at: [number, number, number][]; point: number; again: boolean };
export type PlacesView = {
  fixed: Places | null;
  point: number;
  others: number[];
  movers: number[];
  fast: number[];
  is_counted: boolean;
  is_from_file: boolean;
  is_look: boolean;
  at_once: number;
};
export type PlainTexture = { file: string; name: string; what: string; look: string; layer?: string };
export type Plays = "alike" | "fully" | "partly" | "nothing";
export type PointFix = { point: number } & Fix;
export type PointUse = {
  point: number;
  is_place: boolean;
  is_value: boolean;
  classes: string[];
  start: [number, number, number];
  from: Origin;
  filed: [number, number, number] | null;
  code: Code | null;
  hint: [number, number, number] | null;
  attach: string | null;
  follows: boolean;
};
export type PointView = { point: number; code: string | null; places: PlaceView[] };
export type Preview = {
  ability: string;
  field: string;
  class: string;
  changed: boolean;
  quick?: Quick;
  refused?: string;
};
export type Probe = {
  ends: number | null;
  most_alive: number;
  most_drawn: number;
  reach: number;
  fits: number;
  distance: number;
  lit: boolean;
  broken: boolean;
  best: number;
};
export type ProblemView = { said: string; detail: string; part: [string, number] | null; is_error: boolean };
export type Quick = "on" | "off" | "not_instant" | "not_confirm";
export type Rate = { n: number; minutes: number; of: Making; left: number };
export type Recolor =
  | { mode: "shift"; t: Shift }
  | { mode: "pick"; color: [number, number, number]; keepBrightness: boolean }
  | { mode: "palette"; colors: [number, number, number][]; by: string; lo: number; hi: number; keepBrightness: boolean };
export type Refract = { solid: boolean };
export type Refusal = { said: string; detail: string | null; reopen: boolean };
export type Relief = { texture: number; strength: number };
export type Renderer = {
  index: number;
  system: number;
  turn: number;
  blend: Blend;
  orientation: number;
  sorted: boolean;
  pull: number;
  gamma_colors: boolean;
  lit: boolean;
  glow: boolean;
  cut: Cut | null;
  draws: Draws;
  depth_test: boolean;
  behind: boolean;
  surface: number | null;
  sides: number | null;
  strip: Strip | null;
  animation_rate: number;
  animate_in_fps: boolean;
  blend_frames: boolean;
  crops: boolean;
  fade_dot: [number, number];
  textures: TextureUse[];
  relief: Relief | null;
  motion: Motion | null;
  refract: Refract | null;
  as_stored: boolean;
  outline: Outline | null;
  soft_edges: SoftEdges | null;
};
export type ReplaceInfo = { duration: number; rate: number; channels: number; reencoded?: boolean };
export type Replayed = { effect: Edited; lost: Lost[] };
export type Restored = { kept: string | null; left?: string; moved?: boolean; ours?: boolean };
export type Row = {
  path: string;
  classes: number[];
  children: number[];
  plays: Plays;
  look: Look;
  uses: number[];
  alike: number;
  named: boolean;
  homes: number[];
  unnamed: boolean;
};
export type Runs = "always" | "before" | "after";
export type SavedNow = { set_aside?: string } & EditState;
export type Scale = "bytes" | "unit";
export type SearchResult = {
  total_files: number;
  matches: number;
  exts: Record<string, number>;
  rows: EntryInfo[];
  layers: LayerInfo;
};
export type SessionSummary = {
  stats: ModelStats;
  clips: ClipInfo[];
  materials: MaterialInfo[];
  constraints: BoneConstraint[];
  opening: Opening | null;
};
export type Setting = { field: string; value: Shown; unit?: Unit };
export type Shape = {
  file: string;
  points: number;
  holds: string[];
  size: [number, number, number];
  dots: [number, number][];
};
export type SheetSequence = {
  total_time: number;
  clamp: boolean;
  starts: number[];
  frames: [number, number, number, number][];
};
export type Shift = { hue: number; sat: number; val: number };
export type Shown =
  | { kind: "flag"; on: boolean }
  | { kind: "number"; value: number }
  | { kind: "text"; text: string }
  | { kind: "vector"; value: number[] }
  | { kind: "color"; color: [number, number, number, number] }
  | { kind: "random"; min: number[]; max: number[] }
  | { kind: "input"; from: string; map: string | null; curve: [number, number, number, number][] | null; cut?: [number, number] }
  | { kind: "gradient"; from: string | null; stops: [number, [number, number, number, number]][] }
  | { kind: "point"; point: number; what: string }
  | { kind: "file"; name: string }
  | { kind: "group"; fields: Setting[] }
  | { kind: "list"; items: Shown[] };
export type SnapshotView = { list: string; index: number; point: number; made_by: string | null; chosen_at: number | null };
export type SoftEdges = { start: number; end: number };
export type SoundEntry = { path: string; name: string; dir: boolean; size: number };
export type SoundLibrary = { root: string; entries: SoundEntry[] };
export type Source =
  | { from: "unset" }
  | { from: "literal"; value: number }
  | { from: "random"; min: number; max: number; mode: Choice; seed: number; sign_flip: boolean }
  | { from: "random_biased"; min: number; max: number; mode: Choice; seed: number; sign_flip: boolean; bias: Bias }
  | { from: "effect_age" }
  | { from: "endcap_age" }
  | { from: "point"; point: number; component: number }
  | { from: "point_change_age"; point: number }
  | { from: "point_speed"; point: number }
  | { from: "point_distance"; point: number }
  | { from: "noise" } & Noise
  | { from: "particle_age" }
  | { from: "particle_life" }
  | { from: "attribute"; attribute: number }
  | { from: "attribute_at_birth"; attribute: number }
  | { from: "vector_attribute"; attribute: number; component: number }
  | { from: "particle_speed" }
  | { from: "particle_number"; reverse: boolean }
  | { from: "particle_number_share" }
  | { from: "rope_place"; reverse: boolean }
  | { from: "rope_share" }
  | { from: "other"; choice: Choice };
export type SpreadInfo = { clips: number; files: number; max_uses: number; reencoded?: number };
export type StandIn = { points: StandInPoint[]; lasts: Lasts; end: End | null; end_fault?: Refusal };
export type StandInPoint = { point: number; is_value: boolean; given: GivenAs };
export type Step = number | string;
export type Strip = { limited: boolean; clamp_v: boolean; along: boolean; steps: [number, number]; step_scale: number };
export type Surface = {
  name: string;
  textures: [number | null, number | null, number | null, number | null, number | null, number | null, number | null, number | null];
  second_uv: [boolean, boolean, boolean, boolean, boolean, boolean, boolean, boolean];
  mean: [number, number, number];
  alpha: Alpha;
  additive: boolean;
  both_sides: boolean;
  keeps_depth: boolean;
  depth_first: boolean;
  lit: boolean;
  glows: boolean;
  two_alphas: number | null;
  masks_tint: boolean;
  masks_particle: boolean;
  particle_first: boolean;
  painted: boolean;
  levels: boolean;
  details: number | null;
  outline: ModelOutline | null;
  jitter: Jitter | null;
  left_out: string[];
};
export type Table = { state: TableState; why: string | null };
export type TableState = "verified" | "new_build" | "missing";
export type Takes =
  | "bool"
  | "int"
  | "attribute"
  | "float"
  | "vector"
  | "color"
  | "text"
  | "file"
  | "choice"
  | "float_input"
  | "vec_input"
  | "transform"
  | "model"
  | "curve"
  | "gradient"
  | "list"
  | "object"
  | "unknown";
export type TestResult = {
  path: string;
  files: number;
  edited: number;
  bytes: number;
  left_out?: number;
  unplayed?: number;
  other_data?: boolean;
  backup: string | null;
  late?: string;
  left?: string;
  put_back?: string[];
  dropped?: string[];
  unrecorded?: string;
  launched: boolean;
  running?: boolean;
};
export type TexAlpha = {
  texture: string;
  outline: string | null;
  width: number;
  height: number;
  png_width: number;
  png_height: number;
  transparent: number;
  written: string[];
};
export type TexCards = {
  picture: boolean;
  picture_files: string[];
  alpha: boolean;
  transparent: number;
  alpha_files: string[];
  outline: boolean;
};
export type TexEditInfo = { path: string; transparent: number };
export type TexImage = {
  texture: string;
  also: string[];
  skipped?: string[];
  width: number;
  height: number;
  png_width: number;
  png_height: number;
  png_alpha: boolean;
  transparent: number;
  fitted?: boolean;
  material?: string;
  written?: string[];
};
export type Texture = {
  name: string;
  error: string | null;
  width: number;
  height: number;
  sequences: number;
  frames: number;
};
export type TexturePreview = {
  width: number;
  height: number;
  source_width: number;
  source_height: number;
  data_url: string;
  sheet: SheetSequence[] | null;
};
export type TextureRef = { slot: string; path: string; file: string; found: boolean };
export type TextureUse = {
  texture: number | null;
  kind: number;
  channels: number;
  blend_mode: number;
  scatter: boolean;
  clamp: boolean;
  by: [number, number, number, number, number, number, number];
  seeds: [number, number, number, number, number, number, number, number, number, number];
};
export type TimeLeft = { minutes: number; more: boolean };
export type ToLook = { path: string; homes: string[] };
export type Toggled = { id: string; moved: string };
export type Torn = { text: string; ready: boolean };
export type Touched = { lines: number; clips: number; speakers: string[]; also: AlsoTouched[] };
export type Tree = { uses: Use[]; uses_fault: string | null } & Node;
export type TreeGroup = { id: string; count: number; subs: TreeSub[] };
export type TreeSub = { id: string; count: number; topics: Facet[] };
export type Unit =
  | "life"
  | "period"
  | "seconds"
  | "inches"
  | "speed"
  | "pull"
  | "radii"
  | "degrees"
  | "degrees_per_second"
  | "radians"
  | "radians_per_second"
  | "per_second"
  | "times"
  | "spin";
export type Unplayed = { paths: string[]; said: string };
export type UnreadGraph = { path: string; why: string };
export type Use = {
  by: string;
  field: string;
  kind: Kind;
  ends: Ends;
  configuration: string | null;
  sets: DrivingSet[];
  whole: boolean;
  like: string | null;
};
export type UseArg = {
  by: string;
  field: string;
  kind: Kind;
  ends: Ends;
  configuration?: string | null;
  sets: DrivingSetArg[];
  whole?: boolean;
  like?: string | null;
};
export type ValueState = "stored" | "default" | "unknown" | "unreadable";
export type VecIn =
  | { from: "unset" }
  | { from: "literal"; value: [number, number, number] }
  | { from: "color"; color: number[] }
  | { from: "attribute"; attribute: number; scale: [number, number, number] }
  | { from: "attribute_at_birth"; attribute: number; scale: [number, number, number] }
  | { from: "velocity"; scale: [number, number, number] }
  | { from: "point"; point: number; scale: [number, number, number] }
  | { from: "point_position"; point: number; position: [number, number, number] }
  | { from: "point_direction"; point: number; direction: [number, number, number] }
  | { from: "point_delta"; point: number; to: number }
  | { from: "components"; parts: [FloatIn, FloatIn, FloatIn] }
  | { from: "between"; input: FloatIn; range: [number, number]; output: [[number, number, number], [number, number, number]]; clamped: boolean }
  | { from: "gradient"; input: FloatIn; range: [number, number]; stops: FieldStop[] }
  | { from: "random"; min: [number, number, number]; max: [number, number, number] }
  | { from: "random_offset"; min: [number, number, number]; max: [number, number, number]; attribute: number; scale: [number, number, number] }
  | { from: "other"; choice: Choice };
export type VecInArg =
  | { from: "unset" }
  | { from: "literal"; value: [number, number, number] }
  | { from: "color"; color: number[] }
  | { from: "attribute"; attribute: number; scale: [number, number, number] }
  | { from: "attribute_at_birth"; attribute: number; scale: [number, number, number] }
  | { from: "velocity"; scale: [number, number, number] }
  | { from: "point"; point: number; scale: [number, number, number] }
  | { from: "point_position"; point: number; position: [number, number, number] }
  | { from: "point_direction"; point: number; direction: [number, number, number] }
  | { from: "point_delta"; point: number; to: number }
  | { from: "components"; parts: [FloatInArg, FloatInArg, FloatInArg] }
  | { from: "between"; input: FloatInArg; range: [number, number]; output: [[number, number, number], [number, number, number]]; clamped: boolean }
  | { from: "gradient"; input: FloatInArg; range: [number, number]; stops: FieldStop[] }
  | { from: "random"; min: [number, number, number]; max: [number, number, number] }
  | { from: "random_offset"; min: [number, number, number]; max: [number, number, number]; attribute: number; scale: [number, number, number] }
  | { from: "other"; choice: Choice };
export type VfxApplied = {
  path: string;
  changed: number;
  skipped: number;
  error: string | null;
  hidden: boolean;
  look: boolean;
  own?: number;
};
export type VfxFile = {
  path: string;
  size: number;
  origin: string;
  hero: string | null;
  colors: number | null;
  error: string | null;
  only_edit?: boolean;
};
export type VfxList = {
  heroes: string[];
  detected: string[];
  all_heroes: string[];
  files: VfxFile[];
  whole_game?: boolean;
};
export type VoiceFilter = {
  hero?: string | null;
  category?: string | null;
  perspective?: string | null;
  group?: string | null;
  sub?: string | null;
  topic?: string | null;
  edited?: string | null;
  origin?: string | null;
  text?: string;
  spellings?: Record<string, string[]>;
  min_duration?: number | null;
  max_duration?: number | null;
  only_with_clips?: boolean;
};
export type VoiceInfo = {
  facets: Facets;
  all_heroes: Facet[];
  others: Facet[];
  scope: string[] | null;
  detected: string[];
};
export type VoiceLine = {
  event: string;
  hero: string | null;
  label: string;
  perspective: string;
  category: string;
  group: string;
  sub: string;
  topic: string;
  clips: string[];
  duration: number | null;
  source: string;
  origin: string;
};
export type VoicePage = { matches: number; rows: VoiceLine[]; touched?: Touched };
export type VpkOut = { path: string; files: number; bytes: number };
export type VpkOverview = {
  files: number;
  bytes: number;
  kinds: KindStat[];
  biggest: [string, number][];
  folders: [string, number, number][];
};
export type Wave = {
  often: [number, number, number];
  speed: number;
  far: [[number, number, number], [number, number, number], [number, number, number]];
};
export type Way = "fade" | "clear" | "cut";

export interface Commands {
  ability_effect_own: { args: { ability: string; field: string }; reply: Made };
  ability_effect_set: { args: { ability: string; field: string; effect?: string | null }; reply: AbilityDataSet };
  ability_previews: { args: { effect: string }; reply: Preview[] };
  anim_clips: { args: { skeleton: string; model?: string | null }; reply: AnimClip[] };
  anim_graph: { args: { path: string }; reply: AnimGraphView };
  anim_graphs: { args: { variation: string }; reply: AnimGraphRow[] };
  anim_heroes: { args: { repair?: string[] | null }; reply: AnimHero[] };
  anim_loop: { args: { graph: string; slot: number; on?: boolean | null }; reply: null };
  anim_revert: { args: { graph?: string | null }; reply: string[] };
  anim_soften: { args: { skeleton: string; clip: string; on: boolean; embedded?: string | null }; reply: number | null };
  anim_swap: { args: { graph: string; original: string; new?: string | null; embedded?: string | null; skeleton?: string | null }; reply: number };
  aside_bring_back: { args: { name: string }; reply: EditState };
  backup_restore: { args: { pak: string; backup: string }; reply: Restored };
  backups_free: { args: Record<string, never>; reply: Freed };
  cache_delete: { args: Record<string, never>; reply: CacheInfo };
  cache_folder: { args: { folder?: string | null }; reply: CacheInfo };
  cache_info: { args: Record<string, never>; reply: CacheInfo };
  cache_model_next: { args: Record<string, never>; reply: ArrayBuffer };
  cache_model_put: { args: { path: string; picture: string }; reply: null };
  cache_start: { args: { mode?: CacheMode | null; launch?: boolean | null }; reply: CacheInfo };
  cache_stop: { args: Record<string, never>; reply: CacheInfo };
  cancel_job: { args: { id: number }; reply: boolean };
  dir_samples: { args: { dir: string; game?: boolean | null }; reply: Record<string, string[]> };
  edit_state: { args: Record<string, never>; reply: EditState };
  edited_paths: { args: Record<string, never>; reply: string[] };
  edits_load: { args: Record<string, never>; reply: Loaded };
  edits_save: { args: { replace?: boolean | null }; reply: SavedNow };
  edits_start_here: { args: Record<string, never>; reply: EditState };
  effect_abilities: { args: Record<string, never>; reply: Ability[] };
  effect_change: { args: { session: number; change: ChangeArg }; reply: Changed };
  effect_close: { args: { session: number }; reply: null };
  effect_delete: { args: { path: string; drop?: boolean | null }; reply: null };
  effect_edit_apply: { args: { path: string; label: string; ops: OpArg[]; drop?: boolean | null }; reply: Applied };
  effect_edit_borrow: { args: { path: string; from: string; above?: string | null; points?: PointFix[] | null; atEnd?: boolean | null; end?: End | null; piece?: string | null }; reply: Made };
  effect_edit_borrow_plan: { args: { path: string; from: string; root?: string | null; above?: string | null; ways?: string[][] | null; piece?: string | null }; reply: Before };
  effect_edit_duplicate: { args: { path: string; target: On }; reply: Made };
  effect_edit_fields: { args: { path: string; at: At }; reply: FieldView[] };
  effect_edit_first_ops: { args: { path: string }; reply: Op[] };
  effect_edit_new_parts: { args: { path: string; list: string }; reply: NewPart[] };
  effect_edit_open: { args: { path: string }; reply: Edited };
  effect_edit_own: { args: { root: string; place: number[] }; reply: Made };
  effect_edit_part: { args: { path: string; target: On }; reply: string };
  effect_edit_part_fields: { args: { path: string; list: string; part: string }; reply: FieldView[] };
  effect_edit_place_ops: { args: { path: string; places?: Places | null }; reply: Op[] };
  effect_edit_plain_textures: { args: Record<string, never>; reply: PlainTexture[] };
  effect_edit_replay: { args: { path: string; drop?: boolean | null }; reply: Replayed };
  effect_edit_revert: { args: { path: string; drop?: boolean | null }; reply: null };
  effect_edit_shapes: { args: Record<string, never>; reply: Shape[] };
  effect_edited_files: { args: Record<string, never>; reply: Record<string, number> };
  effect_frames: { args: { session: number; from: number; count: number; camera?: Camera | null }; reply: ArrayBuffer };
  effect_hero: { args: { session: number }; reply: ArrayBuffer };
  effect_index: { args: Record<string, never>; reply: Index };
  effect_list: { args: Record<string, never>; reply: EffectList };
  effect_look_at: { args: { all: ToLook[] }; reply: (JointInfo | null)[] };
  effect_model: { args: { session: number; model: number }; reply: ArrayBuffer };
  effect_new: { args: { name: string }; reply: Made };
  effect_open: { args: { path: string; inexact: boolean; by?: UseArg | null; hero?: string | null }; reply: Opened<EffectInfo> };
  effect_open_still: { args: { path: string }; reply: Opened<EffectInfo> };
  effect_open_together: { args: { path: string; inexact: boolean; by?: UseArg | null; hero?: string | null; part: number[] }; reply: Opened<JointInfo> };
  effect_put: { args: { from: string; to: string; end?: End | null; drop?: boolean | null }; reply: Made };
  effect_put_alone: { args: { from: string; ability: string; fields: string[]; end?: End | null }; reply: Made };
  effect_put_check: { args: { from: string; to: string; sets: number[] }; reply: StandIn };
  effect_recolor_open: { args: { path: string; part: number[]; by?: UseArg | null; colors: Colors; paths: string[] }; reply: Opened<JointInfo> };
  effect_recolor_tree: { args: { path: string }; reply: Tree };
  effect_slots: { args: { ability: string }; reply: EffectBuildSlot[] };
  effect_stop: { args: { session: number; at?: number | null; how: Ending }; reply: number };
  effect_texture: { args: { session: number; index: number; most?: number | null }; reply: ArrayBuffer };
  effect_tree: { args: { path: string }; reply: Tree };
  export_dmm: { args: { output: string; pakName?: string | null; omitBundledMedia?: boolean | null; leaveUnplayed?: boolean | null }; reply: DmmExport };
  extract_entries: { args: { paths: string[]; outDir: string }; reply: number };
  extract_folder: { args: { dir: string; outDir: string; game?: boolean | null }; reply: number };
  extract_vpk: { args: { paths: string[]; folders: string[]; game?: boolean | null; output: string }; reply: VpkOut };
  extractor_export: { args: { paths: string[]; outDir: string; glb: boolean; raw: boolean }; reply: ExtractResult[] };
  extractor_glb: { args: { path: string }; reply: ArrayBuffer };
  extractor_image: { args: { path: string; max?: number | null }; reply: string };
  extractor_models: { args: Record<string, never>; reply: ModelEntry[] };
  extractor_open: { args: { path?: string | null }; reply: ExtractorInfo };
  extractor_preview: { args: { path: string }; reply: SessionSummary };
  extractor_vpk: { args: { paths: string[]; output: string }; reply: VpkOut };
  game_addons: { args: Record<string, never>; reply: AddonsInfo };
  hero_name_set: { args: { code: string; name?: string | null }; reply: null };
  hero_names: { args: Record<string, never>; reply: HeroNames };
  hero_title_set: { args: { code: string; svg: string }; reply: null };
  image_list: { args: { prefix: string }; reply: ImageEntry[] };
  image_png: { args: { path: string; original: boolean; max?: number | null }; reply: string };
  image_save: { args: { path: string; out: string }; reply: null };
  images_save: { args: { paths: string[]; dir: string }; reply: number };
  library_add: { args: { dir: string; files: string[] }; reply: AddReport };
  library_export: { args: { dir: string; id: string; output: string }; reply: number };
  library_extract: { args: { dir: string; id: string; outDir: string; name: string }; reply: FilesOut };
  library_looks: { args: { dir: string; ids: string[]; known: string[] }; reply: ModLooks[] };
  library_put_together: { args: { dir: string; id: string }; reply: string };
  library_remove: { args: { dir: string; id: string }; reply: null };
  library_reveal: { args: { dir: string; id: string }; reply: null };
  library_scan: { args: { gameVpk?: string | null }; reply: LibraryInfo };
  library_toggle: { args: { dir: string; id: string; enable: boolean }; reply: Toggled };
  library_vpk: { args: { dir: string; id: string; output: string }; reply: VpkOut };
  list_dir: { args: { dir: string; game?: boolean | null }; reply: DirResult };
  model_clip_glb: { args: { index: number }; reply: ArrayBuffer };
  model_edits: { args: Record<string, never>; reply: ModelEditInfo[] };
  model_glb: { args: Record<string, never>; reply: ArrayBuffer };
  model_open: { args: { path: string }; reply: SessionSummary };
  model_opening_glb: { args: { path: string; game: boolean }; reply: ArrayBuffer };
  model_prepare: { args: { path: string }; reply: null };
  model_preview: { args: { path: string }; reply: SessionSummary };
  model_preview_glb: { args: { path: string }; reply: ArrayBuffer };
  model_replace: { args: { target: string; source: string; model?: string | null }; reply: ModelReplaced };
  model_revert: { args: { targets?: string[] | null }; reply: Dropped[] };
  model_sources: { args: { source: string }; reply: string[] };
  model_thumb_glb: { args: { path: string }; reply: ArrayBuffer };
  model_thumb_kept: { args: { path: string }; reply: string | null };
  open_kofi: { args: Record<string, never>; reply: null };
  open_link: { args: { which: string }; reply: null };
  open_viewer_window: { args: { path: string; clip?: string | null }; reply: null };
  open_vpk: { args: { path: string; gamePath?: string | null; discard?: boolean | null }; reply: SearchResult };
  pack_unplayed: { args: { onlyEdits: boolean }; reply: Unplayed | null };
  pack_vpk: { args: { output: string; onlyEdits: boolean; omitBundledMedia?: boolean | null; leaveUnplayed?: boolean | null }; reply: PackResult };
  page_pending: { args: { on: boolean }; reply: null };
  phys_apply: { args: { path: string; settings: PhysSettingsArg }; reply: PhysApplied };
  phys_bones: { args: { path: string }; reply: AddInfo };
  phys_clip_glb: { args: { path: string; index: number }; reply: ArrayBuffer };
  phys_clips: { args: { path: string }; reply: SessionSummary };
  phys_edits: { args: Record<string, never>; reply: string[] };
  phys_models: { args: { game: boolean }; reply: PhysModel[] };
  phys_preview: { args: { path: string; settings: PhysSettingsArg }; reply: PhysInfo };
  phys_read: { args: { path: string }; reply: PhysInfo };
  phys_revert: { args: { path: string }; reply: null };
  picture_url: { args: { path: string; max: number; opaque?: boolean | null }; reply: string };
  piece_delete: { args: { id: string }; reply: null };
  piece_list: { args: Record<string, never>; reply: Piece[] };
  piece_save: { args: { path: string; name: string; picture?: string | null }; reply: Made };
  preview_place: { args: Record<string, never>; reply: ArrayBuffer };
  preview_texture: { args: { path: string; maxDim?: number | null; opaque?: boolean | null }; reply: TexturePreview };
  quit: { args: Record<string, never>; reply: null };
  redo: { args: Record<string, never>; reply: string | null };
  search_vpk: { args: { query: string; also?: string[] | null; exts?: string[] | null; game?: boolean | null }; reply: SearchResult };
  select_heroes: { args: Record<string, never>; reply: Hero[] };
  select_text: { args: { code: string }; reply: HeroText };
  set_game_vpk: { args: { path?: string | null }; reply: SearchResult };
  sounds_add: { args: RawBody; reply: string };
  sounds_delete: { args: { path: string }; reply: null };
  sounds_import: { args: { dir: string; paths: string[] }; reply: Imported };
  sounds_list: { args: Record<string, never>; reply: SoundLibrary };
  sounds_mkdir: { args: { path: string }; reply: null };
  sounds_move: { args: { path: string; toDir: string }; reply: null };
  sounds_read: { args: { path: string }; reply: ArrayBuffer };
  sounds_rename: { args: { path: string; name: string }; reply: null };
  start_game: { args: Record<string, never>; reply: boolean };
  svg_read: { args: { path: string }; reply: string };
  test_in_game: { args: { name: string; launch: boolean; omitBundledMedia?: boolean | null; leaveUnplayed?: boolean | null }; reply: TestResult };
  texture_alpha: { args: { path: string; pngPath: string; outline?: boolean | null }; reply: TexAlpha };
  texture_cards: { args: { path: string }; reply: TexCards };
  texture_edits: { args: Record<string, never>; reply: TexEditInfo[] };
  texture_image: { args: { path: string; pngPath: string; keepShape?: boolean | null; frame?: Frame | null }; reply: TexImage };
  texture_revert: { args: { paths?: string[] | null; material?: string | null }; reply: null };
  title_draw: { args: { text: string; font: string; index: number; color: string; spacing: number }; reply: string };
  title_fonts: { args: Record<string, never>; reply: Font[] };
  undo: { args: Record<string, never>; reply: string | null };
  undo_checkpoint: { args: { label: string }; reply: null };
  undo_discard: { args: Record<string, never>; reply: null };
  vfx_apply: { args: { paths: string[]; recolor: Recolor }; reply: VfxApplied[] };
  vfx_edits: { args: Record<string, never>; reply: VfxApplied[] };
  vfx_heat: { args: { paths: string[]; stops: HeatStop[] }; reply: VfxApplied[] };
  vfx_hide: { args: { paths: string[] }; reply: VfxApplied[] };
  vfx_list: { args: { includeGame: boolean; heroes?: string[] | null }; reply: VfxList };
  vfx_raw: { args: { path: string }; reply: string };
  vfx_revert: { args: { paths?: string[] | null }; reply: null };
  vfx_scan: { args: { path: string }; reply: DlVfxSlot[] };
  viewer_take_clip: { args: Record<string, never>; reply: string | null };
  viewer_target: { args: Record<string, never>; reply: string | null };
  voice_audio: { args: { clip: string }; reply: ArrayBuffer };
  voice_edits: { args: Record<string, never>; reply: EditInfo[] };
  voice_mute_clips: { args: { clips: string[]; mute: boolean }; reply: number };
  voice_mute_matching: { args: { filter: VoiceFilter; mute: boolean }; reply: number };
  voice_open: { args: Record<string, never>; reply: VoiceInfo };
  voice_replace: { args: { clips: string[]; audioPath: string }; reply: ReplaceInfo };
  voice_replace_spread: { args: { clips?: string[] | null; filter?: VoiceFilter | null; audioPaths: string[] }; reply: SpreadInfo };
  voice_revert: { args: { clip: string }; reply: null };
  voice_revert_matching: { args: { filter: VoiceFilter }; reply: number };
  voice_save_clip: { args: { clip: string; outPath: string }; reply: null };
  voice_search: { args: { filter: VoiceFilter; offset: number; limit: number; line?: LineTakes | null }; reply: VoicePage };
  voice_set_scope: { args: { heroes: string[] }; reply: VoiceInfo };
  voice_stage_file: { args: RawBody; reply: string };
  voice_tree: { args: { filter: VoiceFilter }; reply: TreeGroup[] };
  vpk_overview: { args: Record<string, never>; reply: VpkOverview };
}
