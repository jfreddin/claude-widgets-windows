//! The Widget Manager: one normal, resizable app window (taskbar button, Alt+Tab)
//! that lists installed widgets with a show/hide switch and delete. It uses the same
//! invisible DWM frame and 16px transparent shadow buffer as the widgets, so its card
//! has the same 28px corners and ambient shadow. The title bar, window buttons and
//! resize edges are drawn by the page and call back into the host.
//!
//! Closing it only hides it (the host and widgets keep running); the tray icon, the
//! tray menu or launching the exe again brings it back.

use std::borrow::Cow;

use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, ResizeDirection, Window, WindowBuilder};
use wry::http::{header, Request, Response, StatusCode};
use wry::{WebContext, WebView, WebViewBuilder};

use crate::{win, UserEvent, BUFFER};

// The page is compiled into the exe, so the manager works wherever the exe runs.
const PAGE: &str = include_str!("../manager/index.html");
const CSS: &str = include_str!("../manager/style.css");
const JS: &str = include_str!("../manager/main.js");

/// Card size (logical px); the window adds BUFFER on every side.
const CARD: (u32, u32) = (560, 520);
const MIN_CARD: (u32, u32) = (460, 420);

pub struct Manager {
    pub window: Window,
    webview: WebView,
    maximized: bool,
}

impl Manager {
    pub fn build(
        target: &EventLoopWindowTarget<UserEvent>,
        ctx: &mut WebContext,
        proxy: EventLoopProxy<UserEvent>,
        icon: Icon,
    ) -> Option<Self> {
        let b = 2 * BUFFER;
        let window = WindowBuilder::new()
            .with_title("Widgets")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(true)
            .with_undecorated_shadow(false)
            .with_visible(false)
            .with_window_icon(Some(icon))
            .with_inner_size(LogicalSize::new(CARD.0 + b, CARD.1 + b))
            .with_min_inner_size(LogicalSize::new(MIN_CARD.0 + b, MIN_CARD.1 + b))
            .build(target)
            .map_err(|e| eprintln!("[widgets] manager window failed: {e}"))
            .ok()?;
        win::make_frame_invisible(window.hwnd() as isize);

        // Centered on the primary monitor the first time it opens; after that it stays
        // wherever it was moved.
        if let Some(m) = target.primary_monitor() {
            let (mp, ms, ws) = (m.position(), m.size(), window.outer_size());
            let x = mp.x + (ms.width as i32 - ws.width as i32) / 2;
            let y = mp.y + (ms.height as i32 - ws.height as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(x, y));
        }

        let webview = WebViewBuilder::new_with_web_context(ctx)
            .with_transparent(true)
            .with_background_color((0, 0, 0, 0))
            .with_devtools(cfg!(debug_assertions))
            .with_custom_protocol("manager".into(), |_id, req| serve(&req))
            .with_ipc_handler(move |req: Request<String>| {
                let _ = proxy.send_event(UserEvent::Manager(req.into_body()));
            })
            .with_url("http://manager.localhost/index.html")
            .build(&window)
            .map_err(|e| eprintln!("[widgets] manager webview failed: {e}"))
            .ok()?;
        Some(Self { window, webview, maximized: false })
    }

    /// Show, restore from the taskbar, and bring to the front.
    pub fn open(&self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    /// The close button: hide the window (and its taskbar button). Nothing else stops.
    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    /// Call a function on the page's `manager` object with a JSON argument.
    pub fn push(&self, func: &str, json: &str) {
        let _ = self.webview.evaluate_script(&format!("window.manager&&manager.{func}({json})"));
    }

    /// Tell the page when the window is maximized, so it drops the buffer and radius.
    pub fn sync_maximized(&mut self, force: bool) {
        let m = self.window.is_maximized();
        if force || m != self.maximized {
            self.maximized = m;
            self.push("maximized", if m { "true" } else { "false" });
        }
    }

    /// Window-chrome messages from the page. Returns false if `t` isn't one of them.
    pub fn on_chrome(&mut self, t: &str, msg: &serde_json::Value) -> bool {
        match t {
            "drag" => {
                let _ = self.window.drag_window();
            }
            "minimize" => self.window.set_minimized(true),
            "maximize" => self.window.set_maximized(!self.window.is_maximized()),
            "close" => self.hide(),
            "resize" => {
                let dir = match msg["dir"].as_str().unwrap_or("") {
                    "n" => ResizeDirection::North,
                    "s" => ResizeDirection::South,
                    "e" => ResizeDirection::East,
                    "w" => ResizeDirection::West,
                    "ne" => ResizeDirection::NorthEast,
                    "nw" => ResizeDirection::NorthWest,
                    "se" => ResizeDirection::SouthEast,
                    "sw" => ResizeDirection::SouthWest,
                    _ => return true,
                };
                if !self.window.is_maximized() {
                    let _ = self.window.drag_resize_window(dir);
                }
            }
            _ => return false,
        }
        true
    }
}

fn serve(req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let (body, mime) = match req.uri().path() {
        "/" | "/index.html" => (PAGE, "text/html; charset=utf-8"),
        "/style.css" => (CSS, "text/css"),
        "/main.js" => (JS, "text/javascript"),
        _ => {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Cow::Borrowed(&b"not found"[..]))
                .unwrap();
        }
    };
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Cow::Borrowed(body.as_bytes()))
        .unwrap()
}
