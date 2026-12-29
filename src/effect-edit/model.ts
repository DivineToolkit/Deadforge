// What the effect editor and the backend tell each other (`crates/dl-effect-edit`).

/** A choice by its name, or by its number when no name has it. */
export type Choice = string | number;
export type Vec3 = [number, number, number];
export type Pair = [number, number];
/** Red, green, blue and, when stored, alpha: 0 to 255. */
export type Color = number[];
export type Stop = { position: number; color: Color };
export type CurveKey = { x: number; y: number; slope_in: number; slope_out: number };
/** `tangents`: the incoming and the outgoing one of each key. */
export type Curve = { keys: CurveKey[]; tangents: [string, string][]; min: Pair; max: Pair };
export type Bias = { shape: Choice; parameter: number };

type Random = { min: number; max: number; mode: Choice; seed: number; sign_flip: boolean };
export type Noise = {
  position_attribute: number;
  point: number;
  output: Pair;
  scale: number;
  offset_rate: Vec3;
  offset: number;
  octaves: number;
  turbulence: Choice;
  turbulence_scale: number;
  turbulence_mix: number;
  shape: Choice;
  modifier: Choice;
};

/** Where a number comes from. */
export type Source =
  | { from: "unset" | "effect_age" | "endcap_age" | "particle_age" | "particle_life" | "particle_speed" | "particle_number_share" | "rope_share" }
  | { from: "literal"; value: number }
  | ({ from: "random" } & Random)
  | ({ from: "random_biased"; bias: Bias } & Random)
  | { from: "point"; point: number; component: number }
  | { from: "point_change_age" | "point_speed" | "point_distance"; point: number }
  | ({ from: "noise" } & Noise)
  | { from: "attribute" | "attribute_at_birth"; attribute: number }
  | { from: "vector_attribute"; attribute: number; component: number }
  | { from: "particle_number" | "rope_place"; reverse: boolean }
  | { from: "other"; choice: Choice };

/** What is done with the number then. */
export type Mapping =
  | { map: "direct" }
  | { map: "times"; factor: number }
  | { map: "remap"; input: Pair; output: Pair; mode: Choice }
  | { map: "remap_biased"; input: Pair; output: Pair; mode: Choice; bias: Bias }
  | { map: "curve"; curve: Curve; mode: Choice }
  | { map: "notched"; range: Pair; outside: number; inside: number }
  | { map: "round"; how: Choice }
  | { map: "mod"; divisor: number }
  | { map: "other"; choice: Choice };

export type FloatInput = { source: Source; map: Mapping };

export type VecInput =
  | { from: "unset" }
  | { from: "literal"; value: Vec3 }
  | { from: "color"; color: Color }
  | { from: "attribute" | "attribute_at_birth"; attribute: number; scale: Vec3 }
  | { from: "velocity"; scale: Vec3 }
  | { from: "point"; point: number; scale: Vec3 }
  | { from: "point_position"; point: number; position: Vec3 }
  | { from: "point_direction"; point: number; direction: Vec3 }
  | { from: "point_delta"; point: number; to: number }
  | { from: "components"; parts: [FloatInput, FloatInput, FloatInput] }
  | { from: "between"; input: FloatInput; range: Pair; output: [Vec3, Vec3]; clamped: boolean }
  | { from: "gradient"; input: FloatInput; range: Pair; stops: Stop[] }
  | { from: "random"; min: Vec3; max: Vec3 }
  | { from: "random_offset"; min: Vec3; max: Vec3; attribute: number; scale: Vec3 }
  | { from: "other"; choice: Choice };

/** What a setting holds. */
export type Value =
  | { kind: "bool"; on: boolean }
  | { kind: "int"; value: number }
  | { kind: "float"; value: number }
  | { kind: "choice"; choice: Choice }
  | { kind: "vector"; value: Vec3 }
  | { kind: "color"; color: Color }
  | { kind: "text"; text: string }
  /** Another file of the game, by the name effects use; empty for none. */
  | { kind: "file"; name: string }
  | ({ kind: "float_input" } & FloatInput)
  | { kind: "vec_input"; input: VecInput }
  | { kind: "transform"; type: Choice; point: number; use_orientation: boolean; range_max: number; growth_time: number; name: string }
  | { kind: "model"; type: Choice; point: number }
  | ({ kind: "curve" } & Curve)
  | { kind: "gradient"; stops: Stop[] }
  | { kind: "list"; items: Value[] }
  | { kind: "object"; class: string; fields: Record<string, Value> }
  | { kind: "null" };

/** What a change is made to. The class or name says which one is meant: with another there now, the change is refused. */
export type On = { on: "system" } | { on: "part"; list: string; index: number; class: string } | { on: "child"; index: number; name: string };
/** `path`: fields by name and items of lists by number, down to the setting. */
export type At = On & { path: (string | number)[] };

/** A part, child or list item as stored. Only the backend makes it. */
export type PartData = string;

/** Positions are those when the change is made: after the ones before it in the same step. */
export type Op =
  | { op: "set"; at: At; value: Value }
  /** Takes the stored value out, so the game uses its own default. */
  | { op: "reset"; at: At }
  | { op: "turn"; target: On; enabled: boolean }
  | { op: "insert"; list: string; index: number; part: PartData }
  | { op: "insert_child"; index: number; child: PartData }
  | { op: "add_child"; index: number; name: string }
  | { op: "duplicate" | "remove"; target: On }
  | { op: "move"; target: On; to: number }
  | { op: "add_item"; at: At; index: number; item: PartData | null }
  | { op: "remove_item"; at: At; index: number }
  | { op: "move_item"; at: At; index: number; to: number }
  | { op: "renumber"; points: Pair[] }
  /** Another effect in the place of the whole file. */
  | { op: "replace"; name: string; file: string };

/** `was`, for a changed value: what was stored before. */
export type Change = Op & { was?: { state: "unset" } | { state: "unreadable" } | { state: "stored"; value: Value }; /** The class of a part that was put in. */ part_class?: string };
/** A part of a class that sets nothing yet, or a common one: that has values, and its name says what it does. */
export type NewPart = { class: string; name: string; is_common: boolean; part: PartData };
/** The stored points of a snapshot. `size`: how far they lie apart; `dots`: some of them, right and down from 0 to 1. */
export type Shape = { file: string; points: number; holds: string[]; size: Vec3; dots: Pair[] };
/** A change that does not fit the new version of the file. */
export type Lost = { change: Change; why: Refusal };

export type Part = { index: number; class: string; name: string; enabled: boolean; /** The particle value it sets. */ writes: number | null; /** The first picture it draws. */ texture: string | null };
export type PartList = { list: string; name: string; parts: Part[] };
export type Child = { index: number; name: string; enabled: boolean; delay: number; end_cap: boolean };
/** `part`: its list and position, null for the emitter itself. `is_start`: it only gives the point a start value. */
export type PointPlace = { part: [string, number] | null; path: string; stored: boolean; is_start: boolean };
/** `code`: what the game's code sets it to as a rule, whatever the file says. */
export type Point = { point: number; code: string | null; places: PointPlace[] };

export type Doc = {
  path: string;
  changes: Change[];
  behavior_version: number;
  /** All seven, empty ones too. */
  lists: PartList[];
  children: Child[];
  points: Point[];
  places: { fixed: Places | null; /** The control point new particles start at. */ point: number; /** Parts that place them too, by position: fixed places turn them off. */ others: number[]; /** Operators that move the particles off their places later. */ movers: number[]; /** Parts that also give speed: of `others`, and of those that are off for the places. */ fast: number[]; /** Another number of places changes how many particles come. */ is_counted: boolean; /** They came with the file: what was there before is not known. */ is_from_file: boolean; /** It makes the look of a status effect, where places may do nothing. */ is_look: boolean; /** Particles there before the others: they get the first places too. */ at_once: number };
  /** The file it began with is not the one the mod or the game has now. */
  other_start: boolean;
  /** Changed by an older version of the app, which kept no list of it. */
  unlisted: boolean;
  /** The recolor page changed its colours; that lies on top of the changes. */
  recolored: boolean;
  /** Hidden on the recolor page: it draws nothing in the game. */
  hidden: boolean;
  problems: Problem[];
  /** The control points it reads and does not surely set, open ones first. */
  needs: Need[];
  snapshots: Snapshot[];
};
/** `at`: forward, left and up from the control point, for one particle after another. `again`: those after the last start over. */
export type Places = { at: Vec3[]; point: number; again: boolean };
/** `look`: a CSS background. `layer`: what a texture layer has to be for it. */
export type PlainTexture = { file: string; name: string; what: string; look: string; layer?: string };
/** `part`: its list and position. `is_error`: the game leaves something out because of it. */
export type Problem = { said: string; detail: string; part: [string, number] | null; is_error: boolean };
/** `is_open`: nothing in the effect sets it. `is_value`: read for numbers, not as a place. `code`: what the game's code sets it to. */
export type Need = { point: number; is_open: boolean; is_value: boolean; is_place: boolean; /** Read for the points of a snapshot. */ is_snapshot: boolean; /** Nothing in the effect ever puts one there. */ no_snapshot: boolean; code: string | null; classes: string[] };

/** A part that reads the snapshot at a control point. `made_by`: the class of the part that makes it; `chosen_at`: where the emitter's own settings put one. */
export type Snapshot = { list: string; index: number; point: number; made_by: string | null; chosen_at: number | null };

/** The kinds of value, and "attribute": a whole number that names a particle attribute. */
export type Takes = Exclude<Value["kind"], "null"> | "attribute" | "unknown";
export type Setting = {
  field: string;
  name: string;
  takes: Takes;
  /** What the items of a list are. */
  items?: Takes;
  /** The kind of file, by its ending. */
  ending?: string;
  /** It is decided for each particle, so the age and values of a particle can decide it. */
  per_particle: boolean;
  /** `unknown`: not stored, and the game's default is not known. `unreadable`: it can only be replaced. */
  state: "stored" | "default" | "unknown" | "unreadable";
  value: Value | null;
  choices?: string[];
};

/** `said` is for the creator. `reopen`: the page shows another state than there is. */
export type Refusal = { said: string; detail: string | null; reopen: boolean; /** What a creator made that would go too. */ drops?: Dropped[] };
/** `look`: recolored or hidden. */
export type Dropped = { path: string; changes: number; look: boolean; /** The effect the command is about, not a copy that goes with it. */ here?: boolean };

export const SYSTEM: On = { on: "system" };
export const onPart = (l: PartList, p: Part): On => ({ on: "part", list: l.list, index: p.index, class: p.class });
export const onChild = (c: Child): On => ({ on: "child", index: c.index, name: c.name });
export const at = (on: On, ...path: At["path"]): At => ({ ...on, path });

/** Every failed call as a refusal. */
export function refusalOf(e: unknown): Refusal {
  if (typeof e === "object" && e !== null && "said" in e) return e as Refusal;
  return { said: e instanceof Error ? e.message : String(e), detail: null, reopen: false };
}
