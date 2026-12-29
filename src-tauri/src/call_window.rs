//! Perilaku jendela selama panggilan: bentuk kecil di atas program lain, dan tombol pintas.

use crate::in_use;
use serde::Deserialize;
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
const MIN: LogicalSize<f64> = LogicalSize::new(480.0, 400.0);
const BAR_HEIGHT: f64 = 38.0;
const GAP: i32 = 10;
/// Tombol pintas dan aksinya di call.js.
const KEYS: [(&str, &str); 3] = [("Ctrl+Alt+T", "answer"), ("Ctrl+Alt+M", "mic"), ("Ctrl+Alt+E", "hangup")];

/// Bentuk jendela selama pengguna di program lain. Dipilih oleh call.js.
#[derive(Deserialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    /// Satu baris di kanan atas.
    #[default]
    Bar,
    /// Panggilan masuk, besar di kanan bawah.
    Ring,
    /// Video kecil di kanan bawah. Bisa diubah ukurannya.
    Pip,
}
const RING: LogicalSize<f64> = LogicalSize::new(380.0, 440.0);
const PIP: LogicalSize<f64> = LogicalSize::new(360.0, 225.0);
const PIP_MIN: LogicalSize<f64> = LogicalSize::new(240.0, 150.0);

type Place = (PhysicalPosition<i32>, PhysicalSize<u32>);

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
    look: Mutex<Look>,
    /// Letak dan ukuran video kecil yang terakhir diatur pengguna.
    pip: Mutex<Option<Place>>,
    /// Terisi selama jendela mengecil.
    mini: Mutex<Option<Before>>,
}

pub fn in_call(app: &AppHandle) -> bool {
    app.state::<CallWindow>().on.load(Ordering::Relaxed)
}

fn bar_size(app: &AppHandle) -> LogicalSize<f64> {
    LogicalSize::new(*app.state::<CallWindow>().width.lock().unwrap(), BAR_HEIGHT)
}

/// Memberi jendela kecil ukuran dan letak sesuai bentuknya.
fn place(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<()> {
    let s = app.state::<CallWindow>();
    let look = *s.look.lock().unwrap();
    let (size, min) = match look {
        Look::Bar => (bar_size(app), LogicalSize::new(120.0, 30.0)),
        Look::Ring => (RING, RING),
        Look::Pip => (PIP, PIP_MIN),
    };
    w.set_min_size(Some(min))?;
    w.set_resizable(look == Look::Pip)?;
    let last = s.pip.lock().unwrap().filter(|(at, _)| {
        // Monitornya bisa saja sudah dicabut.
        look == Look::Pip && w.monitor_from_point(at.x as f64 + 20.0, at.y as f64 + 20.0).is_ok_and(|m| m.is_some())
    });
    if let Some((at, size)) = last {
        w.set_position(at)?;
        return w.set_size(size);
    }
    w.set_size(size)?;
    let Some(m) = w.current_monitor()?.or(w.primary_monitor()?) else { return Ok(()) };
    let (area, px) = (m.work_area(), size.to_physical::<i32>(m.scale_factor()));
    // Tepi luar jendela sedikit lebih lebar daripada yang terlihat.
    let edge = (w.outer_size()?.width as i32 - w.inner_size()?.width as i32) / 2;
    let gap = if look == Look::Bar { GAP } else { GAP * 2 };
    let y = if look == Look::Bar { gap } else { area.size.height as i32 - px.height - edge - gap };
    w.set_position(PhysicalPosition::new(area.position.x + area.size.width as i32 - px.width - edge - gap, area.position.y + y))
}

/// Satu sumbu: panjang dan letak yang muat di antara `from` dan `from + room`.
fn within(at: i32, len: i32, from: i32, room: i32) -> (i32, i32) {
    let len = len.min(room);
    (at.clamp(from, from + room - len), len)
}

/// Jendela yang lebih besar dari layar menyembunyikan kotak tulis di balik taskbar, misalnya di laptop kecil dengan skala 125%.
pub fn fit(w: &WebviewWindow) -> tauri::Result<()> {
    if w.is_maximized()? {
        return Ok(());
    }
    let Some(m) = w.current_monitor()?.or(w.primary_monitor()?) else { return Ok(()) };
    let (area, at, outer, inner) = (m.work_area(), w.outer_position()?, w.outer_size()?, w.inner_size()?);
    let (frame_w, frame_h) = (outer.width as i32 - inner.width as i32, outer.height as i32 - inner.height as i32);
    // Tepi kiri, kanan, dan bawah tidak terlihat, jadi boleh melewati layar.
    let edge = frame_w / 2;
    let (x, width) = within(at.x, outer.width as i32, area.position.x - edge, area.size.width as i32 + edge * 2);
    let (y, height) = within(at.y, outer.height as i32, area.position.y, area.size.height as i32 + edge);
    if (width, height) != (outer.width as i32, outer.height as i32) {
        w.set_size(PhysicalSize::new((width - frame_w) as u32, (height - frame_h) as u32))?;
    }
    if (x, y) != (at.x, at.y) {
        w.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

/// Dipanggil sebelum meninggalkan bentuk video kecil.
fn keep_pip(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<()> {
    let s = app.state::<CallWindow>();
    if *s.look.lock().unwrap() == Look::Pip {
        *s.pip.lock().unwrap() = Some((w.outer_position()?, w.inner_size()?));
    }
    Ok(())
}

/// Mengecilkan jendela panggilan di pojok layar, selalu di depan program lain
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
    w.set_decorations(false)?;
    place(app, &w)?;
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
    keep_pip(app, w)?;
    w.set_always_on_top(false)?;
    w.set_resizable(true)?;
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

/// Ukuran tulisan pilihan pengguna: seluruh isi jendela utama diperbesar atau diperkecil.
#[tauri::command]
pub fn set_zoom(w: WebviewWindow, size: f64) -> Result<(), String> {
    w.set_zoom(size.clamp(0.8, 1.5)).map_err(|e| e.to_string())
}

/// Mengganti bentuk kecilnya. Lebar bar mengikuti isinya, dan tepi kanannya tetap di tempat.
#[tauri::command]
pub async fn set_look(app: AppHandle, look: Look, width: f64, hide: bool) -> Result<(), String> {
    let s = app.state::<CallWindow>();
    s.hide.store(hide, Ordering::Relaxed);
    let old = std::mem::replace(&mut *s.width.lock().unwrap(), width.clamp(150.0, 600.0));
    let small = s.mini.lock().unwrap().is_some();
    let was = *s.look.lock().unwrap();
    let Some(w) = app.get_webview_window("main").filter(|_| small && (was != look || look == Look::Bar && old != width)) else {
        *s.look.lock().unwrap() = look;
        return Ok(());
    };
    let work = || -> tauri::Result<()> {
        if was != look {
            keep_pip(&app, &w)?;
            *s.look.lock().unwrap() = look;
            return place(&app, &w);
        }
        let (at, before) = (w.outer_position()?, w.inner_size()?);
        let size = bar_size(&app).to_physical::<i32>(w.scale_factor()?);
        w.set_position(PhysicalPosition::new(at.x + before.width as i32 - size.width, at.y))?;
        w.set_size(PhysicalSize::new(size.width as u32, size.height as u32))
    };
    work().map_err(|e| e.to_string())
}

/// Panggilan mulai: jendela muncul, atau mengecil di pojok jika pengguna sedang di program lain.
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

#[cfg(test)]
mod tests {
    use super::within;

    #[test]
    fn jendela_selalu_muat_di_layar() {
        assert_eq!(within(0, 913, 0, 850), (0, 850), "lebih tinggi dari layar");
        assert_eq!(within(200, 700, 0, 850), (150, 700), "muat, tapi lewat ke bawah");
        assert_eq!(within(50, 700, 0, 850), (50, 700), "sudah pas");
        assert_eq!(within(-1900, 1000, -1920, 1920), (-1900, 1000), "monitor di sebelah kiri");
    }
}
