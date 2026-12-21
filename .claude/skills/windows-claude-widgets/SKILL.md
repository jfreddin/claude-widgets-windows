---
name: windows-claude-widgets
description: Use this skill, NOT iphone-widget-builder, android-widget-builder or a browser Artifact, whenever the user asks to make, build, create, redesign, restyle, resize or fix a widget for their Windows desktop, or just "a widget" with no device named (unless they explicitly ask for iPhone, iPad, Android or a web artifact). Widgets are folders in the user's desktop-widget project (Rust tao + wry/WebView2 tray host). Gives the absolute project path, file layout, widget.json schema, kit API, host events and the hard visual rules.
---

# Windows Claude widgets

**Where to write (absolute paths; use these from any session, whatever its folder):**
<!-- setup.ps1 replaces {{PROJECT_DIR}} with the clone's path when it installs this skill. -->
- Project: `{{PROJECT_DIR}}`
- Widgets: `{{PROJECT_DIR}}\widgets\<id>\` (one new folder per widget)
- Kit (read-only reference): `{{PROJECT_DIR}}\widgets\_kit\kit.css` and `kit.js`
- Read `{{PROJECT_DIR}}\CLAUDE.md` and one reference widget before writing.

Do NOT make an iPhone/Android widget or an Artifact for a desktop request: the deliverable
is the four files written into that `widgets\` folder. If the project folder is missing,
say so and ask the user where the project now lives; don't recreate it elsewhere.

**Seeing it:** the running host hot-reloads new folders, so the widget appears on the desktop
within a second. If no `desk-widgets.exe` is running, the user starts it from the Desktop
shortcut `Claude Widgets.lnk` (it runs `{{PROJECT_DIR}}\target\release\desk-widgets.exe --manager` in `{{PROJECT_DIR}}`). After changing Rust or `manager\` files, run `cargo build --release` in `{{PROJECT_DIR}}` (quit the host from the tray first).
The tray icon opens the Widget Manager (show/hide, magnet, delete).

The host is a Rust tray app (tao 0.38 + wry 0.58, WebView2): **not Tauri**, so there is no
`invoke()` and no `data-tauri-*` attribute. Widget code talks to the host only through
the injected `widget` object. Never edit `src\`, the frameless DWM setup, or `_kit\`
to build a widget.

## Files and discovery
- One folder per widget: `widgets/<id>/` (id = folder name, kebab-case). Required:
  `widget.json`, `index.html`, `style.css`, `main.js`. Optional: `data.json` (sample data).
- The host loads every folder in `widgets/` that has a valid `widget.json`, skipping names that start with `_` or `.`.
  Saving any file hot-reloads that widget within about 200ms, and a `widget.json` edit respawns its window.
  Nothing needs restarting, and no Rust rebuild is needed.
- Pages are served at `http://widget.localhost/<id>/`. Shared kit: `/_kit/kit.css` (link it),
  `/_kit/kit.js` (injected by the host before your scripts; do NOT add a script tag).
- `widgets/.state.json` is host-owned (positions per monitor layout, sizes, pins,
  `visible`, `snapToGrid`). Never write it. It overrides `widget.json` defaults.

## widget.json (every real field; all optional except `name`)
| field | type | default | meaning |
|---|---|---|---|
| `name` | string | "" | Title shown in the Widget Manager |
| `size` | `"1x1"`\|`"2x1"`\|`"2x2"`\|`"4x2"` | `"1x1"` | starting size; unknown keys fail to load |
| `supportedSizes` | string[] | `["1x1","2x1","2x2"]` | sizes the hover toolbar cycles through |
| `pinned` | bool | false | start topmost instead of on the desktop layer |
| `snapToGrid` | bool | false | start locked to the block grid |
| `position` | [x, y] | cascade from 60,60 | card top-left in logical px; negative counts from right/bottom |
| `subscribe` | string[] | [] | host feeds; only `"system"` exists |
| `scripts` | {id: {run, args?, timeout?}} | {} | the ONLY commands JS may run (`timeout` seconds, default 15) |
| `enabled` | bool | true | default shown/hidden (Manager's switch overrides it) |

Card sizes (logical px; window = card + 16px transparent buffer each side):
`1x1` 196×196 · `2x1` 408×196 · `2x2` 408×408 · `4x2` 620×408 (named 4x2, but 3 cells wide; use only if listed in `supportedSizes`).
Grid: 196px cells, 16px gutters (212 stride), 24px from the work-area edges. Cards must stay exactly
these sizes so they interlock: two 1x1 cards plus a gutter equal one 2x1.

## index.html (exact boilerplate)
```html
<!doctype html>
<html>
<head>
<meta charset="utf-8">
<link rel="stylesheet" href="/_kit/kit.css">
<link rel="stylesheet" href="style.css">
</head>
<body>
  <div class="card">  <!-- kit adds .widget-card + data-size; ONE card, nothing outside it -->
    …
  </div>
  <script src="main.js"></script>
</body>
</html>
```
```json
{ "name": "Focus Timer", "size": "1x1", "supportedSizes": ["1x1", "2x1", "2x2"] }
```

## Kit API (`widget`, global)
- `widget.size` / `widget.sizes`. `widget.on("size", s => …)` runs after a size change. By then `.widget-card[data-size]`
  and `<html data-size>` are already set. Re-render anything count-based (rows, dots) here.
- `widget.on("system", d => …)` needs `"subscribe": ["system"]`. It fires every 2s while unpaused with
  `{cpu, cores[], memUsed, memTotal, netDown, netUp, uptime}` (cpu %, bytes, bytes/s, seconds).
- `widget.run(id, input?)` returns a Promise of `{ok, code, stdout, stderr, ms}`. `id` must be a key in `scripts`.
  `input` reaches the process only as the `WIDGET_INPUT` env var (never argv). The working directory is the widget folder.
- `widget.paused` / `widget.on("pause", p => …)` / class `.w-paused` on `<html>`: an app
  covers this monitor. The window stays shown: stop timers/fetches, never hide or blank content.
- `widget.every(ms, fn)`: interval that skips while paused (use it for all polling).
- `widget.pinned`, `widget.fmt.bytes(n)`, `.pct(n)`, `.duration(sec)`, `widget.log(...)` (host stdout).
- Host messages (internal, for reference only): page→host `window.ipc.postMessage(JSON)` with
  `t` = `ready|drag|size|pin|hover|run|log`; host→page `widget._emit(topic, data)` with topics
  `system|pause|size|pinned|__script`. Don't post these yourself; use the API above.

## What the kit and host already do (never duplicate)
- Hover toolbar `.w-bar` (⠿ move, size, pin) on the card's top edge, middle-right. Keep that zone free of anything that
  must stay visible on hover. Dragging only starts from the grip or Alt+drag. Never start a drag from widget code.
- Only `.widget-card` takes the pointer: the 16px shadow buffer is click-through (host
  cursor hook). Put nothing interactive or visible outside the card.
- Fonts (Inter, Newsreader, JetBrains Mono) are imported by kit.css. Don't re-import or bundle them.

## kit.css contract
- Your `style.css` sets the palette on `:root`: `--surface` (opaque card bg), `--ink`,
  `--inset` (nested panel tint, same hue), `--hairline`. Also set `--radius: 28px` (the kit default is 24).
- Tokens: `--buffer:16px` (never change) · `--pad:18px` · `--inner-pad:12px` ·
  `--radius-inner` (radius − inner-pad) · `--gap:10px` · `--text-min:13.5px` ·
  `--text-body:15px` · `--text-title:17px` · `--cta-h:38px` · `--bar-h:10px` ·
  `--serif` `--sans` `--mono` · `--ease` `--spring`.
- Classes: `.card`/`.widget-card`, `.inset`, `.hero` (44px tabular), `.serif` `.sans` `.mono`
  `.num`, `.meta` (13.5px at 0.82 opacity), `.row` `.spread` `.stack` `.grow`, `.pill`, `.icon-btn`,
  `.segmented`, `.check`. Size layouts: `.widget-card[data-size="1x1"|"2x1"|"2x2"] …`.

## Hard visual rules (non-negotiable)
**Object, not dashboard.** Each widget is a tactile physical or editorial object (scoreboard,
airmail envelope, boarding pass, split-flap clock, recipe card). Opaque per-widget palette:
cream `#F6F2E9`, white, cobalt `#153EC4`, crimson `#A91D48`, plum `#450C52`, lime `#DDF53A`,
terminal `#0E0F11`, forest `#1F6E43`, coral `#F4A98C`, butter `#FFF08A`. No glassmorphism, blur,
backdrop-filter, neon glow, gradients-as-decoration, or ALL-CAPS dashboard headers.

**Geometry.** 28px card radius. Inner panels use concentric radii (12–14px), tinted from the card's hue, never gray.
On 2x1, use a full-bleed two-tone split of one hue (darker ~42% / brighter ~58%) with no divider line.
Add an edge motif only when the prompt implies an object (6–8px airmail stripe, notched flap hinge), and clip it
inside the card. A 1x1 is an exact square; nothing may stretch it.

**Type floors.**
- Nothing is ever below 13.5px (`--text-min`), including timestamps and captions. Never use 10–12px.
- Body and list text is 14–16px.
- One hero anchor at 28–44px bold, covering 35–45% of the card.
- Use serif for calm or editorial widgets, sans (-0.03em, tabular-nums) for metrics and lists, mono for dev or system widgets.
- If something doesn't fit, show less; don't shrink it.

**Ink floors.**
- Dark or saturated cards: primary `#FFFFFF` at 0.95–1.0, secondary ≥ `rgba(255,255,255,0.82)`.
- Light white or cream cards: primary `#111827` or `#1E1B16`, secondary ≥ `rgba(0,0,0,0.65)` / `#4B5563`. Never `#9CA3AF`.
- Bright cards (lime, butter): ink tinted toward the hue, e.g. `#181A0B` on lime. Never `#000`.
- Accents carry meaning: gold `#FACC15` bullets on cobalt, mint `#7EE7B8` for upward trends on plum.

**Content budget.** Show only what was asked. Never invent filler such as date ranges, "+1 more", or extra streak dots.
- 1x1: at most 3–4 elements (e.g. label, hero, bar, delta).
- 2x1: at most 2 roomy rows (paginate with `‹ ›`) or 3 concise bullets.
- Lines wrap to 2 clean lines. Never truncate mid-word with "…".

**Controls.**
- Primary CTA pills are 36–42px tall (`--cta-h`) with 14–15px semibold text.
- Saturated card: one solid white pill, with its text in the card color.
- Light card: 1px hairline outline (`rgba(0,0,0,.16)`) or warm-sand `#EAE4D8` pills. At most one solid accent pill.
- Icons use 1.5px strokes. Feedback appears on the control that was used; no status bars.

**Micro-visuals.** No chart libraries and no donut gauges.
- Comparison: one rounded pill bar, 9–10px thick (`--bar-h`), with a white benchmark tick and a compact delta ("9% ahead ↗").
- Progress: segmented bars or dot grids. Counters: split-flap tiles.

**Data.**
- Interactive state (scores, checks, timers) goes in `localStorage`.
- For sources the host doesn't provide (mail, calendar, metrics), ship realistic mid-range sample data in `data.json`,
  loaded with `fetch("data.json", {cache:"no-store"})`. Keep one clearly marked `// ---- DATA HOOK ----` function in `main.js`
  that returns the shape, and note how to swap in `widget.run("<script>")`. Never show an empty "Connect API" state.

**Performance.** Animate only `transform` and `opacity` with CSS transitions, and only on events.
No `requestAnimationFrame` loops, no continuous animations, and no polling faster than needed (use `widget.every`).

## Every size must work
Support each size in `supportedSizes` with CSS for `[data-size]`:
- 1x1 keeps only the hero.
- 2x1 is the two-zone layout.
- 2x2 adds rows, a list or a chart.

No clipping or overflow at any size. Check all sizes before finishing.

## Reference widgets (read one before building)
- `widgets/signups/`: plum 1x1 metric, pill bar + benchmark tick, `data.json` + DATA HOOK.
- `widgets/airmail/`: white 2x1 mail list with stripe edge and paginated rows.
- `widgets/next-meeting/`: Meeting Prep, 2x1 tonal split with a Join CTA.
- `widgets/pickleball/`: lime 1x1 split-flap scoreboard, tap to score, `localStorage`.
- `widgets/quick-actions/`: `scripts` + `widget.run`. `widgets/system-stats/`: `subscribe: ["system"]`.

## Finish checklist
1. All four files exist, `widget.json` parses, and the size keys are valid.
2. Every text size is ≥ 13.5px and every ink color meets its floor.
3. Each supported size renders with no overflow or ellipsis, and a 1x1 is square.
4. Nothing interactive sits outside `.card`, and no drag code is in the widget.
5. Pausing stops work without hiding content. No rAF loops.
