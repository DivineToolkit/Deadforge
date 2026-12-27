//! Replies made comparable: sorted keys, placeholders for machine paths, data URLs as files.

use serde_json::{Map, Value};

/// Absolute folders and the placeholder each becomes.
pub struct Normaliser {
    places: Vec<(String, &'static str)>,
}

impl Normaliser {
    pub fn new(places: &[(&std::path::Path, &'static str)]) -> Normaliser {
        let mut v: Vec<(String, &'static str)> = places
            .iter()
            .map(|(p, n)| (p.display().to_string().replace('\\', "/").to_ascii_lowercase().trim_end_matches('/').to_string(), *n))
            .filter(|(p, _)| !p.is_empty())
            .collect();
        // Longest first, so a folder inside another gets its own name.
        v.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        Normaliser { places: v }
    }

    /// A string with each known folder replaced and its separators made `/`.
    pub fn text(&self, s: &str) -> String {
        let s = s.strip_prefix(r"\\?\").unwrap_or(s);
        let flat = s.replace('\\', "/");
        let lower = flat.to_ascii_lowercase();
        for (p, name) in &self.places {
            if let Some(i) = lower.match_indices(p.as_str()).map(|(i, _)| i).find(|&i| ends_a_component(&lower[i + p.len()..])) {
                let head = self.text(&flat[..i]);
                let rest = self.text(&flat[i + p.len()..]);
                return aside_names(&imports(&temp_names(&format!("{head}{name}{rest}"))));
            }
        }
        aside_names(s)
    }

    /// `v` with sorted keys and placeholders; data URLs go to `side` and leave their index.
    pub fn value(&self, v: &Value, side: &mut Vec<Vec<u8>>) -> Value {
        match v {
            Value::String(s) => match data_url(s) {
                Some(bytes) => {
                    side.push(bytes);
                    Value::String(format!("data-url #{}", side.len()))
                }
                None => Value::String(self.text(s)),
            },
            Value::Array(a) => Value::Array(a.iter().map(|x| self.value(x, side)).collect()),
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                let mut out = Map::new();
                for k in keys {
                    let name = self.text(k);
                    let v = self.value(&m[k], side);
                    assert!(out.insert(name.clone(), v).is_none(), "two keys give the same key {name:?}");
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }
}

/// True when `rest` cannot continue a file name component.
fn ends_a_component(rest: &str) -> bool {
    let mut c = rest.chars();
    match c.next() {
        None => true,
        Some('.') => !c.next().is_some_and(char::is_alphanumeric),
        Some(x) => !(x.is_alphanumeric() || x == '_' || x == '-'),
    }
}

/// A save set aside is `<stem>_<16 hex digits of its VPK's path>.aside<n>`: the digits change with the machine.
pub fn aside_names(s: &str) -> String {
    let hash = s.find(".aside").and_then(|i| s.get(i.checked_sub(17)?..i));
    match hash.filter(|h| h.strip_prefix('_').is_some_and(|h| h.chars().all(|x| x.is_ascii_hexdigit()))) {
        Some(h) => s.replace(h, "_HASH"),
        None => s.to_string(),
    }
}

/// Names the app makes from the clock: `drop-<nanos>.ext`.
fn temp_names(s: &str) -> String {
    let Some(i) = s.find("drop-") else { return s.to_string() };
    let digits = s[i + 5..].chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return s.to_string();
    }
    format!("{}drop-<n>{}", &s[..i], &s[i + 5 + digits..])
}

/// The folder of an opened zip, `<stem>_<8 hex digits of the zip's path>`, without the digits: they change with the machine.
pub fn import_name(c: &str) -> String {
    match c.rsplit_once('_') {
        Some((stem, h)) if h.len() == 8 && h.chars().all(|x| x.is_ascii_hexdigit()) => format!("{stem}_ID"),
        _ => c.to_string(),
    }
}

fn imports(s: &str) -> String {
    const IN: &str = "/imports/";
    let Some(i) = s.find(IN).map(|i| i + IN.len()) else { return s.to_string() };
    let end = s[i..].find('/').map_or(s.len(), |n| i + n);
    format!("{}{}{}", &s[..i], import_name(&s[i..end]), &s[end..])
}

fn data_url(s: &str) -> Option<Vec<u8>> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let rest = s.strip_prefix("data:")?;
    let (_, b64) = rest.split_once(";base64,")?;
    STANDARD.decode(b64).ok()
}

/// Pretty JSON with a final newline.
pub fn to_text(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).unwrap();
    s.push('\n');
    s
}

#[test]
fn paths_become_placeholders_with_forward_slashes() {
    let n = Normaliser::new(&[(std::path::Path::new(r"C:\Temp\box"), "<sandbox>"), (std::path::Path::new(r"D:\Steam\Deadlock"), "<game>")]);
    assert_eq!(n.text(r"C:\Temp\box\out\pak01_dir.vpk"), "<sandbox>/out/pak01_dir.vpk");
    assert_eq!(n.text(r"\\?\c:\temp\BOX\out"), "<sandbox>/out");
    assert_eq!(n.text(r"game VPK d:/steam/deadlock/game/citadel/pak01_dir.vpk: not found"), "game VPK <game>/game/citadel/pak01_dir.vpk: not found");
    assert_eq!(n.text(r"C:\Temp\box\temp\deadlock-tool-drops\drop-1734567890123.wav"), "<sandbox>/temp/deadlock-tool-drops/drop-<n>.wav");
    assert_eq!(n.text(r"C:\Temp\box\imports\my_mod_01ab23cd\c-89abcdef\pak01_dir.vpk"), "<sandbox>/imports/my_mod_ID/c-89abcdef/pak01_dir.vpk");
    assert_eq!(n.text(r"C:\Temp\box\saves\pak05_dir_00ab12cd34ef5678.aside1"), "<sandbox>/saves/pak05_dir_HASH.aside1");
    assert_eq!(n.text("pak05_dir_00ab12cd34ef5678.aside1"), "pak05_dir_HASH.aside1");
    assert_eq!(n.text("models/heroes/haze.vmdl_c"), "models/heroes/haze.vmdl_c");
    assert_eq!(n.text(r"C:\Other\x"), r"C:\Other\x");
}

#[test]
fn values_get_sorted_keys_and_data_urls_move_aside() {
    let n = Normaliser::new(&[(std::path::Path::new(r"C:\box"), "<sandbox>")]);
    let v = serde_json::json!({ "z": 1, "a": [r"C:\box\a", "data:image/png;base64,AAEC"], "m": { "y": true, "b": null } });
    let mut side = Vec::new();
    let got = n.value(&v, &mut side);
    assert_eq!(serde_json::to_string(&got).unwrap(), r#"{"a":["<sandbox>/a","data-url #1"],"m":{"b":null,"y":true},"z":1}"#);
    assert_eq!(side, [vec![0u8, 1, 2]]);
    assert_eq!(to_text(&serde_json::json!({ "a": 1 })), "{\n  \"a\": 1\n}\n");
}

#[test]
fn a_place_matches_only_whole_path_components() {
    let n = Normaliser::new(&[(std::path::Path::new("c:/box"), "<sandbox>")]);
    assert_eq!(n.text(r"C:\box2\x"), "C:\\box2\\x");
    assert_eq!(n.text(r"C:\box-old\x"), "C:\\box-old\\x");
    assert_eq!(n.text(r"C:\box.bak"), "C:\\box.bak");
    assert_eq!(n.text(r"C:\box\x"), "<sandbox>/x");
    assert_eq!(n.text(r"C:\box"), "<sandbox>");
    assert_eq!(n.text(r"cannot open C:\box\x.vpk: not found"), "cannot open <sandbox>/x.vpk: not found");
    assert_eq!(n.text(r#"path "C:\box" missing"#), r#"path "<sandbox>" missing"#);
    assert_eq!(n.text(r"C:\box2 and C:\box\y"), "C:/box2 and <sandbox>/y");
}

#[test]
#[should_panic(expected = "same key")]
fn keys_that_normalise_alike_are_refused() {
    let n = Normaliser::new(&[(std::path::Path::new(r"C:\box"), "<sandbox>")]);
    n.value(&serde_json::json!({ r"C:\box\a": 1, "<sandbox>/a": 2 }), &mut Vec::new());
}

#[test]
fn text_before_a_match_is_normalised_too() {
    let n = Normaliser::new(&[(std::path::Path::new("c:/box"), "<sandbox>"), (std::path::Path::new("c:/box/game"), "<game>")]);
    assert_eq!(n.text(r"C:\box\x and C:\box\game\y"), "<sandbox>/x and <game>/y");
}

#[test]
fn trailing_separators_and_empty_places_are_ignored() {
    let n = Normaliser::new(&[(std::path::Path::new(r"C:\box\"), "<sandbox>"), (std::path::Path::new(""), "<empty>")]);
    assert_eq!(n.text(r"C:\box\x"), "<sandbox>/x");
    assert_eq!(n.text("plain"), "plain");
}
