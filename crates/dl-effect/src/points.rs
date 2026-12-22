//! The control points an effect reads: the game sets them while it plays, the preview leaves them at zero.

use std::collections::BTreeSet;

use s2_kv3::NodeRef;
use s2_particle::ParticleFile;

/// Numbers of the control points that values of `file` come from. Point 0 is where the effect stands.
pub(crate) fn read(file: &ParticleFile) -> Vec<i64> {
    let mut found = BTreeSet::new();
    for f in file.system().all_functions() {
        if f.get("m_bDisableOperator").and_then(|n| n.as_bool()) != Some(true) {
            f.fields().for_each(|(_, n)| walk(n, &mut found));
        }
    }
    found.into_iter().collect()
}

fn walk(n: NodeRef<'_>, found: &mut BTreeSet<i64>) {
    let member = |key| n.members().find(|(k, _)| *k == key).map(|(_, n)| n);
    let kind = member("m_nType");
    // `PF_TYPE_CONTROL_POINT_COMPONENT`, `PVEC_TYPE_CP_VALUE`, `PT_TYPE_CONTROL_POINT` and their like.
    if kind.as_ref().and_then(|k| k.as_str()).is_some_and(|k| k.contains("_CONTROL_POINT") || k.contains("_CP_")) {
        found.extend(member("m_nControlPoint").and_then(|p| p.as_i64()).filter(|p| *p > 0));
    }
    n.members().for_each(|(_, n)| walk(n, found));
    n.items().for_each(|n| walk(n, found));
}
