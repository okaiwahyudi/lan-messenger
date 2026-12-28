//! Berbagi file di atas koneksi yang sama dengan chat.
//!
//! Alur: File (tawaran) -> Get (penerima setuju, mulai dari offset) -> potongan -> Sum (hash)
//! -> Got (cocok). Penerima yang meminta, jadi melanjutkan cukup dengan meminta offset berikutnya.
//!
//! Status: offer, active, paused, done, declined, cancelled, failed.

use crate::{
    bahasa::{say, t},
    groups::is_group,
    media::image_kind_of,
    link::{Out, Res, Wire},
    node::{now, Event, Link, Node},
    store::{FileRec, Message},
};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

const CHUNK: usize = 60_000;
const SHOW_EVERY: Duration = Duration::from_millis(150);
type Key = (String, String);

struct Incoming {
    /// Percakapan tempat file ini ditawarkan: pengirimnya, atau grup.
    chat: String,
    file: File,
    done: u64,
    size: u64,
    /// Nomor koneksi yang membawa file ini.
    conn: u64,
    shown: Instant,
}

#[derive(Default)]
pub struct Transfers {
    incoming: Mutex<HashMap<Key, Incoming>>,
    outgoing: Mutex<HashMap<Key, Arc<AtomicBool>>>,
}

impl Transfers {
    /// Mendaftarkan kiriman keluar dan menghentikan kiriman lama dengan kunci yang sama.
    pub(crate) fn only(&self, peer: &str, uid: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(old) = self.outgoing.lock().unwrap().insert(key(peer, uid), stop.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        stop
    }

    /// Menghentikan pengiriman file ini ke semua orang.
    pub(crate) fn stop_all(&self, uid: &str) {
        self.outgoing.lock().unwrap().retain(|k, stop| {
            stop.store(k.1 == uid, Ordering::Relaxed);
            k.1 != uid
        });
    }
}

fn key(peer: &str, uid: &str) -> Key {
    (peer.into(), uid.into())
}

impl Node {
    /// Ada file yang sedang berjalan, juga dari HP.
    pub fn moving_files(&self) -> bool {
        !self.transfers.incoming.lock().unwrap().is_empty() || !self.transfers.outgoing.lock().unwrap().is_empty() || self.uploading()
    }
}

/// Rekaman diberi nama ini oleh voice.js.
fn is_voice(name: &str) -> bool {
    name.starts_with("Pesan suara ") && name.ends_with(".webm")
}

/// Sebutan file untuk kutipan dan notifikasi.
pub fn label(name: &str) -> String {
    match crate::preview::kind(name) {
        _ if is_voice(name) => "Pesan suara".into(),
        Some(("image", _)) => "Foto".into(),
        Some(_) => "Video".into(),
        None => format!("File: {name}"),
    }
}

/// "Mengirim foto", "Mengirim file: a.pdf", dan seterusnya, dalam bahasa pilihan pengguna.
pub fn sending(name: &str) -> String {
    match crate::preview::kind(name) {
        _ if is_voice(name) => t("Mengirim pesan suara").into(),
        Some(("image", _)) => t("Mengirim foto").into(),
        Some(_) => t("Mengirim video").into(),
        None => say("Mengirim file: {}", &[name]),
    }
}

/// Nama dari PC lain tidak boleh menentukan folder atau menipu ekstensi.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let clean: String =
        last.chars().filter(|c| !hidden(*c)).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.chars().count() <= 20 => (s, format!(".{e}")),
        _ => (clean, String::new()),
    };
    let stem: String = stem.chars().take(100).collect();
    let first = clean.split('.').next().unwrap_or("").trim().to_uppercase();
    let reserved = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (first.chars().count() == 4 && (first.starts_with("COM") || first.starts_with("LPT")));
    match (clean.is_empty(), reserved) {
        (true, _) => "file".into(),
        (_, true) => format!("_{stem}{ext}"),
        _ => format!("{stem}{ext}"),
    }
}

/// Nama yang belum dipakai: "a.pdf", "a (1).pdf", dan seterusnya.
pub(crate) fn free_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (0..)
        .map(|n| dir.join(if n == 0 { name.to_string() } else { format!("{stem} ({n}){ext}") }))
        .find(|p| !p.exists())
        .unwrap()
}

/// Nama yang aman dan ukurannya, atau alasan kenapa tidak bisa dikirim.
pub(crate) fn readable(path: &Path) -> Result<(String, u64), String> {
    let name = safe_name(&path.file_name().unwrap_or_default().to_string_lossy());
    let meta = fs::metadata(path).map_err(|_| format!("{name} tidak bisa dibaca."))?;
    if !meta.is_file() {
        return Err(format!("{name} adalah folder. Jadikan ZIP dulu, lalu kirim."));
    }
    Ok((name, meta.len()))
}

/// Tanda "dari jaringan lain", supaya Windows memeriksa program sebelum dijalankan.
pub(crate) fn from_outside(path: &Path) {
    let _ = fs::write(format!("{}:Zone.Identifier", path.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
}

fn hash_file(path: &Path) -> io::Result<String> {
    let mut h = blake3::Hasher::new();
    io::copy(&mut File::open(path)?, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}

enum Sent {
    All,
    /// Dibatalkan atau koneksi putus. Statusnya diurus di tempat lain.
    Stopped,
}

impl Node {
    pub(crate) fn progress(&self, peer: &str, uid: &str, me: bool, done: u64) {
        (self.notify)(Event::Progress { peer: peer.into(), uid: uid.into(), me, done });
    }

    /* ---------- Pengirim ---------- */

    pub fn send_file(&self, peer: &str, path: &Path) -> Result<(), String> {
        if !self.store.has_contact(peer).map_err(|e| e.to_string())? {
            return Err("Kontak tidak ditemukan.".into());
        }
        let (name, size) = readable(path)?;
        let m = Message::new(Uuid::new_v4().to_string(), true, name.clone(), now(), "wait");
        let file = FileRec::new(peer, true, &m.uid, &name, size, &path.to_string_lossy());
        self.store.add_file(&m, &file).map_err(|e| e.to_string())?;
        self.post(peer, Wire::File { uid: m.uid, name, size: file.size, ts: m.ts });
        (self.notify)(Event::Changed);
        Ok(())
    }

    /// Mengirim file ke orang atau grup. Di grup, foto sampai 25 MB langsung tampil dan disimpan di folder media.
    pub fn send_path(&self, chat: &str, path: &Path, re: Option<&str>) -> Result<(), String> {
        if chat == self.id {
            return self.note_file(path);
        }
        if !is_group(chat) {
            return self.send_file(chat, path);
        }
        let (name, size) = readable(path)?;
        if size <= crate::preview::AUTO_MAX && image_kind_of(path).is_some() {
            return self.send_photo(chat, path, re);
        }
        self.send_group(chat, &name, re.and_then(|uid| self.quote(chat, uid)), Some((path, size)), false).map(drop)
    }

    /// Penerima meminta isi file mulai dari `offset`.
    pub(crate) fn on_get(self: &Arc<Self>, from: &str, uid: String, offset: u64, link: &Link) -> Res<()> {
        let f = match self.store.file(from, true, &uid)? {
            Some(f) => f,
            // File grup: siapa pun yang masih anggota boleh mengambilnya.
            None => match self.store.shared_file(&uid)? {
                Some(f) if self.store.group(&f.peer)?.is_some_and(|g| g.state == "in" && g.has(from)) => f,
                _ => return Ok(()),
            },
        };
        if !f.open() && !f.shared() {
            // Sudah dibatalkan saat penerima sedang offline.
            self.tell(&f);
            return Ok(());
        }
        let stop = self.transfers.only(from, &uid);
        self.store.set_state(from, true, &uid, "active")?;
        let (me, bulk, from) = (self.clone(), link.bulk.clone(), from.to_string());
        tokio::task::spawn_blocking(move || {
            let result = me.pump(&f, offset, &bulk, &stop);
            let mut out = me.transfers.outgoing.lock().unwrap();
            let k = key(&from, &f.uid);
            if out.get(&k).is_some_and(|s| Arc::ptr_eq(s, &stop)) {
                out.remove(&k);
            }
            drop(out);
            if result.is_err() && f.shared() {
                me.post(&from, Wire::Stop { uid: f.uid, reason: "failed".into(), sender: true });
            } else if result.is_err() {
                me.close_file(&f.peer, true, &f.uid, "failed");
            }
        });
        Ok(())
    }

    fn pump(&self, f: &FileRec, offset: u64, bulk: &tokio::sync::mpsc::Sender<Out>, stop: &AtomicBool) -> io::Result<Sent> {
        let mut file = File::open(&f.path)?;
        if file.metadata()?.len() != f.size || offset > f.size {
            return Err(io::Error::other("file berubah sejak ditawarkan"));
        }
        let mut hash = blake3::Hasher::new();
        io::copy(&mut (&mut file).take(offset), &mut hash)?;
        let uid = Uuid::parse_str(&f.uid).map_err(io::Error::other)?;
        let (mut done, mut shown) = (offset, Instant::now());
        // File grup dikirim ke beberapa orang sekaligus, jadi tidak punya satu angka kemajuan.
        let show = |done| if !f.shared() { self.progress(&f.peer, &f.uid, true, done) };
        show(done);
        while done < f.size {
            let mut data = vec![0; CHUNK.min((f.size - done) as usize)];
            file.read_exact(&mut data)?;
            hash.update(&data);
            let n = data.len() as u64;
            if stop.load(Ordering::Relaxed) || bulk.blocking_send(Out::Chunk { uid, offset: done, data }).is_err() {
                return Ok(Sent::Stopped);
            }
            done += n;
            if shown.elapsed() > SHOW_EVERY || done == f.size {
                shown = Instant::now();
                show(done);
            }
        }
        let sum = Wire::Sum { uid: f.uid.clone(), hash: hash.finalize().to_hex().to_string() };
        Ok(if bulk.blocking_send(Out::Wire(sum)).is_ok() { Sent::All } else { Sent::Stopped })
    }

    /* ---------- Penerima ---------- */

    pub(crate) fn on_offer(&self, from: &str, uid: &str, name: &str, size: u64, ts: i64) -> Res<bool> {
        if Uuid::parse_str(uid)?.to_string() != uid || size > i64::MAX as u64 {
            return Err("tawaran file tidak sah".into());
        }
        let name = safe_name(name);
        let m = Message::new(uid.into(), false, name.clone(), ts.min(now()), "new");
        Ok(self.store.add_file(&m, &FileRec::new(from, false, uid, &name, size, ""))?)
    }

    pub fn folder(&self) -> PathBuf {
        self.store.get("folder").ok().flatten().map_or_else(|| self.downloads.clone(), PathBuf::from)
    }

    pub fn set_folder(&self, dir: &Path) -> Result<(), String> {
        self.store.set("folder", &dir.to_string_lossy()).map_err(|e| e.to_string())?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn accept_file(&self, peer: &str, uid: &str) -> Result<(), String> {
        let f = self.store.file(peer, false, uid).map_err(|e| e.to_string())?.ok_or("File tidak ditemukan.")?;
        if f.state != "offer" {
            return Ok(());
        }
        let dir = self.folder();
        fs::create_dir_all(&dir).map_err(|e| format!("Folder penyimpanan tidak bisa dipakai: {e}"))?;
        let part = dir.join(format!("{}.{}.part", f.name, &uid[..8]));
        self.store.set_path(peer, false, uid, &part.to_string_lossy()).map_err(|e| e.to_string())?;
        self.store.set_state(peer, false, uid, "paused").map_err(|e| e.to_string())?;
        self.request(peer, uid);
        (self.notify)(Event::Changed);
        Ok(())
    }

    /// PC yang mengirim atau menerima file di percakapan ini.
    fn holder(&self, chat: &str, uid: &str) -> String {
        if is_group(chat) { self.store.sender(chat, uid).ok().flatten().unwrap_or_default() } else { chat.into() }
    }

    /// Meminta (sisa) file. Jika pengirim offline, statusnya tetap paused.
    fn request(&self, peer: &str, uid: &str) {
        let Ok(Some(f)) = self.store.file(peer, false, uid) else { return };
        let opened = (|| -> io::Result<(File, u64)> {
            let file = OpenOptions::new().create(true).append(true).open(&f.path)?;
            let len = file.metadata()?.len();
            if len > f.size {
                file.set_len(0)?;
                return Ok((file, 0));
            }
            Ok((file, len))
        })();
        let Ok((file, done)) = opened else {
            return self.close_file(peer, false, uid, "failed");
        };
        // Kunci dipegang sampai Get terkirim, supaya potongan pertama tidak datang terlalu dini.
        let mut incoming = self.transfers.incoming.lock().unwrap();
        let from = self.holder(peer, uid);
        if let Some(conn) = self.post(&from, Wire::Get { uid: uid.into(), offset: done }) {
            incoming.insert(key(&from, uid), Incoming { chat: peer.into(), file, done, size: f.size, conn, shown: Instant::now() });
            drop(incoming);
            let _ = self.store.set_state(peer, false, uid, "active");
            self.progress(peer, uid, false, done);
        }
    }

    pub(crate) fn on_chunk(&self, from: &str, conn: u64, uid: Uuid, offset: u64, data: &[u8]) {
        let uid = uid.to_string();
        let mut incoming = self.transfers.incoming.lock().unwrap();
        // Tidak dikenal berarti baru saja dibatalkan, atau tidak pernah disetujui.
        let Some(f) = incoming.get_mut(&key(from, &uid)).filter(|f| f.conn == conn) else { return };
        let end = f.done + data.len() as u64;
        if offset != f.done || end > f.size || f.file.write_all(data).is_err() {
            let chat = f.chat.clone();
            drop(incoming);
            return self.close_file(&chat, false, &uid, "failed");
        }
        f.done = end;
        if f.shown.elapsed() > SHOW_EVERY || end == f.size {
            f.shown = Instant::now();
            let chat = f.chat.clone();
            drop(incoming);
            self.progress(&chat, &uid, false, end);
        }
    }

    pub(crate) fn on_sum(self: &Arc<Self>, from: &str, conn: u64, uid: String, hash: String) {
        let mut incoming = self.transfers.incoming.lock().unwrap();
        let k = key(from, &uid);
        if incoming.get(&k).is_none_or(|f| f.conn != conn) {
            return;
        }
        let f = incoming.remove(&k).unwrap();
        drop(incoming);
        let (me, from) = (self.clone(), f.chat.clone());
        tokio::task::spawn_blocking(move || {
            let ok = f.done == f.size && f.file.sync_all().is_ok();
            drop(f);
            if !ok || me.finish_file(&from, &uid, &hash).is_err() {
                me.close_file(&from, false, &uid, "failed");
            }
        });
    }

    fn finish_file(&self, peer: &str, uid: &str, hash: &str) -> Res<()> {
        let f = self.store.file(peer, false, uid)?.ok_or("file tidak dikenal")?;
        let part = PathBuf::from(&f.path);
        if hash_file(&part)? != hash {
            return Err("isi file tidak cocok".into());
        }
        let path = free_path(part.parent().ok_or("folder tidak dikenal")?, &f.name);
        fs::rename(&part, &path)?;
        from_outside(&path);
        self.store.set_path(peer, false, uid, &path.to_string_lossy())?;
        if self.store.close(peer, false, uid, "done")? {
            self.tell(&self.store.file(peer, false, uid)?.ok_or("file tidak dikenal")?);
        }
        (self.notify)(Event::Changed);
        Ok(())
    }

    /* ---------- Berhenti, putus, dan lanjut ---------- */

    pub fn cancel_file(&self, peer: &str, uid: &str, me: bool) -> Result<(), String> {
        let f = self.store.file(peer, me, uid).map_err(|e| e.to_string())?.ok_or("File tidak ditemukan.")?;
        self.close_file(peer, me, uid, if !me && f.state == "offer" { "declined" } else { "cancelled" });
        Ok(())
    }

    /// Menutup kiriman dari sisi ini dan memberi tahu lawan.
    pub(crate) fn close_file(&self, peer: &str, me: bool, uid: &str, state: &str) {
        self.drop_file(peer, me, uid, state);
        if peer == self.id {
            return;
        }
        if let Ok(Some(f)) = self.store.file(peer, me, uid) {
            if f.state == state {
                self.tell(&f);
            }
        }
    }

    fn drop_file(&self, peer: &str, me: bool, uid: &str, state: &str) {
        let k = key(peer, uid);
        if me {
            if let Some(s) = self.transfers.outgoing.lock().unwrap().remove(&k) {
                s.store(true, Ordering::Relaxed);
            }
        } else {
            let k = key(&self.holder(peer, uid), uid);
            self.transfers.incoming.lock().unwrap().remove(&k);
        }
        let before = self.store.file(peer, me, uid).ok().flatten();
        if self.store.close(peer, me, uid, state).unwrap_or(false) {
            // Hanya potongan sementara yang dihapus. File asli pengirim tidak pernah disentuh.
            if let Some(f) = before.filter(|f| !me && f.path.ends_with(".part")) {
                let _ = fs::remove_file(f.path);
            }
        }
        (self.notify)(Event::Changed);
    }

    /// `sender` benar jika yang berhenti adalah pengirim, jadi bagi kita itu file masuk.
    pub(crate) fn on_stop(&self, from: &str, uid: &str, reason: &str, sender: bool) {
        if ["declined", "cancelled", "failed"].contains(&reason) {
            let chat = if sender { self.store.chat_of(from, uid).ok().flatten() } else { None };
            self.drop_file(chat.as_deref().unwrap_or(from), !sender, uid, reason);
        }
    }

    /// Pesannya dihapus pengirim: hentikan kirimannya. File yang sudah tersimpan dibiarkan.
    pub(crate) fn forget_file(&self, chat: &str, uid: &str) {
        self.drop_file(chat, false, uid, "cancelled");
    }

    /// Mengabarkan hasil akhir. Jika lawan offline, diulang saat tersambung lagi.
    fn tell(&self, f: &FileRec) {
        let uid = f.uid.clone();
        let m = match f.state.as_str() {
            "done" => Wire::Got { uid },
            _ => Wire::Stop { uid, reason: f.state.clone(), sender: f.me },
        };
        if is_group(&f.peer) {
            // Pengirimnya tidak menghitung siapa saja yang sudah mengambil, jadi tidak perlu diulang.
            self.post(&self.holder(&f.peer, &f.uid), m);
            return;
        }
        let told = self.post(&f.peer, m).is_some();
        let _ = self.store.set_told(&f.peer, f.me, &f.uid, told);
    }

    pub(crate) fn resume_files(&self, peer: &str) {
        for f in self.store.untold(peer).unwrap_or_default() {
            self.tell(&f);
        }
        for (chat, uid) in self.store.paused_incoming(peer).unwrap_or_default() {
            self.request(&chat, &uid);
        }
    }

    pub(crate) fn conn_lost(&self, peer: &str, conn: u64) {
        let lost: Vec<Key> = {
            let mut incoming = self.transfers.incoming.lock().unwrap();
            let keys: Vec<Key> = incoming.iter().filter(|(k, f)| k.0 == peer && f.conn == conn).map(|(k, _)| k.clone()).collect();
            keys.iter().filter_map(|k| incoming.remove(k).map(|f| key(&f.chat, &k.1))).collect()
        };
        for (chat, uid) in lost {
            let _ = self.store.pause(&chat, false, &uid);
        }
        if self.online(peer) {
            self.resume_files(peer);
        } else {
            let _ = self.store.pause_outgoing(peer);
        }
    }
}
