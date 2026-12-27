//! The animation graphs of a hero. The files say which: the hero's main graph names the graphs it plays, those
//! name more, and the hero's model names its menu graph.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::sync::Arc;

use s2_vpk::Layers;
use serde::Serialize;

use crate::anim::GraphLinks;
use crate::anim_clips::{graph_model, Opened};
use crate::anim_models::AnimModels;

/// The graphs all heroes share: the state there that plays a graph says what it is for.
const BASES: [&str; 2] = ["/hero.vnmgraph+", "/hero_playercontrol.vnmgraph+"];
/// The role of a menu graph, which no other graph plays.
const MENU: &str = "Menu";

#[derive(Debug, Clone, PartialEq)]
pub struct HeroGraph {
    /// The file, `..._c`.
    pub path: String,
    /// Without the hero's name: `hero_ui`, `hero_aim (item)`, `abilityset_idle`.
    pub name: String,
    /// The states of the shared graphs that play it: `Idle`, `HasPath`, `Reload`, ...
    pub roles: Vec<String>,
    /// Moves something of the hero's: a bird, a turret.
    pub helper: bool,
    /// Other heroes that play the same file.
    pub shared: Vec<String>,
}

/// A graph as the page lists it.
#[derive(Debug, Clone, Serialize)]
pub struct AnimGraphRow {
    pub path: String,
    /// `hero_ui`, `hero_melee`, ... (with the variation's suffix, e.g. `hero_aim (ooc)`).
    pub name: String,
    pub edited: usize,
    /// What plays it: `Idle`, `HasPath`, `Reload`, ...
    pub roles: Vec<String>,
    pub helper: bool,
    /// Other heroes a change reaches too.
    pub shared: Vec<String>,
}

/// A hero with an animation graph.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphHero {
    pub variation: String,
    pub skeleton: String,
    /// The model the hero's graph moves, when it exists.
    pub model: Option<String>,
    /// The opened mod changes this hero's model.
    pub in_mod: bool,
}

/// Every hero with an animation graph, one for each main graph. `step` hears how far it is, and stops it on `Break`: `None`.
pub fn heroes(o: &impl Opened, step: impl Fn(usize, usize, &str) -> ControlFlow<()>) -> Option<Vec<GraphHero>> {
    let layers = o.layers();
    let main = dl_data::newest().paths.animation.hero_graph.as_str();
    let hero = |p: &str| p.strip_prefix(main)?.strip_suffix(".vnmgraph_c").map(String::from);
    let paths: Vec<(&str, String)> = layers.entries().filter_map(|(_, e)| Some((e.path(), hero(e.path())?))).collect();
    let mut out = Vec::new();
    for (i, (p, hero)) in paths.iter().enumerate() {
        if step(i, paths.len(), hero).is_break() {
            return None;
        }
        let Ok(b) = layers.read(p) else { continue };
        let Some((skeleton, variation)) = crate::anim::graph_skeleton(&b) else { continue };
        let model = graph_model(o, p, &skeleton);
        let in_mod = model.as_ref().is_some_and(|m| layers.top().entries().iter().any(|e| e.path() == m));
        out.push(GraphHero { variation, skeleton, model, in_mod });
    }
    step(paths.len(), paths.len(), "").is_continue().then_some(out)
}

/// Hero, as the files name them -> the graphs that play clips.
#[derive(Default)]
pub struct AnimGraphs(BTreeMap<String, Vec<HeroGraph>>);

type Links = BTreeMap<String, GraphLinks>;
/// A graph and its role.
type Found = Vec<(String, String)>;

fn variation(graph: &str) -> Option<&str> {
    graph.split_once(".vnmgraph+").map(|(_, v)| v.trim_end_matches(".vnmgraph"))
}

/// The hero something is named after, the longest name when more fit.
fn named<'a>(heroes: &'a BTreeSet<String>, x: &str) -> Option<&'a str> {
    let starts = |h: &&String| x.strip_prefix(h.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('_'));
    heroes.iter().filter(starts).max_by_key(|h| h.len()).map(String::as_str)
}

fn name(heroes: &BTreeSet<String>, graph: &str) -> String {
    let without = |x: &str| named(heroes, x).and_then(|h| x.strip_prefix(h)).unwrap_or(x).trim_start_matches('_').to_string();
    let file = graph.rsplit('/').next().unwrap_or(graph);
    let Some((base, _)) = file.split_once(".vnmgraph+") else { return without(file.trim_end_matches(".vnmgraph")) };
    let extra = without(variation(file).unwrap_or(""));
    if extra.is_empty() {
        base.to_string()
    } else {
        format!("{base} ({extra})")
    }
}

/// `start` and every graph below it that plays clips.
fn walk(links: &Links, start: &str, role: &str, seen: &mut BTreeSet<(String, String)>, out: &mut Found) {
    let mut next = vec![(start.to_string(), role.to_string())];
    while let Some((graph, role)) = next.pop() {
        let Some(g) = links.get(&graph) else { continue };
        if !seen.insert((graph.clone(), role.clone())) {
            continue;
        }
        let base = BASES.iter().any(|b| graph.contains(b));
        for (child, node) in g.graphs.iter().rev() {
            let state = node.rsplit('/').nth(1).filter(|_| base).unwrap_or(&role);
            next.push((child.clone(), state.to_string()));
        }
        if g.clips > 0 {
            out.push((graph, role));
        }
    }
}

impl AnimGraphs {
    pub fn read(layers: &Arc<Layers>, models: &AnimModels) -> Self {
        let folder = dl_data::newest().paths.animation.graphs.as_str();
        let paths: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(|p| p.starts_with(folder) && p.ends_with(".vnmgraph_c")).collect();
        let one = |p: &&str| Some((p.strip_suffix("_c")?.to_string(), crate::anim::graph_links(&layers.read(p).ok()?).ok()?));
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        let links: Links = std::thread::scope(|s| {
            let parts: Vec<_> =
                paths.chunks(paths.len().div_ceil(threads).max(1)).map(|c| s.spawn(move || c.iter().filter_map(one).collect::<Vec<_>>())).collect();
            parts.into_iter().filter_map(|t| t.join().ok()).flatten().collect()
        });
        Self::of(&links, models)
    }

    fn of(links: &Links, models: &AnimModels) -> Self {
        let animation = &dl_data::newest().paths.animation;
        let main = animation.hero_graph.as_str();
        let folder = main.rsplit_once('/').map_or("", |(dir, _)| dir);
        let menu = format!("{folder}/{}.vnmgraph+", animation.menu_graph);
        let heroes: BTreeSet<String> = links.keys().filter(|p| p.starts_with(main)).filter_map(|p| variation(p)).map(String::from).collect();
        let owner = |g: &str| match variation(g) {
            Some(v) => named(&heroes, v),
            None => g.strip_prefix(folder)?.strip_prefix('/')?.split_once('/').and_then(|(dir, _)| heroes.get(dir)).map(String::as_str),
        };
        let mut all = BTreeMap::new();
        for hero in &heroes {
            let own = format!("{main}{hero}.vnmgraph");
            let (mut seen, mut found, mut helpers) = (BTreeSet::new(), Found::new(), Found::new());
            walk(links, &own, "", &mut seen, &mut found);
            let skeleton = links.get(&own).map_or("", |g| g.skeleton.as_str());
            let of_model = models.of_graph(&own, skeleton).map_or(&[][..], |m| models.graphs(m));
            for g in std::iter::once(&format!("{menu}{hero}.vnmgraph")).chain(of_model).filter(|g| g.starts_with(&menu)) {
                walk(links, g, MENU, &mut seen, &mut found);
            }
            // All a helper's model names goes with the one graph that has the hero's name.
            let helper = |graphs: &&[String]| !graphs.iter().any(|g| g.starts_with(main)) && graphs.iter().any(|g| owner(g) == Some(hero));
            for g in models.all_graphs().filter(helper).flatten() {
                walk(links, g, "", &mut seen, &mut helpers);
            }
            let mut list: Vec<HeroGraph> = Vec::new();
            let found = found.into_iter().map(|x| (x, false)).chain(helpers.into_iter().map(|x| (x, true)));
            for ((graph, role), helper) in found {
                let path = format!("{graph}_c");
                let i = list.iter().position(|x| x.path == path).unwrap_or_else(|| {
                    list.push(HeroGraph { path, name: name(&heroes, &graph), roles: vec![], helper, shared: vec![] });
                    list.len() - 1
                });
                if !role.is_empty() && !list[i].roles.contains(&role) {
                    list[i].roles.push(role);
                }
            }
            all.insert(hero.clone(), list);
        }
        let mut players: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (hero, list) in &all {
            list.iter().filter(|g| !g.helper).for_each(|g| players.entry(g.path.clone()).or_default().push(hero.clone()));
        }
        for (hero, list) in &mut all {
            for g in list {
                g.shared = players.get(&g.path).into_iter().flatten().filter(|h| *h != hero).cloned().collect();
            }
        }
        Self(all)
    }

    /// Graphs name some heroes with capitals (`Bookworm`); file paths have none.
    pub fn of_hero(&self, hero: &str) -> &[HeroGraph] {
        self.0.get(&hero.to_lowercase()).map_or(&[], Vec::as_slice)
    }

    /// The graphs of a hero for the page; `edited` counts the changes in one.
    pub fn rows(&self, hero: &str, edited: impl Fn(&str) -> usize) -> Vec<AnimGraphRow> {
        let row = |g: &HeroGraph| AnimGraphRow {
            path: g.path.clone(),
            name: g.name.clone(),
            edited: edited(&g.path),
            roles: g.roles.clone(),
            helper: g.helper,
            shared: g.shared.clone(),
        };
        self.of_hero(hero).iter().map(row).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = "animgraphs/animgraph2/hero/";

    type Graph<'a> = (&'a str, usize, &'a [(&'a str, &'a str)]);

    fn links(graphs: &[Graph]) -> Links {
        let one = |&(g, clips, plays): &Graph| {
            let graphs = plays.iter().map(|(g, node)| (format!("{DIR}{g}.vnmgraph"), node.to_string())).collect();
            (format!("{DIR}{g}.vnmgraph"), GraphLinks { skeleton: String::new(), clips, graphs })
        };
        graphs.iter().map(one).collect()
    }

    #[test]
    fn a_hero_has_the_graphs_its_main_graph_leads_to() {
        let all = AnimGraphs::of(
            &links(&[
                ("hero.vnmgraph+ice", 0, &[("hero_playercontrol.vnmgraph+ice", "Base/PlayerControl/RG")]),
                (
                    "hero_playercontrol.vnmgraph+ice",
                    0,
                    &[("ice/ice_idle", "Move/SM/Idle/RG"), ("ice/ice_idle", "Move/Slide/RG"), ("ice/ice_aims", "Aim/AimAdditive/RG")],
                ),
                ("ice/ice_idle", 2, &[]),
                ("ice/ice_aims", 0, &[("hero_aim.vnmgraph+ice", "Sets/Weapon/RG"), ("hero_aim.vnmgraph+ice_item", "Sets/Item/RG")]),
                ("hero_aim.vnmgraph+ice", 3, &[]),
                // One that leads back does no harm.
                ("hero_aim.vnmgraph+ice_item", 3, &[("ice/ice_aims", "x/y")]),
                ("ice/ice_old", 4, &[]),
                ("hero_ui.vnmgraph+ice", 1, &[]),
                ("hero_ui.vnmgraph+ice_bird", 1, &[]),
                ("hero.vnmgraph+ice_wip", 0, &[("ice/ice_old", "Base/Lift/RG")]),
                ("hero.vnmgraph+goo", 0, &[("hero_playercontrol.vnmgraph+goo", "Base/PlayerControl/RG")]),
                ("hero_playercontrol.vnmgraph+goo", 0, &[("ice/ice_idle", "Move/SM/Idle/RG")]),
            ]),
            &AnimModels::default(),
        );
        let shown = |h: &str| all.of_hero(h).iter().map(|g| format!("{} {} {}", g.name, g.roles.join(","), g.shared.join(","))).collect::<Vec<_>>();
        assert_eq!(shown("Ice"), ["idle Idle,Slide goo", "hero_aim AimAdditive ", "hero_aim (item) AimAdditive ", "hero_ui Menu "]);
        assert_eq!(shown("goo"), ["idle Idle ice"]);
        assert_eq!(shown("ice_wip"), ["old Lift "]);
        assert!(all.of_hero("nobody").is_empty());
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn every_hero_has_its_idle_and_its_runs() {
        let game = s2_testkit::Corpus::open().expect("the game").install().game_vpk();
        let layers = Arc::new(Layers::new(s2_vpk::VpkArchive::open(game).unwrap(), None));
        let models = AnimModels::read(&layers);
        let started = std::time::Instant::now();
        let all = AnimGraphs::read(&layers, &models);
        println!("read in {:?}", started.elapsed());
        let main = dl_data::newest().paths.animation.hero_graph.as_str();
        let heroes = layers.entries().filter(|(_, e)| e.path().starts_with(main)).count();
        assert!(heroes > 40 && all.0.len() == heroes, "{} of {heroes}", all.0.len());
        for (hero, list) in &all.0 {
            let count = |f: fn(&HeroGraph) -> bool| list.iter().filter(|g| f(g)).count();
            println!("{hero}: {} graphs, {} of helpers, {} shared", list.len(), count(|g| g.helper), count(|g| !g.shared.is_empty()));
            for role in ["Idle", "HasPath", "InAir", "Melee"] {
                assert!(list.iter().any(|g| g.roles.iter().any(|r| r == role)), "{hero} has no {role}");
            }
            assert!(list.iter().all(|g| layers.contains(&g.path) && (g.helper || !g.roles.is_empty())), "{hero}");
        }
        let of = |hero: &str, file: &str| all.of_hero(hero).iter().find(|g| g.path.ends_with(file)).cloned().unwrap_or_else(|| panic!("{hero} without {file}"));
        assert_eq!(of("haze", "/haze_abilityset_idle.vnmgraph_c").roles, ["Idle"]);
        // The game's Viscous moves as Kelvin does.
        assert_eq!(of("viscous_v1", "/kelvin_abilityset_idle.vnmgraph_c").shared, ["kelvin"]);
        assert!(of("mcginnis", "/turret.vnmgraph_c").helper && of("vindicta", "+vindicta_bird_02.vnmgraph_c").helper);
        assert!(all.of_hero("haze").iter().all(|g| !g.path.contains("haze_wip")));
    }
}
