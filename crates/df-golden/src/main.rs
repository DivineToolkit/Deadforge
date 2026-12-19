//! `df-golden manifest <run>` writes `<run>/manifest.txt`.
//! `df-golden compare [--values] [--covered] <old run> <new run>` exits 1 if any file is different;
//! `--values` lets KV3 number widths, constants and array kinds differ; `--covered` compares only
//! the files the old run has and counts the rest.

use std::path::Path;
use std::process::ExitCode;

use df_golden::{compare_covered, compare_runs, manifest, manifest_text, Rule, Summary, Verdict};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["manifest", run] => write_manifest(Path::new(run)),
        ["compare", rest @ ..] if rest.len() >= 2 && rest[..rest.len() - 2].iter().all(|f| ["--values", "--covered"].contains(f)) => {
            let (flags, runs) = rest.split_at(rest.len() - 2);
            let rule = if flags.contains(&"--values") { Rule::Values } else { Rule::Strict };
            compare(Path::new(runs[0]), Path::new(runs[1]), rule, flags.contains(&"--covered"))
        }
        _ => {
            eprintln!("usage: df-golden manifest <run> | df-golden compare [--values] [--covered] <old run> <new run>");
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

fn compare(old: &Path, new: &Path, rule: Rule, covered: bool) -> ExitCode {
    let run = if covered { compare_covered(old, new, rule) } else { compare_runs(old, new, rule).map(|r| (r, 0)) };
    let (results, extra) = match run {
        Ok(x) => x,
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
            Verdict::Skipped(why) => println!("skipped    {path}: {why}"),
        }
    }
    let skipped = if summary.skipped > 0 { format!(", {} skipped", summary.skipped) } else { String::new() };
    println!("{} identical, {} equivalent, {} different{skipped}", summary.identical, summary.equivalent, summary.different);
    if covered {
        println!("{extra} files only in the new run, not compared");
    }
    if results.is_empty() {
        eprintln!("no files were compared; check the run folders");
    }
    if summary.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
