// What the classes of effect files do, in plain words. A class that is not here shows its own name.

const TABLE: Record<string, [name: string, what: string]> = {
  // Emitters
  C_OP_InstantaneousEmitter: ["Burst", "Makes all its particles at one moment"],
  C_OP_ContinuousEmitter: ["Steady stream", "Makes so many particles a second"],
  C_OP_NoiseEmitter: ["Uneven stream", "Makes particles at a rate that wavers"],
  C_OP_MaintainEmitter: ["Keep the number up", "Makes a new particle whenever one dies"],

  // Before emission
  C_OP_SetSingleControlPointPosition: ["Place a control point", "Puts one control point somewhere"],
  C_OP_SetControlPointPositions: ["Place control points", "Puts up to four control points somewhere"],
  C_OP_SetControlPointOrientation: ["Turn a control point", "Gives a control point a direction"],
  C_OP_SetControlPointRotation: ["Spin a control point", "Turns a control point around an axis all the time"],
  C_OP_SetControlPointToVectorExpression: ["Work out a control point", "Sets a control point from a sum of others"],
  C_OP_SetControlPointFieldToScalarExpression: ["Work out a control point's number", "Sets one number of a control point from others"],
  C_OP_SetCPOrientationToPointAtCP: ["Point at a control point", "Turns one control point towards another"],
  C_OP_StopAfterCPDuration: ["Stop after a time", "Ends the effect after the time a control point holds"],
  C_OP_PlayEndCapWhenFinished: ["Play the ending when done", "Starts the ending once nothing comes or lives any more"],
  C_OP_RemapSpeedtoCP: ["Speed to a control point", "Writes how fast a control point moves into another one"],
  C_OP_SetParentControlPointsToChildCP: ["Hand points to a child", "Copies control points to a child effect"],
  C_OP_HSVShiftToCP: ["Colour shift to a control point", "Writes a shift of hue, saturation and value into a control point"],
  C_OP_DistanceBetweenCPsToCP: ["Distance to a control point", "Writes the distance of two control points into a third"],
  C_OP_SetControlPointToPlayer: ["Follow the player", "Puts a control point where the player is"],
  C_OP_RepeatedTriggerChildGroup: ["Start children again and again", "Starts a group of child effects at intervals"],
  C_OP_SetControlPointToCenter: ["Centre between points", "Puts a control point between two others"],
  C_OP_SetControlPointToImpactPoint: ["Put a point on the hit surface", "Puts a control point where a line meets the world"],

  // Initializers
  C_INIT_InitFloat: ["Set a number at birth", "Gives each new particle a size, lifetime, opacity or other number"],
  C_INIT_InitVec: ["Set a vector at birth", "Gives each new particle a colour, place or direction"],
  C_INIT_CreateWithinSphereTransform: ["Start in a sphere", "Places new particles in a ball and can push them outwards"],
  C_INIT_CreateWithinBox: ["Start in a box", "Places new particles in a box"],
  C_INIT_PositionOffset: ["Shift the start", "Moves each new particle by a random amount"],
  C_INIT_RandomColor: ["Random colour", "Gives each new particle a colour between two"],
  C_INIT_RandomSequence: ["Random picture", "Picks a sequence of the sprite sheet for each particle"],
  C_INIT_RandomSecondSequence: ["Random second picture", "Picks a sequence for the second texture"],
  C_INIT_RandomYawFlip: ["Random flip", "Turns some new particles by half a turn"],
  C_INIT_RingWave: ["Start on a ring", "Places new particles on a circle and can push them outwards"],
  C_INIT_InitialVelocityNoise: ["Uneven starting speed", "Pushes new particles by smooth noise"],
  C_INIT_CreateSequentialPathV2: ["Start along a line", "Places new particles one after another between control points"],
  C_INIT_CreateSequentialPath: ["Start along a line (old)", "Places new particles one after another between control points"],
  C_INIT_CreateOnGrid: ["Start on a grid", "Places new particles in rows, columns and layers"],
  C_INIT_CreateSpiralSphere: ["Start on a ball, evenly", "Places new particles along a spiral over a ball"],
  C_INIT_CreateInEpitrochoid: ["Start on a looped curve", "Places new particles on the curve a rolling wheel draws"],
  C_INIT_AgeNoise: ["Uneven age", "Makes some new particles older than others by a noise"],
  C_INIT_RemapScalarToVector: ["Value from a number", "Sets a place, colour or direction from one of the particle's numbers"],
  C_INIT_VelocityFromCP: ["Speed from a point", "Gives new particles the speed that a control point tells"],
  C_INIT_VelocityFromNormal: ["Push along the facing", "Pushes each new particle the way it faces"],
  C_INIT_CreateAlongPath: ["Start anywhere on a line", "Places new particles at random between control points"],
  C_INIT_CreateOnModel: ["Start on a model", "Places new particles on a model's body"],
  C_INIT_VelocityRandom: ["Random starting speed", "Pushes each new particle in a random direction"],
  C_INIT_VelocityRadialRandom: ["Burst outwards", "Pushes each new particle away from a control point"],
  C_INIT_NormalAlignToCP: ["Face like a control point", "Gives new particles the direction of a control point"],
  C_INIT_NormalOffset: ["Random facing", "Changes the direction new particles face"],
  C_INIT_RemapParticleCountToScalar: ["Number by order", "Gives the first and the last particle different values"],
  C_INIT_RemapInitialDirectionToTransformToVector: ["Direction to a point", "Stores the direction from a control point to the new particle"],
  C_INIT_InheritFromParentParticles: ["Take from the parent", "Copies a value of the parent effect's particles"],
  C_INIT_CreateFromParentParticles: ["Start at the parent's particles", "Places new particles where the parent effect's are"],
  C_INIT_PositionPlaceOnGround: ["Start on the ground", "Drops new particles onto the ground"],
  C_INIT_RemapTransformOrientationToRotations: ["Turn like a control point", "Gives new particles the turn of a control point"],
  C_INIT_RemapInitialTransformDirectionToRotation: ["Turn where a point faces", "Turns new particles by the direction a control point faces"],
  C_INIT_RemapTransformToVector: ["Value by a point's place", "Gives new particles a value by where a control point is"],
  C_INIT_PositionWarpScalar: ["Stretch the start", "Scales the starting places by a number"],
  C_INIT_PositionWarp: ["Stretch the start by axis", "Scales the starting places along each axis"],
  C_INIT_CreationNoise: ["Noise at birth", "Gives new particles a value from smooth noise"],
  C_INIT_DistanceToCPInit: ["Value by distance", "Gives new particles a value by how far a control point is"],
  C_INIT_InheritVelocity: ["Take over speed", "Gives new particles the speed of a control point"],
  C_INIT_InitFromCPSnapshot: ["Take from a snapshot", "Copies a value from stored points"],
  C_INIT_StatusEffectCitadel: ["Status effect look", "Sets up the look the game puts over a hero"],
  C_INIT_SetVectorAttributeToVectorExpression: ["Work out a vector", "Sets a vector of new particles from others"],
  C_INIT_InitSkinnedPositionFromCPSnapshot: ["Start on a snapshot of a model", "Places new particles on stored points of a moving model"],

  // Operators
  C_OP_Decay: ["End of life", "Removes a particle when its lifetime is over"],
  C_OP_BasicMovement: ["Movement", "Moves particles by their speed, gravity and drag"],
  C_OP_SetFloat: ["Set a number", "Sets a size, opacity or other number while the effect plays"],
  C_OP_SetVec: ["Set a vector", "Sets a colour, place or direction while the effect plays"],
  C_OP_PositionLock: ["Move along with a point", "Carries particles along with a control point"],
  C_OP_InterpolateRadius: ["Size over life", "Grows or shrinks a particle over its life"],
  C_OP_FadeInSimple: ["Fade in", "Fades a particle in at the start of its life"],
  C_OP_FadeOutSimple: ["Fade out", "Fades a particle out near the end of its life"],
  C_OP_FadeIn: ["Fade in, varied", "Fades each particle in over its own time"],
  C_OP_FadeOut: ["Fade out, varied", "Fades each particle out over its own time"],
  C_OP_FadeAndKill: ["Fade in and out, then remove", "Fades a particle in and out and removes it at the end"],
  C_OP_ColorInterpolate: ["Colour over life", "Changes a particle's colour to another one"],
  C_OP_RampScalarLinearSimple: ["Steady change", "Raises or lowers a number at an even rate"],
  C_OP_RampScalarLinear: ["Steady change, varied", "Raises or lowers a number, each particle at its own rate"],
  C_OP_SpinUpdate: ["Keep turning", "Turns particles by their roll speed"],
  C_OP_Spin: ["Turn", "Turns particles at a rate and can slow them down"],
  C_OP_SpinYaw: ["Turn sideways", "Turns particles around the upright axis"],
  C_OP_ClampScalar: ["Keep a number in range", "Holds a number between two limits"],
  C_OP_VectorNoise: ["Waver a vector", "Changes a colour, place or direction by smooth noise"],
  C_OP_EndCapTimedDecay: ["Remove at the ending", "Removes particles some time after the effect is told to end"],
  C_OP_EndCapDecay: ["Remove at once at the ending", "Removes particles when the effect is told to end"],
  C_OP_LerpEndCapScalar: ["Change at the ending", "Moves a number to another one after the effect is told to end"],
  C_OP_LockToBone: ["Stick to a bone", "Keeps particles on a bone of the model"],
  C_OP_MovementRotateParticleAroundAxis: ["Circle around", "Moves particles around an axis"],
  C_OP_RemapVelocityToVector: ["Speed to a vector", "Writes a particle's direction of travel into another value"],
  C_OP_NormalLock: ["Turn along with a point", "Turns the way particles face with a control point"],
  C_INIT_SetAttributeToScalarExpression: ["Work out a number at birth", "Sets a number of new particles from others"],
  C_INIT_SetFloatAttributeToVectorExpression: ["Number from vectors at birth", "Sets a number of new particles from two vectors, such as a distance"],
  C_OP_SetFloatAttributeToVectorExpression: ["Number from vectors", "Sets a number from two vectors, such as a distance"],
  C_OP_SetControlPointFieldFromVectorExpression: ["Control point number from vectors", "Sets one number of a control point from two vectors, such as a distance"],
  C_OP_RemapTransformOrientationToRotations: ["Turn like a control point", "Gives particles the turn of a control point"],
  C_OP_MaintainSequentialPath: ["Keep in line", "Holds particles on a line between control points"],
  C_OP_LockToSavedSequentialPathV2: ["Keep on their place in the line", "Holds each particle on its own place of a line"],
  C_OP_SetChildControlPoints: ["Lead child effects", "Puts control points of child effects on particles"],
  C_OP_SetControlPointsToParticle: ["Put control points on particles", "Keeps control points where particles are"],
  C_OP_SetPerChildControlPoint: ["Lead each child effect", "Gives every child effect the place of one particle"],
  C_OP_CalculateVectorAttribute: ["Work out a vector", "Sets a vector from others"],
  C_OP_SetVectorAttributeToVectorExpression: ["Work out a vector", "Sets a vector from a sum of others"],
  C_OP_SetAttributeToScalarExpression: ["Work out a number", "Sets a number from others"],
  C_OP_OscillateVector: ["Swing a vector", "Moves a colour, place or direction to and fro"],
  C_OP_OscillateScalar: ["Pulse", "Moves a number up and down, each particle at its own rate"],
  C_OP_OscillateScalarSimple: ["Even pulse", "Moves a number up and down"],
  C_OP_DistanceToTransform: ["Value by distance", "Sets a number by how far a control point is"],
  C_OP_InheritFromParentParticlesV2: ["Follow the parent", "Copies a value of the parent effect's particles all the time"],
  C_OP_Orient2DRelToCP: ["Turn towards a point", "Turns particles towards a control point"],
  C_INIT_Orient2DRelToCP: ["Turned towards a point", "Turns new particles towards a control point"],
  C_OP_MovementPlaceOnGround: ["Stay on the ground", "Keeps particles on the ground"],
  C_OP_DampenToCP: ["Slow down near a point", "Brakes particles close to a control point"],
  C_OP_RemapSpeed: ["Value by speed", "Sets a number by how fast a particle is"],
  C_OP_PinParticleToCP: ["Pin to a point", "Holds chosen particles on a control point"],
  C_OP_RemapDirectionToCPToVector: ["Direction to a point", "Stores the direction to a control point"],
  C_OP_LerpScalar: ["Move to a number", "Moves a number to another one over a time"],
  C_OP_SetFloatCollection: ["Set one number for all", "Sets the same number on all particles"],
  C_OP_RadiusDecay: ["Remove when small", "Removes particles below a size"],
  C_OP_AlphaDecay: ["Remove when faded", "Removes particles below an opacity"],
  C_OP_CycleScalar: ["Repeat a number", "Runs a number from one value to another, over and over"],
  C_OP_RemapCPtoScalar: ["Control point to a number", "Sets a number from a control point"],
  C_OP_RemapCPtoVector: ["Control point to a vector", "Sets a vector from a control point"],
  C_OP_MaxVelocity: ["Speed limit", "Keeps particles below a speed"],
  C_OP_Noise: ["Waver", "Changes a number by smooth noise"],
  C_OP_RemapCrossProductOfTwoVectorsToVector: ["Right angle to two vectors", "Sets a vector that stands on two others"],

  // Forces
  C_OP_CurlNoiseForce: ["Swirling force", "Pushes particles along smooth whirls"],
  C_OP_AttractToControlPoint: ["Pull to a point", "Pulls particles to a control point"],
  C_OP_RandomForce: ["Random force", "Pushes particles in random directions"],
  C_OP_TwistAroundAxis: ["Twist", "Pushes particles around an axis"],
  C_OP_LocalAccelerationForce: ["Force along the effect", "Pushes particles in the direction of a control point"],
  C_OP_TurbulenceForce: ["Turbulence", "Pushes particles by layers of noise"],

  // Constraints
  C_OP_ConstrainDistance: ["Stay near a point", "Keeps particles within a distance of a control point"],
  C_OP_ConstrainDistanceToPath: ["Stay near a line", "Keeps particles within a distance of a line"],
  C_OP_WorldTraceConstraint: ["Collide with the world", "Stops particles at walls and ground"],
  C_OP_RopeSpringConstraint: ["Rope springs", "Keeps neighbours of a rope at their distance"],
  C_OP_PlanarConstraint: ["Stay on one side", "Keeps particles on one side of a plane"],
  C_OP_BoxConstraint: ["Stay in a box", "Keeps particles inside a box"],
  C_OP_CollideWithSelf: ["Push each other apart", "Keeps particles from overlapping"],
  C_OP_ConstrainDistanceToUserSpecifiedPath: ["Stay near a drawn path", "Keeps particles near a path of given places"],
  C_OP_RampScalarSpline: ["Curved change", "Raises or lowers a number along a curve"],

  // Renderers
  C_OP_RenderSprites: ["Sprites", "Draws a flat picture for each particle"],
  C_OP_RenderRopes: ["Rope", "Draws one ribbon through all particles"],
  C_OP_RenderTrails: ["Trails", "Draws a streak behind each particle"],
  C_OP_RenderModels: ["Models", "Draws a 3D model for each particle"],
  C_OP_RenderProjected: ["Decal", "Paints a picture onto the ground and walls"],
  C_OP_RenderStandardLight: ["Light", "Lights the world around each particle"],
  C_OP_RenderOmni2Light: ["Round light", "Lights the world in all directions"],
  C_OP_RenderDeferredLight: ["Simple light", "Lights the world around each particle"],
  C_OP_RenderStatusEffectCitadel: ["Status effect", "Puts a look over a hero"],
  C_OP_RenderCables: ["Cable", "Draws a round cable through all particles"],
  C_OP_RenderBlobs: ["Liquid", "Melts particles into one body"],
  C_OP_RenderScreenShake: ["Screen shake", "Shakes the camera"],
  C_OP_RenderLightBeam: ["Light beam", "Lights the world along a beam"],
};

/** A class without what every class of its kind starts with. */
export const className = (c: string) => c.replace(/^C_(OP|INIT)_/, "");
/** Its plain name, else its own. */
export const plainName = (c: string) => TABLE[c]?.[0] ?? className(c);
export const plainWhat = (c: string): string | undefined => TABLE[c]?.[1];
export const isNamed = (c: string) => c in TABLE;
export const NAMED = Object.keys(TABLE);

// Letters the engine puts before a name for its type.
const TYPE = /^(?:fl|vec|ang|str|sz|ul|un|n|b|f|h|i|v|p)(?=[A-Z])/;
const FIELDS: Record<string, string> = {
  m_nOutputField: "Sets",
  m_nFieldOutput: "Sets",
  m_nField: "Works on",
  m_nFieldInput: "Reads",
  m_InputValue: "Value",
  m_nSetMethod: "How it is set",
  m_TransformInput: "Relative to",
  m_transformInput: "Relative to",
  m_nParticlesToEmit: "Particles",
  m_flEmitRate: "Particles a second",
  m_flEmissionDuration: "Emits for",
  m_vecTexturesInput: "Textures",
  m_hTexture: "Texture",
  m_nOutputBlendMode: "Blending",
  m_flOpStrength: "Strength",
  m_nOpEndCapState: "At the ending",
  m_bDisableOperator: "Turned off",
  m_fDrag: "Drag",
  m_flOverbrightFactor: "Brightness",
};

/** "m_flRadiusMin" as "Radius min". */
export function fieldName(field: string): string {
  if (FIELDS[field]) return FIELDS[field];
  const bare = field.replace(/^m_/, "").replace(TYPE, "");
  const text = bare
    .replace(/_/g, " ")
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/([A-Z])([A-Z][a-z])/g, "$1 $2")
    .split(" ")
    // Shorthand such as CP and UV stays as it is.
    .map((w, i) => (w.length > 1 && w === w.toUpperCase() ? w : i ? w.toLowerCase() : w[0].toUpperCase() + w.slice(1)))
    .join(" ");
  return text || field;
}

