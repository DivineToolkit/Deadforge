#[test]
#[should_panic(expected = "run it in a Sandbox")]
fn a_test_cannot_reach_the_creators_own_folder() {
    super::seams::in_a_sandbox(std::path::Path::new("C:/creator/AppData/Roaming/Deadforge"));
}

#[test]
fn the_spread_seed_is_the_clock_unless_a_recording_fixes_it() {
    assert!(super::spread_seed() > 1_700_000_000_000_000_000);
    *super::seams::SPREAD_SEED.lock().unwrap() = Some(7);
    assert_eq!(super::spread_seed(), 7);
    *super::seams::SPREAD_SEED.lock().unwrap() = None;
    assert!(super::spread_seed() > 1_700_000_000_000_000_000);
}

#[test]
fn test_in_game_uses_the_recording_folder_only_when_one_is_set() {
    let _alone = super::held(&super::seams::ALONE);
    let d = std::env::temp_dir().join(format!("df-addons-seam-{}", std::process::id()));
    std::fs::create_dir_all(d.join("addons")).unwrap();
    let mod_vpk = d.join("addons").join("pak01_dir.vpk");
    s2_vpk::write_vpk(&mod_vpk, &[("a.txt".to_string(), b"a".to_vec())]).unwrap();
    let layers = s2_vpk::Layers::new(s2_vpk::VpkArchive::open(&mod_vpk).unwrap(), None);
    assert_eq!(super::addons_dir(&layers), Some(d.join("addons")));
    *super::seams::ADDONS.lock().unwrap() = Some(d.join("elsewhere"));
    assert_eq!(super::addons_dir(&layers), Some(d.join("elsewhere")));
    *super::seams::ADDONS.lock().unwrap() = None;
    assert_eq!(super::addons_dir(&layers), Some(d.join("addons")));
    drop(layers);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_test_outside_a_sandbox_finds_no_installed_game() {
    assert_eq!(super::extra::game_pak(), None);
}
