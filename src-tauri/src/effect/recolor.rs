//! Effects as the Recolor page shows them: before its changes, or in colours nobody applied yet.

use std::collections::{HashSet, VecDeque};

use super::*;
use crate::particle_edit::{before_look, Recolor};

/// Open at once: one before, one after, the one that takes its place, and a small picture.
const MOST: usize = 4;

/// The effects that play beside that of the Effects page, the oldest first.
#[derive(Default)]
pub struct Beside(Mutex<VecDeque<(u32, Arc<Session>)>>);

impl Beside {
    pub(super) fn get(&self, id: u32) -> Option<Arc<Session>> {
        held(&self.0).iter().find(|(i, _)| *i == id).map(|(_, s)| s.clone())
    }

    pub(super) fn close(&self, id: u32) {
        held(&self.0).retain(|(i, _)| *i != id);
    }

    fn keep(&self, id: u32, session: Session) {
        let mut all = held(&self.0);
        all.push_back((id, Arc::new(session)));
        while all.len() > MOST {
            all.pop_front();
        }
    }
}

/// Which colours an effect has.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    /// With every edit, as it is packed.
    Now,
    /// Without what the Recolor page did.
    Before,
    /// As if this were applied.
    With(Recolor),
}

struct Painted {
    now: Arc<Now>,
    edits: Edits,
    colors: Colors,
    /// The files that `Colors::With` changes.
    paths: HashSet<String>,
}

impl Files for Painted {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        if matches!(self.colors, Colors::Now) || !path.ends_with(".vpcf_c") {
            return self.now.read(path);
        }
        let bytes = before_look(&self.now.view, path, &self.edits).or_else(|_| self.now.read(path))?;
        match &self.colors {
            // A file that cannot be recolored keeps its colours in the game too.
            Colors::With(r) if self.paths.contains(path) => Ok(dl_vfx::recolor_vpcf(&bytes, |c| r.apply(c)).map_or(bytes, |p| p.bytes)),
            _ => Ok(bytes),
        }
    }

    fn has(&self, path: &str) -> bool {
        self.now.has(path)
    }
}

fn painted(state: &AppState, now: Arc<Now>, colors: Colors, paths: Vec<String>) -> Result<Arc<Painted>, String> {
    Ok(Arc::new(Painted { now, edits: layers(state)?.1, colors, paths: paths.into_iter().collect() }))
}

/// Like [`effect_tree`], for the effect before what the Recolor page did.
#[tauri::command(async)]
pub fn effect_recolor_tree(path: String, state: State<AppState>) -> Result<Tree, String> {
    let files = painted(&state, ready(&state, false)?.files, Colors::Before, Vec::new())?;
    let root = dl_effect::tree(&path, &*files)?;
    let (uses, uses_fault) = match scripts(&state) {
        Ok(s) => (driving::uses(s.iter(), &path), None),
        Err(e) => (Vec::new(), Some(e)),
    };
    Ok(Tree { root, uses, uses_fault })
}

/// Like [`effect_open_together`], in other colours and beside what plays; `paths` are the files that get them. Without the
/// game's random numbers it plays with others.
#[tauri::command(async)]
pub fn effect_recolor_open(
    path: String,
    part: Vec<usize>,
    by: Option<driving::Use>,
    colors: Colors,
    paths: Vec<String>,
    state: State<AppState>,
) -> Result<Opened<JointInfo>, String> {
    let r = ready(&state, true)?;
    let files = painted(&state, r.files.clone(), colors, paths)?;
    let (mut hero, body) = self::hero(&state, &r.files, None, by.as_ref()).unzip();
    let open = |on: Option<&Body>| Joint::open_part(&path, &part, files.clone(), r.tables.clone(), r.why.clone(), Role { by: by.as_ref(), on });
    let mut joint = open(body.flatten().as_ref())?;
    if let Some((other, body)) = (hero.is_none() && joint.wants_hero()).then(|| stand_in(&state, &r.files, &path)).flatten() {
        joint = open(Some(&body))?;
        hero = Some(other);
    }
    let session = joint.play()?.map(|s| {
        let id = state.effect.count.fetch_add(1, Ordering::Relaxed) + 1;
        state.effect.beside.keep(id, s);
        id
    });
    Ok(Opened { session, hero, info: joint.info })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, open, Files as Game};

    const HAT: &str = "particles/hat.vpcf_c";
    const OTHER: &str = "particles/other.vpcf_c";

    fn start() -> (Game, Harness) {
        let f = Game::new();
        f.game(vec![(HAT.into(), effect([200, 40, 0])), (OTHER.into(), effect([200, 40, 0]))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        (f, h)
    }

    fn blue() -> Value {
        json!({ "mode": "pick", "color": [0, 0, 200], "keepBrightness": false })
    }

    fn color(h: &Harness, path: &str, colors: Value) -> Option<[u8; 3]> {
        let state = h.state();
        let now = ready(&state, true).unwrap().files;
        let files = painted(&state, now, serde_json::from_value(colors).unwrap(), vec![HAT.into()]).unwrap();
        let bytes = files.read(path).unwrap();
        dl_vfx::scan_vpcf(&bytes).unwrap().first().map(|s| s.rgb)
    }

    #[test]
    fn an_effect_is_read_before_its_recolor_with_it_and_with_one_not_applied() {
        let (_f, h) = start();
        let green = json!({ "with": { "mode": "pick", "color": [0, 200, 0], "keepBrightness": false } });
        assert_eq!(color(&h, HAT, json!("now")), Some([200, 40, 0]));
        edit(&h, "vfx_apply", json!({ "paths": [HAT], "recolor": blue() })).ok();
        assert_eq!(color(&h, HAT, json!("now")), Some([0, 0, 200]));
        assert_eq!(color(&h, HAT, json!("before")), Some([200, 40, 0]));
        assert_eq!(color(&h, HAT, green.clone()), Some([0, 200, 0]));
        assert_eq!(color(&h, OTHER, green), Some([200, 40, 0]), "only the files that are named");
    }

    #[test]
    fn a_hidden_effect_is_whole_before_it_was_hidden() {
        let (_f, h) = start();
        edit(&h, "vfx_hide", json!({ "paths": [HAT] })).ok();
        let state = h.state();
        let emitters = |colors: Colors| {
            let files = painted(&state, ready(&state, true).unwrap().files, colors, Vec::new()).unwrap();
            s2_particle::ParticleFile::read(&files.read(HAT).unwrap()).unwrap().system().functions(s2_particle::List::Emitters).len()
        };
        assert_eq!((emitters(Colors::Now), emitters(Colors::Before)), (0, 1));
    }

    #[test]
    fn a_few_play_beside_each_other_and_the_oldest_goes() {
        let (_f, h) = start();
        let play = |colors: Value| {
            let r = h.call("effect_recolor_open", json!({ "path": HAT, "part": [], "by": null, "colors": colors, "paths": [HAT] })).ok().clone();
            r["session"].as_u64().unwrap()
        };
        let runs = |id: u64| matches!(h.call("effect_frames", json!({ "session": id, "from": 0, "count": 1 })), Reply::Raw(_));
        let all: Vec<u64> = (0..=MOST).map(|i| play(if i % 2 == 0 { json!("before") } else { json!({ "with": blue() }) })).collect();
        assert_eq!(all.iter().map(|id| runs(*id)).collect::<Vec<_>>(), [false, true, true, true, true]);
        h.call("effect_close", json!({ "session": all[2] }));
        assert_eq!(all.iter().map(|id| runs(*id)).collect::<Vec<_>>(), [false, true, false, true, true]);
        assert_eq!(h.call("effect_recolor_tree", json!({ "path": HAT })).ok()["path"], HAT);
    }
}
