//! Foto profil dan GIF. Keduanya disimpan menurut hash isinya, dan hanya hash itu yang disebut
//! di chat atau perkenalan. PC yang belum punya isinya meminta dengan `Want`; jawabannya `Media`
//! (ukuran), lalu potongan lewat jalur lambat yang sama dengan file.

use crate::{
    link::{Out, Res, Wire},
    node::{Event, Link, Node},
};
use std::{
    collections::HashMap,
    fs,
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
}

impl Media {
    pub fn new(dir: PathBuf) -> Self {
        Media { dir, asked: Default::default() }
    }

    /// Hash dari PC lain menjadi nama file, jadi bentuknya harus diperiksa dulu.
    fn path(&self, hash: &str) -> Option<PathBuf> {
        is_hash(hash).then(|| self.dir.join(hash))
    }

    fn save(&self, data: &[u8]) -> std::io::Result<String> {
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

/// Kunci potongan: 16 byte pertama dari hash.
fn key(hash: &str) -> Option<Uuid> {
    is_hash(hash).then(|| Uuid::parse_str(&hash[..32]).ok()).flatten()
}

/// Hash GIF jika pesan ini adalah GIF.
pub fn gif_of(text: &str) -> Option<&str> {
    text.strip_prefix(GIF_TEXT)?.strip_suffix(']').filter(|h| is_hash(h))
}

/// Teks untuk notifikasi.
pub fn preview(text: &str) -> &str {
    if gif_of(text).is_some() { "Mengirim GIF" } else { text }
}

impl Node {
    pub fn photo(&self) -> String {
        self.store.get("photo").ok().flatten().unwrap_or_default()
    }

    /// Kosong berarti menghapus foto.
    pub fn set_photo(&self, data: &[u8]) -> Result<(), String> {
        let hash = if data.is_empty() {
            String::new()
        } else if data.len() > MAX_PHOTO || !is_jpeg(data) {
            return Err("Foto tidak bisa dipakai.".into());
        } else {
            self.media.save(data).map_err(|e| format!("Foto tidak bisa disimpan: {e}"))?
        };
        self.store.set("photo", &hash).map_err(|e| e.to_string())?;
        self.hello_all();
        Ok(())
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
        let bulk = link.bulk.clone();
        tokio::task::spawn_blocking(move || {
            let Ok(data) = fs::read(path) else { return };
            let mut sent = bulk.blocking_send(Out::Wire(Wire::Media { hash, size: data.len() as u64 })).is_ok();
            for (i, part) in data.chunks(CHUNK).enumerate() {
                sent = sent && bulk.blocking_send(Out::Chunk { uid, offset: (i * CHUNK) as u64, data: part.to_vec() }).is_ok();
            }
        });
    }

    pub(crate) fn on_media(&self, from: &str, hash: &str, size: u64) {
        let Some(k) = key(hash) else { return };
        let mut asked = self.media.asked.lock().unwrap();
        // Hanya yang benar-benar diminta, dari orang yang diminta.
        let Some(a) = asked.get_mut(&k).filter(|a| a.hash == hash && a.from == from) else { return };
        if size == 0 || size > a.max as u64 {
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
        let ok = (is_gif(&a.data) || is_jpeg(&a.data)) && blake3::hash(&a.data).to_hex().as_str() == a.hash;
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
