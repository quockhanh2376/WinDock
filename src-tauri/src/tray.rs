use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::{apply_settings, platform, AppState};

const ZOOMS: [f64; 7] = [0.8, 0.9, 1.0, 1.25, 1.5, 1.75, 2.0];
const OPACITIES: [f64; 4] = [0.45, 0.6, 0.75, 0.9];
const ABOUT: &str = concat!("WinDock v", env!("CARGO_PKG_VERSION"), " · by ZonNguyen");

pub struct Tray {
    lock: CheckMenuItem<Wry>,
    light: CheckMenuItem<Wry>,
    auto_collapse: CheckMenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    zoom: Vec<(f64, CheckMenuItem<Wry>)>,
    opacity: Vec<(f64, CheckMenuItem<Wry>)>,
}

fn pct(v: f64) -> String {
    format!("{}%", (v * 100.0).round() as i64)
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let cfg = app.state::<AppState>().cfg.lock().unwrap().clone();

    let lock = CheckMenuItem::with_id(app, "lock", "Lock position", true, cfg.locked, None::<&str>)?;
    let light = CheckMenuItem::with_id(app, "light", "Light theme", true, cfg.theme == "light", None::<&str>)?;
    let auto_collapse = CheckMenuItem::with_id(
        app,
        "auto_collapse",
        "Auto-collapse after 5 minutes idle",
        true,
        cfg.auto_collapse,
        None::<&str>,
    )?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        true,
        platform::autostart::is_enabled(),
        None::<&str>,
    )?;

    let zoom = ZOOMS
        .iter()
        .map(|&z| {
            Ok((z, CheckMenuItem::with_id(app, format!("zoom:{z}"), pct(z), true, same(cfg.zoom, z), None::<&str>)?))
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let opacity = OPACITIES
        .iter()
        .map(|&o| {
            Ok((o, CheckMenuItem::with_id(app, format!("opacity:{o}"), pct(o), true, same(cfg.opacity, o), None::<&str>)?))
        })
        .collect::<tauri::Result<Vec<_>>>()?;

    fn refs<K>(v: &[(K, CheckMenuItem<Wry>)]) -> Vec<&dyn IsMenuItem<Wry>> {
        v.iter().map(|(_, i)| i as &dyn IsMenuItem<Wry>).collect()
    }
    let zoom_menu =
        Submenu::with_id_and_items(app, "zoom", "Size (Ctrl + wheel or drag a corner)", true, &refs(&zoom))?;
    let opacity_menu = Submenu::with_id_and_items(app, "opacity", "Background opacity", true, &refs(&opacity))?;

    let about = MenuItem::with_id(app, "about", ABOUT, false, None::<&str>)?;
    let sep_about = PredefinedMenuItem::separator(app)?;
    let toggle = MenuItem::with_id(app, "toggle", "Show / hide widget", true, None::<&str>)?;
    let sep0 = PredefinedMenuItem::separator(app)?;
    let network = MenuItem::with_id(app, "network", "Open Network Connections", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit WinDock", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[
            &about,
            &sep_about,
            &toggle,
            &sep0,
            &lock,
            &light,
            &auto_collapse,
            &zoom_menu,
            &opacity_menu,
            &sep1,
            &network,
            &autostart,
            &sep2,
            &quit,
        ],
    )?;

    // White glyph for the (default) dark taskbar, dark glyph for a light taskbar.
    let png: &[u8] = if platform::taskbar_light() {
        include_bytes!("../icons/tray-win-dark.png")
    } else {
        include_bytes!("../icons/tray-win.png")
    };
    TrayIconBuilder::with_id("main")
        .icon(tauri::image::Image::from_bytes(png)?)
        .tooltip(ABOUT)
        .menu(&menu)
        // Left-click shows/hides the widget; right-click opens the menu (Quit exits).
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|icon, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                crate::toggle_widget(icon.app_handle());
            }
        })
        .on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()))
        .build(app)?;

    app.manage(Tray { lock, light, auto_collapse, autostart, zoom, opacity });
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    let tray = app.state::<Tray>();
    match id {
        "lock" => {
            let v = tray.lock.is_checked().unwrap_or(false);
            apply_settings(app, |c| c.locked = v);
        }
        "light" => {
            let v = tray.light.is_checked().unwrap_or(false);
            apply_settings(app, |c| c.theme = if v { "light" } else { "dark" }.into());
        }
        "auto_collapse" => {
            let v = tray.auto_collapse.is_checked().unwrap_or(true);
            apply_settings(app, |c| c.auto_collapse = v);
        }
        "autostart" => {
            let want = tray.autostart.is_checked().unwrap_or(false);
            let app = app.clone();
            std::thread::spawn(move || {
                let result = platform::autostart::set(want);
                let now = platform::autostart::is_enabled();
                let _ = app.state::<Tray>().autostart.set_checked(now);
                if let Err(e) = result {
                    let _ = app.emit("toast", format!("Scheduled Task: {e}"));
                }
            });
        }
        "toggle" => crate::toggle_widget(app),
        "network" => platform::open_network_connections(),
        "quit" => app.exit(0),
        _ => {
            if let Some(v) = id.strip_prefix("zoom:").and_then(|v| v.parse::<f64>().ok()) {
                apply_settings(app, |c| c.zoom = v);
            } else if let Some(v) = id.strip_prefix("opacity:").and_then(|v| v.parse::<f64>().ok()) {
                apply_settings(app, |c| c.opacity = v);
            }
        }
    }
}

pub fn set_autostart_checked(app: &AppHandle, on: bool) {
    if let Some(tray) = app.try_state::<Tray>() {
        let _ = tray.autostart.set_checked(on);
    }
}

/// Reflect current settings in the tray menu's check marks.
pub fn sync(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else { return };
    let cfg = app.state::<AppState>().cfg.lock().unwrap().clone();
    let _ = tray.lock.set_checked(cfg.locked);
    let _ = tray.light.set_checked(cfg.theme == "light");
    let _ = tray.auto_collapse.set_checked(cfg.auto_collapse);
    for (z, item) in &tray.zoom {
        let _ = item.set_checked(same(cfg.zoom, *z));
    }
    for (o, item) in &tray.opacity {
        let _ = item.set_checked(same(cfg.opacity, *o));
    }
}
