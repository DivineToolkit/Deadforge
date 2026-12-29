//! Who starts the effects that no script names: clips, models, maps, panels, other effects, or nobody that was found.
//! The list is in `starters.txt`.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::written::{points, Row};
use super::Kind;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Starter {
    /// None was found in the files and the code of the game.
    None,
    /// No file of the game names it, nor what starts it: less than having looked for its starter.
    Unnamed,
    /// It hangs below this effect, or the game takes it for that one.
    Like(&'static str),
    By {
        name: &'static str,
        kind: Kind,
        configuration: Option<&'static str>,
        row: Row,
    },
}

static ALL: LazyLock<HashMap<String, Starter>> = LazyLock::new(|| read(include_str!("starters.txt")));

/// Any other line counts before that nothing names the effect.
fn read(text: &'static str) -> HashMap<String, Starter> {
    let (unnamed, other): (Vec<_>, Vec<_>) = text.lines().filter_map(line).flatten().partition(|(_, s)| *s == Starter::Unnamed);
    unnamed.into_iter().chain(other).collect()
}

fn line(l: &'static str) -> Option<Vec<(String, Starter)>> {
    let (word, rest) = l.split_once(' ')?;
    if word == "#" {
        return None;
    }
    let (effect, rest) = rest.split_once(' ')?;
    let one = |s| Some(vec![(effect.to_owned(), s)]);
    let folder = |s: Starter| Some(rest.split(' ').map(|n| (format!("{effect}/{n}").trim_start_matches('/').to_owned(), s.clone())).collect());
    let kind = match word {
        "none" => return folder(Starter::None),
        "unnamed" => return folder(Starter::Unnamed),
        "child" | "instead" => return one(Starter::Like(rest)),
        "clip" => Kind::Clip,
        "model" => Kind::Model,
        "map" => Kind::Map,
        "panel" => Kind::Panel,
        "code" => Kind::Code,
        "surface" => Kind::BulletImpact,
        "modifier" => Kind::Modifier,
        _ => return None,
    };
    let (name, rest) = rest.split_once(' ')?;
    let (configuration, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    one(Starter::By { name, kind, configuration: Some(configuration).filter(|c| *c != "-"), row: points(rest)? })
}

/// For the compiled effect at `path`.
pub(super) fn of(path: &str) -> Option<&'static Starter> {
    let name = path.to_ascii_lowercase();
    ALL.get(name.trim_end_matches("_c").trim_end_matches(".vpcf").trim_start_matches("particles/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_looked_into_counts_before_that_nothing_names_it() {
        for text in ["none a b c\nchild a/d a/e\nunnamed a b d f", "unnamed a b d f\nnone a b c\nchild a/d a/e"] {
            let all = read(text);
            let of = |e: &str| all[e].clone();
            assert_eq!([of("a/b"), of("a/c"), of("a/d"), of("a/f")], [Starter::None, Starter::None, Starter::Like("a/e"), Starter::Unnamed]);
        }
    }

    #[test]
    fn every_line_is_understood_and_leads_somewhere() {
        for l in include_str!("starters.txt").lines().filter(|l| !l.starts_with('#')) {
            assert!(line(l).is_some(), "{l}");
        }
        assert_eq!(ALL.values().filter(|s| **s == Starter::None).count(), 1995);
        assert_eq!(ALL.values().filter(|s| **s == Starter::Unnamed).count(), 5814);
        assert_eq!(of("particles/impact_concrete_cheap.vpcf_c"), Some(&Starter::None), "one in no folder");
        for (from, s) in ALL.iter() {
            let mut at = s;
            for _ in 0..super::super::STEPS {
                let Starter::Like(other) = at else { break };
                let Some(next) = ALL.get(*other) else { break };
                at = next;
            }
            assert!(!matches!(at, Starter::Like(o) if ALL.contains_key(*o)), "{from} goes too far");
            assert!(s == at || !matches!(at, Starter::None | Starter::Unnamed), "{from} hangs below nothing that starts");
        }
    }
}
