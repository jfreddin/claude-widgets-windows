# Desk Widgets: rules for every new widget

Host: tao + wry (WebView2) tray app. Don't change the stack, the Rust event bridge,
or the frameless setup: DWM `DWMWCP_DONOTROUND`, `DWMWA_COLOR_NONE`, no backdrop,
no native shadow, a transparent WebView, and a 16px transparent buffer around the card.
Each widget lives in `widgets/<name>/{widget.json, index.html, style.css, main.js}`
and links `/_kit/kit.css`.

## Skill: Tactile Editorial Desktop Widgets

**Philosophy.** Every widget is a standalone physical or editorial object: a scoreboard,
airmail envelope, boarding pass, recipe card, pocket terminal or color-blocked poster.
Never glass panels, generic OS utility cards or uniform dark dashboards.

**Size.** Pick a starting size by content; `size` in widget.json is a grid key and the host adds the buffer.
A 1x1 card is an exact 196×196 square (228×228 window); nothing inside may stretch it.
- Small `"1x1"` (196×196): one hero metric plus a comparison, a 2-counter scoreboard, a countdown, a single status.
  Four elements at most (e.g. label, hero, bar, delta); cut secondary lines before shrinking type.
- Medium `"2x1"` (408×196): two-part info plus an action (next meeting with a Join button), or a 2–3 row list with inline pills.
- Large `"2x2"` (408×408): calendars, multi-step recipes, checklists with 4+ items and progress.
- XL `"4x2"` (620×408): only when declared in `supportedSizes`.

**Every size must work.** Users switch sizes from the hover toolbar, so a widget supports
`supportedSizes` (default `["1x1", "2x1", "2x2"]`) with layouts in CSS:
`.widget-card[data-size="1x1"]` drops secondary columns and keeps the hero,
`[data-size="2x1"]` is the two-zone layout, `[data-size="2x2"]` adds rows, lists or a chart.
No clipping or overflow at any size. If the amount of content depends on size (rows
listed, dots shown), read `widget.size` and re-render on `widget.on("size", …)`.
Leave the top edge's middle-right free of anything that must stay visible on hover:
the kit's toolbar sits there, straddling the card edge.
Only the card takes the pointer: the 16px shadow margin is click-through (the host
decides), so never put anything interactive outside `.widget-card`.
Widgets may sit on the block grid (196px cells, 16px gutters), so the 1x1 / 2x1 / 2x2
cards must keep their exact sizes.

**Geometry.**
- Card: opaque, `--radius: 28px`, padding 18–22px, the kit's ambient shadow.
- Inset panels: radius = outer radius − padding (12–14px), tinted from the card's own hue, never gray.
- 2×1 tonal split: two full-bleed zones of the same hue (darker ~42% / brighter ~58%), no divider line.
- Themed edge detail when the prompt implies an object: crisp, restrained, clipped by the card. For example a 6–8px airmail diagonal stripe, or notched split-flap hinges. Never cheesy 3D.

**Color.**
- Give each widget its own opaque palette: cream `#F6F2E9`, white `#FFFFFF`, cobalt `#153EC4`, crimson `#A91D48`, plum `#450C52`, lime `#DDF53A`, terminal `#0E0F11`, forest `#1F6E43`, coral `#F4A98C`, butter `#FFF08A`.
- Tinted ink: never `#000` or neutral gray on a colored card. Tint the darks toward the hue: `#181A0B` on lime, `#1E1B16` on cream, lavender-white on plum.
- On saturated dark cards, primary text is white and secondary is at least 82% tinted white.

**Type.**
- Serif (Newsreader) for calm, print, literary, morning or recipe widgets.
- Sans (Inter, -0.03em tracking, tabular-nums) for metrics, meetings and lists.
- Mono (JetBrains Mono) for terminal, system or dev widgets.
- One hero anchor at 28–44px bold, filling 35–45% of the card. No ALL-CAPS dashboard headers.
- **Legibility floor (hard rule):** no text below 13.5px (`--text-min`), anywhere,
  at any size: timestamps, captions and labels included. Body text and list rows are
  14–16px (`--text-body` 15px). If it doesn't fit at 13.5px, show less, don't shrink it.
- **Ink floor (hard rule).** Dark cards: primary `#FFFFFF` at 0.95–1, secondary at
  least `rgba(255,255,255,0.82)` (or the same opacity of a tinted white, such as lilac on plum).
  Light cards: primary `#111827`, secondary at least `rgba(0,0,0,0.65)` / `#4B5563`.
  Accents carry meaning, not decoration: gold `#FACC15` bullets on cobalt, mint
  `#7EE7B8` for an upward trend on plum.
- Truncation: never end a line in an ellipsis when it can wrap to two clean lines.

**Micro-visuals.**
- No chart libraries and no donut gauges.
- Period comparison: one rounded pill bar (9–10px thick, `--bar-h`) with a white
  benchmark tick and a compact delta ("9% ahead ↗"). No hairline progress bars.
- Progress: dot-matrix grids or segmented bars.
- Counters: split-flap tiles with knockout digits in the card color and a notched hinge.

**Controls.**
- Primary CTAs (Join, Draft, Reply) are 36–42px tall (`--cta-h` 38px) with 14–15px semibold text.
- Saturated or dark card: at most one primary pill, solid white with text in the card color.
- Light card: secondary buttons are 1px hairline outlines (`rgba(0,0,0,.16)`, transparent) or soft warm fills (`#EAE4D8`). At most one solid accent pill.
- Icons are 1.5px strokes (`< >`, `↻`, `↩`, checkboxes).
- No status bars. Feedback appears on the control that was used.

**Data.**
- Local interactive state (scores, checklists, timers) goes in `localStorage`.
- Sources not wired into the host (meetings, metrics, mail) get realistic sample data in `data.json`, never a "Connect API" empty state. Keep one clearly marked hook in `main.js` for swapping in host events or API/MCP data later.
- Host data: `widget.on("system", …)`. Scripts: `widget.run(id)`, and only for ids declared in widget.json.
- Never start a window drag from widget code; the kit owns dragging (toolbar grip or Alt+drag).

**Motion.**
- Animate only `transform` and `opacity`, only on events. No continuous `requestAnimationFrame` loops.
- Honor `widget.paused` / `.w-paused`. Paused means covered by a maximized app: the
  window stays shown, so never hide or empty the widget on pause; just stop work.
