# Claude Widgets for Windows

Tactile, Claude-mobile-style widgets for the Windows 11 desktop: each widget is a small
HTML/CSS/JS folder that a lightweight Rust host (`tao` + `wry`, WebView2) puts on your
desktop, and a bundled Claude skill lets you create new ones by asking Claude in one sentence.

Comes with eight widgets: a split-flap clock, Airmail (unread mail with tap-to-draft),
Meeting Prep, Signups (week-over-week), a pickleball scoreboard, Pomodoro, System stats
and Quick Actions.

## Prerequisites

- **Windows 11.** WebView2 is built in, so there is nothing to install for it.
- **Git**: `winget install Git.Git`
- **Visual Studio C++ Build Tools** (Rust's linker):
  ```powershell
  winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
  ```
- **Rust**: `winget install Rustlang.Rustup` (then open a new terminal)
- **Claude Code**, the CLI or the Code tab in Claude Desktop, to make widgets by asking.
  It reads skills from `%USERPROFILE%\.claude\skills`.

## Quick start

```powershell
git clone https://github.com/jfreddin/claude-widgets-windows.git
cd claude-widgets-windows
powershell -ExecutionPolicy Bypass -File .\setup.ps1
```

Windows blocks scripts by default, which is why `-ExecutionPolicy Bypass` is there; it
applies to this one run only. Setup:

1. checks for Rust and the C++ build tools, with install commands if either is missing;
2. builds the host (`cargo build --release`; the first build takes a few minutes);
3. installs the Claude skill to `%USERPROFILE%\.claude\skills\windows-claude-widgets\SKILL.md`,
   pointing it at your clone (an older copy is kept as `SKILL.md.bak`);
4. creates **Claude Widgets** on your Desktop;
5. starts the widgets.

Run it again any time (after a `git pull`, say): it stops the host, rebuilds and restarts it.

<details>
<summary>The same steps by hand</summary>

```powershell
cargo build --release

# Install the skill, pointing it at this folder (UTF-8, LF line endings)
$dir = "$env:USERPROFILE\.claude\skills\windows-claude-widgets"
New-Item -ItemType Directory -Force $dir | Out-Null
$text = (Get-Content -Raw .claude\skills\windows-claude-widgets\SKILL.md).Replace("{{PROJECT_DIR}}", (Get-Location).Path) -replace "`r`n", "`n"
[IO.File]::WriteAllText("$dir\SKILL.md", $text, (New-Object Text.UTF8Encoding($false)))

.\target\release\desk-widgets.exe --create-shortcut   # Desktop shortcut
Start-Process .\target\release\desk-widgets.exe        # start the widgets
```
</details>

## Making widgets with Claude

Open Claude Code in any folder and just ask. The skill knows where your widgets live,
the exact file format and the design rules, so the widget appears on your desktop
within a second of Claude writing it. For example:

- "Make me a desktop widget that counts down to my flight on Friday at 7:40."
- "Build a cream recipe-card widget with today's dinner steps and checkboxes."
- "I want a widget showing my GitHub PRs waiting for review, with an Open button."
- "Redesign the Signups widget as a cobalt 2x2 with a daily bar chart."

Each widget is a folder in `widgets\<name>\`: `widget.json`, `index.html`, `style.css`,
`main.js` (and optional sample data in `data.json`). Edit any of them by hand too.

## Using the widgets

**Hover toolbar.** Hover a widget and a small toolbar appears on its top edge:

- **Move**: drag the grip (or hold Alt and drag anywhere on the card).
- **Size**: click to step through the widget's sizes, `1×1` → `2×1` → `2×2` (and `4×2`
  when the widget offers it). The window snaps to the new size in one step.
- **Pin**: keeps the widget above other windows; click again to send it back to the desktop.

**Widget Manager.** Left-click the tray icon (four tiles) or open **Claude Widgets** on
your Desktop. One row per widget:

- **Show / Hide** switch: a hidden widget is fully closed and stays hidden after a restart.
- **Magnet** (snap to grid): locks the widget to an iOS-style grid of 196px cells with
  16px gutters, and keeps it clear of other snapped widgets. **Snap all** in the header
  arranges every widget at once; **Unsnap all** frees them where they stand.
- **Delete**: asks inline, then moves the widget's folder to the Recycle Bin.

The tray menu also has **Reload widgets**, **Open widgets folder**, **Add Desktop shortcut**
and **Quit**. Closing the manager only hides it; **Quit** is the only thing that stops the widgets.

**Scripts are whitelisted.** A widget can only run commands declared in its own
`widget.json`, by name. Page code can pass data (as the `WIDGET_INPUT` environment
variable) but never a command line:

```json
{
  "name": "Quick Actions",
  "size": "2x1",
  "scripts": {
    "disk": { "run": "powershell.exe", "args": ["-NoProfile", "-Command", "Get-PSDrive C"], "timeout": 10 }
  }
}
```
```js
const r = await widget.run("disk");   // { ok, code, stdout, stderr, ms }
```

## Editing

- **Widgets** (`widgets\`): save a file and that widget reloads in about 200 ms. No rebuild.
- **Rust host** (`src\`) or **Widget Manager** page (`manager\`): run `cargo build --release`,
  or simply `setup.ps1` again, which stops, rebuilds and restarts the host.

Under the hood (multi-monitor handling, the cosmetic-shadow cursor hook, the grid math,
the full widget API and design rules): [docs/how-it-works.md](docs/how-it-works.md).
Rules Claude follows for every widget: [CLAUDE.md](CLAUDE.md).

## License

[MIT](LICENSE)
