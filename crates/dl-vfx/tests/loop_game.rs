//! "Plays once" on the game's own animation graph.
#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use dl_vfx::anim;
use s2_vpk::VpkArchive;

const IDLE: &str = "animgraphs/animgraph2/hero/haze/haze_abilityset_idle.vnmgraph_c";

fn nodes(graph: &[u8]) -> Vec<serde_json::Value> {
    dl_vfx::data_json(graph, None).unwrap()["m_nodes"].as_array().unwrap().clone()
}

#[test]
#[ignore = "DF_GAME=1: reads the installed game"]
fn plays_once_on_hazes_idle_stops_the_blends_too() {
    if std::env::var_os("DF_GAME").is_none() {
        return;
    }
    let v = VpkArchive::open(s2_testkit::Corpus::open().expect("the game").install().game_vpk()).unwrap();
    let b = v.read(v.get(IDLE).unwrap()).unwrap();
    let info = anim::graph_info(&b).unwrap();
    // Standing and crouching idle share the blends; the third slot's pair is apart.
    assert_eq!((info.slots[0].linked.clone(), info.slots[2].linked.clone()), (vec![1], vec![3]));
    assert!(info.slots[0].looping);
    let once = anim::set_slot_looping(&b, 0, false).unwrap();
    let (before, after) = (nodes(&b), nodes(&once));
    let changed: Vec<usize> = (0..before.len()).filter(|&i| before[i] != after[i]).collect();
    assert_eq!(changed, [45, 46, 47, 68, 69, 70]);
    assert!(changed.iter().all(|&i| after[i]["m_bAllowLooping"] == false));
    let shown: Vec<bool> = anim::graph_info(&once).unwrap().slots.iter().map(|s| s.looping).collect();
    assert_eq!(shown, [false, false, true, true, true, true, true, true]);
    let back = anim::set_slot_looping(&once, 0, true).unwrap();
    assert_eq!(nodes(&back), before);
}
