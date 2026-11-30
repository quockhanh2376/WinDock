use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::{apply_settings, platform, AppState};

const ZOOMS: [f64; 7] = [0.8, 0.9, 1.0, 1.25, 1.5, 1.75, 2.0];
const OPACITIES: [f64; 4] = [0.45, 0.6, 0.75, 0.9];
const LANGS: [(&str, &str); 2] = [("vi", "Tiếng Việt"), ("en", "English")];

pub struct Tray {
    lock: CheckMenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    zoom_menu: Submenu<Wry>,
    zoom: Vec<(f64, CheckMenuItem<Wry>)>,
    opacity_menu: Submenu<Wry>,
    opacity: Vec<(f64, CheckMenuItem<Wry>)>,
    lang_menu: Submenu<Wry>,
    lang: Vec<(&'static str, CheckMenuItem<Wry>)>,
    network: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

fn label(lang: &str, key: &str) -> &'static str {
    let vi = lang == "vi";
    match key {
        "lock" => if vi { "Khoá vị trí" } else { "Lock position" },
        "autostart" => if vi { "Khởi động cùng Windows (Admin)" } else { "Start with Windows (Admin)" },
        "zoom" => if vi { "Cỡ chữ / hiển thị (Ctrl + lăn chuột)" } else { "Text size (Ctrl + wheel)" },
        "opacity" => if vi { "Độ đậm nền" } else { "Background opacity" },
        "lang" => if vi { "Ngôn ngữ" } else { "Language" },
        "network" => if vi { "Mở Network Connections" } else { "Open Network Connections" },
        "quit" => if vi { "Thoát WinDock" } else { "Quit WinDock" },
        _ => "",
    }
}

fn pct(v: f64) -> String {
    format!("{}%", (v * 100.0).round() as i64)
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let cfg = app.state::<AppState>().cfg.lock().unwrap().clone();
    let l = cfg.lang.as_str();

    let lock = CheckMenuItem::with_id(app, "lock", label(l, "lock"), true, cfg.locked, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        label(l, "autostart"),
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
    let lang = LANGS
        .iter()
        .map(|&(code, name)| {
            Ok((code, CheckMenuItem::with_id(app, format!("lang:{code}"), name, true, cfg.lang == code, None::<&str>)?))
        })
        .collect::<tauri::Result<Vec<_>>>()?;

    fn refs<K>(v: &[(K, CheckMenuItem<Wry>)]) -> Vec<&dyn IsMenuItem<Wry>> {
        v.iter().map(|(_, i)| i as &dyn IsMenuItem<Wry>).collect()
    }
    let zoom_menu = Submenu::with_id_and_items(app, "zoom", label(l, "zoom"), true, &refs(&zoom))?;
    let opacity_menu = Submenu::with_id_and_items(app, "opacity", label(l, "opacity"), true, &refs(&opacity))?;
    let lang_menu = Submenu::with_id_and_items(app, "lang", label(l, "lang"), true, &refs(&lang))?;

    let network = MenuItem::with_id(app, "network", label(l, "network"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", label(l, "quit"), true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[&lock, &zoom_menu, &opacity_menu, &lang_menu, &sep1, &network, &autostart, &sep2, &quit],
    )?;

    // White glyph for the (default) dark taskbar, dark glyph for a light taskbar.
    let png: &[u8] = if platform::taskbar_light() {
        include_bytes!("../icons/tray-win-dark.png")
    } else {
        include_bytes!("../icons/tray-win.png")
    };
    TrayIconBuilder::with_id("main")
        .icon(tauri::image::Image::from_bytes(png)?)
        .tooltip("WinDock")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()))
        .build(app)?;

    app.manage(Tray { lock, autostart, zoom_menu, zoom, opacity_menu, opacity, lang_menu, lang, network, quit });
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    let tray = app.state::<Tray>();
    match id {
        "lock" => {
            let v = tray.lock.is_checked().unwrap_or(false);
            apply_settings(app, |c| c.locked = v);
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
        "network" => platform::open_network_connections(),
        "quit" => app.exit(0),
        _ => {
            if let Some(v) = id.strip_prefix("zoom:").and_then(|v| v.parse::<f64>().ok()) {
                apply_settings(app, |c| c.zoom = v);
            } else if let Some(v) = id.strip_prefix("opacity:").and_then(|v| v.parse::<f64>().ok()) {
                apply_settings(app, |c| c.opacity = v);
            } else if let Some(v) = id.strip_prefix("lang:") {
                let v = v.to_string();
                apply_settings(app, |c| c.lang = v);
            }
        }
    }
}

/// Reflect current settings (checks + language) in the tray menu.
pub fn sync(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else { return };
    let cfg = app.state::<AppState>().cfg.lock().unwrap().clone();
    let l = cfg.lang.as_str();
    let _ = tray.lock.set_checked(cfg.locked);
    for (z, item) in &tray.zoom {
        let _ = item.set_checked(same(cfg.zoom, *z));
    }
    for (o, item) in &tray.opacity {
        let _ = item.set_checked(same(cfg.opacity, *o));
    }
    for (code, item) in &tray.lang {
        let _ = item.set_checked(cfg.lang == *code);
    }
    let _ = tray.lock.set_text(label(l, "lock"));
    let _ = tray.autostart.set_text(label(l, "autostart"));
    let _ = tray.zoom_menu.set_text(label(l, "zoom"));
    let _ = tray.opacity_menu.set_text(label(l, "opacity"));
    let _ = tray.lang_menu.set_text(label(l, "lang"));
    let _ = tray.network.set_text(label(l, "network"));
    let _ = tray.quit.set_text(label(l, "quit"));
}
