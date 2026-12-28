//! Which hero an effect belongs to, and which are tries, told as the Effects page tells it (`effectHeroes` and `isTest` in src/effects/list.ts).

use std::collections::{BTreeMap, HashMap, HashSet};

/// The folder of the effects this app made; the one below it has the name of the effect it began with.
const MADE: &str = "particles/deadforge/";

/// Folders many heroes share, where a file starts with the name of its hero.
const LOOSE: [&str; 5] = ["particles/abilities", "particles/generic", "particles/hideout", "particles/status_fx", "particles/weapon_fx/tracers"];

/// Effects of others that start with a hero's code name.
const OTHERS: [&str; 4] = ["ghost_of_", "ghost_soldier_", "ghost_box_", "ghost_fire"];

/// Whose effects are whose, by the heroes' code names.
#[derive(Debug, Default)]
pub struct Owners {
    /// Code names and the names players know.
    names: BTreeMap<String, String>,
    /// The code name of each name players know, as a folder has it.
    folders: HashMap<String, String>,
    /// Older code names that files still go by.
    old: HashMap<String, String>,
    /// The one hero whose abilities name an effect.
    named: HashMap<String, Option<String>>,
    /// Effects listed even when their names are those of tries.
    kept: HashSet<String>,
}

/// A name as a folder has it: letters and digits.
fn plain(name: &str) -> String {
    name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

/// `hat_v2` -> `hat`.
fn without_version(name: &str) -> &str {
    name.rsplit_once("_v").filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map_or(name, |(n, _)| n)
}

/// Whether a code name or a path is of the developers' own tries.
fn is_try(name: &str) -> bool {
    const TRIES: [&str; 8] = ["test", "tests", "debug", "dev", "template", "dummy", "targetdummy", "genericperson"];
    let ends = |rest: &str| rest.is_empty() || rest.starts_with(|c: char| c == '.' || c.is_ascii_digit());
    name.to_lowercase().split(['/', '_']).any(|w| TRIES.iter().any(|t| w.strip_prefix(t).is_some_and(ends)))
}

impl Owners {
    pub fn new(names: BTreeMap<String, String>, old: HashMap<String, String>) -> Owners {
        let names: BTreeMap<_, _> = names.into_iter().filter(|(code, _)| !is_try(code)).collect();
        let mut folders = HashMap::new();
        for (code, name) in &names {
            folders.entry(plain(name)).or_insert_with(|| code.clone());
        }
        Owners { names, folders, old, named: HashMap::new(), kept: HashSet::new() }
    }

    /// An ability of `heroes` names these effects.
    pub fn ability(&mut self, heroes: &[String], effects: &[String]) {
        self.keep(effects.iter().cloned());
        for hero in heroes {
            for path in effects {
                let one = self.names.contains_key(hero) && self.named.get(path).is_none_or(|h| h.as_ref().is_some_and(|h| self.same(h, hero)));
                self.named.insert(path.clone(), one.then(|| hero.clone()));
            }
        }
    }

    /// These stay listed, whatever their names.
    pub fn keep(&mut self, effects: impl IntoIterator<Item = String>) {
        self.kept.extend(effects);
    }

    /// A try of the developers that no ability names.
    pub fn is_internal(&self, path: &str) -> bool {
        is_try(path) && !self.kept.contains(path)
    }

    /// Two code names of one hero.
    fn same(&self, a: &str, b: &str) -> bool {
        a == b || self.names.get(a).is_some_and(|n| self.names.get(b) == Some(n))
    }

    /// The hero a folder is called after, by any name their files go by.
    fn called(&self, folder: &str) -> Option<&str> {
        // Effects many share, not the hero of that code name.
        if folder == "generic" {
            return None;
        }
        let name = without_version(folder);
        let code = self.old.get(name).map_or(name, String::as_str);
        let known = self.names.get_key_value(code).map(|(code, _)| code.as_str());
        known.or_else(|| self.folders.get(&plain(name)).map(String::as_str))
    }

    /// The code name of the hero the effect at `path` belongs to: by its folders, else by the abilities that
    /// name it, else by the start of its own name where heroes share a folder.
    pub fn of(&self, path: &str) -> Option<&str> {
        let lower = path.to_lowercase();
        let (folder, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
        let found = if lower.starts_with(MADE) {
            folder.rsplit('/').next().filter(|f| !OTHERS.iter().any(|o| f.starts_with(o))).and_then(|f| self.called(f.split('_').next()?))
        } else {
            folder.split('/').find_map(|f| self.called(f))
        };
        let named = || match self.named.get(path) {
            Some(hero) => hero.as_deref(),
            None if LOOSE.contains(&folder) => self.called(file.split_once('_')?.0),
            None => None,
        };
        found.or_else(named)
    }

    /// The first of `heroes` the effect at `path` belongs to.
    pub fn among(&self, path: &str, heroes: &[String]) -> Option<String> {
        let of = self.of(path)?;
        heroes.iter().find(|h| self.same(of, h)).cloned()
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Ability {
        heroes: Vec<String>,
        effects: Vec<String>,
    }

    /// The page tests read the same file, so both pages tell heroes alike.
    #[derive(Deserialize)]
    struct Case {
        names: BTreeMap<String, String>,
        old: HashMap<String, String>,
        abilities: Vec<Ability>,
        of: BTreeMap<String, Option<String>>,
        internal: BTreeMap<String, bool>,
    }

    #[test]
    fn an_effect_belongs_to_the_hero_the_effects_page_says() {
        let case: Case = serde_json::from_str(include_str!("../../../tests-js/effect-heroes.json")).unwrap();
        let mut owners = Owners::new(case.names, case.old);
        case.abilities.iter().for_each(|a| owners.ability(&a.heroes, &a.effects));
        for (path, hero) in &case.of {
            assert_eq!(owners.of(path).map(|c| owners.names[c].as_str()), hero.as_deref(), "{path}");
        }
        for (path, internal) in &case.internal {
            assert_eq!(owners.is_internal(path), *internal, "{path}");
        }
        owners.keep(["particles/abilities/hat/debug.vpcf_c".to_owned()]);
        assert!(!owners.is_internal("particles/abilities/hat/debug.vpcf_c"));
        let heroes = ["cap".to_string(), "hat".to_string()];
        assert_eq!(owners.among("particles/abilities/top_hat/a.vpcf_c", &heroes).as_deref(), Some("hat"));
        assert_eq!(owners.among("particles/abilities/top_hat/a.vpcf_c", &heroes[..1]), None);
    }
}
