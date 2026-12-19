//! `df-golden manifest <run>` writes `<run>/manifest.txt`.
//! `df-golden compare [--values] <old run> <new run>` exits 1 if any file is different;
//! `--values` lets KV3 number widths, constants and array kinds differ.

use std::path::Path;
use std::process::ExitCode;

use df_golden::{compare_runs, manifest, manifest_text, Rule, Summary, Verdict};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["manifest", run] => write_manifest(Path::new(run)),
        ["compare", old, new] => compare(Path::new(old), Path::new(new), Rule::Strict),
        ["compare", "--values", old, new] => compare(Path::new(old), Path::new(new), Rule::Values),
        _ => {
            eprintln!("usage: df-golden manifest <run> | df-golden compare [--values] <old run> <new run>");
            ExitCode::from(2)
        }
    }
}

fn write_manifest(run: &Path) -> ExitCode {
    match manifest(run) {
        Ok(m) => {
            let text = manifest_text(&m);
            print!("{text}");
            println!("{} files, {} bytes", m.len(), m.iter().map(|e| e.size).sum::<u64>());
            match std::fs::write(run.join("manifest.txt"), text) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}: {e}", run.display());
                    ExitCode::from(2)
                }
            }
        }
        Err(e) => {
            eprintln!("{}: {e}", run.display());
            ExitCode::from(2)
        }
    }
}

fn compare(old: &Path, new: &Path, rule: Rule) -> ExitCode {
    let results = match compare_runs(old, new, rule) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let summary = Summary::of(&results);
    for (path, v) in &results {
        match v {
            Verdict::Identical => {}
            Verdict::Equivalent => println!("equivalent {path}"),
            Verdict::Different(why) => println!("DIFFERENT  {path}: {why}"),
        }
    }
    println!("{} identical, {} equivalent, {} different", summary.identical, summary.equivalent, summary.different);
    if results.is_empty() {
        eprintln!("no files were compared; check the run folders");
    }
    if summary.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
