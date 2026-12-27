/** Names in materials that their shader does not declare. */
const UNKNOWN: Record<string, string[]> = {
  "pbr.vfx": [
    "F_DISABLE_SSAO", "F_SPECULAR", "F_MORPH_SUPPORTED", "F_SPECULAR_CUBE_MAP", "F_ARTIST_CUBE_MAP",
    "F_ADVANCED_FRESNEL_CONTROLS", "F_TINT_MASK", "F_NORMAL_MAP", "F_FRESNEL_GLOW",
  ],
  "projected_decals.vfx": ["F_COLOR_MAP"],
};

/** What the viewer does instead. */
const NOT_FOLLOWED: Record<string, string> = {
  F_USE_STATUS_EFFECTS_PROXY: "the game can recolour it while something works on the hero",
  F_CLOAK: "it is not see-through and bends nothing",
  F_SECONDARY_UV: "all of it lies by the first set of coordinates",
  F_DETAIL: "its texture of details is missing",
  F_JITTER_VERTICES: "it does not shake",
  F_ADVANCED_TRANSLUCENCY: "its second texture of opacity is missing",
  F_SHEEN: "its sheen is only close to the game's",
  F_OVERRIDE_BLOOM_AMOUNT: "nothing blooms",
  F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES: "what the game does with its back is not known yet, here it takes light as a back",
  F_DISABLE_Z_PREPASS: "it is drawn like any other material",
  F_DO_NOT_CAST_SHADOWS: "no shadows are drawn at all",
  F_WORLD_OVERLAY: "its overlay is missing",
  F_UV_OVERLAY: "its overlay is missing",
};

/** Followed for this shader, not for others. */
const FOLLOWED: Record<string, string[]> = { "pbr.vfx": ["F_SECONDARY_UV", "F_DETAIL", "F_ADVANCED_TRANSLUCENCY"] };

/** Any of these leaves a material without an outline. */
const NO_OUTLINE = ["F_DISABLE_NPR_OUTLINE", "F_TRANSLUCENT", "F_UNLIT", "F_CLOAK", "F_GLASS"];

/** Why a feature that is on does not show in the viewer, or may show otherwise than in the game. `on`: all that the game leaves on. */
export function notFollowed(shader: string, feature: string, on: string[]): string | undefined {
  if (UNKNOWN[shader.toLowerCase()]?.includes(feature)) return "does nothing, the game's shader does not know it";
  if (feature === "F_SOLID_COLOR_OUTLINE") {
    // Drawn as the game's code says.
    if (!on.includes("F_USE_NPR_LIGHTING") || NO_OUTLINE.some((f) => on.includes(f))) return "it has no outline";
    return "its outline darkens what is behind it by its own tint, which is unsettled until seen in the game";
  }
  if (FOLLOWED[shader.toLowerCase()]?.includes(feature)) return undefined;
  const instead = NOT_FOLLOWED[feature];
  return instead && `not followed here: ${instead}`;
}
