//! App icon art (a 2x2 grid of rounded tiles, drawn in code so the app ships no image
//! files) and the "Claude Widgets" Desktop shortcut.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

/// Terracotta: reads on both light and dark taskbars.
pub const ACCENT: [u8; 3] = [0xC9, 0x52, 0x38];

/// RGBA pixels of the tile grid at `size` px in one color.
pub fn tiles_rgba(size: usize, rgb: [u8; 3]) -> Vec<u8> {
    let k = size as f32 / 32.0;
    let (tile, r) = (13.0 * k, 3.5 * k);
    let mut px = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            for (ox, oy) in [(2.0, 2.0), (17.0, 2.0), (2.0, 17.0), (17.0, 17.0)] {
                let (lx, ly) = (fx - ox * k, fy - oy * k);
                if lx < 0.0 || ly < 0.0 || lx > tile || ly > tile {
                    continue;
                }
                let d = ((lx - lx.clamp(r, tile - r)).powi(2) + (ly - ly.clamp(r, tile - r)).powi(2)).sqrt();
                let a = (r + 0.5 - d).clamp(0.0, 1.0);
                if a > 0.0 {
                    let i = (y * size + x) * 4;
                    px[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], (a * 255.0) as u8]);
                }
            }
        }
    }
    px
}

/// A Windows .ico holding the tile grid at several sizes (32-bit BMP entries).
fn ico_bytes(rgb: [u8; 3]) -> Vec<u8> {
    let sizes = [16usize, 32, 48, 256];
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let px = tiles_rgba(s, rgb);
            let mask_row = s.div_ceil(32) * 4;
            let mut img = Vec::with_capacity(40 + s * s * 4 + mask_row * s);
            for v in [40u32, s as u32, 2 * s as u32] {
                img.extend(v.to_le_bytes()); // biSize, biWidth, biHeight (color + mask)
            }
            img.extend(1u16.to_le_bytes()); // biPlanes
            img.extend(32u16.to_le_bytes()); // biBitCount
            img.extend([0u8; 24]); // compression, image size, resolution, palette: all 0
            for y in (0..s).rev() {
                for x in 0..s {
                    let i = (y * s + x) * 4;
                    img.extend([px[i + 2], px[i + 1], px[i], px[i + 3]]); // BGRA, bottom-up
                }
            }
            img.extend(std::iter::repeat_n(0u8, mask_row * s)); // AND mask: alpha does the work
            img
        })
        .collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (s, img) in sizes.iter().zip(&images) {
        let dim = if *s >= 256 { 0 } else { *s as u8 };
        out.extend([dim, dim, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((img.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in images {
        out.extend(img);
    }
    out
}

/// Create (or refresh) "Claude Widgets.lnk" on the user's Desktop. It runs this exe
/// with `--manager` from the folder that holds `widgets/`, so it opens the Widget
/// Manager, starting the host first if it isn't running. Returns the shortcut's path.
pub fn create_desktop_shortcut(widgets_dir: &Path) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let work = widgets_dir.parent().unwrap_or(widgets_dir);
    let icon = exe.with_file_name("claude-widgets.ico");
    std::fs::write(&icon, ico_bytes(ACCENT)).map_err(|e| format!("could not write the icon: {e}"))?;

    // WScript.Shell makes .lnk files; paths go in as single-quoted literals.
    let q = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let script = format!(
        "$ErrorActionPreference='Stop';\
         $lnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Claude Widgets.lnk';\
         $s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk);\
         $s.TargetPath = {exe}; $s.Arguments = '--manager'; $s.WorkingDirectory = {work};\
         $s.IconLocation = {icon} + ',0'; $s.Description = 'Open the Widget Manager';\
         $s.Save(); Write-Output $lnk",
        exe = q(&exe),
        work = q(work),
        icon = q(&icon),
    );
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
}
