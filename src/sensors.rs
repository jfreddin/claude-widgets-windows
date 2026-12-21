//! One background thread that samples the system and watches whether the desktop is
//! covered. Widgets never poll: the host pushes a "system" event to the ones that
//! subscribed, and stops sampling while every subscriber is covered. It also
//! notices monitor-layout changes so the host can bring widgets back on screen.

use crate::{win, UserEvent};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Networks, System};
use tao::event_loop::EventLoopProxy;

const SAMPLE_EVERY: Duration = Duration::from_secs(2);
const OCCLUSION_EVERY: Duration = Duration::from_millis(750);

pub fn spawn(proxy: EventLoopProxy<UserEvent>, wanted: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("sensors".into())
        .spawn(move || run(proxy, wanted))
        .expect("spawn sensors thread");
}

fn run(proxy: EventLoopProxy<UserEvent>, wanted: Arc<AtomicBool>) {
    let Ok(mut sys) = System::new() else {
        return eprintln!("[widgets] system sensors unavailable");
    };
    let Ok(mut nets) = Networks::new_with_refreshed_list() else {
        return eprintln!("[widgets] network sensors unavailable");
    };
    // CPU usage is a difference between two readings: take a baseline so the first
    // value sent to widgets is real instead of a spike.
    sys.refresh_cpu_usage();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    let mut covered: Option<win::Rect> = None;
    // WM_DISPLAYCHANGE is *sent* to top-level windows, so it never reaches tao's event
    // loop. Comparing the monitor-layout signature here catches every topology change
    // (plug/unplug, resolution, arrangement, primary switch) with one cheap call.
    let mut layout = win::layout_signature(&win::monitors());
    let mut last_sample = Instant::now() - SAMPLE_EVERY;
    let mut last_net = Instant::now();

    loop {
        let now_layout = win::layout_signature(&win::monitors());
        if now_layout != layout {
            layout = now_layout;
            if proxy.send_event(UserEvent::DisplayChanged).is_err() {
                return;
            }
        }

        let now_covered = win::covered_monitor();
        if now_covered != covered {
            covered = now_covered;
            if proxy.send_event(UserEvent::Covered(covered)).is_err() {
                return;
            }
        }

        // `wanted` is false when no subscribed widget is visible (all paused or none).
        if wanted.load(Ordering::Relaxed) && last_sample.elapsed() >= SAMPLE_EVERY {
            last_sample = Instant::now();
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            nets.refresh(true);
            let secs = last_net.elapsed().as_secs_f64().max(0.001);
            last_net = Instant::now();
            let (mut rx, mut tx) = (0u64, 0u64);
            for (_, data) in &nets {
                rx += data.received();
                tx += data.transmitted();
            }
            let payload = json!({
                "cpu": (sys.global_cpu_usage() * 10.0).round() / 10.0,
                "cores": sys.cpus().iter().map(|c| c.usage().round()).collect::<Vec<_>>(),
                "memUsed": sys.used_memory(),
                "memTotal": sys.total_memory(),
                "netDown": (rx as f64 / secs) as u64,
                "netUp": (tx as f64 / secs) as u64,
                "uptime": System::uptime().unwrap_or(0),
            });
            if proxy.send_event(UserEvent::System(payload.to_string())).is_err() {
                return;
            }
        }

        std::thread::sleep(OCCLUSION_EVERY);
    }
}
