//! Notifikasi pesan di pojok layar. Pesan biasa: kotak kecil yang menutup sendiri. Pesan penting dan PING: kotak
//! mencolok yang tetap ada sampai dibuka atau ditutup, dan pengingat yang membuka aplikasi jika belum dibalas.

use crate::{bahasa::{say, t}, call_window::in_call, in_use, live::PING, node::Node};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, UserAttentionType, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

/// Harus sama dengan ukuran di notice.css.
const WIDTH: f64 = 420.0;
const CARD: f64 = 150.0;
const SMALL_WIDTH: f64 = 312.0;
const SMALL_CARD: f64 = 68.0;
/// Untuk tiap ukuran.
const MAX_CARDS: usize = 3;

pub struct New {
    pub peer: String,
    pub name: String,
    pub text: String,
    pub urgent: bool,
    pub ping: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Notice {
    /// Berganti setiap ada pesan baru, supaya hitungan menutupnya mulai lagi.
    no: u64,
    peer: String,
    name: String,
    text: String,
    count: usize,
    ping: bool,
    /// Tetap ada sampai ditekan.
    big: bool,
    /// Hash foto dan ID PC yang memilikinya.
    photo: Option<(String, String)>,
}

static LAST: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct Notices {
    list: Mutex<Vec<Notice>>,
    /// Kapan pesan pertama yang belum dibalas datang, per orang.
    waiting: Mutex<HashMap<String, Instant>>,
    /// Hanya satu yang boleh membuat atau mengatur jendela pada satu waktu.
    window: Mutex<()>,
}

/// Satu kotak per orang untuk tiap ukuran, supaya pesan biasa tidak menutupi pesan penting. Yang kecil di atas,
/// jadi yang besar tidak bergeser saat yang kecil menutup.
fn merge(list: &mut Vec<Notice>, new: New, photo: Option<(String, String)>) {
    let big = new.urgent || new.ping;
    let count = list.iter().position(|n| n.peer == new.peer && n.big == big).map_or(0, |i| list.remove(i).count) + 1;
    let no = LAST.fetch_add(1, Ordering::Relaxed);
    list.insert(0, Notice { no, peer: new.peer, name: new.name, text: new.text.chars().take(200).collect(), count, ping: new.ping, big, photo });
    let mut have = [0; 2];
    list.retain(|n| {
        have[n.big as usize] += 1;
        have[n.big as usize] <= MAX_CARDS
    });
    list.sort_by_key(|n| n.big);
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
pub fn message(app: &AppHandle, mut new: New, remind: bool) {
    let s = state(app);
    let (peer, ping, big) = (new.peer.clone(), new.ping, new.urgent || new.ping);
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
    // Informational berkedip sebentar di taskbar, Critical sampai jendelanya dibuka.
    let _ = w.request_user_attention(Some(if big { UserAttentionType::Critical } else { UserAttentionType::Informational }));
    let node = app.try_state::<Arc<Node>>();
    let mode = node.as_ref().map_or("full".into(), |n| n.notify_mode());
    if mode == "off" {
        return;
    }
    if mode != "full" {
        new.text = if ping { PING.into() } else if new.urgent { t("Pesan penting").into() } else { t("Pesan baru").into() };
    }
    let photo = node.and_then(|n| n.face(&peer));
    merge(&mut s.list.lock().unwrap(), new, photo);
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = show(&app) {
            eprintln!("notifikasi gagal: {e}");
        }
        let _ = app.emit_to("notice", "notice", !in_call(&app));
    });
}

/// Ada kotak yang belum dilihat, atau pesan penting yang masih akan diingatkan. Keduanya hilang jika aplikasi ditutup.
pub fn pending(app: &AppHandle) -> bool {
    let s = state(app);
    let remind = app.try_state::<Arc<Node>>().is_some_and(|n| n.remind() > 0);
    let shown = !s.list.lock().unwrap().is_empty();
    shown || (remind && !s.waiting.lock().unwrap().is_empty())
}

/// Kabar dari aplikasi sendiri, bukan dari orang: `peer` kosong.
pub fn updated(app: &AppHandle, version: &str) {
    if app.state::<Arc<Node>>().notify_mode() == "off" {
        return;
    }
    let text = say("Sudah diperbarui ke versi {}", &[version]);
    merge(&mut state(app).list.lock().unwrap(), New { peer: String::new(), name: "LAN Messenger".into(), text, urgent: false, ping: false }, None);
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = show(&app) {
            eprintln!("notifikasi gagal: {e}");
        }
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
    for n in state(app).list.lock().unwrap().iter_mut().filter(|n| n.peer == peer) {
        (n.text, n.ping) = (t(crate::changes::GONE).into(), false);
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
    let (width, height) = area(&s.list.lock().unwrap());
    let old = app.get_webview_window("notice");
    if height == 0.0 {
        return old.map_or(Ok(()), |w| w.hide());
    }
    let w = match old {
        Some(w) => w,
        None => create(app)?,
    };
    if let Some(m) = w.primary_monitor()? {
        let (area, scale) = (m.work_area(), m.scale_factor());
        let size = LogicalSize::new(width, height);
        let px = size.to_physical::<i32>(scale);
        w.set_size(size)?;
        w.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - px.width,
            area.position.y + area.size.height as i32 - px.height,
        ))?;
    }
    w.show()
}

/// Tidak lebih besar dari isinya: bagian yang bening tetap menghalangi klik ke program di bawahnya.
fn area(list: &[Notice]) -> (f64, f64) {
    let big = list.iter().filter(|n| n.big).count();
    (if big > 0 { WIDTH } else { SMALL_WIDTH }, big as f64 * CARD + (list.len() - big) as f64 * SMALL_CARD)
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    // Semua jendela WebView2 satu aplikasi wajib memakai argumen yang sama.
    let args = app.config().app.windows[0].additional_browser_args.clone().unwrap_or_default();
    WebviewWindowBuilder::new(app, "notice", WebviewUrl::App("notice.html".into()))
        .title(t("Pesan baru"))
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

/// Waktu kotak kecilnya habis. Tidak berlaku jika sementara itu ada pesan baru.
#[tauri::command]
pub fn notice_expire(app: AppHandle, no: u64) {
    let s = state(&app);
    s.list.lock().unwrap().retain(|n| n.big || n.no != no);
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = show(&app);
        let _ = app.emit_to("notice", "notice", false);
    });
}

#[tauri::command]
pub fn notice_open(app: AppHandle, peer: &str) {
    seen(&app, peer);
    if !peer.is_empty() {
        let _ = app.emit_to("main", "open-chat", peer);
    }
    crate::open_window(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(p: &str, t: &str, urgent: bool, ping: bool) -> New {
        New { peer: p.into(), name: p.to_uppercase(), text: t.into(), urgent, ping }
    }

    #[test]
    fn pesan_penting_tidak_tertutup_pesan_biasa() {
        let mut l = vec![];
        for (p, t, urgent, ping) in [("a", "penting", true, false), ("a", "biasa", false, false), ("b", "PING", false, true), ("c", "1", false, false), ("d", "2", false, false), ("e", "3", false, false)] {
            merge(&mut l, new(p, t, urgent, ping), None);
        }
        let got: Vec<_> = l.iter().map(|n| (n.text.as_str(), n.big)).collect();
        assert_eq!(got, [("3", false), ("2", false), ("1", false), ("PING", true), ("penting", true)]);
        assert_eq!(area(&l), (WIDTH, 3.0 * SMALL_CARD + 2.0 * CARD));
        assert_eq!(area(&l[..1]), (SMALL_WIDTH, SMALL_CARD));
    }

    #[test]
    fn pesan_digabung_per_orang() {
        let mut l = vec![];
        for (p, t) in [("a", "1"), ("b", "2"), ("a", "3"), ("c", "4"), ("d", "5")] {
            merge(&mut l, new(p, t, false, false), None);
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
