//! Notifikasi pesan: kotak mencolok di pojok layar yang tetap ada sampai dibuka atau ditutup,
//! dan pengingat yang membuka aplikasi jika pesan belum dibalas.

use crate::{call_window::in_call, in_use, live::PING, node::Node};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, UserAttentionType, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

/// Harus sama dengan ukuran di notice.css.
const WIDTH: f64 = 420.0;
const CARD: f64 = 150.0;
const MAX_CARDS: usize = 3;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Notice {
    peer: String,
    name: String,
    text: String,
    count: usize,
    ping: bool,
}

#[derive(Default)]
pub struct Notices {
    list: Mutex<Vec<Notice>>,
    /// Kapan pesan pertama yang belum dibalas datang, per orang.
    waiting: Mutex<HashMap<String, Instant>>,
    /// Hanya satu yang boleh membuat atau mengatur jendela pada satu waktu.
    window: Mutex<()>,
}

fn merge(list: &mut Vec<Notice>, peer: String, name: String, text: String, ping: bool) {
    let count = list.iter().position(|n| n.peer == peer).map_or(0, |i| list.remove(i).count) + 1;
    list.insert(0, Notice { peer, name, text: text.chars().take(200).collect(), count, ping });
    list.truncate(MAX_CARDS);
}

/// Orang yang pesannya sudah terlalu lama belum dibalas. Tiap orang hanya diingatkan sekali.
fn take_due(waiting: &mut HashMap<String, Instant>, now: Instant, limit: Duration) -> Option<String> {
    let late = |t: &Instant| now.duration_since(*t) >= limit;
    let first = waiting.iter().filter(|(_, t)| late(t)).min_by_key(|(_, t)| **t).map(|(p, _)| p.clone());
    waiting.retain(|_, t| !late(t));
    first
}

fn state(app: &AppHandle) -> State<'_, Notices> {
    app.state::<Notices>()
}

/// Dipanggil untuk setiap pesan masuk.
pub fn message(app: &AppHandle, peer: String, name: String, text: String, remind: bool, ping: bool) {
    let s = state(app);
    if remind {
        s.waiting.lock().unwrap().entry(peer.clone()).or_insert_with(Instant::now);
    }
    let Some(w) = app.get_webview_window("main") else { return };
    let used = in_use(&w);
    if ping {
        // Jika tidak sedang dipakai, bunyinya dari kotak notifikasi.
        let _ = app.emit_to("main", "ping", serde_json::json!({ "peer": peer, "sound": used && !in_call(app) }));
    }
    if used {
        return;
    }
    let _ = w.request_user_attention(Some(UserAttentionType::Critical));
    let mode = app.try_state::<Arc<Node>>().map_or("full".into(), |n| n.notify_mode());
    if mode == "off" {
        return;
    }
    merge(&mut s.list.lock().unwrap(), peer, name, if mode == "full" { text } else if ping { PING.into() } else { "Pesan baru".into() }, ping);
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = show(&app) {
            eprintln!("notifikasi gagal: {e}");
        }
        let _ = app.emit_to("notice", "notice", !in_call(&app));
    });
}

/// Pesannya sudah dibuka: kotaknya tidak perlu lagi.
pub fn seen(app: &AppHandle, peer: &str) {
    state(app).list.lock().unwrap().retain(|n| n.peer != peer);
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = show(&app);
        let _ = app.emit_to("notice", "notice", false);
    });
}

/// Pesannya dihapus pengirim: isinya tidak boleh tetap terbaca di kotak notifikasi.
pub fn removed(app: &AppHandle, peer: &str) {
    if let Some(n) = state(app).list.lock().unwrap().iter_mut().find(|n| n.peer == peer) {
        (n.text, n.ping) = (crate::changes::GONE.into(), false);
    }
    let _ = app.emit_to("notice", "notice", false);
}

pub fn replied(app: &AppHandle, peer: &str) {
    state(app).waiting.lock().unwrap().remove(peer);
    seen(app, peer);
}

/// Menyesuaikan jendela dengan isi daftar: dibuat, diubah ukurannya, atau disembunyikan.
fn show(app: &AppHandle) -> tauri::Result<()> {
    let s = state(app);
    let _one = s.window.lock().unwrap();
    let cards = s.list.lock().unwrap().len();
    let old = app.get_webview_window("notice");
    if cards == 0 {
        return old.map_or(Ok(()), |w| w.hide());
    }
    let w = match old {
        Some(w) => w,
        None => create(app)?,
    };
    if let Some(m) = w.primary_monitor()? {
        let (area, scale) = (m.work_area(), m.scale_factor());
        let size = LogicalSize::new(WIDTH, CARD * cards as f64);
        let px = size.to_physical::<i32>(scale);
        w.set_size(size)?;
        w.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - px.width,
            area.position.y + area.size.height as i32 - px.height,
        ))?;
    }
    w.show()
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    // Semua jendela WebView2 satu aplikasi wajib memakai argumen yang sama.
    let args = app.config().app.windows[0].additional_browser_args.clone().unwrap_or_default();
    WebviewWindowBuilder::new(app, "notice", WebviewUrl::App("notice.html".into()))
        .title("Pesan baru")
        .additional_browser_args(&args)
        .decorations(false)
        .resizable(false)
        .shadow(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        // Tidak pernah merebut ketikan dari program yang sedang dipakai.
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()
}

/// Memeriksa pesan yang belum dibalas selama aplikasi berjalan.
pub fn start_reminder(app: AppHandle) {
    // Hanya untuk uji coba otomatis, supaya tidak perlu menunggu bermenit-menit.
    let test = std::env::var("LANMSG_DATA_DIR").and(std::env::var("LANMSG_INGAT_DETIK")).ok().and_then(|s| s.parse().ok());
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(if test.is_some() { 1 } else { 5 }));
        let Some(node) = app.try_state::<Arc<Node>>() else { continue };
        let limit = node.remind() * 60;
        // Panggilan tidak boleh terganggu. Pengingatnya menyusul setelah selesai.
        if limit == 0 || in_call(&app) {
            continue;
        }
        let limit = Duration::from_secs(test.unwrap_or(limit));
        let due = take_due(&mut state(&app).waiting.lock().unwrap(), Instant::now(), limit);
        let (Some(peer), Some(w)) = (due, app.get_webview_window("main")) else { continue };
        if in_use(&w) {
            let _ = app.emit_to("main", "remind", peer);
            continue;
        }
        let _ = app.emit_to("main", "open-chat", &peer);
        bring_front(&w);
        seen(&app, &peer);
    });
}

/// Menampilkan jendela di depan tanpa merebut ketikan.
fn bring_front(w: &WebviewWindow) {
    let _ = w.set_focusable(false);
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_always_on_top(true);
    let _ = w.set_always_on_top(false);
    let _ = w.set_focusable(true);
    let _ = w.request_user_attention(Some(UserAttentionType::Critical));
}

#[tauri::command]
pub fn notices(app: AppHandle) -> Vec<Notice> {
    state(&app).list.lock().unwrap().clone()
}

#[tauri::command]
pub fn notice_close(app: AppHandle, peer: &str) {
    seen(&app, peer);
}

#[tauri::command]
pub fn notice_open(app: AppHandle, peer: &str) {
    seen(&app, peer);
    let _ = app.emit_to("main", "open-chat", peer);
    crate::open_window(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pesan_digabung_per_orang() {
        let mut l = vec![];
        for (p, t) in [("a", "1"), ("b", "2"), ("a", "3"), ("c", "4"), ("d", "5")] {
            merge(&mut l, p.into(), p.to_uppercase(), t.into(), false);
        }
        let got: Vec<_> = l.iter().map(|n| (n.peer.as_str(), n.text.as_str(), n.count)).collect();
        assert_eq!(got, [("d", "5", 1), ("c", "4", 1), ("a", "3", 2)]);
    }

    #[test]
    fn diingatkan_sekali_setelah_batas() {
        let (t, min) = (Instant::now(), |n: u64| Duration::from_secs(n * 60));
        let mut w = HashMap::from([("a".to_string(), t), ("b".to_string(), t + min(10))]);
        assert_eq!(take_due(&mut w, t + min(14), min(15)), None);
        assert_eq!(take_due(&mut w, t + min(15), min(15)).as_deref(), Some("a"));
        assert_eq!(take_due(&mut w, t + min(16), min(15)), None);
        assert_eq!(take_due(&mut w, t + min(25), min(15)).as_deref(), Some("b"));
        assert!(w.is_empty());
    }
}
