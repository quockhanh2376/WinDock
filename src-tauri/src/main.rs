#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod log;
mod model;
mod platform;
mod publicip;
mod tray;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, RunEvent, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use model::{Machine, Nic, Stats};

const WIDGET: &str = "widget";
const NET_INTERVAL: Duration = Duration::from_secs(3);
const PUBLIC_IP_INTERVAL: Duration = Duration::from_secs(60);

pub struct AppState {
    pub cfg: Mutex<config::Config>,
    cfg_dirty: AtomicBool,
    machine: Mutex<Option<Machine>>,
    nics: Mutex<Vec<Nic>>,
    public_ip: Mutex<Option<String>>,
    net_poke: Mutex<mpsc::Sender<()>>,
    ip_poke: Mutex<mpsc::Sender<()>>,
}

/// Change settings, persist them, and push them to the widget and the tray menu.
pub fn apply_settings(app: &AppHandle, f: impl FnOnce(&mut config::Config)) {
    let st = app.state::<AppState>();
    let cfg = {
        let mut g = st.cfg.lock().unwrap();
        f(&mut g);
        g.clone()
    };
    config::save(&cfg);
    let _ = app.emit("settings", &cfg);
    tray::sync(app);
}

// ---------------------------------------------------------------- commands

#[derive(Serialize)]
struct Snapshot {
    machine: Option<Machine>,
    nics: Vec<Nic>,
    public_ip: Option<String>,
    settings: config::Config,
    elevated: bool,
    version: &'static str,
}

#[tauri::command]
fn get_snapshot(state: State<AppState>) -> Snapshot {
    Snapshot {
        machine: state.machine.lock().unwrap().clone(),
        nics: state.nics.lock().unwrap().clone(),
        public_ip: state.public_ip.lock().unwrap().clone(),
        settings: state.cfg.lock().unwrap().clone(),
        elevated: platform::is_elevated(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command]
fn start_drag(window: WebviewWindow, state: State<AppState>) {
    if !state.cfg.lock().unwrap().locked {
        let _ = window.start_dragging();
    }
}

#[tauri::command]
fn set_locked(app: AppHandle, locked: bool) {
    apply_settings(&app, |c| c.locked = locked);
}

/// The widget's X button: hide to the tray. Left-click the tray icon to show it
/// again; right-click → Quit WinDock exits completely.
#[tauri::command]
fn hide_widget(app: AppHandle) {
    set_widget_visible(&app, false);
}

/// The user hid the widget (X button or tray). Every start begins shown.
static USER_HIDDEN: AtomicBool = AtomicBool::new(false);

pub fn set_widget_visible(app: &AppHandle, show: bool) {
    USER_HIDDEN.store(!show, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(WIDGET) {
        let _ = if show { w.show() } else { w.hide() };
    }
}

pub fn toggle_widget(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WIDGET) {
        let visible = w.is_visible().unwrap_or(true);
        set_widget_visible(app, !visible);
    }
}

/// Opacity slider on the widget: background alpha 10%–100%.
#[tauri::command]
fn set_opacity(app: AppHandle, opacity: f64) {
    let o = (opacity.clamp(0.1, 1.0) * 100.0).round() / 100.0;
    apply_settings(&app, |c| c.opacity = o);
}

/// Ctrl + mouse wheel on the widget: zoom between 80% and 200%.
#[tauri::command]
fn set_zoom(app: AppHandle, zoom: f64) {
    let z = (zoom.clamp(0.8, 2.0) * 20.0).round() / 20.0;
    apply_settings(&app, |c| c.zoom = z);
}

#[tauri::command]
fn set_expanded(state: State<AppState>, name: String, open: bool) {
    let mut c = state.cfg.lock().unwrap();
    c.collapsed.retain(|n| n != &name);
    if !open {
        c.collapsed.push(name);
    }
    state.cfg_dirty.store(true, Ordering::Relaxed);
}

/// Theme button on the widget: "dark" or "light".
#[tauri::command]
fn set_theme(app: AppHandle, theme: String) {
    let t = if theme == "light" { "light" } else { "dark" };
    apply_settings(&app, |c| c.theme = t.into());
}

/// Fit the native window to the card. While a left/top corner is being dragged,
/// `keep_right` / `keep_bottom` keep the opposite edge fixed so the widget grows
/// toward the dragged corner.
#[tauri::command]
fn resize(
    window: WebviewWindow,
    state: State<AppState>,
    w: f64,
    h: f64,
    keep_right: Option<bool>,
    keep_bottom: Option<bool>,
) {
    let size = LogicalSize::new(w.max(120.0), h.max(40.0));
    let (snap_x, snap_y) = {
        let c = state.cfg.lock().unwrap();
        (c.snap_x.clone(), c.snap_y.clone())
    };
    // Snapped to an edge: stay glued to it whatever the new size is.
    if snap_x.is_some() || snap_y.is_some() {
        if let Ok(sf) = window.scale_factor() {
            let new = size.to_physical::<u32>(sf);
            let _ = window.set_size(size);
            if let Some(p) = snapped_position(&window, new.width as i32, new.height as i32, &snap_x, &snap_y) {
                let _ = window.set_position(p);
            }
            return;
        }
    }
    let (kr, kb) = (keep_right.unwrap_or(false), keep_bottom.unwrap_or(false));
    if let (Ok(pos), Ok(old), Ok(sf)) = (window.outer_position(), window.outer_size(), window.scale_factor()) {
        let new = size.to_physical::<u32>(sf);
        let (w, h) = (new.width as i32, new.height as i32);
        let mut x = if kr { pos.x + old.width as i32 - w } else { pos.x };
        let mut y = if kb { pos.y + old.height as i32 - h } else { pos.y };
        // Never let the widget grow under the taskbar / off the work area.
        if let Some((l, t, r, b, _)) = work_area(&window, x, y, w, h) {
            x = x.min(r - w).max(l);
            y = y.min(b - h).max(t);
        }
        if (x, y) != (pos.x, pos.y) {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = window.set_size(size);
}

#[tauri::command]
async fn set_nic(app: AppHandle, name: String, enable: bool) -> Result<(), String> {
    let result = tauri::async_runtime::spawn_blocking(move || platform::set_adapter(&name, enable))
        .await
        .map_err(|e| e.to_string())?;
    let _ = app.state::<AppState>().net_poke.lock().unwrap().send(());
    result
}

#[tauri::command]
fn open_network() {
    platform::open_network_connections();
}

// ---------------------------------------------------------------- edge snapping

const SNAP_DISTANCE: f64 = 20.0; // logical px: drop this close to an edge to snap
const SNAP_GAP: f64 = 8.0; // logical px kept between a snapped widget and the edge

/// Work area (screen minus taskbar) of the monitor holding the window's center,
/// plus that monitor's scale factor.
fn work_area(win: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) -> Option<(i32, i32, i32, i32, f64)> {
    let (cx, cy) = (x + w / 2, y + h / 2);
    let monitors = win.available_monitors().unwrap_or_default();
    let m = monitors
        .iter()
        .find(|m| {
            let (p, s) = (m.position(), m.size());
            cx >= p.x && cy >= p.y && cx < p.x + s.width as i32 && cy < p.y + s.height as i32
        })
        .cloned()
        .or_else(|| win.current_monitor().ok().flatten())?;
    let wa = m.work_area();
    let (l, t) = (wa.position.x, wa.position.y);
    Some((l, t, l + wa.size.width as i32, t + wa.size.height as i32, m.scale_factor()))
}

/// Position that keeps a `w`×`h` window on its snapped edges (None if not snapped).
fn snapped_position(
    win: &WebviewWindow,
    w: i32,
    h: i32,
    snap_x: &Option<String>,
    snap_y: &Option<String>,
) -> Option<PhysicalPosition<i32>> {
    let pos = win.outer_position().ok()?;
    let (l, t, r, b, sf) = work_area(win, pos.x, pos.y, w, h)?;
    let gap = (SNAP_GAP * sf).round() as i32;
    let x = match snap_x.as_deref() {
        Some("left") => l + gap,
        Some("right") => r - gap - w,
        _ => pos.x,
    };
    let y = match snap_y.as_deref() {
        Some("top") => t + gap,
        Some("bottom") => b - gap - h,
        _ => pos.y,
    };
    // Taller / wider than the work area: keep the header (top-left) on screen.
    Some(PhysicalPosition::new(x.max(l), y.max(t)))
}

/// After a drag: snap to any work-area edge within SNAP_DISTANCE, remember which.
fn snap_after_drag(app: &AppHandle) {
    let Some(win) = app.get_webview_window(WIDGET) else { return };
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { return };
    let (w, h) = (size.width as i32, size.height as i32);
    let Some((l, t, r, b, sf)) = work_area(&win, pos.x, pos.y, w, h) else { return };
    let reach = ((SNAP_DISTANCE + SNAP_GAP) * sf).round() as i32;
    // `d` is the free space between the widget and an edge; negative means the widget
    // was dropped past that edge (e.g. over the taskbar), which also snaps to it.
    let near = |d: i32| d <= reach;
    let snap_x = if near(pos.x - l) {
        Some("left")
    } else if near(r - (pos.x + w)) {
        Some("right")
    } else {
        None
    };
    let snap_y = if near(pos.y - t) {
        Some("top")
    } else if near(b - (pos.y + h)) {
        Some("bottom")
    } else {
        None
    };
    let (snap_x, snap_y) = (snap_x.map(String::from), snap_y.map(String::from));
    if let Some(p) = snapped_position(&win, w, h, &snap_x, &snap_y) {
        let _ = win.set_position(p);
    }
    let st = app.state::<AppState>();
    let mut c = st.cfg.lock().unwrap();
    c.snap_x = snap_x;
    c.snap_y = snap_y;
    st.cfg_dirty.store(true, Ordering::Relaxed);
}

// ---------------------------------------------------------------- window

fn create_widget(app: &AppHandle) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, WIDGET, WebviewUrl::App("index.html".into()))
        .title("WinDock")
        .inner_size(340.0, 260.0)
        .decorations(false)
        .transparent(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .build()?;

    let (x, y) = {
        let c = app.state::<AppState>().cfg.lock().unwrap().clone();
        (c.x, c.y)
    };
    win.set_position(initial_position(&win, x, y))?;
    platform::desktop::attach(win.hwnd()?.0 as isize);
    let app_snap = app.clone();
    platform::desktop::on_move_end(move || {
        // Runs inside the window procedure; finish the move first.
        let a = app_snap.clone();
        let _ = app_snap.run_on_main_thread(move || snap_after_drag(&a));
    });
    win.show()?;

    let w2 = win.clone();
    let app2 = app.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Moved(_) = e {
            if let Ok(p) = w2.outer_position() {
                let st = app2.state::<AppState>();
                let mut c = st.cfg.lock().unwrap();
                if c.x != Some(p.x) || c.y != Some(p.y) {
                    c.x = Some(p.x);
                    c.y = Some(p.y);
                    st.cfg_dirty.store(true, Ordering::Relaxed);
                }
            }
        }
    });
    Ok(())
}

/// Saved position if it is still on a connected monitor, else top-left of the primary monitor.
fn initial_position(win: &WebviewWindow, x: Option<i32>, y: Option<i32>) -> PhysicalPosition<i32> {
    if let (Some(x), Some(y)) = (x, y) {
        let monitors = win.available_monitors().unwrap_or_default();
        let on_screen = monitors.iter().any(|m| {
            let (p, s) = (m.position(), m.size());
            let (cx, cy) = (x + 40, y + 20);
            cx >= p.x && cy >= p.y && cx < p.x + s.width as i32 && cy < p.y + s.height as i32
        });
        if on_screen {
            return PhysicalPosition::new(x, y);
        }
    }
    // First run: top-left corner of the primary monitor's work area (clear of a
    // taskbar docked on the left/top).
    if let Ok(Some(m)) = win.primary_monitor() {
        let margin = (12.0 * m.scale_factor()) as i32;
        let wa = m.work_area();
        return PhysicalPosition::new(wa.position.x + margin, wa.position.y + margin);
    }
    PhysicalPosition::new(100, 100)
}

// ---------------------------------------------------------------- background work

/// Unless the user hid it, keep the widget visible on the desktop. At logon Explorer
/// can bring up its desktop after WinDock and cover the widget; re-place it then.
/// Checked every second for the first 3 minutes, then every 5 seconds.
fn spawn_keep_visible(app: AppHandle) {
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        loop {
            let fast = start.elapsed() < Duration::from_secs(180);
            std::thread::sleep(Duration::from_secs(if fast { 1 } else { 5 }));
            if USER_HIDDEN.load(Ordering::SeqCst) {
                continue;
            }
            let Some(reason) = platform::desktop::hidden_reason() else { continue };
            if reason == platform::desktop::UNDER_DESKTOP && platform::desktop::lift_above_desktop() {
                log::write(&format!("widget was {reason}; lifted above the desktop"));
                continue;
            }
            // Same as tray hide + show.
            log::write(&format!("widget was {reason}; showing it again"));
            let a = app.clone();
            let _ = app.run_on_main_thread(move || {
                if USER_HIDDEN.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(w) = a.get_webview_window(WIDGET) {
                    let _ = w.hide();
                    let _ = w.unminimize();
                    let _ = w.show();
                }
                platform::desktop::lift_above_desktop();
            });
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// CPU/RAM every second; also flushes pending config changes.
fn spawn_stats(app: AppHandle) {
    std::thread::spawn(move || {
        let mut sys = sysinfo::System::new();
        loop {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            let _ = app.emit(
                "stats",
                Stats { cpu: sys.global_cpu_usage(), ram_used: sys.used_memory(), ram_total: sys.total_memory() },
            );
            let st = app.state::<AppState>();
            if st.cfg_dirty.swap(false, Ordering::Relaxed) {
                let c = st.cfg.lock().unwrap().clone();
                config::save(&c);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// NICs every 3 s (or right after a NIC is toggled); machine info every minute.
fn spawn_net(app: AppHandle, poke: mpsc::Receiver<()>) {
    std::thread::spawn(move || {
        let collector = match platform::Collector::new() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[net] {e}");
                let _ = app.emit("toast", format!("WMI: {e}"));
                return;
            }
        };
        let mut tick: u64 = 0;
        let mut last_sig: Option<String> = None;
        loop {
            let st = app.state::<AppState>();
            if tick % 20 == 0 {
                let m = collector.machine();
                let changed = {
                    let mut g = st.machine.lock().unwrap();
                    let changed = g.as_ref() != Some(&m);
                    if changed {
                        *g = Some(m.clone());
                    }
                    changed
                };
                if changed {
                    let _ = app.emit("machine", &m);
                }
            }

            let nics = collector.nics();
            let changed = {
                let mut g = st.nics.lock().unwrap();
                let changed = *g != nics;
                if changed {
                    *g = nics.clone();
                }
                changed
            };
            if changed {
                let _ = app.emit("nics", &nics);
            }

            // Re-check the public IP right away when the network situation changes.
            let sig = nics
                .iter()
                .filter(|n| n.connected)
                .map(|n| format!("{}:{}:{}:{}", n.name, n.ipv4.join(","), n.gateways.join(","), n.internet))
                .collect::<Vec<_>>()
                .join("|");
            if last_sig.as_ref().is_some_and(|s| *s != sig) {
                let _ = st.ip_poke.lock().unwrap().send(());
            }
            last_sig = Some(sig);

            tick += 1;
            let _ = poke.recv_timeout(NET_INTERVAL);
            while poke.try_recv().is_ok() {}
        }
    });
}

/// Public IP every minute; the widget is only updated when the IP changes.
fn spawn_public_ip(app: AppHandle, poke: mpsc::Receiver<()>) {
    std::thread::spawn(move || loop {
        let ip = publicip::fetch();
        let st = app.state::<AppState>();
        let changed = {
            let mut g = st.public_ip.lock().unwrap();
            let changed = *g != ip;
            if changed {
                *g = ip.clone();
            }
            changed
        };
        if changed {
            let _ = app.emit("public_ip", &ip);
        }
        let _ = poke.recv_timeout(PUBLIC_IP_INTERVAL);
        while poke.try_recv().is_ok() {}
    });
}

// ---------------------------------------------------------------- main

/// At logon the Scheduled Task can start WinDock before Explorer has created the
/// desktop and the taskbar. Wait for them (up to 2 minutes) so the tray icon can
/// be added and the widget is placed above the desktop, not under it.
fn wait_for_shell() {
    let start = std::time::Instant::now();
    if platform::desktop::shell_ready() {
        return;
    }
    log::write("explorer not ready yet; waiting for the desktop and taskbar");
    while !platform::desktop::shell_ready() && start.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(500));
    }
    // Give Explorer a moment to finish setting up the notification area.
    std::thread::sleep(Duration::from_secs(2));
    log::write(&format!(
        "explorer ready={} after {:.1}s",
        platform::desktop::shell_ready(),
        start.elapsed().as_secs_f32()
    ));
}

/// Add the tray icon, retrying for a while if the notification area refuses it.
fn build_tray(app: &AppHandle) {
    for attempt in 1..=30 {
        match tray::build(app) {
            Ok(()) => {
                if attempt > 1 {
                    log::write(&format!("tray icon added on attempt {attempt}"));
                }
                return;
            }
            Err(e) => {
                log::write(&format!("tray icon attempt {attempt} failed: {e}"));
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

fn main() {
    log::write(&format!(
        "start v{} exe={} elevated={}",
        env!("CARGO_PKG_VERSION"),
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        platform::is_elevated()
    ));
    if !platform::single_instance() {
        log::write("another WinDock is already running; exiting");
        return;
    }
    std::panic::set_hook(Box::new(|info| log::write(&format!("panic: {info}"))));
    wait_for_shell();
    let (net_tx, net_rx) = mpsc::channel();
    let (ip_tx, ip_rx) = mpsc::channel();
    let first_run = !config::exists();

    tauri::Builder::default()
        .manage(AppState {
            cfg: Mutex::new(config::load()),
            cfg_dirty: AtomicBool::new(false),
            machine: Mutex::new(None),
            nics: Mutex::new(Vec::new()),
            public_ip: Mutex::new(None),
            net_poke: Mutex::new(net_tx),
            ip_poke: Mutex::new(ip_tx),
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            start_drag,
            set_locked,
            set_zoom,
            hide_widget,
            set_opacity,
            set_theme,
            set_expanded,
            resize,
            set_nic,
            open_network
        ])
        .setup(move |app| {
            let h = app.handle().clone();
            build_tray(&h);
            {
                let h = h.clone();
                std::thread::spawn(move || {
                    if first_run {
                        // Start with Windows by default (per-user Run key, no admin).
                        match platform::autostart::enable_default() {
                            Ok(()) => log::write("start with Windows: on (default)"),
                            Err(e) => log::write(&format!("start with Windows default failed: {e}")),
                        }
                    }
                    platform::autostart::tidy();
                    let on = platform::autostart::is_enabled();
                    log::write(&format!("autostart: task={} enabled={on}", platform::autostart::task_exists()));
                    tray::set_autostart_checked(&h, on);
                });
            }
            if first_run {
                // First run after install: show the tray icon on the taskbar instead of
                // the "^" overflow. Later the user's own choice in Settings is kept.
                config::save(&h.state::<AppState>().cfg.lock().unwrap());
                std::thread::spawn(|| {
                    for _ in 0..30 {
                        std::thread::sleep(Duration::from_secs(1));
                        if platform::promote_tray_icon() {
                            log::write("tray icon promoted to the taskbar");
                            return;
                        }
                    }
                    log::write("tray icon entry not found; left in the overflow");
                });
            }
            if let Err(e) = create_widget(&h) {
                log::write(&format!("create_widget failed: {e}"));
                return Err(e.into());
            }
            log::write("widget shown");
            spawn_keep_visible(h.clone());
            spawn_stats(h.clone());
            spawn_net(h.clone(), net_rx);
            spawn_public_ip(h, ip_rx);
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            log::write(&format!("failed to start: {e}"));
            std::process::exit(1);
        })
        .run(|app, event| match event {
            // Keep running in the tray; only "Quit" (exit code set) ends the app.
            RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
            // Flush settings changed in the last second (position, snap edge, …).
            RunEvent::Exit => {
                let st = app.state::<AppState>();
                if st.cfg_dirty.swap(false, Ordering::Relaxed) {
                    config::save(&st.cfg.lock().unwrap());
                }
            }
            _ => {}
        });
}
