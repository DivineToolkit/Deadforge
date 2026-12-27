/** A line of the material list: plain words, and the names the game uses for it. */
export type Line = { text: string; raw: string };

/** Names in materials that their shader does not declare. */
const UNKNOWN: Record<string, string[]> = {
  "pbr.vfx": [
    "F_DISABLE_SSAO", "F_SPECULAR", "F_MORPH_SUPPORTED", "F_SPECULAR_CUBE_MAP", "F_ARTIST_CUBE_MAP",
    "F_ADVANCED_FRESNEL_CONTROLS", "F_TINT_MASK", "F_NORMAL_MAP", "F_FRESNEL_GLOW", "F_CLEAR_COAT", "F_HIGHLIGHT_TINT",
    "F_HAS_SPHERICAL_TREE_NORMALS", "F_SELF_ILLUM_COLOR_MAP", "F_TRANSMISSIVE_SUNLIGHT", "F_EDITOR_MATERIAL",
  ],
  "projected_decals.vfx": ["F_COLOR_MAP"],
};

/** What a setting is called, what it does in the game, and what the viewer does instead when it does not show it. */
const SETTINGS: Record<string, [name: string, does: string, instead?: string]> = {
  F_USE_NPR_LIGHTING: ["Character light", "It is lit the way the game lights characters."],
  F_DISABLE_NPR_OUTLINE: ["No outline", "It has no dark outline."],
  F_OVERRIDE_NPR_OUTLINE: ["Own outline width", "It sets how thick its outline is."],
  F_SOLID_COLOR_OUTLINE: ["Colored outline", "Its outline darkens what is behind it, with a color of its own."],
  F_NO_SPECULAR_AT_FULL_ROUGHNESS: ["No shine when rough", "Its fully rough parts do not shine."],
  F_SELF_ILLUM: ["Glow", "Parts of it glow by themselves."],
  F_UNLIT: ["No lighting", "Light does not change it: it always shows its own color."],
  F_TRANSLUCENT: ["See-through", "It can be partly see-through."],
  F_ALPHA_TEST: ["Cut-out", "Holes are cut where its texture is transparent."],
  F_ADDITIVE_BLEND: ["Adds light", "It brightens what is behind it instead of covering it."],
  F_ADVANCED_TRANSLUCENCY: ["Second opacity", "A second texture also decides how see-through it is.", "that second texture is missing"],
  F_GLASS: ["Glass", "It is glass: what is behind it shows through, tinted, and can be bent and blurred."],
  F_CLOAK: ["Cloak", "The game can make it invisible.", "it stays solid"],
  F_USE_STATUS_EFFECTS_PROXY: ["Status effects", "The game can recolor it while a status effect is on the hero.", "it keeps its own look"],
  F_SHEEN: ["Sheen", "It has a soft shine, like cloth.", "the shine is only close to the game's"],
  F_DETAIL: ["Detail texture", "A second, finer texture lies over its color.", "that texture is missing"],
  F_VERTEX_COLOR: ["Painted colors", "Colors painted on the model itself tint it."],
  F_PAINT_VERTEX_COLORS: ["Painted colors", "Colors painted on the model itself tint it."],
  F_ENABLE_TEXTURE_TRANSFORMS: ["Placed textures", "Its textures can be moved, turned, scaled or scrolled."],
  F_SECONDARY_UV: ["Second UV set", "Some of its textures use the model's second set of UVs.", "all of them use the first set"],
  F_RENDER_BACKFACES: ["Two-sided", "Its faces show from both sides."],
  F_RENDER_BACKFACES_ONLY: ["Inside only", "Only the back of its faces shows.", "the front may show too"],
  F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES: ["Light on back sides", "The game lights the back of its faces in a special way.", "they are lit like any other back side"],
  F_DISABLE_DEPTH_WRITE: ["Hides nothing", "It does not hide other see-through things behind it."],
  F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING: ["Nearest surface only", "You see its nearest surface only, not its own far side through it."],
  F_DISABLE_Z_PREPASS: ["Drawing order", "The game draws it at another moment than most materials.", "it is drawn like any other"],
  F_DO_NOT_CAST_SHADOWS: ["No shadow", "It casts no shadow.", "nothing casts a shadow"],
  F_JITTER_VERTICES: ["Shaking", "It shakes or moves in the game.", "it stands still"],
  F_OVERRIDE_BLOOM_AMOUNT: ["Own bloom", "It sets how much light spreads around its bright parts (bloom).", "there is no bloom"],
  F_LAYER_COUNT: ["Layers", "It blends several layers of textures.", "you see the first layer only"],
  F_WORLD_OVERLAY: ["Overlay", "Another texture lies over it.", "that texture is missing"],
  F_UV_OVERLAY: ["Overlay", "Another texture lies over it.", "that texture is missing"],
  F_SNOW_TRAILS: ["Snow trails", "Heroes leave trails in its snow.", "there are none"],
  F_SCREEN_FACING: ["Faces the camera", "It always turns towards the camera.", "it stands still"],
  F_MATERIAL_VARIANT: ["Variant", "It was made as a variant of another material. That changes nothing in how it looks."],
};
for (const n of [1, 2, 3]) SETTINGS[`F_LAYER${n}_BIPLANAR`] = [`Layer ${n} from two sides`, `The textures of layer ${n} are laid on from two sides.`, "they lie by the model's UVs"];

/** Seen only with the switch under the model. */
const SWITCHED = [
  "F_USE_NPR_LIGHTING", "F_OVERRIDE_NPR_OUTLINE", "F_SOLID_COLOR_OUTLINE", "F_NO_SPECULAR_AT_FULL_ROUGHNESS",
  "F_ADVANCED_TRANSLUCENCY", "F_DETAIL", "F_ENABLE_TEXTURE_TRANSFORMS", "F_SECONDARY_UV",
];

/** Followed for this shader, not for others. */
const FOLLOWED: Record<string, string[]> = { "pbr.vfx": ["F_SECONDARY_UV", "F_DETAIL", "F_ADVANCED_TRANSLUCENCY"] };

/** Any of these leaves a material without an outline. */
const NO_OUTLINE = ["F_DISABLE_NPR_OUTLINE", "F_TRANSLUCENT", "F_UNLIT", "F_CLOAK", "F_GLASS"];

/** The values that place a feature's textures and say how much of them shows. */
const PLACED: Record<string, RegExp> = { F_DETAIL: /Detail/, F_ADVANCED_TRANSLUCENCY: /Transluc/ };

/** `ThatName2` as `That name 2`. */
const spaced = (s: string) => {
  const words = s.replace(/_/g, " ").replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/([A-Za-z])(\d)/g, "$1 $2").trim().toLowerCase();
  return words && words[0].toUpperCase() + words.slice(1);
};

/** What a setting is called. */
export const settingName = (feature: string) => SETTINGS[feature]?.[0] ?? spaced(feature.replace(/^F_/, "").toLowerCase());

const SLOTS: Record<string, string> = {
  g_tColor: "Color",
  g_tAltColor_Reveal: "Second color",
  g_tAltTranslucency: "Second opacity",
  g_tAmbientOcclusion: "Shade in creases (AO)",
  g_tDetail: "Detail",
  g_tGlass: "Glass mask",
  g_tJitterMask: "Shake mask",
  g_tMasks1: "Detail mask",
  g_tMetalness: "Metal",
  g_tNormalRoughness: "Bumps and roughness",
  g_tNprOutlineMask: "Outline width",
  g_tNprTransmissiveColor: "Light shining through",
  g_tSelfIllumMask: "Glow mask",
  g_tSelfIllumTintMask: "Glow tint mask",
  g_tSheen: "Sheen",
  g_tTintMask: "Tint mask",
  g_tTintMaskRimLightMask: "Tint and rim light mask",
  g_tColorOverlay: "Overlay color",
  g_tColorWorldOverlay: "Overlay color",
  g_tNormalRoughnessOverlay: "Overlay bumps and roughness",
  g_tRevealOverlay: "Overlay mask",
};
const LAYERS: Record<string, string> = { Color: "Color", NormalRoughness: "Bumps and roughness", Packed: "Glow and metal", RevealMask: "Blend mask" };

/** What a texture of a material is for. */
export function slotName(slot: string) {
  const [, part, n] = /^g_t(\D+)(\d)$/.exec(slot) ?? [];
  return SLOTS[slot] ?? (LAYERS[part] ? `${LAYERS[part]}, layer ${n}` : spaced(slot.replace(/^g_t/, "")));
}

const WHOSE: [RegExp, string][] = [
  [/SelfIllum/, "Glow"], [/Detail/, "Detail texture"], [/Transluc\w*1_1$/, "Second opacity texture"], [/Transluc/, "Opacity texture"],
  [/NormalAndRoughness/, "Bumps and roughness"], [/Albedo/, "Color texture"], [/Overlay/, "Overlay"], [/Reveal/, "Blend mask"],
  [/Jitter/, "Shaking"], [/Cloak/, "Cloak"], [/Sheen/, "Sheen"], [/Bloom/, "Bloom"], [/RimLight/, "Rim light"],
];
const WHICH: [RegExp, string][] = [
  [/ScaleRotationTranslation/, "position, size and rotation"], [/ScrollSpeed/, "scroll speed"], [/Offset/, "position"], [/Rotation/, "rotation"],
  [/T(ex)?[cC]oordScale/, "size"], [/FresnelMaskTint/, "edge color"], [/FresnelMaskExponent/, "edge width"],
  [/ContrastSaturationBrightness/, "contrast, saturation and brightness"], [/AlbedoFactor/, "share of the color under it"],
  [/Tint/, "color"], [/Speed/, "speed"], [/BlurAmount/, "blur"], [/BlendFactor|Amount|Scale|Intensity|Opacity/, "strength"], [/Expression/, "movement"],
];
const VALUES: Record<string, string> = {
  g_flAlphaAnglePower: "See-through towards the edges",
  g_flAlphaTestReference: "Where holes are cut",
  g_flAltTextureAmount: "How much of the second color shows",
  g_flOpacityScale: "Opacity",
  g_vColorTint: "Color tint",
  g_vScaleRotationTranslation: "Position, size and rotation of layer 1",
  g_vScaleRotationTranslation2: "Position, size and rotation of layer 2",
};

/** What a value of a material sets. */
export function valueName(name: string) {
  const bare = name.replace(/(?<=[a-z])1$/, "");
  if (VALUES[bare]) return VALUES[bare];
  // A texture that is picked by a formula.
  if (/^g_t/.test(name)) return `Texture “${slotName(name)}”`;
  const find = (list: [RegExp, string][]) => list.find(([is]) => is.test(name))?.[1];
  const [whose, which] = [find(WHOSE), find(WHICH)];
  if (whose && which) return `${whose} ${which}`;
  return whose ?? spaced(bare.replace(/^g_(fl|v|n|b|f)?/, ""));
}

/** What the material leaves to the running game, a line for each value. */
export const byGame = (values: Record<string, string[]> = {}): Line[] =>
  Object.entries(values).map(([name, by]) => ({ text: `${valueName(name)}: the game changes this during a match. Here you see the value saved in the material.`, raw: [name, ...by].join(" ") }));

/** What changes over time in the game and not here, a line for each value. */
export const overTime = (values: Record<string, boolean> = {}): Line[] =>
  Object.entries(values).map(([name, averaged]) => ({
    text: `${valueName(name)}: this changes over time in the game. Here you see ${averaged ? "its average" : "the value saved in the material"}.`, raw: name,
  }));

/** Why the game leaves a setting off that the material switches on. `why`: the sentence of the backend, which names other settings. */
export function switchedOff(feature: string, why: string): Line {
  const others = (why.match(/F_\w+/g) ?? []).map((f) => `“${settingName(f)}”`).join(" or ");
  const rule = !others ? "" : why.includes("only with") ? `: it works only together with ${others}` : `: it does not work together with ${others}`;
  return { text: `${settingName(feature)}: switched on, but the game ignores it${rule}.`, raw: feature };
}

type Look = {
  /** All that the game leaves on. */
  on?: string[];
  /** The textures the material names. */
  slots?: string[];
  /** What it leaves to the running game. */
  values?: Record<string, string[]>;
  /** The Deadlock shader is switched on. */
  lit?: boolean;
};

/** What a setting that is on does, and what the viewer does with it. */
export function setting(shader: string, feature: string, { on = [], slots = [], values = {}, lit = true }: Look = {}): Line {
  const say = (...text: string[]): Line => ({ text: `${settingName(feature)}: ${text.join(" ")}`, raw: feature });
  const kind = shader.toLowerCase();
  if (UNKNOWN[kind]?.includes(feature)) return say("this does nothing, the game no longer uses it.");
  if (!SETTINGS[feature]) return say("this viewer does not know this setting. In the game it can look different.");
  const [, does, instead] = SETTINGS[feature];
  const shown = SWITCHED.includes(feature) && !lit ? "Switch on “Deadlock shader” under the model to see it." : "";
  if (feature === "F_SOLID_COLOR_OUTLINE") {
    if (!on.includes("F_USE_NPR_LIGHTING") || NO_OUTLINE.some((f) => on.includes(f))) return say("this does nothing here, the material has no outline.");
    // Drawn as the game's code says, but not compared with the game.
    return say(does, shown || "The color shown here may differ a little from the game.");
  }
  if (FOLLOWED[kind]?.includes(feature)) {
    if (feature === "F_DETAIL" && !slots.includes("g_tDetail")) return say("switched on, but the material names no detail texture, so none is shown.");
    const left = Object.keys(values).some((v) => PLACED[feature]?.test(v));
    return say(does, shown || (left ? "The game moves or fades it during a match, here it stays as saved." : "Shown here."));
  }
  if (feature === "F_GLASS" && lit && on.includes("F_USE_NPR_LIGHTING")) return say(does, "Shown here, but where nothing is behind it you see plain light, as in a bright room.");
  if (instead) return say(does, `Not shown here: ${instead}.`);
  if (feature === "F_MATERIAL_VARIANT") return say(does);
  return say(does, shown || (kind === "pbr.vfx" ? "Shown here." : "This viewer shows this kind of material only roughly."));
}
