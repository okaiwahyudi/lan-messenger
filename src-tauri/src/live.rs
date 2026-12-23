//! Kabar sesaat yang tidak disimpan: siapa yang sedang mengetik, dan lagu yang sedang didengar.

use crate::{
    groups::is_group,
    link::Wire,
    node::{Event, Node},
    store::Quote,
};
use std::{collections::HashMap, sync::{Arc, Mutex}, time::{Duration, Instant}};
use windows::Media::{
    Control::{GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status},
    MediaPlaybackType,
};

/// Pesan biasa dengan isi ini menggetarkan layar penerima. Sama dengan PING di live.js.
pub const PING: &str = "PING!!!";
const PING_EVERY: Duration = Duration::from_secs(10);
/// Sedikit lebih longgar di penerima, karena jaringan bisa tersendat.
const PING_HEARD: Duration = Duration::from_secs(8);
const MAX_SONG: usize = 120;
/// Pengganti uid pada kutipan yang mengomentari lagu. Sama dengan SONG_UID di live.js.
const SONG_UID: &str = "lagu";
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// Judul video di browser bukan lagu, dan bisa bersifat pribadi.
const BROWSERS: [&str; 9] = ["chrome", "msedge", "microsoftedge", "firefox", "308046b0af4a39cb", "opera", "brave", "vivaldi", "arc"];

#[derive(Default)]
pub struct Live {
    /// Lagu di PC ini. Kosong jika tidak ada atau tidak dibagikan.
    song: Mutex<String>,
    songs: Mutex<HashMap<String, String>>,
    /// PING terakhir, per arah dan percakapan.
    pings: Mutex<HashMap<String, Instant>>,
}

fn tidy(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).take(MAX_SONG).collect();
    s.trim().into()
}

impl Node {
    /// Memberi tahu orang atau grup bahwa pengguna sedang (atau berhenti) mengetik.
    pub fn typing(&self, chat: &str, on: bool) {
        if !is_group(chat) {
            self.post(chat, Wire::Typing { group: String::new(), on });
            return;
        }
        let Ok(Some(g)) = self.store.group(chat) else { return };
        for m in g.members.iter().filter(|m| g.state == "in" && m.id != self.id) {
            self.post(&m.id, Wire::Typing { group: chat.into(), on });
        }
    }

    pub(crate) fn on_typing(&self, from: &str, group: String, on: bool) {
        if !group.is_empty() {
            let g = self.store.group(&group).ok().flatten();
            if !g.is_some_and(|g| g.state == "in" && g.members.iter().any(|m| m.id == from)) {
                return;
            }
        }
        let chat = if group.is_empty() { from.into() } else { group };
        (self.notify)(Event::Typing { from: from.into(), chat, on });
    }

    /* ---------- PING ---------- */

    /// Sisa detik sebelum boleh lagi, atau 0 dan langsung dicatat.
    fn ping_wait(&self, key: String, every: Duration) -> u64 {
        let mut pings = self.live.pings.lock().unwrap();
        if let Some(left) = pings.get(&key).and_then(|t| every.checked_sub(t.elapsed())).filter(|d| !d.is_zero()) {
            return left.as_secs() + 1;
        }
        pings.insert(key, Instant::now());
        0
    }

    pub(crate) fn may_ping(&self, chat: &str, text: &str) -> Result<(), String> {
        match if text == PING { self.ping_wait(format!("out:{chat}"), PING_EVERY) } else { 0 } {
            0 => Ok(()),
            n => Err(format!("Tunggu {n} detik sebelum PING lagi.")),
        }
    }

    /// Benar jika pesan masuk ini harus menggetarkan layar.
    pub(crate) fn on_ping(&self, from: &str, chat: &str, text: &str) -> bool {
        text == PING && self.ping_wait(format!("in:{from}:{chat}"), PING_HEARD) == 0
    }

    /* ---------- Lagu ---------- */

    /// off, music, atau all (termasuk browser; bawaan).
    pub fn share_song(&self) -> String {
        self.store.get("share_song").ok().flatten().unwrap_or_else(|| "all".into())
    }

    pub fn set_share_song(&self, mode: &str) -> Result<(), String> {
        if !["off", "music", "all"].contains(&mode) {
            return Err("Pilihan lagu tidak dikenal.".into());
        }
        self.store.set("share_song", mode).map_err(|e| e.to_string())?;
        if mode == "off" {
            self.set_song("");
        }
        Ok(())
    }

    pub fn song(&self) -> String {
        self.live.song.lock().unwrap().clone()
    }

    /// Komentar pada lagu `peer`. Judulnya dari tampilan, karena lagunya bisa sudah berganti saat komentar dikirim.
    pub fn song_quote(&self, peer: &str, song: &str) -> Option<Quote> {
        let song = tidy(song);
        (!song.is_empty()).then(|| Quote { uid: SONG_UID.into(), from: peer.into(), text: format!("♪ {song}") })
    }

    pub fn song_of(&self, id: &str) -> String {
        self.live.songs.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    pub(crate) fn set_song(&self, text: &str) {
        let text = tidy(text);
        {
            let mut song = self.live.song.lock().unwrap();
            if *song == text {
                return;
            }
            song.clone_from(&text);
        }
        for id in self.online_ids() {
            self.post(&id, Wire::Song { text: text.clone() });
        }
        (self.notify)(Event::Changed);
    }

    /// Dipanggil saat `id` baru tersambung.
    pub(crate) fn tell_song(&self, id: &str) {
        let text = self.song();
        if !text.is_empty() {
            self.post(id, Wire::Song { text });
        }
    }

    pub(crate) fn on_song(&self, from: &str, text: &str) {
        let text = tidy(text);
        let mut songs = self.live.songs.lock().unwrap();
        if text.is_empty() { songs.remove(from) } else { songs.insert(from.into(), text) };
    }

    pub(crate) fn forget_song(&self, id: &str) {
        self.live.songs.lock().unwrap().remove(id);
    }
}

/// Video yang diputar di aplikasi ini sendiri juga dilaporkan oleh Windows.
const OWN: [&str; 3] = ["webview2", "lan-messenger", "lanmessenger"];

fn allowed(app: &str, music: bool, all: bool) -> bool {
    let app = app.to_lowercase();
    if OWN.iter().any(|o| app.contains(o)) {
        return false;
    }
    all || music && !BROWSERS.iter().any(|b| app.contains(b))
}

/// Judul dan artis dari program yang sedang memutar, menurut Windows.
fn playing(all: bool) -> windows::core::Result<String> {
    let manager = Manager::RequestAsync()?.join()?;
    // Yang terakhir dipakai menurut Windows didahulukan jika beberapa program memutar bersamaan.
    let first = manager.GetCurrentSession().ok();
    for s in first.into_iter().chain(manager.GetSessions()?) {
        let info = s.GetPlaybackInfo()?;
        if info.PlaybackStatus()? != Status::Playing {
            continue;
        }
        // Banyak pemutar musik tidak menyebut jenisnya. Yang menyebut dirinya video atau gambar dilewati.
        let music = info.PlaybackType().and_then(|t| t.Value()).map_or(true, |t| t == MediaPlaybackType::Music || t == MediaPlaybackType::Unknown);
        if !allowed(&s.SourceAppUserModelId()?.to_string(), music, all) {
            continue;
        }
        let Ok(about) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) else { continue };
        let (title, artist) = (about.Title()?.to_string(), about.Artist()?.to_string());
        match (title.trim(), artist.trim()) {
            ("", _) => continue,
            (t, "") => return Ok(t.into()),
            (t, a) => return Ok(format!("{t} · {a}")),
        }
    }
    Ok(String::new())
}

pub fn watch_song(node: Arc<Node>) {
    std::thread::spawn(move || loop {
        let mode = node.share_song();
        if mode != "off" {
            let text = playing(mode == "all").unwrap_or_default();
            // Bisa saja baru dimatikan selama Windows ditanyai.
            if node.share_song() == mode {
                node.set_song(&text);
            }
        }
        std::thread::sleep(LOOK_EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};

    #[test]
    fn browser_tidak_dianggap_pemutar_musik() {
        assert!(allowed("Spotify.exe", true, false));
        assert!(allowed("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", true, false));
        for b in ["Chrome", "MSEdge", "308046B0AF4A39CB", "firefox.exe"] {
            assert!(!allowed(b, true, false) && allowed(b, true, true), "{b}");
        }
        assert!(!allowed("vlc.exe", false, false));
        assert!(!allowed("id.okai.lanmessenger", true, true));
    }

    #[tokio::test]
    async fn lagu_terlihat_lalu_hilang() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        assert_eq!(a.share_song(), "all");
        a.set_song("Senja · Arka");
        a.dial(addr(&b), None).await.unwrap();
        // Lagu yang sudah diputar sebelum tersambung ikut terlihat.
        until("lagu pertama", || b.song_of(&a.id) == "Senja · Arka").await;
        assert_eq!(b.snapshot().unwrap().people[0].song, "Senja · Arka");
        a.set_song("Hujan");
        until("lagu berganti", || b.song_of(&a.id) == "Hujan").await;
        a.set_share_song("off").unwrap();
        until("dimatikan", || b.song_of(&a.id).is_empty()).await;
    }

    #[tokio::test]
    async fn komentar_lagu_masuk_ke_chat() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        a.say(&b.id, "enak lagunya", a.song_quote(&b.id, "Senja · Arka"), false).unwrap();
        until("komentar sampai", || b.messages(&a.id).unwrap().len() == 1).await;
        let q = b.messages(&a.id).unwrap().remove(0).re.unwrap();
        assert_eq!((q.uid.as_str(), &q.from, q.text.as_str()), (SONG_UID, &b.id, "♪ Senja · Arka"));
        assert!(a.song_quote(&b.id, " ").is_none());
    }

    #[tokio::test]
    async fn mengetik_hanya_dari_anggota_grup() {
        use std::sync::Mutex;
        let (da, db) = (Dir::new(), Dir::new());
        let seen: Arc<Mutex<Vec<(String, bool)>>> = Default::default();
        let log = seen.clone();
        let a = node(&da).await;
        let b = Node::start(&db.0, std::net::Ipv4Addr::LOCALHOST, false, db.0.clone(), move |e| {
            if let Event::Typing { chat, on, .. } = e { log.lock().unwrap().push((chat, on)) }
        }).await.unwrap();
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        a.typing(&b.id, true);
        a.typing(&b.id, false);
        until("kabar mengetik", || seen.lock().unwrap().len() == 2).await;
        assert_eq!(*seen.lock().unwrap(), [(a.id.clone(), true), (a.id.clone(), false)]);
        // Grup yang tidak dikenal penerima.
        b.on_typing(&a.id, uuid::Uuid::new_v4().to_string(), true);
        assert_eq!(seen.lock().unwrap().len(), 2);
        let g = a.create_group("Tim", &[b.id.clone()]).unwrap();
        until("grup sampai", || b.store.group(&g).unwrap().is_some()).await;
        a.typing(&g, true);
        until("mengetik di grup", || seen.lock().unwrap().last() == Some(&(g.clone(), true))).await;
    }
}
