//! Foto profil dan GIF. Keduanya disimpan menurut hash isinya, dan hanya hash itu yang disebut
//! di chat atau perkenalan. PC yang belum punya isinya meminta dengan `Want`; jawabannya `Media`
//! (ukuran), lalu potongan lewat jalur lambat yang sama dengan file.

use crate::{
    bahasa::t,
    files::{free_path, safe_name},
    link::{Out, Res, Wire},
    node::{Event, Link, Node},
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const CHUNK: usize = 60_000;
pub const MAX_PHOTO: usize = 512 * 1024;
pub const MAX_GIF: usize = 8 * 1024 * 1024;
/// Tanpa kabar selama ini, permintaan boleh diulang.
const PATIENCE: Duration = Duration::from_secs(20);
/// Kalimat ini yang terlihat di versi 0.4.3 ke bawah. Harus sama dengan GIF_TEXT di media.js.
const GIF_TEXT: &str = "[GIF] Perbarui LAN Messenger untuk melihatnya. [gif:";

/// Foto di grup adalah pesan teks seperti GIF. Harus sama dengan PHOTO_TEXT di media.js.
const PHOTO_TEXT: &str = "[Foto] Perbarui LAN Messenger untuk melihatnya. [foto:";
const MAX_IMAGE: usize = crate::preview::AUTO_MAX as usize;

const STARTER: [&[u8]; 8] = [
    include_bytes!("../gifs/oke.gif"), include_bytes!("../gifs/makasih.gif"), include_bytes!("../gifs/haha.gif"), include_bytes!("../gifs/siap.gif"),
    include_bytes!("../gifs/semangat.gif"), include_bytes!("../gifs/otw.gif"), include_bytes!("../gifs/maaf.gif"), include_bytes!("../gifs/mantap.gif"),
];

struct Asked {
    hash: String,
    from: String,
    max: usize,
    /// Baru diketahui setelah `Media` datang.
    size: Option<usize>,
    data: Vec<u8>,
    at: Instant,
}

pub struct Media {
    dir: PathBuf,
    asked: Mutex<HashMap<Uuid, Asked>>,
    /// Yang sedang dikirim: nomor koneksi dan kunci isinya.
    sending: Arc<Mutex<HashSet<(u64, Uuid)>>>,
}

impl Media {
    pub fn new(dir: PathBuf) -> Self {
        Media { dir, asked: Default::default(), sending: Default::default() }
    }

    /// Hash dari PC lain menjadi nama file, jadi bentuknya harus diperiksa dulu.
    fn path(&self, hash: &str) -> Option<PathBuf> {
        is_hash(hash).then(|| self.dir.join(hash))
    }

    pub(crate) fn save(&self, data: &[u8]) -> std::io::Result<String> {
        let hash = blake3::hash(data).to_hex().to_string();
        let path = self.dir.join(&hash);
        if !path.exists() {
            fs::create_dir_all(&self.dir)?;
            let part = self.dir.join(format!("{}.part", Uuid::new_v4()));
            fs::write(&part, data)?;
            fs::rename(part, path)?;
        }
        Ok(hash)
    }
}

pub fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_gif(data: &[u8]) -> bool {
    data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")
}

fn is_jpeg(data: &[u8]) -> bool {
    data.starts_with(&[0xff, 0xd8, 0xff])
}

/// Jenis gambar menurut isinya, bukan namanya: jenis isi dan ekstensinya.
pub fn image_kind(data: &[u8]) -> Option<(&'static str, &'static str)> {
    Some(match data {
        d if is_jpeg(d) => ("image/jpeg", "jpg"),
        d if is_gif(d) => ("image/gif", "gif"),
        d if d.starts_with(b"\x89PNG\r\n\x1a\n") => ("image/png", "png"),
        d if d.starts_with(b"RIFF") && d.get(8..12) == Some(b"WEBP") => ("image/webp", "webp"),
        d if d.starts_with(b"BM") => ("image/bmp", "bmp"),
        _ => return None,
    })
}

pub fn image_kind_of(path: &Path) -> Option<(&'static str, &'static str)> {
    let mut head = Vec::new();
    fs::File::open(path).ok()?.take(16).read_to_end(&mut head).ok()?;
    image_kind(&head)
}

/// Kunci potongan: 16 byte pertama dari hash.
fn key(hash: &str) -> Option<Uuid> {
    is_hash(hash).then(|| Uuid::parse_str(&hash[..32]).ok()).flatten()
}

/// Hash GIF jika pesan ini adalah GIF.
pub fn gif_of(text: &str) -> Option<&str> {
    text.strip_prefix(GIF_TEXT)?.strip_suffix(']').filter(|h| is_hash(h))
}

pub fn photo_of(text: &str) -> Option<&str> {
    text.strip_prefix(PHOTO_TEXT)?.strip_suffix(']').filter(|h| is_hash(h))
}

/// Teks untuk notifikasi.
pub fn preview(text: &str) -> String {
    if gif_of(text).is_some() { t("Mengirim GIF").into() } else if photo_of(text).is_some() { t("Mengirim foto").into() } else { crate::changes::headline(text) }
}

/// Teks untuk kutipan.
pub fn short(text: &str) -> &str {
    if gif_of(text).is_some() { "GIF" } else if photo_of(text).is_some() { "Foto" } else { text }
}

impl Node {
    pub fn photo(&self) -> String {
        self.store.get("photo").ok().flatten().unwrap_or_default()
    }

    /// Kosong berarti menghapus foto.
    pub fn set_photo(&self, data: &[u8]) -> Result<(), String> {
        let hash = self.keep_photo(data)?;
        self.store.set("photo", &hash).map_err(|e| e.to_string())?;
        self.hello_all();
        Ok(())
    }

    fn keep_photo(&self, data: &[u8]) -> Result<String, String> {
        if data.is_empty() {
            Ok(String::new())
        } else if data.len() > MAX_PHOTO || !is_jpeg(data) {
            Err("Foto tidak bisa dipakai.".into())
        } else {
            self.media.save(data).map_err(|e| format!("Foto tidak bisa disimpan: {e}"))
        }
    }

    /* ---------- Foto grup ---------- */

    /// None berarti belum pernah diketahui: jangan dikabarkan, supaya tidak menghapus foto di PC lain.
    /// Foto orang atau grup: hash-nya, dan ID PC tempat isinya bisa diminta.
    pub fn face(&self, chat: &str) -> Option<(String, String)> {
        let photo = if crate::groups::is_group(chat) {
            (self.group_photo(chat)?, self.store.group(chat).ok()??.owner)
        } else {
            (self.store.contact_photo(chat).ok()??, chat.into())
        };
        Some(photo).filter(|(hash, _)| !hash.is_empty())
    }

    pub fn group_photo(&self, group: &str) -> Option<String> {
        self.store.get(&format!("gphoto:{group}")).ok().flatten()
    }

    pub fn set_group_photo(&self, group: &str, data: &[u8]) -> Result<(), String> {
        let one = self.groups.lock().unwrap();
        let g = self.managed(group)?;
        let hash = self.keep_photo(data)?;
        self.store.set(&format!("gphoto:{group}"), &hash).map_err(|e| e.to_string())?;
        for id in g.others(&self.id) {
            self.post(&id, Wire::GroupPhoto { group: group.into(), photo: hash.clone() });
        }
        drop(one);
        (self.notify)(Event::Changed);
        Ok(())
    }

    /// Diulang setiap kali tersambung, jadi PC yang baru diperbarui juga mendapatnya.
    pub(crate) fn tell_group_photos(&self, id: &str) {
        for g in self.store.groups_with(id).unwrap_or_default().into_iter().filter(|g| g.owner == self.id) {
            if let Some(photo) = self.group_photo(&g.id) {
                self.post(id, Wire::GroupPhoto { group: g.id, photo });
            }
        }
    }

    pub(crate) fn on_group_photo(&self, from: &str, group: &str, photo: &str) -> Res<()> {
        let from_boss = self.store.group(group)?.is_some_and(|g| g.state == "in" && g.owner == from);
        if from_boss && (photo.is_empty() || is_hash(photo)) {
            self.store.set(&format!("gphoto:{group}"), photo)?;
            self.want(from, photo, MAX_PHOTO);
        }
        Ok(())
    }

    /* ---------- Foto di grup ---------- */

    pub fn send_photo(&self, group: &str, path: &Path, re: Option<&str>) -> Result<(), String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let size = fs::metadata(path).map_err(|_| format!("{name} tidak bisa dibaca."))?.len();
        if size > MAX_IMAGE as u64 {
            return Err(format!("{name} terlalu besar. Paling besar 25 MB di grup."));
        }
        let data = fs::read(path).map_err(|_| format!("{name} tidak bisa dibaca."))?;
        if image_kind(&data).is_none() {
            return Err(format!("{name} bukan foto. Di grup baru bisa mengirim foto."));
        }
        let hash = self.media.save(&data).map_err(|e| format!("Foto tidak bisa disimpan: {e}"))?;
        self.reply(group, &format!("{PHOTO_TEXT}{hash}]"), re)
    }

    pub(crate) fn want_photo(&self, from: &str, text: &str) {
        if let Some(hash) = photo_of(text) {
            self.want(from, hash, MAX_IMAGE);
        }
    }

    /// Foto yang terputus di tengah jalan diminta lagi saat pengirimnya kembali.
    pub(crate) fn missing_photos(&self, id: &str) {
        if self.auto_media() {
            for text in self.store.recent_texts(id, 20).unwrap_or_default() {
                self.want_photo(id, &text);
            }
        }
    }

    /// Gambar kartu link yang belum sampai, sama seperti foto di atas.
    pub(crate) fn missing_cards(&self, id: &str) {
        for card in self.store.recent_cards(id, 20).unwrap_or_default() {
            self.want(id, &card.image, crate::site::MAX_IMAGE);
        }
    }

    pub fn media_file(&self, hash: &str) -> Option<PathBuf> {
        self.media.path(hash).filter(|p| p.exists())
    }

    /// Benar jika fotonya sudah ada di PC ini. Jika belum dan `ask`, diminta ke pengirimnya.
    pub fn photo_ready(&self, from: &str, hash: &str, ask: bool) -> bool {
        let ready = self.media_file(hash).is_some();
        if !ready && ask {
            self.want(from, hash, MAX_IMAGE);
        }
        ready
    }

    /// Menyalin foto dari chat ke folder penyimpanan file.
    pub fn save_photo(&self, hash: &str, name: &str) -> Result<PathBuf, String> {
        let from = self.media_file(hash).ok_or("Foto ini belum selesai diunduh.")?;
        let ext = image_kind_of(&from).ok_or("Foto ini tidak bisa dibaca.")?.1;
        let dir = self.folder();
        fs::create_dir_all(&dir).map_err(|e| format!("Folder penyimpanan tidak bisa dipakai: {e}"))?;
        let to = free_path(&dir, &safe_name(&format!("{name}.{ext}")));
        fs::copy(from, &to).map_err(|e| format!("Foto tidak bisa disimpan: {e}"))?;
        Ok(to)
    }

    /* ---------- Gambar yang ditempel ---------- */

    pub fn save_paste(&self, name: &str, data: &[u8]) -> Result<PathBuf, String> {
        let fail = |e: std::io::Error| format!("Gambar tidak bisa ditempel: {e}");
        fs::create_dir_all(&self.pastes).map_err(fail)?;
        let path = free_path(&self.pastes, &safe_name(name));
        fs::write(&path, data).map_err(fail)?;
        Ok(path)
    }

    /// Yang tidak jadi dikirim dihapus saat aplikasi dibuka.
    pub fn clean_pastes(&self) {
        for f in fs::read_dir(&self.pastes).into_iter().flatten().flatten() {
            if self.store.has_path(&f.path().to_string_lossy()).is_ok_and(|used| !used) {
                let _ = fs::remove_file(f.path());
            }
        }
    }

    /// Isi foto atau GIF. Jika belum ada di sini, diminta ke `from` dan tampil belakangan.
    pub fn media(&self, from: &str, hash: &str) -> Result<Vec<u8>, String> {
        let found = self.media.path(hash).and_then(|p| fs::read(p).ok());
        found.ok_or_else(|| {
            self.want(from, hash, MAX_GIF);
            "belum ada".into()
        })
    }

    pub(crate) fn want(&self, from: &str, hash: &str, max: usize) {
        let (Some(path), Some(k)) = (self.media.path(hash), key(hash)) else { return };
        let mut asked = self.media.asked.lock().unwrap();
        asked.retain(|_, a| a.at.elapsed() < PATIENCE);
        if path.exists() || asked.contains_key(&k) {
            return;
        }
        // Kunci dipegang sampai Want terkirim, supaya jawabannya tidak datang terlalu dini.
        if self.post(from, Wire::Want { hash: hash.into() }).is_some() {
            asked.insert(k, Asked { hash: hash.into(), from: from.into(), max, size: None, data: vec![], at: Instant::now() });
        }
    }

    pub(crate) fn on_want(&self, hash: String, link: &Link) {
        let (Some(path), Some(uid)) = (self.media.path(&hash), key(&hash)) else { return };
        let (bulk, sending, job) = (link.bulk.clone(), self.media.sending.clone(), (link.no, uid));
        // Diminta dua kali di koneksi yang sama: yang sedang berjalan sudah cukup.
        if !sending.lock().unwrap().insert(job) {
            return;
        }
        tokio::task::spawn_blocking(move || {
            // Dibaca sepotong-sepotong: satu foto bisa dikirim ke banyak anggota sekaligus.
            let _ = (|| -> Res<()> {
                let mut file = fs::File::open(path)?;
                let size = file.metadata()?.len();
                bulk.blocking_send(Out::Wire(Wire::Media { hash, size }))?;
                let mut offset = 0;
                while offset < size {
                    let mut data = vec![0; CHUNK.min((size - offset) as usize)];
                    file.read_exact(&mut data)?;
                    let n = data.len() as u64;
                    bulk.blocking_send(Out::Chunk { uid, offset, data })?;
                    offset += n;
                }
                Ok(())
            })();
            sending.lock().unwrap().remove(&job);
        });
    }

    pub(crate) fn on_media(&self, from: &str, hash: &str, size: u64) {
        let Some(k) = key(hash) else { return };
        let mut asked = self.media.asked.lock().unwrap();
        // Hanya yang benar-benar diminta, dari orang yang diminta.
        let Some(a) = asked.get_mut(&k).filter(|a| a.hash == hash && a.from == from) else { return };
        let paid = a.max < MAX_IMAGE || self.budget.take(from, size);
        if size == 0 || size > a.max as u64 || !paid {
            // Tetap tercatat sampai kedaluwarsa, supaya tidak langsung diminta lagi.
            a.size = None;
            return;
        }
        (a.size, a.data, a.at) = (Some(size as usize), Vec::new(), Instant::now());
    }

    /// Benar jika potongan ini milik foto atau GIF, bukan file.
    pub(crate) fn on_media_chunk(&self, from: &str, uid: Uuid, offset: u64, data: &[u8]) -> bool {
        let mut asked = self.media.asked.lock().unwrap();
        let Some(a) = asked.get_mut(&uid).filter(|a| a.from == from) else { return false };
        let Some(size) = a.size else { return true };
        if offset != a.data.len() as u64 || a.data.len() + data.len() > size {
            a.size = None;
            return true;
        }
        a.data.extend_from_slice(data);
        a.at = Instant::now();
        if a.data.len() < size {
            return true;
        }
        let a = asked.remove(&uid).unwrap();
        drop(asked);
        let ok = image_kind(&a.data).is_some() && blake3::hash(&a.data).to_hex().as_str() == a.hash;
        if ok && self.media.save(&a.data).is_ok() {
            (self.notify)(Event::Changed);
        }
        true
    }

    /* ---------- Koleksi GIF ---------- */

    pub fn gifs(&self) -> Result<Vec<String>, String> {
        self.store.gifs().map_err(|e| e.to_string())
    }

    pub fn add_gif(&self, path: &Path) -> Result<(), String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if fs::metadata(path).map_err(|_| format!("{name} tidak bisa dibaca."))?.len() > MAX_GIF as u64 {
            return Err(format!("{name} terlalu besar. Paling besar 8 MB."));
        }
        let data = fs::read(path).map_err(|_| format!("{name} tidak bisa dibaca."))?;
        self.add_gif_data(&data).map_err(|_| format!("{name} bukan GIF."))
    }

    fn add_gif_data(&self, data: &[u8]) -> Res<()> {
        if !is_gif(data) {
            return Err("bukan GIF".into());
        }
        Ok(self.store.keep_gif(&self.media.save(data)?)?)
    }

    pub fn keep_gif(&self, hash: &str) -> Result<(), String> {
        if !self.media.path(hash).is_some_and(|p| p.exists()) {
            return Err("GIF ini belum selesai diunduh.".into());
        }
        self.store.keep_gif(hash).map_err(|e| e.to_string())
    }

    /// Isinya tidak dihapus: chat lama masih menampilkannya.
    pub fn drop_gif(&self, hash: &str) -> Result<(), String> {
        self.store.drop_gif(hash).map_err(|e| e.to_string())
    }

    /// GIF awal, sekali saja. Yang dihapus pengguna tidak muncul lagi.
    pub fn starter_gifs(self: &Arc<Self>) {
        if self.once("gifs") {
            for g in STARTER.iter().rev() {
                let _ = self.add_gif_data(g);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};

    fn gif(len: usize) -> Vec<u8> {
        let mut g = b"GIF89a".to_vec();
        g.extend((0..len).map(|i| (i * 7 % 251) as u8));
        g
    }
    fn text(hash: &str) -> String {
        format!("{GIF_TEXT}{hash}]")
    }

    #[tokio::test]
    async fn foto_profil_sampai_dan_bisa_dihapus() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        assert!(a.set_photo(b"<svg>").is_err());
        let photo = |n: u8| [&[0xff, 0xd8, 0xff][..], &vec![n; 100_000]].concat();
        a.set_photo(&photo(1)).unwrap();
        a.dial(addr(&b), None).await.unwrap();
        let shown = || b.snapshot().unwrap().people.first().map(|p| p.photo.clone()).unwrap_or_default();
        until("foto pertama", || !shown().is_empty() && b.media(&a.id, &shown()).is_ok_and(|d| d == photo(1))).await;
        // Diganti selama tersambung.
        a.set_photo(&photo(2)).unwrap();
        until("foto kedua", || b.media(&a.id, &shown()).is_ok_and(|d| d == photo(2))).await;
        a.set_photo(&[]).unwrap();
        until("foto dihapus", || shown().is_empty()).await;
    }

    #[tokio::test]
    async fn gif_sampai_utuh_bersama_pesannya() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        let data = gif(1_000_000);
        a.add_gif_data(&data).unwrap();
        let hash = a.gifs().unwrap()[0].clone();
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        a.send(&b.id, &text(&hash)).unwrap();
        until("GIF sampai", || b.media.path(&hash).unwrap().exists()).await;
        assert_eq!(b.media(&a.id, &hash).unwrap(), data);
        // Belum masuk koleksi penerima sebelum disimpan sendiri.
        assert!(b.gifs().unwrap().is_empty());
        b.keep_gif(&hash).unwrap();
        assert_eq!(b.gifs().unwrap(), [hash.clone()]);
        b.drop_gif(&hash).unwrap();
        assert!(b.gifs().unwrap().is_empty() && b.media(&a.id, &hash).is_ok());
    }

    #[tokio::test]
    async fn kiriman_yang_tidak_diminta_atau_palsu_ditolak() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || b.online(&a.id)).await;
        let good = gif(50);
        let hash = blake3::hash(&good).to_hex().to_string();
        let uid = key(&hash).unwrap();
        let exists = |h: &str| b.media.path(h).unwrap().exists();
        // Tidak diminta.
        b.on_media(&a.id, &hash, good.len() as u64);
        assert!(!b.on_media_chunk(&a.id, uid, 0, &good));
        // Isi tidak cocok dengan hash. (A tidak punya isinya, jadi tidak ikut menjawab.)
        b.want(&a.id, &hash, MAX_GIF);
        b.on_media(&a.id, &hash, good.len() as u64);
        let mut bad = good.clone();
        bad[20] ^= 1;
        assert!(b.on_media_chunk(&a.id, uid, 0, &bad) && !exists(&hash));
        // Terlalu besar.
        b.want(&a.id, &hash, 10);
        b.on_media(&a.id, &hash, good.len() as u64);
        assert!(b.on_media_chunk(&a.id, uid, 0, &good) && !exists(&hash));
        // Cocok dengan hash, tetapi bukan gambar.
        let page = b"<html>".to_vec();
        let h = blake3::hash(&page).to_hex().to_string();
        b.want(&a.id, &h, MAX_GIF);
        b.on_media(&a.id, &h, page.len() as u64);
        assert!(b.on_media_chunk(&a.id, key(&h).unwrap(), 0, &page) && !exists(&h));
        // Nama yang mencoba keluar dari folder.
        for s in ["../../messenger.db", "", &"A".repeat(64), &"z".repeat(64)] {
            assert!(b.media.path(s).is_none() && key(s).is_none() && gif_of(&text(s)).is_none());
        }
    }

    #[tokio::test]
    async fn gif_awal_hanya_sekali() {
        let d = Dir::new();
        let a = node(&d).await;
        a.starter_gifs();
        let all = a.gifs().unwrap();
        assert_eq!(all.len(), STARTER.len());
        a.drop_gif(&all[0]).unwrap();
        a.starter_gifs();
        assert_eq!(a.gifs().unwrap().len(), STARTER.len() - 1);
        assert_eq!(preview(&text(&all[0])), "Mengirim GIF");
        assert_eq!(preview("[GIF] biasa"), "[GIF] biasa");
    }
}
