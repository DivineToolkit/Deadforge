//! Parts to put into an effect: new ones of a class, and those other effects have.

use s2_kv3::{Node, Val, WireType};
use s2_particle::schema::schema;
use s2_particle::typed::Part;
use s2_particle::List;
use serde::Serialize;

use crate::op::{On, PartData};
use crate::refusal::{part_name, Refusal, Why};
use crate::view::{views, FieldView};
use crate::Session;

/// A class the game takes in a list: a part that sets nothing yet, or a common one with values to start from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NewPart {
    pub class: &'static str,
    pub name: String,
    /// It has values, and `name` says what it then does.
    pub is_common: bool,
    pub part: PartData,
}

pub(crate) fn blank(class: &str) -> Option<Part> {
    let name = Node::new(WireType::String, Val::String(class.to_owned()));
    Part::from_node(Node::new(WireType::Object, Val::Object(vec![("_class".to_owned(), name)]))).ok()
}

impl Session {
    /// Every class the game would take in `list` of this emitter, by name. Those it has replaced are left out.
    pub fn addable(&self, list: List) -> Vec<NewPart> {
        let mut file = self.file().clone();
        // The schema also holds classes that others are built on; only these have an instance.
        let real = |c: &s2_particle::schema::Class| c.dump_defaults && ["C_OP_", "C_INIT_"].iter().any(|p| c.name.starts_with(p));
        let fits = schema().classes.iter().filter(|c| c.list == Some(list) && c.is_function() && !c.obsolete && c.replacement.is_none() && real(c));
        let mut all: Vec<NewPart> = fits
            .filter_map(|c| {
                let part = blank(c.name)?;
                let at = file.insert_part(list, usize::MAX, &part).ok()?;
                file.remove_function(list, at).ok()?;
                Some(NewPart { class: c.name, name: part_name(c.name), is_common: false, part: PartData(part) })
            })
            .collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    /// The settings a part would have in `list` of this emitter; refused where the game would not take it.
    pub fn part_fields(&self, list: List, part: &PartData) -> Result<Vec<FieldView>, Refusal> {
        let mut file = self.file().clone();
        let not = |e, file: &_| Why::value(&e, None, file).refuse(&format!("“{}” cannot be added here.", part.name()));
        let at = file.insert_part(list, usize::MAX, &part.0).map_err(|e| not(e, self.file()))?;
        let o = file.function_mut(list, at).map_err(|e| not(e, self.file()))?;
        Ok(views(o.as_ref(), |_| false))
    }

    /// A part or child as it is stored, to put into another effect.
    pub fn part(&self, on: &On) -> Result<PartData, Refusal> {
        let not = |w: Why| w.refuse("The part was not taken.");
        on.check(self.file()).map_err(not)?;
        let system = self.file().system();
        let part = match on {
            On::System => return Err(not(Why::stale("an emitter is no part"))),
            On::Part { list, index, .. } => system.functions(*list).get(*index).and_then(|e| e.function()).map(|f| f.part()),
            On::Child { index, .. } => system.children().iter().find(|c| c.index == *index).map(|c| c.part()),
        };
        let part = part.ok_or_else(|| not(Why::stale("not there")))?;
        part.map(PartData).map_err(|e| not(Why::value(&e, None, self.file())))
    }
}
