//! Which model moves with an animation graph or a skeleton. The models name both; the files themselves
//! often lie in other folders and under other names.

use std::sync::Arc;

use s2_model::Model;
use s2_vpk::Layers;

/// Where models that heroes and their helpers use lie.
const FOLDERS: [&str; 4] = ["models/heroes_", "models/abilities/", "models/npc/", "models/npc_units/"];

struct Moved {
    model: String,
    graphs: Vec<String>,
    skeletons: Vec<String>,
}

/// Every model that names a skeleton.
#[derive(Default)]
pub struct AnimModels(Vec<Moved>);

fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.split('.').next().unwrap_or(file)
}

impl AnimModels {
    pub fn read(layers: &Arc<Layers>) -> Self {
        let wanted = |p: &&str| p.ends_with(".vmdl_c") && FOLDERS.iter().any(|f| p.starts_with(f));
        let paths: Vec<&str> = layers.entries().map(|(_, e)| e.path()).filter(wanted).collect();
        let one = |p: &&str| {
            let bytes = layers.read(p).ok()?;
            let m = Model::parse(&bytes).ok()?;
            let skeletons: Vec<String> = m.nm_skeletons().ok()?.iter().map(|s| s.to_lowercase()).collect();
            let graphs = m.anim_graphs().unwrap_or_default().into_iter().map(|g| g.graph.to_lowercase()).collect();
            (!skeletons.is_empty()).then(|| Moved { model: p.to_string(), graphs, skeletons })
        };
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        std::thread::scope(|s| {
            let parts: Vec<_> =
                paths.chunks(paths.len().div_ceil(threads).max(1)).map(|c| s.spawn(move || c.iter().filter_map(one).collect::<Vec<_>>())).collect();
            Self(parts.into_iter().filter_map(|t| t.join().ok()).flatten().collect())
        })
    }

    /// Of the models that fit, one that a graph moves, then the one called `name`.
    fn best(&self, name: &str, fits: impl Fn(&Moved) -> bool) -> Option<&str> {
        self.0.iter().filter(|m| fits(m)).min_by_key(|m| (m.graphs.is_empty(), stem(&m.model) != name, &m.model)).map(|m| m.model.as_str())
    }

    pub fn of_skeleton(&self, skeleton: &str) -> Option<&str> {
        let skeleton = skeleton.to_lowercase();
        self.best(stem(&skeleton), |m| m.skeletons.contains(&skeleton))
    }

    /// The model a graph of `skeleton` moves: the hero's own for all graphs of the hero.
    pub fn of_graph(&self, graph: &str, skeleton: &str) -> Option<&str> {
        let (graph, skeleton) = (graph.trim_end_matches("_c").to_lowercase(), skeleton.to_lowercase());
        let hero = graph.split_once(".vnmgraph+").map(|(_, v)| format!("{}{v}", dl_data::newest().paths.animation.hero_graph));
        let name = hero.as_deref().and_then(|h| h.rsplit('+').next()).map_or("", stem);
        let plays = |g: &str| self.best(name, |m| m.skeletons.contains(&skeleton) && m.graphs.iter().any(|x| x == g));
        hero.as_deref().and_then(plays).or_else(|| plays(&graph)).or_else(|| self.of_skeleton(&skeleton))
    }

    /// The model that names a hero's main graph, when the graph itself cannot say its skeleton.
    pub fn naming(&self, graph: &str) -> Option<&str> {
        let graph = graph.trim_end_matches("_c").to_lowercase();
        let name = graph.split_once(".vnmgraph+").map_or("", |(_, v)| stem(v));
        self.best(name, |m| m.graphs.contains(&graph))
    }

    /// The graphs a model names.
    pub fn graphs(&self, model: &str) -> &[String] {
        self.0.iter().find(|m| m.model == model).map_or(&[], |m| &m.graphs)
    }

    /// Those of every model.
    pub fn all_graphs(&self) -> impl Iterator<Item = &[String]> {
        self.0.iter().map(|m| m.graphs.as_slice())
    }

    /// The skeletons a model names.
    pub fn skeletons(&self, model: &str) -> &[String] {
        self.0.iter().find(|m| m.model == model).map_or(&[], |m| &m.skeletons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hero_gets_its_own_model() {
        let moved = |model: &str, graphs: &[&str], skeletons: &[&str]| Moved {
            model: model.into(),
            graphs: graphs.iter().map(|g| format!("animgraphs/animgraph2/hero/{g}.vnmgraph")).collect(),
            skeletons: skeletons.iter().map(|s| s.to_string()).collect(),
        };
        let all = AnimModels(vec![
            moved("m/ice/ice.vmdl_c", &["hero.vnmgraph+ice", "hero_ui.vnmgraph+ice"], &["m/ice/maya/ice.vnmskel"]),
            moved("m/goo/goo.vmdl_c", &["hero.vnmgraph+goo_v1"], &["m/ice/maya/ice.vnmskel"]),
            // An old model beside the skeleton that nothing plays on.
            moved("m/old/old.vmdl_c", &[], &["m/old/old.vnmskel"]),
            moved("m/new/new.vmdl_c", &["hero.vnmgraph+new"], &["m/old/old.vnmskel"]),
            // The menu graph of another hero, by mistake, and a test model.
            moved("m/cat/cat.vmdl_c", &["hero.vnmgraph+cat", "hero_ui.vnmgraph+frank"], &["m/cat/cat.vnmskel"]),
            moved("m/cat/cat_wip.vmdl_c", &["hero.vnmgraph+cat", "hero_ui.vnmgraph+cat"], &["m/cat/cat.vnmskel"]),
        ]);
        let of = |g: &str, s: &str| all.of_graph(&format!("animgraphs/animgraph2/hero/{g}.vnmgraph_c"), s);
        assert_eq!(of("hero_ui.vnmgraph+ice", "m/ice/maya/ice.vnmskel"), Some("m/ice/ice.vmdl_c"));
        assert_eq!(of("hero.vnmgraph+Goo_v1", "m/ice/maya/ice.vnmskel"), Some("m/goo/goo.vmdl_c"));
        assert_eq!(all.of_skeleton("m/ice/maya/ice.vnmskel"), Some("m/ice/ice.vmdl_c"));
        assert_eq!(all.of_skeleton("m/old/old.vnmskel"), Some("m/new/new.vmdl_c"));
        assert_eq!(of("hero_ui.vnmgraph+cat", "m/cat/cat.vnmskel"), Some("m/cat/cat.vmdl_c"));
        // A helper's graph that no model names goes by its skeleton.
        assert_eq!(of("hero_aim.vnmgraph+bird", "m/cat/cat.vnmskel"), Some("m/cat/cat.vmdl_c"));
        assert_eq!(all.of_skeleton("m/none.vnmskel"), None);
        let naming = |g: &str| all.naming(&format!("animgraphs/animgraph2/hero/{g}.vnmgraph_c"));
        assert_eq!((naming("hero.vnmgraph+cat"), naming("hero.vnmgraph+none")), (Some("m/cat/cat.vmdl_c"), None));
        assert_eq!(all.skeletons("m/goo/goo.vmdl_c"), ["m/ice/maya/ice.vnmskel"]);
    }
}
