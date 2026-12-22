//! Perilaku jendela selama panggilan, termasuk mode kecil (picture in picture).

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

const MINI: LogicalSize<f64> = LogicalSize::new(340.0, 220.0);
/// Sama dengan minWidth/minHeight di tauri.conf.json.
const MIN: LogicalSize<f64> = LogicalSize::new(480.0, 480.0);

struct Before {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    maximized: bool,
}

#[derive(Default)]
pub struct CallWindow {
    on: AtomicBool,
    /// Terisi selama jendela dalam mode kecil.
    mini: Mutex<Option<Before>>,
}

pub fn in_call(app: &AppHandle) -> bool {
    app.state::<CallWindow>().on.load(Ordering::Relaxed)
}

/// Mengecilkan jendela panggilan ke pojok kanan atas, selalu di depan program lain.
pub fn shrink(app: &AppHandle) -> tauri::Result<()> {
    let s = app.state::<CallWindow>();
    let Some(w) = app.get_webview_window("main") else { return Ok(()) };
    if w.is_minimized()? {
        w.unminimize()?;
    }
    // Kunci tidak boleh dipegang selama mengatur jendela: thread utama bisa ikut menunggunya.
    if s.mini.lock().unwrap().is_some() {
        return Ok(());
    }
    let maximized = w.is_maximized()?;
    if maximized {
        w.unmaximize()?;
    }
    let before = Before { position: w.outer_position()?, size: w.inner_size()?, maximized };
    *s.mini.lock().unwrap() = Some(before);
    w.set_min_size(Some(LogicalSize::new(240.0, 150.0)))?;
    w.set_decorations(false)?;
    w.set_size(MINI)?;
    if let Some(m) = w.current_monitor()?.or(w.primary_monitor()?) {
        let (area, px) = (m.work_area(), MINI.to_physical::<i32>(m.scale_factor()));
        w.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - px.width - 24,
            area.position.y + 24,
        ))?;
    }
    w.set_always_on_top(true)?;
    w.show()?;
    app.emit_to("main", "mini", true)
}

fn restore(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<bool> {
    let Some(b) = app.state::<CallWindow>().mini.lock().unwrap().take() else { return Ok(false) };
    w.set_always_on_top(false)?;
    w.set_decorations(true)?;
    w.set_min_size(Some(MIN))?;
    w.set_size(b.size)?;
    w.set_position(b.position)?;
    if b.maximized {
        w.maximize()?;
    }
    app.emit_to("main", "mini", false)?;
    Ok(true)
}

pub fn grow(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = restore(app, &w);
    }
}

#[tauri::command]
pub async fn set_mini(app: AppHandle, on: bool) -> Result<(), String> {
    if on && in_call(&app) {
        return shrink(&app).map_err(|e| e.to_string());
    }
    crate::open_window(&app);
    Ok(())
}

/// Panggilan mulai: jendela dimunculkan di depan. Selesai: kembali seperti semula.
#[tauri::command]
pub async fn set_in_call(app: AppHandle, on: bool) -> Result<(), String> {
    app.state::<CallWindow>().on.store(on, Ordering::Relaxed);
    let Some(w) = app.get_webview_window("main") else { return Ok(()) };
    let work = || -> tauri::Result<()> {
        if on {
            w.unminimize()?;
            w.show()?;
            w.set_always_on_top(true)?;
            w.set_always_on_top(false)?;
        } else if restore(&app, &w)? {
            // Pengguna sedang memakai program lain: jangan tutupi dengan jendela besar.
            w.minimize()?;
        }
        Ok(())
    };
    work().map_err(|e| e.to_string())
}
