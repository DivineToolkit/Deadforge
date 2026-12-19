//! List (and optionally extract) files from a VPK.
//!
//!   cargo run -p dl-vpk --example ls -- <pak01_dir.vpk> [filter] [--extract <out_dir>]

use dl_vpk::VpkArchive;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let extract_to = args.iter().position(|a| a == "--extract").map(|i| {
        let dir = args.get(i + 1).cloned().expect("--extract needs a folder");
        args.drain(i..=i + 1);
        dir
    });

    let Some(path) = args.first() else {
        eprintln!("usage: ls <pak01_dir.vpk> [filter] [--extract <out_dir>]");
        std::process::exit(2);
    };
    let filter = args.get(1).map(String::as_str).unwrap_or("");

    let vpk = VpkArchive::open(path).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1);
    });
    eprintln!("VPK v{}, {} files", vpk.version(), vpk.entries().len());

    let mut n = 0usize;
    for e in vpk.search(filter) {
        n += 1;
        match &extract_to {
            Some(out) => match vpk.extract(e, out) {
                Ok(p) => println!("{} -> {}", e.path, p.display()),
                Err(err) => eprintln!("{}: {err}", e.path),
            },
            None => println!("{:>10}  {}", e.size(), e.path),
        }
    }
    eprintln!("{n} match(es)");
}
