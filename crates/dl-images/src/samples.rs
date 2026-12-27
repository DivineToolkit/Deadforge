//! A few files to picture each folder of a folder with: its main model, else pictures.

use std::collections::HashMap;

/// Not worth showing: maps of a material that aren't its colors.
fn dull(p: &str) -> bool {
    [
        "normal",
        "_rough",
        "_ao_",
        "_mask",
        "metal",
        "_orm",
        "_height",
        "_trans",
        "_selfillum",
        "_vmorf",
        "cubemap",
        "lightmap",
        "_noise",
        "_tint",
        "/default/",
        "/dev/",
        "vtex_test",
    ]
    .iter()
    .any(|x| p.contains(x))
}

/// Files with what ranks them, best first.
type Ranked = Vec<((u8, u64), String)>;

pub struct Samples {
    prefix: String,
    files: HashMap<String, Ranked>,
    models: HashMap<String, ((usize, u64), String)>,
}

impl Samples {
    /// For the folders in `dir` (empty = the top).
    pub fn of(dir: &str) -> Self {
        let prefix = if dir.is_empty() { String::new() } else { format!("{}/", dir.trim_matches('/')) };
        Samples { prefix, files: HashMap::new(), models: HashMap::new() }
    }

    /// Takes one file into account.
    pub fn see(&mut self, p: &str, size: u64) {
        let Some((name, rest)) = p.strip_prefix(&self.prefix).and_then(|r| r.split_once('/')) else { return };
        let depth = rest.matches('/').count();
        let what = if p.ends_with(".vmdl_c") {
            // The biggest model near the top pictures the folder best; not for a folder of folders.
            let key = (depth, u64::MAX - size);
            let better = self.models.get(name).is_none_or(|(k, _)| key < *k);
            if depth <= 1 && better && !p.contains("gib") && !p.contains("ragdoll") {
                self.models.insert(name.to_string(), (key, p.to_string()));
            }
            1
        } else if p.ends_with(".vtex_c") && !dull(p) {
            u8::from(!p.contains("_color") && !p.contains("/images/")) * 2
        } else if p.ends_with(".vpcf_c") {
            3
        } else if p.ends_with(".vmat_c") && !dull(p) {
            4
        } else {
            return;
        };
        let key = (what + 5 * depth.min(8) as u8, u64::MAX - size);
        let v = self.files.entry(name.to_string()).or_default();
        if v.iter().any(|x| x.1 == p) {
            return;
        }
        if v.len() < 4 || v[3].0 > key {
            v.truncate(3);
            v.push((key, p.to_string()));
            v.sort();
        }
    }

    /// Each folder with its files, the best first.
    pub fn into_map(self) -> HashMap<String, Vec<String>> {
        let mut out: HashMap<String, Vec<String>> = self.files.into_iter().map(|(k, v)| (k, v.into_iter().map(|x| x.1).collect())).collect();
        for (name, (_, p)) in self.models {
            out.insert(name, vec![p]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_pictures_its_folder_else_its_colour_textures_do() {
        let mut s = Samples::of("models/");
        for (p, size) in [
            ("models/a/a.vmdl_c", 10),
            ("models/a/a_color.vtex_c", 90),
            ("models/b/b_normal.vtex_c", 90),
            ("models/b/small_color.vtex_c", 1),
            ("models/b/big_color.vtex_c", 2),
            ("models/b/other.vtex_c", 99),
            ("sounds/c/c.vmdl_c", 1),
        ] {
            s.see(p, size);
        }
        let got = s.into_map();
        assert_eq!(got.len(), 2);
        assert_eq!(got["a"], ["models/a/a.vmdl_c"]);
        assert_eq!(got["b"], ["models/b/big_color.vtex_c", "models/b/small_color.vtex_c", "models/b/other.vtex_c"]);
    }
}
