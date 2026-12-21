# How it works

The technical reference: running from source, the Widget Manager, the block grid,
cosmetic shadows, the widget API and design rules. For setup, see the [README](../README.md).

iOS-style desktop widgets for Windows. Each widget is a small HTML/CSS/JS folder;
a tiny Rust tray app puts each one on the desktop in a borderless, transparent
WebView2 window.

## Run

```powershell
cargo run --release
```

If the build fails with a "path too long" error, point the build output somewhere shorter:

```powershell
$env:CARGO_TARGET_DIR = "C:\dw-target"; cargo run --release
```

A tray icon (four tiles) appears. **Left-click** it to open the Widget Manager;
right-click it for **Open Widget Manager**, **Reload widgets**, **Open widgets folder**,
**Add Desktop shortcut** and **Quit**. Quit is the only thing that stops the widgets.

Only one host runs at a time. Launching the exe again (from the Desktop shortcut, a
terminal or Explorer) never starts a second host: it tells the running one to open
and focus the Widget Manager, then exits. Launch flags:

| Flag | Effect |
| --- | --- |
| `--manager` | Open the Widget Manager on start (the Desktop shortcut uses this). |
| `--create-shortcut` | Create or refresh `Claude Widgets.lnk` on your Desktop, then exit. |

The shortcut points at the exe you ran it from and starts in the folder holding
`widgets/`. If you rebuild into a different folder, make it again from the tray.

## Widget Manager

A normal app window (taskbar button, Alt+Tab) in warm paper, with the same frameless
DWM setup, 16px shadow buffer and 28px corners as the widgets. It lists every folder in
`widgets/` with its name and current size, and has two controls per row:

- **Magnet (snap to grid).** On: the widget locks into the nearest free cell of the
  block grid right away, and again after every move or size change. Off: it stays
  where it is and moves freely again. Saved as `snapToGrid` in `.state.json`
  (a widget can default to it with `"snapToGrid": true` in `widget.json`).
- **Show / hide switch.** Hiding closes that widget's window and WebView entirely,
  so it costs nothing. The choice is saved as `visible` in `widgets/.state.json`
  and overrides `enabled` in `widget.json`, so a hidden widget stays hidden across restarts.
- **Delete.** The row turns into an inline confirmation (Cancel / Delete). Delete
  closes the widget and moves its folder to the **Recycle Bin**, so it can be restored
  from there. Its saved position, size and pin are forgotten.

Moving, resizing and pinning stay on each widget's own hover toolbar; the manager
only shows the size. In the header, **Snap all** turns the magnet on for every widget
and arranges them into free cells (top to bottom, left to right); once every widget
snaps it reads **Unsnap all**, which frees them all where they stand. **Reload** and
**Open folder** match the tray menu.

### The block grid

Like iOS: 196px cells, 16px gutters (a 212px stride), 24px from the edges of each
monitor's work area, all scaled by that monitor's DPI. A cell's card sits at
`work.x + 24 + col × 212`, `work.y + 24 + row × 212`; the window sits 16px further
up and left for its shadow. Two 1×1 cards (196 + 16 + 196) are exactly as wide as a
2×1 (408), so blocks interlock. Only whole cells that fit count, so a snapped card
never runs off screen (a 1920×1032 work area has 8 × 4 cells). A snapped widget
never lands on another snapped widget's cells; it takes the nearest free spot on the
same monitor instead. When monitors change, snapped widgets re-snap into the cells of
the monitor they end up on. The math lives in `src/grid.rs` with unit tests.

### Shadows are cosmetic

Each widget window is its card plus a 16px transparent shadow margin, and neighbors
sit 16px apart, so one widget's shadow lies over the next one's edge. The host owns
the cursor instead of the windows: a low-level mouse hook (`src/win.rs`, on its own
thread, a few rectangle tests per move) picks the one widget that owns the pointer,
and every other widget is click-through (`WS_EX_TRANSPARENT`). Rules:

1. While a widget's hover pill shows, that widget keeps the pointer over its card
   **or its pill**, even where the pill hangs over a neighbor's card.
2. Otherwise a widget takes the pointer only over its own card. Over a shadow, hovers
   and clicks fall through to whatever is underneath (the next card, the desktop).

The flag changes only when it flips, ownership is frozen while a mouse button is held
(so clicks and drags never switch windows halfway), and nothing is ever focused or raised.

Window behavior: drag the title bar or header (double-click to maximize); resize from
any edge of the shadow margin. **Minimize** goes to the taskbar. **Maximize** fills
the work area with square corners and no margin. **Close** only hides the window and
its taskbar button; the host and widgets keep running.

The page lives in `manager/` (`index.html`, `style.css`, `main.js`) and is compiled
into the exe, so edits there need a rebuild (widgets hot-reload; the manager doesn't).

Hover a widget for a second and a small dark toolbar appears on its top edge:

- **⠿ Move**: drag the grip (or hold **Alt** and drag anywhere on the card). On release
  the card snaps to a 16px grid inside the monitor's work area (or, with the magnet
  on, to the nearest free block-grid cell; see below). Widget buttons never
  start a drag.
- **2×1 Size**: click to cycle through the widget's `supportedSizes`. The window changes
  in one step to the exact grid size, keeps its top-right corner under your pointer,
  and is clamped so it never goes off screen. There is no free resizing.
- **Pin**: keeps the widget above other windows (and running while a maximized
  window covers the desktop). Click again to put it back on the desktop layer.

Positions, sizes and pins are saved in `widgets/.state.json`. Positions are saved
**per monitor setup**: unplug a monitor and its widgets move onto the primary monitor,
keeping their offset from the nearest corner; plug it back in and your exact layout
for that setup returns.

## Make a widget

```
widgets/
  my-widget/
    widget.json   ← size, position, data feeds, allowed scripts
    index.html    ← links /_kit/kit.css, style.css, main.js
    style.css     ← this widget's own palette and layout
    main.js
```

### Design rules

`_kit/kit.css` sets only geometry, type and controls: a 24px card, concentric 12px
inner panels (`.inset`), `.hero` / `.meta` type, `.pill`, `.icon-btn`, `.segmented`,
`.check`, and the font stacks `.serif` (Newsreader), `.sans` (Inter), `.mono`
(JetBrains Mono). It sets **no colors**. Each widget declares its own opaque palette
in `style.css`:

```css
:root { --surface: #F6F2E9; --ink: #1F1C17; --inset: #EAE3D3; --hairline: rgba(31,28,23,.1); }
```

- Each widget gets one hero element (28–44px) and metadata no smaller than 13.5px at 82% or more of the card's ink.
- No glass, blur, glows, gradient borders, donut gauges, icon-tile grids or status bars.
- Show state changes on the element that changed.
- Each widget gets a distinct palette and object metaphor.
- Animate only `transform` and `opacity`, and only in response to an event.

The fonts come from Google Fonts on first load. Offline, they fall back to
Georgia, Segoe UI Variable and Cascadia Mono.

`widget.json`:

```json
{
  "name": "My Widget",
  "size": "2x1",
  "supportedSizes": ["1x1", "2x1", "2x2"],
  "pinned": false,
  "position": [40, 580],
  "subscribe": ["system"],
  "scripts": {
    "hello": { "run": "powershell.exe", "args": ["-NoProfile", "-Command", "'hi'"], "timeout": 10 }
  }
}
```

| Field | Meaning |
|---|---|
| `size` | Starting grid size: `1x1` 196×196, `2x1` 408×196, `2x2` 408×408, `4x2` 620×408 (card px; the window adds 16px on each side). |
| `supportedSizes` | Sizes the toolbar cycles through. Default `["1x1", "2x1", "2x2"]`. |
| `pinned` | Start above other windows instead of on the desktop. Default `false`. |
| `position` | Where it first appears, until you drag it. Negative numbers count from the right/bottom edge of the screen: `[-40, 40]` = top-right corner. |
| `subscribe` | Data the host pushes. `"system"` = CPU, per-core, memory, network, uptime every 2 s. |
| `scripts` | The **only** commands this widget can run. JS picks a script by id and can't change its command or arguments. |
| `enabled` | `false` hides the widget without deleting it. |

`index.html` links `/_kit/kit.css` and uses the `widget` object, which is injected
into every widget automatically:

```js
widget.on("system", s => { /* s.cpu, s.memUsed, s.memTotal, s.netDown, s.netUp, s.cores, s.uptime */ });
widget.on("pause", paused => { /* an app covers (or uncovers) this widget's monitor */ });
const r = await widget.run("hello");        // { ok, code, stdout, stderr, ms }
await widget.run("hello", "some value");    // the script reads it from the WIDGET_INPUT env var
widget.every(60000, () => {});              // an interval that skips while paused
widget.on("size", size => { /* "1x1" | "2x1" | "2x2": re-render anything size-dependent */ });
widget.size; widget.pinned;                 // current state
```

Lay out each size in CSS with `.widget-card[data-size="1x1"]`, `[data-size="2x1"]`
and `[data-size="2x2"]`. The kit adds the `widget-card` class and `data-size` to
your `.card`, so it is correct before the first paint.

Save any file and that widget reloads within about 200 ms. Editing `_kit/` reloads them all.

## Why it stays light

- **One WebView2 environment** shared by all widgets.
- **The host pushes data.** Widgets run no polling timers. System sampling stops
  when no widget subscribes to it.
- **Animations are CSS `transform`/`opacity`**, which the GPU compositor runs with no
  JavaScript per frame. The clock's hands are three CSS animations; the JS only
  updates the text once a minute.
- **Pauses, never hides, under a maximized app.** When a maximized or full-screen
  window covers a monitor, the unpinned widgets on that monitor get `pause`: the host
  stops sending them data, their `widget.every` timers skip, and CSS animations
  freeze. Their windows stay shown underneath, so restoring the app reveals them
  instantly with no pop-in. Widgets on other monitors keep running, and system
  sampling stops only when no subscriber is running.

## Window frame

Windows draws nothing of its own around a widget. The host turns off DWM's corner
rounding, its 1px border and any backdrop material, and gives WebView2 a fully
transparent background. Each window is the card plus a 16px transparent margin
(`BUFFER` in `src/main.rs`, `--buffer` in `kit.css`), so the card's CSS shadow is
never clipped. `size` and `position` in `widget.json` refer to the card itself.

## Known limits (prototype)

- Widgets are tool windows (`WS_EX_TOOLWINDOW`) on the bottom layer, or topmost when
  pinned, never children of the desktop's `WorkerW` window: `WorkerW` parenting is
  what loses windows when displays change. Each widget window is subclassed:
  `WM_WINDOWPOSCHANGING` forces every z-order change on an unpinned widget to
  `HWND_BOTTOM`, and `WM_STYLECHANGING` keeps the tool-window style even when tao
  rewrites it. The cost is that **Win+D** ("show desktop") hides unpinned widgets too.
- Monitor changes arrive two ways: `WM_DISPLAYCHANGE` through that subclass, and a
  backup comparison of the monitor list every 750 ms. Either one schedules a
  reconcile 400 ms later that moves any off-screen widget onto a live monitor (the
  primary, when its own monitor is gone), re-applies the z-order and keeps it shown.
- The block grid is per monitor and only counts widgets whose center is on that
  monitor. A widget with the magnet off can still be dropped on top of snapped ones.
- The cursor watcher is a global low-level mouse hook. It does almost nothing per
  move, but if it can't be installed (very rare), the log says so and shadow margins
  catch the pointer again as before.
- No widget gallery yet; to add a widget, you add a folder (the manager picks it up
  within a moment).
- WebView data (each widget's `localStorage`, such as the pickleball score) is kept in
  `webview-data` next to the exe, so running a copy of the exe from another folder
  starts with fresh widget storage.
