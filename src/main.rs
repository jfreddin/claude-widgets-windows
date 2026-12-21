//! Desk Widgets: a tray app that puts HTML/CSS/JS widgets on the Windows desktop.
//!
//! Each folder in `widgets/` with a `widget.json` becomes a borderless, transparent,
//! bottom-most tool window running WebView2. All widgets share one WebView2 environment.
//! The host pushes data to widgets (no polling in JS), runs only the scripts a widget
//! declared, pauses (never hides) widgets on a monitor an app covers, and hot-reloads.
//! Widgets come in discrete grid sizes, can be pinned above other windows, and are
//! kept on a connected monitor when displays change (positions saved per setup).
//! Shadows are cosmetic: only a widget's visible card (or its hover pill) takes the
//! cursor. Widgets can lock to an iOS-style block grid (the manager's magnet).
//! A Widget Manager window (tray icon, Desktop shortcut, or launching the exe again)
//! shows or hides each widget and deletes widgets. Only one host runs per user.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod grid;
mod manager;
mod scripts;
mod sensors;
mod shortcut;
mod widget;
mod win;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder, WindowId};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::http::{header, Request, Response, StatusCode};
use wry::{WebContext, WebView, WebViewBuilder};

use manager::Manager;
use widget::{Manifest, StateFile};

/// Transparent margin (logical px) around each card, for its CSS drop shadow.
/// Must match `--buffer` in widgets/_kit/kit.css and manager/style.css.
pub const BUFFER: u32 = 16;

pub enum UserEvent {
    Ipc { widget: String, msg: String },
    System(String),
    /// The monitor a maximized/full-screen app now covers (None: nothing covered).
    Covered(Option<win::Rect>),
    ScriptDone { widget: String, req: u64, payload: String },
    FsChanged(PathBuf),
    Menu(MenuId),
    /// The monitor layout changed (plugged, unplugged, resolution, arrangement).
    DisplayChanged,
    /// A message from the Widget Manager page.
    Manager(String),
    /// Open the Widget Manager: tray icon click, or another launch of the exe.
    OpenManager,
    /// The widget window that should take the cursor changed (None: no widget).
    CursorOwner(Option<isize>),
}

struct Live {
    manifest: Manifest,
    window: Window,
    webview: WebView,
    /// Current grid size key, e.g. "2x1".
    size: String,
    /// Always on top (true) or on the desktop layer (false).
    pinned: bool,
    /// Data paused because an app covers this widget's monitor. The window stays shown.
    paused: bool,
    /// Click-through right now: the cursor is over its shadow or somewhere else.
    passthrough: bool,
    /// The hover pill's rectangle while it shows: [x, y, w, h] in CSS px of the window.
    pill: Option<[i32; 4]>,
    /// Read by the window's z-order guard (see win::install_layer_guard). Declared last
    /// so it is dropped after the window.
    pin_flag: Arc<AtomicBool>,
}

impl Live {
    fn hwnd(&self) -> isize {
        self.window.hwnd() as isize
    }
    /// The buffer around the card in physical px at this window's scale.
    fn buffer_px(&self) -> i32 {
        (BUFFER as f64 * self.window.scale_factor()).round() as i32
    }
    /// The card's rectangle (x, y, w, h) in physical px.
    fn card(&self) -> Option<(i32, i32, i32, i32)> {
        let pos = self.window.outer_position().ok()?;
        let size = self.window.outer_size();
        let b = self.buffer_px();
        Some((pos.x + b, pos.y + b, size.width as i32 - 2 * b, size.height as i32 - 2 * b))
    }
}

struct Host {
    dir: PathBuf,
    live: HashMap<String, Live>,
    by_window: HashMap<WindowId, String>,
    state: StateFile,
    ctx: WebContext,
    proxy: EventLoopProxy<UserEvent>,
    wants_system: Arc<AtomicBool>,
    covered: Option<win::Rect>,
    last_system: Option<String>,
    /// Widget ids changed on disk -> whether widget.json itself changed.
    pending: HashMap<String, bool>,
    reload_at: Option<Instant>,
    save_at: Option<Instant>,
    /// Active monitors and their layout signature (the key positions are saved under).
    mons: Vec<win::Monitor>,
    sig: String,
    display_at: Option<Instant>,
    /// Widgets being dragged: snap them to the grid once the mouse is released.
    snap_at: HashMap<String, Instant>,
    /// Built the first time it's opened; closing it only hides it.
    manager: Option<Manager>,
}

/// Grid step for dropping a dragged widget, in logical px.
const SNAP: f64 = 16.0;

fn clamp_into(x: i32, y: i32, w: i32, h: i32, r: win::Rect) -> (i32, i32) {
    (x.min(r.right - w).max(r.left), y.min(r.bottom - h).max(r.top))
}

/// Where a card (physical px) belongs. If its center is on a connected monitor it
/// stays there, clamped fully inside that monitor's work area. Otherwise its monitor
/// is gone: it moves to the primary monitor, keeping its offset from the nearest
/// corner of the monitor it was on (from `prev`), then clamped.
fn place_card(mons: &[win::Monitor], prev: &[win::Monitor], x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    let (cx, cy) = (x + w / 2, y + h / 2);
    if let Some(m) = mons.iter().find(|m| m.work.contains(cx, cy)).or_else(|| mons.iter().find(|m| m.rect.contains(cx, cy))) {
        return clamp_into(x, y, w, h, m.work);
    }
    let Some(p) = mons.iter().find(|m| m.primary).or(mons.first()) else { return (x, y) };
    let (pw, mut nx, mut ny) = (p.work, p.work.left, p.work.top);
    if let Some(o) = prev.iter().find(|m| m.rect.contains(cx, cy)).map(|m| m.work) {
        nx = if cx - o.left <= o.right - cx { pw.left + (x - o.left) } else { pw.right - (o.right - (x + w)) - w };
        ny = if cy - o.top <= o.bottom - cy { pw.top + (y - o.top) } else { pw.bottom - (o.bottom - (y + h)) - h };
    }
    clamp_into(nx, ny, w, h, pw)
}

impl Host {
    fn spawn_widget(&mut self, target: &EventLoopWindowTarget<UserEvent>, id: &str, manifest: Manifest) {
        self.remove_widget(id);
        let size = self
            .state
            .state
            .sizes
            .get(id)
            .filter(|k| manifest.supported_sizes.contains(k))
            .cloned()
            .unwrap_or_else(|| manifest.size.clone());
        let pinned = self.state.state.pinned.get(id).copied().unwrap_or(manifest.pinned);
        let [w, h] = widget::grid_px(&size).unwrap_or([196, 196]);
        // The window is the card plus a transparent BUFFER on every side, so the card's
        // CSS shadow has room to render instead of being clipped at the window edge.
        // resizable(false): sizes change only in grid steps, from the toolbar.
        let mut builder = WindowBuilder::new()
            .with_title(&manifest.name)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_bottom(!pinned)
            .with_always_on_top(pinned)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(w + 2 * BUFFER, h + 2 * BUFFER));
        // Saved position for this monitor setup, else from the last setup (reconciled
        // below), else the manifest default.
        let st = &self.state.state;
        let saved = st
            .layouts
            .get(&self.sig)
            .and_then(|m| m.get(id))
            .or_else(|| st.last_layout.as_ref().and_then(|k| st.layouts.get(k)).and_then(|m| m.get(id)))
            .copied();
        if let Some([x, y]) = saved {
            builder = builder.with_position(PhysicalPosition::new(x, y));
        } else {
            // `position` is where the card goes; negative counts from the right/bottom edge.
            let [mut x, mut y] = manifest.position.unwrap_or([60 + 30 * self.live.len() as i32, 60 + 30 * self.live.len() as i32]);
            if x < 0 || y < 0 {
                if let Some(m) = target.primary_monitor() {
                    let screen = m.size().to_logical::<i32>(m.scale_factor());
                    if x < 0 {
                        x += screen.width - w as i32;
                    }
                    if y < 0 {
                        y += screen.height - h as i32;
                    }
                }
            }
            let b = BUFFER as i32;
            builder = builder.with_position(LogicalPosition::new(x - b, y - b));
        }
        let window = match builder.build(target) {
            Ok(w) => w,
            Err(e) => return eprintln!("[widgets] {id}: window failed: {e}"),
        };
        win::make_frame_invisible(window.hwnd() as isize);
        let pin_flag = Arc::new(AtomicBool::new(pinned));
        win::install_layer_guard(window.hwnd() as isize, &pin_flag);
        win::set_tool_window(window.hwnd() as isize);

        let kit = std::fs::read_to_string(self.dir.join("_kit").join("kit.js")).unwrap_or_default();
        let boot = format!(
            "window.__WIDGET__={};\n{kit}",
            serde_json::json!({
                "id": id,
                "name": manifest.name,
                "debug": cfg!(debug_assertions),
                "size": size,
                "sizes": manifest.supported_sizes,
                "pinned": pinned,
            })
        );
        let serve_dir = self.dir.clone();
        let proxy = self.proxy.clone();
        let wid = id.to_string();
        let webview = WebViewBuilder::new_with_web_context(&mut self.ctx)
            .with_transparent(true)
            .with_background_color((0, 0, 0, 0)) // WebView2 DefaultBackgroundColor: fully transparent
            .with_devtools(cfg!(debug_assertions))
            .with_initialization_script(boot)
            .with_custom_protocol("widget".into(), move |_id, req| serve(&serve_dir, &req))
            .with_ipc_handler(move |req: Request<String>| {
                let _ = proxy.send_event(UserEvent::Ipc { widget: wid.clone(), msg: req.into_body() });
            })
            .with_url(format!("http://widget.localhost/{id}/index.html"))
            .build(&window);
        let webview = match webview {
            Ok(v) => v,
            Err(e) => return eprintln!("[widgets] {id}: webview failed: {e}"),
        };
        // Widgets are never hidden: an app maximized over one simply covers it in the
        // z-order, so restoring the app reveals it instantly with no pop-in.
        window.set_visible(true);
        self.by_window.insert(window.id(), id.to_string());
        self.live.insert(id.to_string(), Live { manifest, window, webview, size, pinned, paused: false, passthrough: false, pill: None, pin_flag });
        let prev = self.mons.clone();
        self.reconcile_one(id, &prev);
        if self.snapped(id) {
            self.block_snap(id, None);
        }
        self.refresh_pause();
        self.refresh_hit_targets();
        println!("[widgets] loaded {id}");
    }

    fn remove_widget(&mut self, id: &str) {
        self.snap_at.remove(id);
        if let Some(old) = self.live.remove(id) {
            self.by_window.remove(&old.window.id());
            self.refresh_subscriptions();
            self.refresh_hit_targets();
        }
    }

    // ---- Cursor ownership (shadows are cosmetic) ---------------------------------

    /// Hand the cursor watcher every widget's card rectangle, plus its hover pill
    /// while that shows, then apply the owner at the current cursor position.
    fn refresh_hit_targets(&mut self) {
        let targets = self
            .live
            .values()
            .filter_map(|l| {
                let (x, y, w, h) = l.card()?;
                let pos = l.window.outer_position().ok()?;
                let s = l.window.scale_factor();
                let px = |v: i32| (v as f64 * s).round() as i32;
                let pill = l.pill.map(|[px0, py0, pw, ph]| win::Rect {
                    left: pos.x + px(px0),
                    top: pos.y + px(py0),
                    right: pos.x + px(px0 + pw),
                    bottom: pos.y + px(py0 + ph),
                });
                let card = win::Rect { left: x, top: y, right: x + w, bottom: y + h };
                Some(win::HitTarget { hwnd: l.hwnd(), card, pill, pinned: l.pinned })
            })
            .collect();
        let owner = win::set_hit_targets(targets);
        self.apply_cursor_owner(owner);
    }

    /// Only the owner takes the cursor; every other widget is click-through, so its
    /// shadow margin never steals a hover or click. Flags change only when they flip,
    /// and nothing is focused or raised.
    fn apply_cursor_owner(&mut self, owner: Option<isize>) {
        for l in self.live.values_mut() {
            let pass = Some(l.hwnd()) != owner;
            if pass != l.passthrough {
                l.passthrough = pass;
                let _ = l.window.set_ignore_cursor_events(pass);
            }
        }
    }

    // ---- Block grid -------------------------------------------------------------

    fn snapped(&self, id: &str) -> bool {
        self.live.get(id).is_some_and(|l| self.state.state.is_snapped(id, &l.manifest))
    }

    /// The monitor a point is on, else the primary.
    fn monitor_at(&self, x: i32, y: i32) -> Option<win::Monitor> {
        self.mons
            .iter()
            .find(|m| m.rect.contains(x, y))
            .or_else(|| self.mons.iter().find(|m| m.primary))
            .or(self.mons.first())
            .cloned()
    }

    /// Lock a widget into the nearest free block-grid slot of its monitor. Cells held
    /// by other snapped widgets on that monitor are avoided; `only` limits which other
    /// widgets count (used when arranging several at once).
    fn block_snap(&mut self, id: &str, only: Option<&[String]>) {
        let Some(l) = self.live.get(id) else { return };
        let Some((x, y, w, h)) = l.card() else { return };
        let scale = l.window.scale_factor();
        let Some(mon) = self.monitor_at(x + w / 2, y + h / 2) else { return };
        let g = grid::Grid::new(mon.work, scale);
        let taken: Vec<grid::Block> = self
            .live
            .iter()
            .filter(|(oid, ol)| {
                oid.as_str() != id
                    && match only {
                        Some(list) => list.iter().any(|x| x == *oid),
                        None => self.state.state.is_snapped(oid, &ol.manifest),
                    }
            })
            .filter_map(|(_, ol)| {
                let (ox, oy, ow, oh) = ol.card()?;
                mon.rect.contains(ox + ow / 2, oy + oh / 2).then(|| g.block_at(ox, oy, ow, oh, ol.window.scale_factor()))
            })
            .collect();
        let (sw, sh) = grid::span(w, h, scale);
        let (col, row) = g.place(x, y, sw, sh, &taken);
        let (nx, ny) = g.cell_pos(col, row);
        let b = l.buffer_px();
        if (nx, ny) != (x, y) {
            l.window.set_outer_position(PhysicalPosition::new(nx - b, ny - b));
        }
        self.remember_position(id, nx - b, ny - b);
    }

    /// Re-lay every snapped widget, in reading order, after something moved under them.
    fn resnap_all(&mut self) {
        let mut ids: Vec<(String, (i32, i32))> = self
            .live
            .iter()
            .filter(|(id, l)| self.state.state.is_snapped(id, &l.manifest))
            .filter_map(|(id, l)| l.card().map(|(x, y, _, _)| (id.clone(), (y, x))))
            .collect();
        ids.sort_by_key(|(_, p)| *p);
        let mut done: Vec<String> = vec![];
        for (id, _) in ids {
            self.block_snap(&id, Some(&done));
            done.push(id);
        }
    }

    /// The manager's magnet for one widget. On: snap now. Off: leave it where it is.
    fn set_widget_snap(&mut self, id: &str, on: bool) {
        if !widget::discover(&self.dir).iter().any(|(i, _)| i == id) {
            return self.push_manager_list();
        }
        self.state.state.snap_to_grid.insert(id.to_string(), on);
        if on {
            self.block_snap(id, None);
        }
        self.state.save();
        self.refresh_hit_targets();
        self.push_manager_list();
    }

    /// Snap all (arranged into free cells, in reading order) or unsnap all.
    fn set_all_snap(&mut self, on: bool) {
        for (id, _) in widget::discover(&self.dir) {
            self.state.state.snap_to_grid.insert(id, on);
        }
        if on {
            self.resnap_all();
        }
        self.state.save();
        self.refresh_hit_targets();
        self.push_manager_list();
    }

    fn load_all(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        let ids: Vec<String> = self.live.keys().cloned().collect();
        for id in ids {
            self.remove_widget(&id);
        }
        for (id, manifest) in widget::discover(&self.dir) {
            if self.state.state.is_visible(&id, &manifest) {
                self.spawn_widget(target, &id, manifest);
            }
        }
        self.push_manager_list();
    }

    /// System sampling runs only while some subscribed widget is not paused.
    fn refresh_subscriptions(&self) {
        let any = self.live.values().any(|l| !l.paused && l.manifest.subscribe.iter().any(|s| s == "system"));
        self.wants_system.store(any, Ordering::Relaxed);
    }

    /// Pause exactly the unpinned widgets whose card sits on the covered monitor.
    /// Pausing only stops data and freezes CSS animation; the window stays visible.
    fn refresh_pause(&mut self) {
        let covered = self.covered;
        let mut changed = vec![];
        for (id, l) in self.live.iter_mut() {
            let on_covered = match (covered, l.card()) {
                (Some(r), Some((x, y, w, h))) => r.contains(x + w / 2, y + h / 2),
                _ => false,
            };
            let paused = on_covered && !l.pinned;
            if paused != l.paused {
                l.paused = paused;
                changed.push((id.clone(), paused));
            }
        }
        for (id, paused) in changed {
            println!("[widgets] {id}: {}", if paused { "paused (monitor covered; window stays shown)" } else { "resumed" });
            self.emit(&id, "pause", if paused { "true" } else { "false" });
            // Catch up right away on what it missed while paused.
            if !paused {
                if let (Some(l), Some(s)) = (self.live.get(&id), self.last_system.clone()) {
                    if l.manifest.subscribe.iter().any(|t| t == "system") {
                        self.emit(&id, "system", &s);
                    }
                }
            }
        }
        self.refresh_subscriptions();
    }

    fn emit(&self, id: &str, topic: &str, json: &str) {
        if let Some(l) = self.live.get(id) {
            let _ = l.webview.evaluate_script(&format!("window.widget&&widget._emit({topic:?},{json})"));
        }
    }

    fn remember_position(&mut self, id: &str, x: i32, y: i32) {
        self.state.state.layouts.entry(self.sig.clone()).or_default().insert(id.to_string(), [x, y]);
        self.state.state.last_layout = Some(self.sig.clone());
        self.save_at = Some(Instant::now() + Duration::from_millis(600));
    }

    /// Make sure one widget is fully on a connected monitor, shown, and in its layer.
    fn reconcile_one(&mut self, id: &str, prev: &[win::Monitor]) {
        let Some(l) = self.live.get(id) else { return };
        let Some((x, y, w, h)) = l.card() else { return };
        let (nx, ny) = place_card(&self.mons, prev, x, y, w, h);
        let b = l.buffer_px();
        if (nx, ny) != (x, y) {
            println!("[widgets] {id}: moved on screen ({x},{y}) -> ({nx},{ny})");
            l.window.set_outer_position(PhysicalPosition::new(nx - b, ny - b));
        }
        win::show_in_layer(l.hwnd(), l.pinned);
        self.remember_position(id, nx - b, ny - b);
    }

    /// reconcile_widget_positions: run at startup and on every monitor-layout change.
    /// Restores the layout saved for this exact monitor setup if there is one, then
    /// brings any widget whose monitor disappeared back onto the primary monitor.
    fn reconcile_widget_positions(&mut self) {
        let mons = win::monitors();
        if mons.is_empty() {
            return; // mid-switch: no monitors reported yet; the next change event retries
        }
        let sig = win::layout_signature(&mons);
        let prev = std::mem::replace(&mut self.mons, mons);
        if sig != self.sig {
            println!("[widgets] monitor layout changed: {sig}");
            self.sig = sig;
            if let Some(saved) = self.state.state.layouts.get(&self.sig) {
                for (id, l) in &self.live {
                    if let Some([x, y]) = saved.get(id) {
                        l.window.set_outer_position(PhysicalPosition::new(*x, *y));
                    }
                }
            }
        }
        let ids: Vec<String> = self.live.keys().cloned().collect();
        for id in ids {
            self.reconcile_one(&id, &prev);
        }
        self.resnap_all(); // grid cells of the monitors as they are now
        self.refresh_pause();
        self.refresh_hit_targets();
    }

    /// After a drag: a snapped widget takes the nearest free block-grid slot; any
    /// other widget puts its corner on the 16px grid of its monitor's work area.
    fn settle_after_drag(&mut self, id: &str) {
        if self.snapped(id) {
            self.block_snap(id, None);
            self.refresh_pause();
            return self.refresh_hit_targets();
        }
        let Some(l) = self.live.get(id) else { return };
        let Some((x, y, w, h)) = l.card() else { return };
        let Some(m) = self.mons.iter().find(|m| m.rect.contains(x + w / 2, y + h / 2)) else {
            return self.reconcile_one(id, &[]);
        };
        let step = SNAP * l.window.scale_factor();
        let snap = |v: i32, origin: i32| origin + (((v - origin) as f64 / step).round() * step).round() as i32;
        let (gx, gy) = clamp_into(snap(x, m.work.left), snap(y, m.work.top), w, h, m.work);
        let b = l.buffer_px();
        if (gx, gy) != (x, y) {
            l.window.set_outer_position(PhysicalPosition::new(gx - b, gy - b));
        }
        self.remember_position(id, gx - b, gy - b);
        self.refresh_pause(); // it may have been dragged onto (or off) a covered monitor
    }

    /// set_widget_size: switch to a discrete grid size in one step. The top-right corner
    /// (where the toolbar is) stays put, and the card is clamped on screen.
    fn set_widget_size(&mut self, id: &str, key: &str) {
        let Some(l) = self.live.get(id) else { return };
        if !l.manifest.supported_sizes.iter().any(|k| k == key) {
            return;
        }
        let Some([w, h]) = widget::grid_px(key) else { return };
        let Ok(pos) = l.window.outer_position() else { return };
        let s = l.window.scale_factor();
        let old_w = l.window.outer_size().width as i32;
        let nw = ((w + 2 * BUFFER) as f64 * s).round() as i32;
        let nh = ((h + 2 * BUFFER) as f64 * s).round() as i32;
        let b = l.buffer_px();
        let (x, y) = (pos.x + old_w - nw, pos.y);
        let (cx, cy) = place_card(&self.mons, &self.mons, x + b, y + b, nw - 2 * b, nh - 2 * b);
        let hwnd = l.hwnd();
        self.emit(id, "size", &serde_json::json!({ "size": key }).to_string());
        win::set_bounds(hwnd, cx - b, cy - b, nw, nh);
        if let Some(l) = self.live.get_mut(id) {
            l.size = key.to_string();
        }
        self.state.state.sizes.insert(id.to_string(), key.to_string());
        self.remember_position(id, cx - b, cy - b);
        if self.snapped(id) {
            self.block_snap(id, None);
        }
        self.refresh_hit_targets();
        self.push_manager_list(); // its size badge
    }

    /// set_widget_pinned: always on top, or back on the desktop layer.
    fn set_widget_pinned(&mut self, id: &str, pinned: bool) {
        let Some(l) = self.live.get_mut(id) else { return };
        l.pinned = pinned;
        l.pin_flag.store(pinned, Ordering::Relaxed);
        if pinned {
            l.window.set_always_on_bottom(false);
            l.window.set_always_on_top(true);
        } else {
            l.window.set_always_on_top(false);
            l.window.set_always_on_bottom(true);
        }
        win::show_in_layer(l.hwnd(), pinned);
        self.emit(id, "pinned", if pinned { "true" } else { "false" });
        self.refresh_pause(); // pinned widgets float above covering apps, so they run
        self.refresh_hit_targets();
        self.state.state.pinned.insert(id.to_string(), pinned);
        self.save_at = Some(Instant::now() + Duration::from_millis(600));
    }

    fn on_ipc(&mut self, id: &str, msg: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(msg) else { return };
        match msg["t"].as_str().unwrap_or("") {
            "size" => return self.set_widget_size(id, msg["size"].as_str().unwrap_or("")),
            "pin" => return self.set_widget_pinned(id, msg["pinned"].as_bool().unwrap_or(false)),
            "hover" => {
                let pill = msg["pill"].as_array().and_then(|a| {
                    let v: Vec<i32> = a.iter().filter_map(|n| n.as_f64().map(|f| f.round() as i32)).collect();
                    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
                });
                if let Some(l) = self.live.get_mut(id) {
                    l.pill = pill;
                }
                return self.refresh_hit_targets();
            }
            _ => {}
        }
        let Some(l) = self.live.get(id) else { return };
        match msg["t"].as_str().unwrap_or("") {
            "drag" => {
                let _ = l.window.drag_window();
            }
            "ready" => {
                self.emit(id, "pause", if l.paused { "true" } else { "false" });
                if l.manifest.subscribe.iter().any(|s| s == "system") {
                    if let Some(s) = self.last_system.clone() {
                        self.emit(id, "system", &s);
                    }
                }
            }
            "run" => {
                let req = msg["req"].as_u64().unwrap_or(0);
                let name = msg["script"].as_str().unwrap_or("");
                let input = msg["input"].as_str().map(str::to_string);
                match l.manifest.scripts.get(name) {
                    Some(script) => scripts::spawn(
                        self.proxy.clone(),
                        id.to_string(),
                        req,
                        script.clone(),
                        self.dir.join(id),
                        input,
                    ),
                    None => {
                        let err = serde_json::json!({ "req": req, "result": { "ok": false, "code": null, "stdout": "", "stderr": format!("script '{name}' is not declared in widget.json"), "ms": 0 } });
                        self.emit(id, "__script", &err.to_string());
                    }
                }
            }
            "log" => println!("[widgets] {id}: {}", msg["msg"].as_str().unwrap_or("")),
            _ => {}
        }
    }

    fn set_covered(&mut self, covered: Option<win::Rect>) {
        self.covered = covered;
        self.refresh_pause();
    }

    fn on_fs_change(&mut self, path: &Path) {
        let Ok(rel) = path.strip_prefix(&self.dir) else { return };
        let Some(Component::Normal(first)) = rel.components().next() else { return };
        let id = first.to_string_lossy().into_owned();
        if id.starts_with('.') {
            return;
        }
        let manifest_changed = rel.file_name().is_some_and(|f| f == "widget.json") || rel.components().count() == 1;
        let entry = self.pending.entry(id).or_insert(false);
        *entry |= manifest_changed;
        self.reload_at = Some(Instant::now() + Duration::from_millis(200));
    }

    fn apply_pending(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        let pending: Vec<(String, bool)> = self.pending.drain().collect();
        for (id, manifest_changed) in pending {
            if id == "_kit" {
                println!("[widgets] kit changed, reloading all");
                return self.load_all(target);
            }
            let manifest = widget::load_manifest(&self.dir.join(&id)).filter(|m| self.state.state.is_visible(&id, m));
            match (manifest, self.live.get(&id)) {
                (None, _) => self.remove_widget(&id),
                (Some(m), Some(_)) if manifest_changed => self.spawn_widget(target, &id, m),
                (Some(_), Some(l)) => {
                    let _ = l.webview.reload();
                    println!("[widgets] reloaded {id}");
                }
                (Some(m), None) => self.spawn_widget(target, &id, m),
            }
        }
        self.push_manager_list(); // folders added, removed or renamed on disk
    }

    // ---- Widget Manager ---------------------------------------------------------

    fn open_manager(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        if self.manager.is_none() {
            let icon = tao::window::Icon::from_rgba(shortcut::tiles_rgba(64, shortcut::ACCENT), 64, 64).ok();
            self.manager = icon.and_then(|icon| Manager::build(target, &mut self.ctx, self.proxy.clone(), icon));
        }
        if let Some(m) = &self.manager {
            m.open();
        }
        self.push_manager_list();
    }

    /// Every installed widget, for the manager's list. Sizes are what the widget shows
    /// now (the toolbar's choice), read-only here.
    fn push_manager_list(&self) {
        let Some(m) = &self.manager else { return };
        let mut items: Vec<Value> = widget::discover(&self.dir)
            .into_iter()
            .map(|(id, man)| {
                let size = self
                    .live
                    .get(&id)
                    .map(|l| l.size.clone())
                    .or_else(|| self.state.state.sizes.get(&id).filter(|k| man.supported_sizes.contains(k)).cloned())
                    .unwrap_or_else(|| man.size.clone());
                serde_json::json!({
                    "id": id,
                    "name": man.name,
                    "size": size,
                    "visible": self.live.contains_key(&id),
                    "snap": self.state.state.is_snapped(&id, &man),
                })
            })
            .collect();
        items.sort_by_key(|v| v["name"].as_str().unwrap_or("").to_lowercase());
        let all_snapped = !items.is_empty() && items.iter().all(|v| v["snap"] == true);
        m.push(
            "list",
            &serde_json::json!({ "widgets": items, "active": self.live.len(), "allSnapped": all_snapped }).to_string(),
        );
    }

    /// Show or hide one widget, and remember it across restarts. Hiding closes the
    /// widget's window and WebView entirely, so a hidden widget costs nothing.
    fn set_widget_visible(&mut self, target: &EventLoopWindowTarget<UserEvent>, id: &str, on: bool) {
        let Some(manifest) = widget::discover(&self.dir).into_iter().find(|(i, _)| i == id).map(|(_, m)| m) else {
            return self.push_manager_list();
        };
        self.state.state.visible.insert(id.to_string(), on);
        match (on, self.live.contains_key(id)) {
            (true, false) => self.spawn_widget(target, id, manifest),
            (false, true) => {
                self.remove_widget(id);
                println!("[widgets] hid {id}");
            }
            _ => {}
        }
        self.state.save();
        self.push_manager_list();
    }

    /// Close a widget and move its folder to the Recycle Bin.
    fn delete_widget(&mut self, id: &str) -> Result<(), String> {
        // Only an installed widget's own folder, by exact name; never a path.
        if !widget::discover(&self.dir).iter().any(|(i, _)| i == id) {
            return Err("That widget is no longer installed.".into());
        }
        let folder = self.dir.join(id);
        if folder.parent() != Some(self.dir.as_path()) {
            return Err("Not a widget folder.".into());
        }
        self.remove_widget(id);
        if let Err(code) = win::recycle(&folder) {
            // Put it back on screen if it was showing and still exists.
            if let Some(m) = widget::load_manifest(&folder) {
                if self.state.state.is_visible(id, &m) {
                    self.pending.insert(id.to_string(), true);
                    self.reload_at = Some(Instant::now());
                }
            }
            return Err(format!("Windows couldn't move it to the Recycle Bin (error {code}). Close any app using its files and try again."));
        }
        println!("[widgets] deleted {id} (moved to the Recycle Bin)");
        self.state.state.forget(id);
        self.state.save();
        Ok(())
    }

    fn on_manager(&mut self, target: &EventLoopWindowTarget<UserEvent>, msg: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(msg) else { return };
        let t = msg["t"].as_str().unwrap_or("");
        if let Some(m) = self.manager.as_mut() {
            if m.on_chrome(t, &msg) {
                return;
            }
        }
        let id = msg["id"].as_str().unwrap_or("");
        match t {
            "ready" => {
                if let Some(m) = self.manager.as_mut() {
                    m.sync_maximized(true);
                }
                self.push_manager_list();
            }
            "visible" => self.set_widget_visible(target, id, msg["on"].as_bool().unwrap_or(true)),
            "snap" => self.set_widget_snap(id, msg["on"].as_bool().unwrap_or(false)),
            "snapAll" => self.set_all_snap(msg["on"].as_bool().unwrap_or(false)),
            "delete" => {
                let result = self.delete_widget(id);
                if let (Err(e), Some(m)) = (&result, &self.manager) {
                    m.push("failed", &serde_json::json!({ "id": id, "error": e }).to_string());
                }
                self.push_manager_list();
            }
            "reload" => self.load_all(target),
            "folder" => {
                let _ = std::process::Command::new("explorer").arg(&self.dir).spawn();
            }
            _ => {}
        }
    }
}

fn serve(dir: &Path, req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let raw = req.uri().path().trim_start_matches('/');
    let rel = Path::new(raw);
    let safe = !raw.is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_)));
    let mut file = dir.join(rel);
    if safe && file.is_dir() {
        file = file.join("index.html");
    }
    let body = if safe { std::fs::read(&file).ok() } else { None };
    match body {
        Some(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, mime(&file))
            .header(header::CACHE_CONTROL, "no-store")
            .body(Cow::Owned(bytes))
            .unwrap(),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Cow::Borrowed(&b"not found"[..]))
            .unwrap(),
    }
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn widgets_dir() -> PathBuf {
    if let Ok(d) = std::env::var("DESK_WIDGETS_DIR") {
        return PathBuf::from(d);
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("widgets").is_dir() {
            return cwd.join("widgets");
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors().skip(1) {
            if dir.join("widgets").is_dir() {
                return dir.join("widgets");
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("widgets")
}

/// The tray icon: the app's tile grid in white, for the dark notification area.
fn tray_icon() -> Icon {
    Icon::from_rgba(shortcut::tiles_rgba(32, [255, 255, 255]), 32, 32).expect("tray icon")
}

fn main() {
    let dir = widgets_dir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--create-shortcut") {
        match shortcut::create_desktop_shortcut(&dir) {
            Ok(p) => println!("[widgets] created {}", p.display()),
            Err(e) => eprintln!("[widgets] shortcut failed: {e}"),
        }
        return;
    }
    // One host per user. Launching the exe again (Desktop shortcut, Start, double
    // click) opens the running host's Widget Manager instead of a duplicate host.
    if !win::claim_single_instance() {
        if !win::signal_open_manager() {
            eprintln!("[widgets] another host is running but didn't answer");
        }
        return;
    }
    let open_manager_at_start = args.iter().any(|a| a == "--manager");
    println!("[widgets] folder: {}", dir.display());

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let data_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("webview-data")))
        .unwrap_or_else(|| dir.join(".webview-data"));

    let wants_system = Arc::new(AtomicBool::new(false));
    let mons = win::monitors();
    let sig = win::layout_signature(&mons);
    let mut state = StateFile::load(dir.join(".state.json"));
    if let Some(old) = state.state.positions.take() {
        // Old format: one set of positions. Adopt it for the current monitor setup.
        state.state.layouts.entry(sig.clone()).or_insert(old);
        state.state.last_layout.get_or_insert_with(|| sig.clone());
    }
    let mut host = Host {
        state,
        mons,
        sig,
        display_at: None,
        snap_at: HashMap::new(),
        dir: dir.clone(),
        live: HashMap::new(),
        by_window: HashMap::new(),
        ctx: WebContext::new(Some(data_dir)),
        proxy: proxy.clone(),
        wants_system: wants_system.clone(),
        covered: None,
        last_system: None,
        pending: HashMap::new(),
        reload_at: None,
        save_at: None,
        manager: None,
    };

    sensors::spawn(proxy.clone(), wants_system);
    // WM_DISPLAYCHANGE reaches every widget window; any of them wakes the rescue. The
    // sensors thread's monitor-list check backs this up in case a message is missed.
    let display_proxy = proxy.clone();
    win::on_display_change(move || {
        let _ = display_proxy.send_event(UserEvent::DisplayChanged);
    });

    let fs_proxy = proxy.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            for p in ev.paths {
                let _ = fs_proxy.send_event(UserEvent::FsChanged(p));
            }
        }
    })
    .ok();
    if let Some(w) = watcher.as_mut() {
        use notify::Watcher;
        if let Err(e) = w.watch(&dir, notify::RecursiveMode::Recursive) {
            eprintln!("[widgets] hot reload disabled: {e}");
        }
    }

    let cursor_proxy = proxy.clone();
    win::watch_cursor(move |owner| {
        let _ = cursor_proxy.send_event(UserEvent::CursorOwner(owner));
    });
    let open_proxy = proxy.clone();
    win::listen_open_manager(move || {
        let _ = open_proxy.send_event(UserEvent::OpenManager);
    });
    let tray_proxy = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = tray_proxy.send_event(UserEvent::OpenManager);
        }
    }));

    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::Menu(e.id));
    })));
    let item_open = MenuItem::new("Open Widget Manager", true, None);
    let item_reload = MenuItem::new("Reload widgets", true, None);
    let item_folder = MenuItem::new("Open widgets folder", true, None);
    let item_shortcut = MenuItem::new("Add Desktop shortcut", true, None);
    let item_quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &item_open,
        &PredefinedMenuItem::separator(),
        &item_reload,
        &item_folder,
        &item_shortcut,
        &PredefinedMenuItem::separator(),
        &item_quit,
    ]);
    let mut tray = None;

    event_loop.run(move |event, target, control_flow| {
        let _keep_alive = &watcher;
        match event {
            Event::NewEvents(StartCause::Init) => {
                tray = TrayIconBuilder::new()
                    .with_tooltip("Desk Widgets")
                    .with_icon(tray_icon())
                    .with_menu(Box::new(menu.clone()))
                    .with_menu_on_left_click(false) // left click opens the manager
                    .build()
                    .map_err(|e| eprintln!("[widgets] tray failed: {e}"))
                    .ok();
                host.load_all(target);
                if open_manager_at_start {
                    host.open_manager(target);
                }
            }
            Event::UserEvent(UserEvent::Ipc { widget, msg }) => host.on_ipc(&widget, &msg),
            Event::UserEvent(UserEvent::Manager(msg)) => host.on_manager(target, &msg),
            Event::UserEvent(UserEvent::OpenManager) => host.open_manager(target),
            Event::UserEvent(UserEvent::CursorOwner(owner)) => host.apply_cursor_owner(owner),
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_), .. } if host.by_window.contains_key(&window_id) => {
                host.refresh_hit_targets();
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. }
                if host.manager.as_ref().is_some_and(|m| m.window.id() == window_id) =>
            {
                // Close only hides the manager; the host and every widget keep running.
                if let Some(m) = &host.manager {
                    m.hide();
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_), .. }
                if host.manager.as_ref().is_some_and(|m| m.window.id() == window_id) =>
            {
                if let Some(m) = host.manager.as_mut() {
                    m.sync_maximized(false);
                }
            }
            Event::UserEvent(UserEvent::System(json)) => {
                for (id, l) in &host.live {
                    if !l.paused && l.manifest.subscribe.iter().any(|s| s == "system") {
                        host.emit(id, "system", &json);
                    }
                }
                host.last_system = Some(json);
            }
            Event::UserEvent(UserEvent::Covered(c)) => host.set_covered(c),
            Event::UserEvent(UserEvent::ScriptDone { widget, req, payload }) => {
                host.emit(&widget, "__script", &format!("{{\"req\":{req},\"result\":{payload}}}"));
            }
            Event::UserEvent(UserEvent::FsChanged(p)) => host.on_fs_change(&p),
            Event::UserEvent(UserEvent::DisplayChanged) => {
                // Let Windows finish shuffling windows and work areas before reconciling.
                host.display_at = Some(Instant::now() + Duration::from_millis(400));
            }
            Event::WindowEvent { event: WindowEvent::ScaleFactorChanged { .. }, .. } => {
                host.display_at = Some(Instant::now() + Duration::from_millis(400));
            }
            Event::UserEvent(UserEvent::Menu(id)) => {
                if id == *item_open.id() {
                    host.open_manager(target);
                } else if id == *item_shortcut.id() {
                    match shortcut::create_desktop_shortcut(&host.dir) {
                        Ok(p) => println!("[widgets] created {}", p.display()),
                        Err(e) => eprintln!("[widgets] shortcut failed: {e}"),
                    }
                } else if id == *item_reload.id() {
                    host.load_all(target);
                } else if id == *item_folder.id() {
                    let _ = std::process::Command::new("explorer").arg(&host.dir).spawn();
                } else if id == *item_quit.id() {
                    host.state.save();
                    host.manager.take();
                    tray.take();
                    *control_flow = ControlFlow::Exit;
                    return;
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::Moved(pos), .. } => {
                if let Some(id) = host.by_window.get(&window_id).cloned() {
                    if win::layout_signature(&win::monitors()) != host.sig {
                        // Windows is moving widgets because a monitor changed. Don't let
                        // that overwrite the saved layout of the setup we're leaving.
                        host.display_at = Some(Instant::now() + Duration::from_millis(400));
                    } else {
                        host.remember_position(&id, pos.x, pos.y);
                        if win::mouse_down() {
                            host.snap_at.insert(id, Instant::now() + Duration::from_millis(150));
                        }
                    }
                    host.refresh_hit_targets();
                }
            }
            _ => {}
        }

        let now = Instant::now();
        if host.reload_at.is_some_and(|t| t <= now) {
            host.reload_at = None;
            host.apply_pending(target);
        }
        if host.display_at.is_some_and(|t| t <= now) {
            host.display_at = None;
            host.reconcile_widget_positions();
        }
        let due: Vec<String> = host.snap_at.iter().filter(|(_, t)| **t <= now).map(|(k, _)| k.clone()).collect();
        for id in due {
            if win::mouse_down() {
                host.snap_at.insert(id, now + Duration::from_millis(100)); // still dragging
            } else {
                host.snap_at.remove(&id);
                host.settle_after_drag(&id);
            }
        }
        if host.save_at.is_some_and(|t| t <= now) {
            host.save_at = None;
            host.state.save();
        }
        let next_snap = host.snap_at.values().min().copied();
        *control_flow = match [host.reload_at, host.save_at, host.display_at, next_snap].into_iter().flatten().min() {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        };
    });
}

#[cfg(test)]
mod tests {
    use super::place_card;
    use crate::win::{Monitor, Rect};

    fn mon(name: &str, l: i32, t: i32, w: i32, h: i32, primary: bool) -> Monitor {
        let rect = Rect { left: l, top: t, right: l + w, bottom: t + h };
        Monitor { name: name.into(), rect, work: Rect { bottom: t + h - 48, ..rect }, primary }
    }

    #[test]
    fn on_screen_card_stays_put() {
        let m = vec![mon("A", 0, 0, 1920, 1080, true)];
        assert_eq!(place_card(&m, &m, 100, 100, 408, 196), (100, 100));
    }

    #[test]
    fn card_is_clamped_inside_the_work_area() {
        let m = vec![mon("A", 0, 0, 1920, 1080, true)];
        // Hangs off the right edge and into the taskbar.
        assert_eq!(place_card(&m, &m, 1700, 900, 408, 196), (1920 - 408, 1032 - 196));
    }

    #[test]
    fn card_from_unplugged_monitor_keeps_its_corner_offset() {
        let before = vec![mon("A", 0, 0, 1920, 1080, true), mon("B", 1920, 0, 2560, 1440, false)];
        let after = vec![mon("A", 0, 0, 1920, 1080, true)];
        // 40px from B's right edge, 40px from its top -> 40px from A's right edge and top.
        let x = 1920 + 2560 - 40 - 408;
        assert_eq!(place_card(&after, &before, x, 40, 408, 196), (1920 - 40 - 408, 40));
        // Near B's bottom-left -> near A's bottom-left (above the taskbar).
        let y = 1440 - 48 - 30 - 196;
        assert_eq!(place_card(&after, &before, 1920 + 30, y, 196, 196), (30, 1032 - 30 - 196));
    }

    #[test]
    fn card_with_no_known_monitor_lands_on_primary() {
        let m = vec![mon("B", -1920, 0, 1920, 1080, false), mon("A", 0, 0, 1920, 1080, true)];
        assert_eq!(place_card(&m, &[], 9000, 9000, 196, 196), (0, 0));
    }
}
