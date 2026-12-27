//! Command-level recordings: the real commands, through the real state and handler list.
//! `DEADFORGE_GOLDEN_DIR=<dir> DEADFORGE_GOLDEN_LABEL=<label> cargo test -p deadlock-tool command_golden::record_command_outputs -- --ignored --exact --test-threads=1`
//! Writes `<dir>/<label>/commands`; the label folder may hold a library-level run, `commands` must be new.

mod checks;
pub mod harness;
mod inputs;
mod made_up;
mod normalise;
mod perf;
mod record;
mod s_anim;
mod s_cache;
mod s_cover_edits;
mod s_cover_files;
mod s_cover_looks;
mod s_cover_voice;
mod s_edits;
mod s_effect_editor;
mod s_effect_page;
mod s_effects;
mod s_files;
mod s_install;
mod s_packs;
mod s_select;
mod s_viewer;
mod s_voice;
mod sandbox;
mod scenarios;

use std::path::{Path, PathBuf};

/// Recordings that other tasks compare against: never added to.
const PROTECTED: [&str; 3] = ["baseline", "baseline-p3", "baseline-p4"];

// `<dir>/<label>/commands`, refusing a missing, nested or protected label and an existing recording.
fn commands_root(dir: &Path, label: Option<&str>) -> Result<PathBuf, String> {
    let label = label.map(str::trim).filter(|l| !l.is_empty()).ok_or("set DEADFORGE_GOLDEN_LABEL to name this run")?;
    let plain = label.trim_end_matches(['.', ' ']);
    if PROTECTED.iter().any(|p| p.eq_ignore_ascii_case(plain)) {
        return Err(format!("label {label:?} is a protected baseline: pick a new label"));
    }
    let mut parts = Path::new(label).components();
    let root = match (parts.next(), parts.next()) {
        (Some(std::path::Component::Normal(_)), None) => dir.join(label).join("commands"),
        _ => return Err(format!("label {label:?} must be a single folder name")),
    };
    if root.exists() {
        return Err(format!("{} already exists: remove it or pick another label", root.display()));
    }
    Ok(root)
}

#[test]
fn commands_root_is_new_and_named() {
    let dir = std::env::temp_dir().join(format!("deadforge-commands-label-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::create_dir_all(dir.join("taken").join("commands")).unwrap();
    for missing in [None, Some(""), Some("  ")] {
        assert!(commands_root(&dir, missing).unwrap_err().contains("DEADFORGE_GOLDEN_LABEL"));
    }
    assert_eq!(commands_root(&dir, Some("lib")).unwrap(), dir.join("lib").join("commands"));
    assert_eq!(commands_root(&dir, Some("new")).unwrap(), dir.join("new").join("commands"));
    for bad in [".", "..", "a/b", "a\\b", "C:\\x"] {
        assert!(commands_root(&dir, Some(bad)).is_err(), "{bad}");
    }
    assert!(commands_root(&dir, Some("taken")).unwrap_err().contains("remove"));
    for protected in ["baseline", "baseline-p3", "baseline-p4", " Baseline-P4 ", "baseline-p4."] {
        assert!(commands_root(&dir, Some(protected)).unwrap_err().contains("protected baseline"), "{protected}");
    }
    assert!(commands_root(&dir, Some("baseline-p5")).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "reads the installed game, writes DEADFORGE_GOLDEN_DIR"]
fn record_command_outputs() {
    let Some(dir) = std::env::var_os("DEADFORGE_GOLDEN_DIR") else {
        eprintln!("skipped: set DEADFORGE_GOLDEN_DIR");
        return;
    };
    let label = std::env::var("DEADFORGE_GOLDEN_LABEL").ok();
    let out = commands_root(Path::new(&dir), label.as_deref()).unwrap_or_else(|e| panic!("{e}"));
    let Some(corpus) = s2_testkit::Corpus::open() else { panic!("the game install was not found: the recorder needs it") };
    assert!(!crate::deadlock_running(), "close Deadlock first: the library commands refuse to run while it is open");
    let real = sandbox::real_places(corpus.install().root());
    let before = sandbox::Listing::of(&real);
    let sb = sandbox::Sandbox::new(std::env::temp_dir().join(format!("deadforge-command-golden-{}", std::process::id())));
    let sandbox_root = sb.root.clone();
    // The app, harness and context are gone when this ends, before the sandbox is.
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let inp = inputs::make(&corpus.install().game_vpk(), &sb.inputs());
        let norm = normalise::Normaliser::new(&[(sb.root.as_path(), "<sandbox>"), (corpus.install().root(), "<game>")]);
        let h = harness::Harness::new();
        std::fs::create_dir_all(&out).unwrap();
        let c = scenarios::Ctx { h: &h, norm: &norm, sb: &sb, inp: &inp, out: out.clone() };
        scenarios::all(&c);
        let left = h.take_events();
        assert!(left.is_empty(), "events were left in the first app after the last scenario: {left:?}");
        let notes = format!("build {:?}\n{}", corpus.install().build_id(), inp.describe(&norm));
        std::fs::write(out.join("inputs.txt"), notes).unwrap();
    }));
    drop(sb);
    let changed = sandbox::Listing::of(&real).changes(&before);
    assert!(changed.is_empty(), "written outside the sandbox: {changed:#?}");
    if let Err(panic) = run {
        std::panic::resume_unwind(panic);
    }
    let _ = std::fs::remove_dir_all(&sandbox_root);
}
