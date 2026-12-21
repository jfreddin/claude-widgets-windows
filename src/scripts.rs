//! Runs a widget's allowlisted script off the UI thread and posts the result back.

use crate::widget::Script;
use crate::UserEvent;
use serde_json::json;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_OUTPUT: usize = 64 * 1024;

pub fn spawn(
    proxy: EventLoopProxy<UserEvent>,
    widget: String,
    req: u64,
    script: Script,
    cwd: PathBuf,
    input: Option<String>,
) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let result = run(&script, &cwd, input.as_deref());
        let ms = started.elapsed().as_millis() as u64;
        let payload = match result {
            Ok((code, stdout, stderr)) => json!({ "ok": code == Some(0), "code": code, "stdout": stdout, "stderr": stderr, "ms": ms }),
            Err(e) => json!({ "ok": false, "code": null, "stdout": "", "stderr": e, "ms": ms }),
        };
        let _ = proxy.send_event(UserEvent::ScriptDone { widget, req, payload: payload.to_string() });
    });
}

fn run(script: &Script, cwd: &PathBuf, input: Option<&str>) -> Result<(Option<i32>, String, String), String> {
    let mut cmd = Command::new(&script.run);
    cmd.args(&script.args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    // Widgets can hand a script a value, but only as data in an environment variable.
    if let Some(v) = input {
        cmd.env("WIDGET_INPUT", v);
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", script.run))?;

    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let out_t = std::thread::spawn(move || read_capped(&mut out));
    let err_t = std::thread::spawn(move || read_capped(&mut err));

    let deadline = Instant::now() + Duration::from_secs(script.timeout.max(1));
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let stdout = out_t.join().unwrap_or_default();
    let mut stderr = err_t.join().unwrap_or_default();
    match status {
        Some(s) => Ok((s.code(), stdout, stderr)),
        None => {
            stderr.push_str(&format!("\n(killed after {}s timeout)", script.timeout));
            Ok((None, stdout, stderr))
        }
    }
}

fn read_capped(r: &mut impl Read) -> String {
    let mut buf = Vec::new();
    let _ = r.take(MAX_OUTPUT as u64).read_to_end(&mut buf);
    // Drain the rest so the child never blocks on a full pipe.
    let _ = std::io::copy(r, &mut std::io::sink());
    String::from_utf8_lossy(&buf).trim_end().to_string()
}
