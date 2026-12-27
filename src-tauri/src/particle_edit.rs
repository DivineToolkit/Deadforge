//! The changed file of one effect, always made in one order: the file below, the editor's changes, colours, hidden.

use std::sync::Arc;

use dl_effect_edit::Saved;
use dl_vfx::heat::Stop;
use serde::{Deserialize, Serialize};

use super::effect_edit::OWN;
use super::error::AppError;
use super::jobs::Progress;
use super::{change, open_archive, view_of, AppState, Blob, Edits, Kind, State, VfxApplied, View};

#[derive(Clone)]
pub struct VfxEdit {
    /// The file with everything made on it.
    pub bytes: Blob,
    /// Colours changed, or the editor's changes when it has no look.
    pub changed: usize,
    /// Colours that could not be written.
    pub skipped: usize,
    pub look: Look,
    pub own: Option<Own>,
}

/// What the effect editor changed.
#[derive(Clone)]
pub struct Own {
    /// The file it began with.
    pub start: Blob,
    /// That file with the changes.
    pub bytes: Blob,
    pub changes: Arc<Saved>,
}

/// What the recolor page did to an effect.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recolor: Option<Recolor>,
    /// Colours over each particle's life, on the recolor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heat: Option<Vec<Stop>>,
    /// Draws nothing in the game.
    #[serde(default)]
    pub hidden: bool,
}

/// The recolor the page shows (same shape as `Recolor` in src/vfx/color.ts).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Recolor {
    Shift {
        t: Shift,
    },
    Pick {
        color: [u8; 3],
        #[serde(rename = "keepBrightness")]
        keep_brightness: bool,
    },
    /// Map every color onto a palette by how hot or cold it is.
    Palette {
        colors: Vec<[u8; 3]>,
        /// "bright" or "warm".
        by: String,
        lo: f64,
        hi: f64,
        #[serde(rename = "keepBrightness")]
        keep_brightness: bool,
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Shift {
    hue: f64,
    sat: f64,
    val: f64,
}

impl Recolor {
    pub fn apply(&self, rgb: [u8; 3]) -> [u8; 3] {
        match self {
            Recolor::Shift { t } => dl_vfx::tweak_rgb(rgb, &dl_vfx::Tweak { hue_shift: t.hue, saturation: t.sat, brightness: t.val, tint: None }),
            Recolor::Pick { color, keep_brightness } => {
                let (ph, ps, pv) = dl_vfx::rgb_to_hsv(*color);
                let (_, _, v) = dl_vfx::rgb_to_hsv(rgb);
                dl_vfx::hsv_to_rgb(ph, ps, if *keep_brightness { v } else { pv })
            }
            Recolor::Palette { colors, by, lo, hi, keep_brightness } => dl_vfx::palette_rgb(rgb, colors, by == "warm", *lo, *hi, *keep_brightness),
        }
    }
}

impl Look {
    pub fn is_none(&self) -> bool {
        *self == Look::default()
    }
}

/// What the edits of an effect lie on.
pub struct Under {
    pub bytes: Blob,
    /// A copy of the mod's own that only an edit holds: it stays also when nothing is changed.
    pub is_made: bool,
}

impl Under {
    pub fn of(view: &View, path: &str, edit: Option<&VfxEdit>) -> Result<Under, String> {
        match (view.below(Kind::Particle, path), edit.and_then(|e| e.own.as_ref())) {
            (Ok(bytes), _) => Ok(Under { bytes, is_made: false }),
            (Err(_), Some(o)) => Ok(Under { bytes: o.start.clone(), is_made: path.starts_with(OWN) }),
            // The bytes of an edit without its start have the colours in them already.
            (Err(e), None) => Err(e.to_string()),
        }
    }
}

impl Own {
    /// `start` with nothing changed yet.
    pub fn none(start: Blob) -> Own {
        Own { changes: Arc::new(Saved::none(&start)), bytes: start.clone(), start }
    }

    /// The editor's changes and nothing else.
    pub fn alone(self) -> VfxEdit {
        VfxEdit { bytes: self.bytes.clone(), changed: self.changes.len(), skipped: 0, look: Look::default(), own: Some(self) }
    }
}

/// The effect as the editor has it: without its recolor, and with what hiding takes out.
pub fn without_look(view: &View, path: &str, edit: Option<&VfxEdit>) -> Result<Blob, String> {
    match edit {
        Some(VfxEdit { own: Some(o), .. }) => Ok(o.bytes.clone()),
        Some(e) if e.look.is_none() => Ok(e.bytes.clone()),
        _ => start_of(view, path, edit),
    }
}

/// The file an edit lies on, or the edit's own when that is all there is.
fn start_of(view: &View, path: &str, edit: Option<&VfxEdit>) -> Result<Blob, String> {
    Under::of(view, path, edit).map(|u| u.bytes).or_else(|e| edit.map(|x| x.bytes.clone()).ok_or(e))
}

/// What the recolor page starts from: the effect with the editor's changes, before any colour.
pub fn before_look(view: &View, path: &str, edits: &Edits) -> Result<Vec<u8>, String> {
    let edit = edits.vfx_edits.get(path);
    let own = edit.and_then(|e| e.own.as_ref()).map(|o| Ok(o.bytes.clone()));
    own.unwrap_or_else(|| start_of(view, path, edit)).map(Vec::from).map_err(|e| format!("{path}: {e}"))
}

impl VfxEdit {
    /// The file made anew over what is `under` it; `None` when nothing is different from that.
    pub fn make(under: &Under, own: Option<Own>, look: Look) -> Result<Option<VfxEdit>, String> {
        let own = own.or_else(|| under.is_made.then(|| Own::none(under.bytes.clone())));
        let mut bytes = own.as_ref().map_or(&under.bytes, |o| &o.bytes).clone();
        let (mut changed, mut skipped, mut same) = (own.as_ref().map_or(0, |o| o.changes.len()), 0, own.is_none());
        if let Some(r) = &look.recolor {
            let p = dl_vfx::recolor_vpcf(&bytes, |c| r.apply(c))?;
            same &= p.changed == 0;
            (bytes, changed, skipped) = (p.bytes.into(), p.changed, p.skipped);
        }
        if let Some(stops) = &look.heat {
            (bytes, changed) = (dl_vfx::heat::heat_vpcf(&bytes, stops)?.0.into(), stops.len());
            same = false;
        }
        if look.hidden {
            let p = dl_vfx::hide_vpcf(&bytes)?;
            // It may draw nothing already.
            if p.changed > 0 {
                (bytes, changed, skipped, same) = (p.bytes.into(), p.changed, p.skipped, false);
            }
        }
        Ok((!same).then_some(VfxEdit { bytes, changed, skipped, look, own }))
    }

    /// Made by the recolor page, not only by the editor.
    pub fn has_look(&self) -> bool {
        self.own.is_none() || !self.look.is_none()
    }

    pub fn applied(&self, path: &str) -> VfxApplied {
        VfxApplied {
            path: path.to_owned(),
            changed: self.changed,
            skipped: self.skipped,
            error: None,
            hidden: self.look.hidden,
            look: self.has_look(),
            own: self.own.as_ref().map(|o| crc32fast::hash(&o.bytes)),
        }
    }
}

/// Hides these effects. One that draws nothing of its own is left as it is.
pub fn hide(state: &State<AppState>, paths: Vec<String>, job: &dyn Progress) -> Result<Vec<VfxApplied>, AppError> {
    let view = view_of(open_archive(state)?, &state.edits());
    let edits = state.edits();
    let shows = |path: &str| {
        let own = edits.vfx_edits.get(path).and_then(|e| e.own.as_ref()).map(|o| o.bytes.clone());
        let bytes = own.map_or_else(|| view.below(Kind::Particle, path).ok(), Some);
        // One that fails says why below.
        bytes.is_none_or(|b| dl_vfx::hide_vpcf(&b).map_or(true, |p| p.changed > 0))
    };
    let (mut some, mut none) = (Vec::new(), Vec::new());
    for path in paths {
        job.go_on(0, 0, &path)?;
        if shows(&path) { &mut some } else { &mut none }.push(path);
    }
    let mut out = set_look(state, some, job, |l| l.hidden = true)?;
    out.extend(none.iter().map(|p| VfxApplied::none(p)));
    Ok(out)
}

const GONE: &str = "Neither the game nor your mod has this effect any more, so its colours cannot be made anew. Nothing was changed.";
const OLD: &str = "This effect was recolored with an older version of Deadforge. Choose its colour once more, then repeat this. Nothing was changed.";
pub const MEANWHILE: &str = "Something else changed it at the same moment. Try again.";

/// Changes the look of these effects, each by itself: one that fails says why and stays as it was. They are kept all at
/// once at the end, so a job that is stopped changed nothing.
pub fn set_look(state: &State<AppState>, paths: Vec<String>, job: &dyn Progress, set: impl Fn(&mut Look)) -> Result<Vec<VfxApplied>, AppError> {
    let of = state.mod_no();
    let layers = open_archive(state)?;
    let edits = state.edits();
    let view = view_of(layers, &edits);
    let mut made = Vec::with_capacity(paths.len());
    for (i, path) in paths.iter().enumerate() {
        job.go_on(i, paths.len(), path)?;
        made.push(with_look(&view, path, edits.vfx_edits.get(path), &set));
    }
    job.go_on(paths.len(), paths.len(), "")?;
    if !made.iter().any(Result::is_ok) {
        return Ok(paths.iter().zip(made).filter_map(|(p, m)| Some(VfxApplied::failed(p, m.err()?))).collect());
    }
    Ok(change(state, of, |e| Ok(paths.iter().zip(made).map(|(p, m)| keep(e, &edits, p, m)).collect()))?)
}

/// The effect with its look changed by `set`, over what is under it now.
fn with_look(view: &View, path: &str, old: Option<&VfxEdit>, set: impl Fn(&mut Look)) -> Result<Option<VfxEdit>, String> {
    let mut look = old.map(|e| e.look.clone()).unwrap_or_default();
    set(&mut look);
    let under = Under::of(view, path, old);
    if old.is_some() && under.is_err() {
        return Err(GONE.into());
    }
    // An old save holds a recolor only as bytes.
    if old.is_some_and(|e| e.own.is_none() && e.look.is_none()) && look.recolor.is_none() && !look.is_none() {
        return Err(OLD.into());
    }
    VfxEdit::make(&under?, old.and_then(|e| e.own.clone()), look)
}

/// Puts what was made of `path` into the edits `e`, unless it is no longer as it was in `was`.
fn keep(e: &mut Edits, was: &Edits, path: &str, made: Result<Option<VfxEdit>, String>) -> VfxApplied {
    let made = match made {
        Ok(m) => m,
        Err(why) => return VfxApplied::failed(path, why),
    };
    let bytes = |e: &Edits| e.vfx_edits.get(path).map(|x| x.bytes.clone());
    let now = bytes(e);
    // The same effect may be asked for twice.
    if now != bytes(was) && now != made.as_ref().map(|m| m.bytes.clone()) {
        return VfxApplied::failed(path, MEANWHILE.into());
    }
    let applied = made.as_ref().map_or_else(|| VfxApplied::none(path), |m| m.applied(path));
    match made {
        Some(m) => drop(e.vfx_edits.insert(path.to_owned(), m)),
        None if now.is_some() => drop(e.vfx_edits.remove(path)),
        None => {}
    }
    applied
}
