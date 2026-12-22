//! The control points an effect reads: the game sets them while it plays, the preview leaves them at zero.

use std::collections::BTreeSet;

use s2_kv3::NodeRef;
use s2_particle::ParticleFile;

/// Control points past 0 that `file` reads and does not place itself. Point 0 is where the effect stands.
pub(crate) fn read(file: &ParticleFile) -> Vec<i64> {
    let (mut found, mut placed) = (BTreeSet::new(), BTreeSet::new());
    for f in file.system().all_functions() {
        if f.get("m_bDisableOperator").and_then(|n| n.as_bool()) != Some(true) {
            f.fields().for_each(|(k, n)| field(k, n, &mut found));
            if f.class() == "C_OP_SetSingleControlPointPosition" {
                placed.insert(f.get("m_nCP1").and_then(|n| n.as_i64()).unwrap_or(1));
            }
        }
    }
    found.difference(&placed).copied().collect()
}

fn field(key: &str, n: NodeRef<'_>, found: &mut BTreeSet<i64>) {
    let names_point = key == "m_nHeadLocation" || key.contains("ControlPoint") && !key.ends_with("Axis") && !key.ends_with("Field");
    if key.starts_with("m_n") && names_point {
        found.extend(n.as_i64().filter(|p| *p > 0));
    }
    walk(n, found);
}

fn walk(n: NodeRef<'_>, found: &mut BTreeSet<i64>) {
    let member = |key| n.members().find(|(k, _)| *k == key).map(|(_, n)| n);
    let Some(kind) = member("m_nType") else {
        n.members().for_each(|(k, n)| field(k, n, found));
        n.items().for_each(|n| walk(n, found));
        return;
    };
    // An input keeps the number of a point it does not use.
    if kind.as_str().is_some_and(|k| k.contains("_CONTROL_POINT") || k.contains("_CP_")) {
        found.extend(member("m_nControlPoint").and_then(|p| p.as_i64()).filter(|p| *p > 0));
    }
    n.members().for_each(|(_, n)| walk(n, found));
}
