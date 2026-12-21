//! Widget manifests (widget.json), the discrete size grid, and saved state
//! (.state.json: positions per monitor layout, chosen sizes, pins).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub name: String,
    /// Default grid size: "1x1", "2x1", "2x2" or "4x2". (A legacy [w, h] array maps
    /// to the nearest grid size.)
    #[serde(deserialize_with = "de_size")]
    pub size: String,
    /// Sizes the toolbar may switch between.
    #[serde(rename = "supportedSizes")]
    pub supported_sizes: Vec<String>,
    /// Start above other windows instead of on the desktop layer.
    pub pinned: bool,
    /// Start locked to the desktop block grid.
    #[serde(rename = "snapToGrid")]
    pub snap_to_grid: bool,
    /// Default position when the widget has never been moved.
    pub position: Option<[i32; 2]>,
    /// Data feeds the widget wants pushed to it, e.g. ["system"].
    pub subscribe: Vec<String>,
    /// The only commands this widget may run. JS can name a script id, never a command line.
    pub scripts: BTreeMap<String, Script>,
    pub enabled: bool,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            name: String::new(),
            size: "1x1".into(),
            supported_sizes: vec!["1x1".into(), "2x1".into(), "2x2".into()],
            pinned: false,
            snap_to_grid: false,
            position: None,
            subscribe: vec![],
            scripts: BTreeMap::new(),
            enabled: true,
        }
    }
}

/// Card size in logical px for a grid key: 196px modules with 16px gutters.
/// The window adds the transparent BUFFER on every side.
pub fn grid_px(key: &str) -> Option<[u32; 2]> {
    Some(match key {
        "1x1" => [196, 196],
        "2x1" => [408, 196],
        "2x2" => [408, 408],
        "4x2" => [620, 408],
        _ => return None,
    })
}

fn de_size<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Key(String),
        Px([u32; 2]),
    }
    Ok(match Raw::deserialize(d)? {
        Raw::Key(k) if grid_px(&k).is_some() => k,
        Raw::Key(k) => return Err(serde::de::Error::custom(format!("unknown size '{k}' (use 1x1, 2x1, 2x2 or 4x2)"))),
        Raw::Px([w, h]) => match (w > 300, h > 300) {
            (false, false) => "1x1",
            (true, false) => "2x1",
            (_, true) if w > 500 => "4x2",
            _ => "2x2",
        }
        .to_string(),
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct Script {
    pub run: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Seconds before the process is killed.
    #[serde(default = "default_timeout")]
    pub timeout: u64,
}

fn default_timeout() -> u64 {
    15
}

pub fn load_manifest(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join("widget.json")).ok()?;
    match serde_json::from_str::<Manifest>(&text) {
        Ok(mut m) => {
            if m.name.is_empty() {
                m.name = dir.file_name()?.to_string_lossy().into_owned();
            }
            m.supported_sizes.retain(|k| grid_px(k).is_some());
            if !m.supported_sizes.contains(&m.size) {
                m.supported_sizes.push(m.size.clone());
            }
            Some(m)
        }
        Err(e) => {
            eprintln!("[widgets] bad widget.json in {}: {e}", dir.display());
            None
        }
    }
}

/// Every installed widget: each folder in the widgets directory with a valid
/// widget.json, shown or hidden (folders starting with `_` are shared assets, like `_kit`).
pub fn discover(widgets_dir: &Path) -> Vec<(String, Manifest)> {
    let mut found = vec![];
    let Ok(entries) = std::fs::read_dir(widgets_dir) else { return found };
    for entry in entries.flatten() {
        let path = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        if !path.is_dir() || id.starts_with('_') || id.starts_with('.') {
            continue;
        }
        if let Some(m) = load_manifest(&path) {
            found.push((id, m));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Monitor-layout signature -> widget id -> window top-left (physical px).
    pub layouts: HashMap<String, HashMap<String, [i32; 2]>>,
    /// The layout positions were last saved under, used for a setup seen for the first time.
    pub last_layout: Option<String>,
    /// Size chosen in the toolbar, overriding widget.json.
    pub sizes: HashMap<String, String>,
    /// Pin state chosen in the toolbar, overriding widget.json.
    pub pinned: HashMap<String, bool>,
    /// Shown or hidden, chosen in the Widget Manager, overriding widget.json's `enabled`.
    pub visible: HashMap<String, bool>,
    /// Locked to the block grid (the manager's magnet), overriding widget.json.
    #[serde(rename = "snapToGrid")]
    pub snap_to_grid: HashMap<String, bool>,
    /// Old single-layout format; moved into `layouts` on load.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub positions: Option<HashMap<String, [i32; 2]>>,
}

impl State {
    /// Whether a widget should have a window: the manager's choice, else widget.json.
    pub fn is_visible(&self, id: &str, m: &Manifest) -> bool {
        self.visible.get(id).copied().unwrap_or(m.enabled)
    }

    /// Whether a widget is locked to the block grid: the manager's choice, else widget.json.
    pub fn is_snapped(&self, id: &str, m: &Manifest) -> bool {
        self.snap_to_grid.get(id).copied().unwrap_or(m.snap_to_grid)
    }

    /// Drop everything saved about a widget (it was deleted).
    pub fn forget(&mut self, id: &str) {
        self.sizes.remove(id);
        self.pinned.remove(id);
        self.visible.remove(id);
        self.snap_to_grid.remove(id);
        for layout in self.layouts.values_mut() {
            layout.remove(id);
        }
    }
}

pub struct StateFile {
    path: PathBuf,
    pub state: State,
}

impl StateFile {
    pub fn load(path: PathBuf) -> Self {
        let state = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { path, state }
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.state) {
            let _ = std::fs::write(&self.path, text);
        }
    }
}
