//! Perilaku jendela selama panggilan: bar kecil di atas program lain, dan tombol pintas.

use crate::in_use;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, UserAttentionType, WebviewWindow,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
};

/// Sama dengan minWidth/minHeight di tauri.conf.json.
const MIN: LogicalSize<f64> = LogicalSize::new(480.0, 480.0);
const BAR_HEIGHT: f64 = 38.0;
const GAP: i32 = 10;
/// Tombol pintas dan aksinya di call.js.
const KEYS: [(&str, &str); 3] = [("Ctrl+Alt+T", "answer"), ("Ctrl+Alt+M", "mic"), ("Ctrl+Alt+E", "hangup")];

struct Before {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    maximized: bool,
    /// Jendela tadinya tersembunyi di tray, jadi kembali ke sana setelah panggilan.
    tray: bool,
}

#[derive(Default)]
pub struct CallWindow {
    on: AtomicBool,
    /// Pilihan pengguna: tidak menampilkan apa pun saat ia di program lain.
    hide: AtomicBool,
    width: Mutex<f64>,
    /// Terisi selama jendela menjadi bar kecil.
    mini: Mutex<Option<Before>>,
}

pub fn in_call(app: &AppHandle) -> bool {
    app.state::<CallWindow>().on.load(Ordering::Relaxed)
}

fn bar_size(app: &AppHandle) -> LogicalSize<f64> {
    LogicalSize::new(*app.state::<CallWindow>().width.lock().unwrap(), BAR_HEIGHT)
}

/// Mengecilkan jendela panggilan jadi bar di pojok kanan atas, selalu di depan program lain
/// tanpa merebut ketikan. Jika pengguna memilih disembunyikan, cukup diminimize.
pub fn shrink(app: &AppHandle) -> tauri::Result<()> {
    let s = app.state::<CallWindow>();
    let Some(w) = app.get_webview_window("main") else { return Ok(()) };
    let tray = !w.is_visible()?;
    if s.hide.load(Ordering::Relaxed) {
        let _ = w.request_user_attention(Some(UserAttentionType::Critical));
        return if tray || w.is_minimized()? { Ok(()) } else { w.minimize() };
    }
    w.set_focusable(false)?;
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
    let before = Before { position: w.outer_position()?, size: w.inner_size()?, maximized, tray };
    *s.mini.lock().unwrap() = Some(before);
    w.set_min_size(Some(LogicalSize::new(120.0, 30.0)))?;
    w.set_decorations(false)?;
    let size = bar_size(app);
    w.set_size(size)?;
    if let Some(m) = w.current_monitor()?.or(w.primary_monitor()?) {
        let (area, px) = (m.work_area(), size.to_physical::<i32>(m.scale_factor()));
        // Tepi luar jendela sedikit lebih lebar daripada yang terlihat.
        let edge = (w.outer_size()?.width as i32 - w.inner_size()?.width as i32) / 2;
        w.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - px.width - edge - GAP,
            area.position.y + GAP,
        ))?;
    }
    w.set_always_on_top(true)?;
    app.emit_to("main", "mini", true)?;
    w.show()?;
    // Windows mengabaikan "selalu di atas" dari Tauri selama program lain di depan, kecuali
    // dilepas dulu lalu dipasang lagi.
    let h = w.hwnd()?.0;
    for place in [HWND_NOTOPMOST, HWND_TOPMOST] {
        unsafe { SetWindowPos(h, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
    Ok(())
}

fn restore(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<Option<Before>> {
    let Some(b) = app.state::<CallWindow>().mini.lock().unwrap().take() else { return Ok(None) };
    w.set_always_on_top(false)?;
    w.set_decorations(true)?;
    w.set_min_size(Some(MIN))?;
    w.set_size(b.size)?;
    w.set_position(b.position)?;
    if b.maximized {
        w.maximize()?;
    }
    w.set_focusable(true)?;
    app.emit_to("main", "mini", false)?;
    Ok(Some(b))
}

pub fn grow(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = restore(app, &w);
        let _ = w.set_focusable(true);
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

/// Lebar bar mengikuti isinya. Tepi kanannya tetap di tempat.
#[tauri::command]
pub async fn set_bar(app: AppHandle, width: f64, hide: bool) -> Result<(), String> {
    let s = app.state::<CallWindow>();
    s.hide.store(hide, Ordering::Relaxed);
    let old = std::mem::replace(&mut *s.width.lock().unwrap(), width.clamp(150.0, 600.0));
    let small = s.mini.lock().unwrap().is_some();
    let Some(w) = app.get_webview_window("main").filter(|_| small && old != width) else { return Ok(()) };
    let work = || -> tauri::Result<()> {
        let (at, before) = (w.outer_position()?, w.inner_size()?);
        let size = bar_size(&app).to_physical::<i32>(w.scale_factor()?);
        w.set_position(PhysicalPosition::new(at.x + before.width as i32 - size.width, at.y))?;
        w.set_size(PhysicalSize::new(size.width as u32, size.height as u32))
    };
    work().map_err(|e| e.to_string())
}

/// Panggilan mulai: jendela muncul, atau menjadi bar kecil jika pengguna sedang di program lain.
/// Selesai: kembali seperti semula. Mengembalikan tombol pintas yang sudah dipakai program lain.
#[tauri::command]
pub async fn set_in_call(app: AppHandle, on: bool, keys: bool) -> Result<Vec<&'static str>, String> {
    app.state::<CallWindow>().on.store(on, Ordering::Relaxed);
    let mut taken = vec![];
    for (key, act) in KEYS {
        // Hanya dipesan selama panggilan, supaya program lain tetap bisa memakainya.
        if !on {
            let _ = app.global_shortcut().unregister(key);
        } else if keys {
            let used = app.global_shortcut().on_shortcut(key, move |app, _, e| {
                if e.state == ShortcutState::Pressed {
                    let _ = app.emit_to("main", "hotkey", act);
                }
            });
            if used.is_err() {
                taken.push(key);
            }
        }
    }
    let Some(w) = app.get_webview_window("main") else { return Ok(taken) };
    let work = || -> tauri::Result<()> {
        if on {
            return if in_use(&w) { Ok(()) } else { shrink(&app) };
        }
        app.state::<crate::screen::Sharing>().clear();
        let tray = app.state::<CallWindow>().mini.lock().unwrap().as_ref().map(|b| b.tray);
        if tray == Some(true) {
            w.hide()?;
        }
        if restore(&app, &w)?.is_some_and(|b| !b.tray) {
            // Pengguna sedang memakai program lain: jangan tutupi dengan jendela besar.
            w.minimize()?;
        }
        Ok(())
    };
    work().map_err(|e| e.to_string())?;
    Ok(taken)
}
