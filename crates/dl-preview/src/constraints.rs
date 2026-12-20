//! Bone constraints of a compiled model.
//!
//! Custom hero models (Ada over Holliday, for example) are often skinned to a second chain of
//! `*_fit` bones that the animations never touch. The game makes each one copy its animated
//! bone through constraints stored in the model's key values (`BoneConstraintList`, bones named
//! by a hash). Without them a viewer only moves the root, so the clip seems not to play.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneConstraint {
    /// `orient`, `point` or `parent` (what the slave copies from the target).
    pub kind: String,
    pub slave: String,
    pub target: String,
    /// Target-space offsets, xyzw and xyz.
    pub q_offset: [f32; 4],
    pub v_offset: [f32; 3],
}

/// Valve's string token hash: MurmurHash2 of the lowercased name, seed 0x31415926.
pub fn bone_hash(name: &str) -> u32 {
    let data = name.to_lowercase().into_bytes();
    const M: u32 = 0x5bd1_e995;
    let mut h: u32 = 0x3141_5926 ^ data.len() as u32;
    let mut chunks = data.chunks_exact(4);
    for c in &mut chunks {
        let mut k = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M) ^ k;
    }
    let rest = chunks.remainder();
    if rest.len() >= 3 {
        h ^= (rest[2] as u32) << 16;
    }
    if rest.len() >= 2 {
        h ^= (rest[1] as u32) << 8;
    }
    if !rest.is_empty() {
        h ^= rest[0] as u32;
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}

fn numbers_after<'a>(text: &'a str, key: &str) -> Option<Vec<f32>> {
    let i = text.find(key)?;
    let rest = &text[i + key.len()..];
    let open = rest.find('[')?;
    let close = rest[open..].find(']')? + open;
    Some(rest[open + 1..close].split(',').filter_map(|x| x.trim().parse().ok()).collect())
}

fn hashes(text: &str) -> Vec<u32> {
    text.match_indices("m_nBoneHash")
        .filter_map(|(i, k)| {
            let rest = text[i + k.len()..].trim_start().trim_start_matches('=').trim_start();
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            rest[..end].parse().ok()
        })
        .collect()
}

/// Read `BoneConstraintList` from a model's key value text (KV3 text). Bones whose hash matches
/// none of `bone_names` are skipped, and so are constraint kinds we do not know.
pub fn parse_constraints(kv_text: &str, bone_names: &[String]) -> Vec<BoneConstraint> {
    let Some(start) = kv_text.find("BoneConstraintList") else { return Vec::new() };
    let by_hash: std::collections::HashMap<u32, &String> = bone_names.iter().map(|n| (bone_hash(n), n)).collect();
    let section = &kv_text[start..];
    let mut out = Vec::new();
    for obj in section.split("_class").skip(1) {
        let class = obj.split('"').nth(1).unwrap_or("");
        let kind = match class {
            "COrientConstraint" => "orient",
            "CPointConstraint" => "point",
            "CParentConstraint" => "parent",
            _ => continue,
        };
        let (slaves, targets) = match obj.find("m_targets") {
            Some(i) => (&obj[..i], &obj[i..]),
            None => continue,
        };
        let Some(target) = hashes(targets).first().and_then(|h| by_hash.get(h)) else { continue };
        let q = numbers_after(targets, "m_qOffset").filter(|v| v.len() == 4).unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
        let v = numbers_after(targets, "m_vOffset").filter(|v| v.len() == 3).unwrap_or(vec![0.0; 3]);
        for h in hashes(slaves) {
            if let Some(slave) = by_hash.get(&h) {
                out.push(BoneConstraint {
                    kind: kind.into(),
                    slave: (*slave).clone(),
                    target: (*target).clone(),
                    q_offset: [q[0], q[1], q[2], q[3]],
                    v_offset: [v[0], v[1], v[2]],
                });
            }
        }
    }
    out
}

/// The constraints of a `.vmdl_c` (empty when it has none or its data cannot be read).
pub fn model_constraints(vmdl_c: &[u8], bone_names: &[String]) -> Vec<BoneConstraint> {
    model_constraints_with(vmdl_c, bone_names, None)
}

/// Like `model_constraints`, with a decode heap limit for callers that read many models at once.
pub fn model_constraints_with(vmdl_c: &[u8], bone_names: &[String], max_heap: Option<u64>) -> Vec<BoneConstraint> {
    let Some(root) = s2_resource::kv3::data_document(vmdl_c, s2_kv3::DecodeOptions::lenient(max_heap)).ok().map(|d| d.to_value()) else {
        return Vec::new();
    };
    let Some(text) = root.get("m_modelInfo").and_then(|m| m.get("m_keyValueText")).and_then(|t| t.as_str()) else {
        return Vec::new();
    };
    parse_constraints(text, bone_names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_the_game() {
        // Hashes taken from a real model's BoneConstraintList (pelvis_fit <- pelvis).
        assert_eq!(bone_hash("pelvis_fit"), 1538437714);
        assert_eq!(bone_hash("pelvis"), 162587645);
    }

    #[test]
    fn reads_orient_constraints() {
        let text = r#"{ BoneConstraintList = [ { _class = "COrientConstraint" m_slaves = [ { m_nBoneHash = 1538437714 } ]
            m_targets = [ { m_qOffset = [ 0.0, 0.0, 0.0, 1.0 ] m_vOffset = [ 0.0, 0.0, 0.0 ] m_nBoneHash = 162587645 } ] },
            { _class = "CTwistConstraint" m_slaves = [] m_targets = [] } ] }"#;
        let names = vec!["pelvis".to_string(), "pelvis_fit".to_string()];
        let c = parse_constraints(text, &names);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].kind.as_str(), c[0].slave.as_str(), c[0].target.as_str()), ("orient", "pelvis_fit", "pelvis"));
        assert_eq!(c[0].q_offset, [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_model_with_an_empty_typed_list_still_gives_its_constraints() {
        let text = r#"{ BoneConstraintList = [ { _class = "COrientConstraint" m_slaves = [ { m_nBoneHash = 1538437714 } ]
            m_targets = [ { m_qOffset = [ 0.0, 0.0, 0.0, 1.0 ] m_vOffset = [ 0.0, 0.0, 0.0 ] m_nBoneHash = 162587645 } ] } ] }"#;
        let info =
            s2_kv3::Value::Object(vec![("m_modelInfo".into(), s2_kv3::Value::Object(vec![("m_keyValueText".into(), s2_kv3::Value::String(text.into()))]))]);
        let data = crate::empty_typed::block(|n| crate::empty_typed::document(&info, n));
        let mut model = s2_resource::ResourceBuf::new(0);
        model.push(s2_resource::FourCC::DATA, data).unwrap();
        let names = vec!["pelvis".to_string(), "pelvis_fit".to_string()];
        let c = model_constraints(&model.encode(), &names);
        assert_eq!(c.iter().map(|c| c.slave.as_str()).collect::<Vec<_>>(), ["pelvis_fit"]);
        // A heap limit too small for the block gives none.
        assert!(model_constraints_with(&model.encode(), &names, Some(1)).is_empty());
    }
}
