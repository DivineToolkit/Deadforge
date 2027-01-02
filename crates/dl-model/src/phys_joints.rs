//! What a creator sets for one joint of a cloth chain.

use serde::{Deserialize, Serialize};

/// What is left out stays as the model has it.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JointSetting {
    /// Off = this joint follows the animation exactly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulate: Option<bool>,
    /// How hard it is pulled to where the animation has it (0 to 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_strength: Option<f64>,
    /// How much of its swing that pull takes away (0 to 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_damping: Option<f64>,
    /// 1 = normal, 0 = floats, -1 = falls up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gravity: Option<f64>,
    /// Times the joint's own mass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    /// Inches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friction: Option<f64>,
    /// How firmly it keeps its distance to the joint above, to the second above and to the third.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stretch: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bend: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torsion: Option<f64>,
    /// The furthest it may be from where the animation has it, in inches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stray: Option<f64>,
}
