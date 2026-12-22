//! CircuitPython examples bundled into the app (examples/circuitpython).

use include_dir::{Dir, include_dir};

static EXAMPLES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../examples/circuitpython");

pub struct Example {
    pub id: String,
    pub title: String,
    pub summary: String,
}

/// Examples (folders containing a code.py), sorted by name.
pub fn list() -> Vec<Example> {
    let mut v: Vec<Example> = EXAMPLES
        .dirs()
        .filter_map(|d| {
            let id = d.path().file_name()?.to_string_lossy().to_string();
            let code = d.get_file(d.path().join("code.py"))?;
            let text = code.contents_utf8().unwrap_or("");
            let summary = text
                .lines()
                .take_while(|l| l.starts_with('#'))
                .map(|l| l.trim_start_matches('#').trim())
                .collect::<Vec<_>>()
                .join(" ");
            let title = id
                .split_once('_')
                .map_or(id.as_str(), |(_, t)| t)
                .replace('_', " ");
            let title = title[..1].to_uppercase() + &title[1..];
            Some(Example { id, title, summary })
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

/// Files for one example: its own files at the drive root plus the shared lib/.
pub fn files(id: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    if let Some(d) = EXAMPLES.get_dir(id) {
        for f in d.files() {
            if let Some(name) = f.path().file_name() {
                out.push((name.to_string_lossy().to_string(), f.contents().to_vec()));
            }
        }
    }
    fn rec(d: &Dir<'_>, out: &mut Vec<(String, Vec<u8>)>) {
        for f in d.files() {
            out.push((
                f.path().to_string_lossy().replace('\\', "/"),
                f.contents().to_vec(),
            ));
        }
        for sub in d.dirs() {
            rec(sub, out);
        }
    }
    if let Some(lib) = EXAMPLES.get_dir("lib") {
        rec(lib, &mut out);
    }
    out
}
