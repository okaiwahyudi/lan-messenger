//! Mengambil gambar layar untuk "Bagikan layar". Jendela pilihan bawaan WebView2 tidak selalu
//! muncul, jadi layar dipilih di tampilan kita sendiri dan gambarnya dikirim ke sana.

use crate::call_window::in_call;
use serde::Serialize;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{ipc::Response, AppHandle, Manager, Monitor, WebviewWindow};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SelectObject,
        SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    },
    UI::WindowsAndMessaging::{DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, ICONINFO},
};

/// Jarak antar-gambar (15 per detik), dan batas diam sebelum gambar yang sama dikirim lagi.
const FRAME: Duration = Duration::from_millis(66);
const IDLE: Duration = Duration::from_secs(1);
const LIMIT: (i32, i32) = (1920, 1200);
const THUMB: (i32, i32) = (320, 200);

#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct Image {
    w: usize,
    h: usize,
    /// Empat byte per titik: biru, hijau, merah, kosong.
    bgrx: Vec<u8>,
}

#[derive(Default)]
pub struct Sharing(Mutex<Option<(Instant, Image)>>);

impl Sharing {
    /// Gambar terakhir tidak disimpan setelah panggilan selesai.
    pub fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

#[derive(Serialize)]
pub struct Screen {
    id: String,
    name: String,
}

/// Ukuran genap terbesar yang muat di `limit` dengan bentuk yang sama.
fn fit(w: i32, h: i32, limit: (i32, i32)) -> (i32, i32) {
    let k = (limit.0 as f64 / w as f64).min(limit.1 as f64 / h as f64).min(1.0);
    let even = |n: i32| (((n as f64 * k).round() as i32) & !1).max(2);
    (even(w), even(h))
}

fn grab(a: Area, limit: (i32, i32), cursor: bool) -> Result<Image, String> {
    let (w, h) = fit(a.w, a.h, limit);
    let mut bgrx = vec![0u8; (w * h * 4) as usize];
    // Semua objek GDI dilepas lagi di akhir blok, juga jika pengambilannya gagal.
    let done = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // negatif: baris pertama di atas
            biPlanes: 1,
            biBitCount: 32,
            ..std::mem::zeroed()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let mut done = false;
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(mem, bitmap);
            done = if (w, h) == (a.w, a.h) {
                BitBlt(mem, 0, 0, w, h, screen, a.x, a.y, SRCCOPY) != 0
            } else {
                SetStretchBltMode(mem, HALFTONE);
                StretchBlt(mem, 0, 0, w, h, screen, a.x, a.y, a.w, a.h, SRCCOPY) != 0
            };
            if done {
                if cursor {
                    draw_cursor(mem, a, w as f64 / a.w as f64);
                }
                GdiFlush();
                std::ptr::copy_nonoverlapping(bits as *const u8, bgrx.as_mut_ptr(), bgrx.len());
            }
            SelectObject(mem, old);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        done
    };
    if done { Ok(Image { w: w as usize, h: h as usize, bgrx }) } else { Err("Layar tidak bisa diambil.".into()) }
}

/// Windows tidak ikut menyalin penunjuk mouse, jadi digambar sendiri.
unsafe fn draw_cursor(dc: windows_sys::Win32::Graphics::Gdi::HDC, a: Area, k: f64) {
    let mut c: CURSORINFO = std::mem::zeroed();
    c.cbSize = size_of::<CURSORINFO>() as u32;
    let mut i: ICONINFO = std::mem::zeroed();
    if GetCursorInfo(&mut c) == 0 || c.flags & CURSOR_SHOWING == 0 || GetIconInfo(c.hCursor, &mut i) == 0 {
        return;
    }
    let at = |p: i32, start: i32, hot: u32| ((p - start) as f64 * k) as i32 - hot as i32;
    DrawIconEx(dc, at(c.ptScreenPos.x, a.x, i.xHotspot), at(c.ptScreenPos.y, a.y, i.yHotspot), c.hCursor, 0, 0, 0,
        std::ptr::null_mut(), DI_NORMAL);
    for b in [i.hbmMask, i.hbmColor] {
        if !b.is_null() {
            DeleteObject(b);
        }
    }
}

/// Lebar dan tinggi (u32), lalu gambar I420 (BT.601): sepertiga ukuran aslinya dan langsung bisa dikodekan.
fn pack(img: &Image) -> Vec<u8> {
    let (w, h) = (img.w, img.h);
    let mut out = Vec::with_capacity(8 + w * h * 3 / 2);
    out.extend((w as u32).to_le_bytes());
    out.extend((h as u32).to_le_bytes());
    out.extend(img.bgrx.chunks_exact(4).map(|p| {
        ((66 * p[2] as i32 + 129 * p[1] as i32 + 25 * p[0] as i32 + 128) >> 8) as u8 + 16
    }));
    let (mut u, mut v) = (Vec::with_capacity(w * h / 4), Vec::with_capacity(w * h / 4));
    for two in img.bgrx.chunks_exact(w * 8) {
        let (top, low) = two.split_at(w * 4);
        for (t, l) in top.chunks_exact(8).zip(low.chunks_exact(8)) {
            let mean = |c: usize| (t[c] as i32 + t[c + 4] as i32 + l[c] as i32 + l[c + 4] as i32 + 2) >> 2;
            let (b, g, r) = (mean(0), mean(1), mean(2));
            u.push((((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8);
            v.push((((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8);
        }
    }
    out.append(&mut u);
    out.append(&mut v);
    out
}

fn key(m: &Monitor) -> String {
    m.name().cloned().unwrap_or_else(|| format!("{},{}", m.position().x, m.position().y))
}

fn area(w: &WebviewWindow, id: &str) -> Result<Area, String> {
    let list = w.available_monitors().map_err(|e| e.to_string())?;
    let m = list.iter().find(|m| key(m) == id).ok_or("Layar itu sudah tidak terpasang.")?;
    Ok(Area { x: m.position().x, y: m.position().y, w: m.size().width as i32, h: m.size().height as i32 })
}

/// Layar hanya boleh diambil selama ada panggilan.
fn allowed(app: &AppHandle) -> Result<(), String> {
    if in_call(app) { Ok(()) } else { Err("Tidak sedang dalam panggilan.".into()) }
}

#[tauri::command]
pub async fn screens(window: WebviewWindow) -> Result<Vec<Screen>, String> {
    let mut list = window.available_monitors().map_err(|e| e.to_string())?;
    let first = window.primary_monitor().map_err(|e| e.to_string())?.map(|m| key(&m));
    list.sort_by_key(key);
    Ok(list.iter().enumerate().map(|(i, m)| {
        let main = if list.len() > 1 && first.as_ref() == Some(&key(m)) { " (utama)" } else { "" };
        Screen { id: key(m), name: format!("Layar {}{main}", i + 1) }
    }).collect())
}

#[tauri::command]
pub async fn screen_thumb(window: WebviewWindow, id: String) -> Result<Response, String> {
    allowed(window.app_handle())?;
    let a = area(&window, &id)?;
    let img = tauri::async_runtime::spawn_blocking(move || grab(a, THUMB, true)).await.map_err(|e| e.to_string())??;
    Ok(Response::new(pack(&img)))
}

/// Satu gambar layar utuh sebagai BMP, untuk dicoret dan dikirim. Jendela kita sendiri tidak ikut terambil.
/// `id` kosong berarti layar tempat jendela ini berada.
#[tauri::command]
pub async fn screenshot(window: WebviewWindow, id: String) -> Result<Response, String> {
    let id = match id.is_empty() {
        true => window.current_monitor().map_err(|e| e.to_string())?.map(|m| key(&m)).ok_or("Layar tidak ditemukan.")?,
        false => id,
    };
    let a = area(&window, &id)?;
    window.set_content_protected(true).map_err(|e| e.to_string())?;
    let img = tauri::async_runtime::spawn_blocking(move || {
        // Windows perlu beberapa gambar layar sebelum jendelanya benar-benar tidak ikut.
        std::thread::sleep(Duration::from_millis(200));
        grab(a, (i32::MAX, i32::MAX), false)
    })
    .await;
    let _ = window.set_content_protected(false);
    Ok(Response::new(bmp(&img.map_err(|e| e.to_string())??)))
}

fn bmp(img: &Image) -> Vec<u8> {
    let size = 54 + img.bgrx.len() as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend(b"BM");
    for n in [size, 0, 54, 40, img.w as u32, (-(img.h as i32)) as u32, 1 | 32 << 16, 0, img.bgrx.len() as u32, 0, 0, 0, 0] {
        out.extend(n.to_le_bytes());
    }
    out.extend(&img.bgrx);
    out
}

/// Gambar berikutnya. Menunggu selama layar tidak berubah, supaya PC tidak terbebani.
#[tauri::command]
pub async fn screen_frame(window: WebviewWindow, id: String) -> Result<Response, String> {
    let app = window.app_handle().clone();
    let a = area(&window, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<Sharing>();
        let mut last = s.0.lock().unwrap();
        loop {
            allowed(&app)?;
            if let Some((at, _)) = &*last {
                std::thread::sleep(FRAME.saturating_sub(at.elapsed()));
            }
            let start = Instant::now();
            let img = grab(a, LIMIT, true)?;
            if let Some((at, old)) = &*last {
                if at.elapsed() < IDLE && (old.w, old.h) == (img.w, img.h) && old.bgrx == img.bgrx {
                    std::thread::sleep(FRAME);
                    continue;
                }
            }
            let data = pack(&img);
            *last = Some((start, img));
            return Ok(Response::new(data));
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ukuran_muat_dan_genap() {
        assert_eq!(fit(1920, 1200, LIMIT), (1920, 1200));
        assert_eq!(fit(3840, 2160, LIMIT), (1920, 1080));
        assert_eq!(fit(1080, 1920, LIMIT), (674, 1200));
        assert_eq!(fit(1367, 769, LIMIT), (1366, 768));
    }

    #[test]
    fn warna_dasar_benar() {
        // Putih, hitam, merah: nilai baku BT.601.
        for (bgr, yuv) in [([255, 255, 255], [235, 128, 128]), ([0, 0, 0], [16, 128, 128]), ([0, 0, 255], [82, 90, 240])] {
            let bgrx = [bgr[0], bgr[1], bgr[2], 0].repeat(8);
            let p = pack(&Image { w: 4, h: 2, bgrx });
            assert_eq!(p.len(), 8 + 8 + 2 + 2);
            assert_eq!((&p[..8], p[8], p[16], p[18]), (&[4, 0, 0, 0, 2, 0, 0, 0][..], yuv[0], yuv[1], yuv[2]));
        }
    }

    #[test]
    fn layar_bisa_diambil() {
        let t = Instant::now();
        let img = grab(Area { x: 0, y: 0, w: 640, h: 480 }, THUMB, true).unwrap();
        assert_eq!((img.w, img.h, img.bgrx.len()), (266, 200, 266 * 200 * 4));
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
