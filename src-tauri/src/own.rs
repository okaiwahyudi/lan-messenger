//! Chat ke diri sendiri: catatan di PC ini, dan jalan bertukar file dengan HP yang terhubung.
//!
//! Disimpan seperti percakapan lain dengan `peer` = ID PC ini. `mine` berarti ditulis di PC, selain itu dari HP, dan
//! `sender` berisi nama HP-nya. Tidak ada yang dikirim ke PC lain. File dari PC tidak disalin: statusnya `done`
//! (bisa diambil di HP) lalu `taken`.

use crate::{
    bahasa::t,
    files::{free_path, from_outside, readable, safe_name},
    node::{now, Event, Node, Own},
    store::{FileRec, Message, Quote},
};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Isi satu permintaan dari HP saat mengambil file.
pub const PART: u64 = 4 * 1024 * 1024;
/// Kiriman dari HP yang diam selama ini dianggap ditinggalkan.
const IDLE: Duration = Duration::from_secs(10 * 60);
const MAX_UPLOADS: usize = 20;
const FOLDER: &str = "Dari HP";
/// Akhiran file yang belum selesai diterima dari HP.
const TEMP: &str = ".hp.part";

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

struct Upload {
    uid: String,
    name: String,
    path: PathBuf,
    file: File,
    done: u64,
    size: u64,
    at: Instant,
    /// Percakapan tujuan dan pesan yang dibalas. None: chat ke diri sendiri, yang kemajuannya tampil di PC.
    to: Option<(String, Option<String>)>,
}

/// ID HP dan nomor kirimannya.
type Key = (String, String);

/// File yang sedang dikirim HP.
#[derive(Default)]
pub struct Uploads {
    open: Mutex<HashMap<Key, Upload>>,
    /// Yang sudah selesai, supaya potongan terakhir yang diulang tidak dianggap terputus.
    finished: Mutex<VecDeque<Key>>,
}

/// Satu potongan kiriman file dari HP.
pub struct Part<'a> {
    /// Kosong atau ID PC ini berarti chat ke diri sendiri.
    pub chat: &'a str,
    pub re: Option<&'a str>,
    pub no: &'a str,
    pub name: &'a str,
    pub size: u64,
    pub offset: u64,
    pub data: &'a [u8],
}

impl Node {
    pub(crate) fn own_chat(&self) -> Result<Own, String> {
        let (last, order, unread) = self.store.chat_summary(&self.id).map_err(text)?;
        let phones = self.store.get("phones").ok().flatten().and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok());
        let phones = phones.unwrap_or_default().iter().filter_map(|p| p["name"].as_str().map(String::from)).collect();
        Ok(Own { id: self.id.clone(), name: format!("{} {}", self.name(), t("(Anda)")), photo: self.photo(), unread, order, last, phones })
    }

    /// `phone`: nama HP yang menulisnya, atau None jika ditulis di PC ini.
    pub(crate) fn note_text(&self, body: &str, re: Option<Quote>, phone: Option<&str>) -> Result<String, String> {
        let mut m = Message::new(Uuid::new_v4().to_string(), phone.is_none(), body.into(), now(), if phone.is_some() { "new" } else { "read" });
        m.re = re;
        m.sender = phone.unwrap_or_default().into();
        self.store.add_message(&self.id, &m).map_err(text)?;
        match phone {
            Some(p) => self.from_phone(p, crate::media::short(body).into()),
            None => (self.notify)(Event::Changed),
        }
        Ok(m.uid)
    }

    fn from_phone(&self, phone: &str, text: String) {
        (self.notify)(Event::Changed);
        (self.notify)(Event::NewMessage { peer: self.id.clone(), name: phone.into(), text, urgent: false, remind: false, ping: false });
    }

    pub(crate) fn note_file(&self, path: &Path) -> Result<(), String> {
        let (name, size) = readable(path)?;
        let m = Message::new(Uuid::new_v4().to_string(), true, name.clone(), now(), "read");
        let mut f = FileRec::new(&self.id, true, &m.uid, &name, size, &path.to_string_lossy());
        f.state = "done".into();
        self.store.add_file(&m, &f).map_err(text)?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn phone_dir(&self) -> Result<PathBuf, String> {
        let dir = self.folder().join(FOLDER);
        fs::create_dir_all(&dir).map_err(|e| format!("Folder penyimpanan tidak bisa dipakai: {e}"))?;
        Ok(dir)
    }

    /// Sisa kiriman HP yang terputus saat aplikasi ditutup. HP mengulangnya dari awal.
    pub fn clean_uploads(&self) {
        for uid in self.store.open_incoming(&self.id).unwrap_or_default() {
            if let Ok(Some(f)) = self.store.file(&self.id, false, &uid) {
                let _ = self.store.close(&self.id, false, &uid, "failed");
                if f.path.ends_with(TEMP) {
                    let _ = fs::remove_file(f.path);
                }
            }
        }
        // Yang ditujukan ke orang lain belum tercatat di mana pun.
        for f in fs::read_dir(self.folder().join(FOLDER)).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().ends_with(TEMP) {
                let _ = fs::remove_file(f.path());
            }
        }
    }

    /// Menerima satu potongan. Mengembalikan jumlah byte yang sudah ada, supaya potongan yang diulang tidak ganda.
    pub fn upload(&self, phone: (&str, &str), p: Part) -> Result<u64, String> {
        let k = (phone.0.to_string(), p.no.to_string());
        if self.uploads.finished.lock().unwrap().contains(&k) {
            return Ok(p.size);
        }
        let mut all = self.uploads.open.lock().unwrap();
        if !all.contains_key(&k) {
            if p.offset != 0 || p.no.is_empty() || p.no.len() > 64 {
                return Err("Kiriman ini terputus. Kirim ulang filenya.".into());
            }
            if all.len() >= MAX_UPLOADS {
                return Err("Terlalu banyak file sekaligus. Tunggu yang lain selesai.".into());
            }
            all.insert(k.clone(), self.new_upload(phone.1, &p)?);
        }
        let u = all.get_mut(&k).expect("baru saja dimasukkan");
        u.at = Instant::now();
        let end = p.offset.checked_add(p.data.len() as u64).filter(|end| *end <= u.size);
        if p.offset < u.done && end.is_some_and(|end| end <= u.done) {
            return Ok(u.done);
        }
        let cancelled = u.to.is_none() && !self.store.file(&self.id, false, &u.uid).ok().flatten().is_some_and(|f| f.open());
        let error = if cancelled {
            Some("Dibatalkan di PC.".to_string())
        } else if p.offset != u.done || end.is_none() || (p.data.is_empty() && u.done < u.size) {
            Some("Kiriman ini tidak utuh. Kirim ulang filenya.".into())
        } else {
            u.file.write_all(p.data).err().map(|e| format!("File tidak bisa disimpan di PC: {e}"))
        };
        if let Some(e) = error {
            let u = all.remove(&k).expect("ada");
            drop(all);
            self.drop_upload(u, "failed");
            return Err(e);
        }
        u.done += p.data.len() as u64;
        if u.done < u.size {
            let (uid, done, own) = (u.uid.clone(), u.done, u.to.is_none());
            drop(all);
            if own {
                self.progress(&self.id, &uid, false, done);
            }
            return Ok(done);
        }
        let u = all.remove(&k).expect("ada");
        drop(all);
        let (uid, path, own) = (u.uid.clone(), u.path.clone(), u.to.is_none());
        self.finish_upload(u, phone.1).inspect_err(|_| {
            let _ = fs::remove_file(path);
            if own {
                self.close_file(&self.id, false, &uid, "failed");
            }
        })?;
        let mut finished = self.uploads.finished.lock().unwrap();
        finished.push_back(k);
        if finished.len() > 200 {
            finished.pop_front();
        }
        Ok(p.size)
    }

    fn new_upload(&self, phone: &str, p: &Part) -> Result<Upload, String> {
        let name = safe_name(p.name);
        if p.size > i64::MAX as u64 {
            return Err("File terlalu besar.".into());
        }
        let to = (!p.chat.is_empty() && p.chat != self.id).then(|| (p.chat.to_string(), p.re.map(String::from)));
        if let Some((chat, _)) = &to {
            // Diperiksa sekarang, bukan setelah file besar selesai dikirim.
            self.can_send(chat)?;
        }
        let uid = Uuid::new_v4().to_string();
        let path = self.phone_dir()?.join(format!("{}{TEMP}", &uid[..13]));
        let file = OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e| format!("File tidak bisa disimpan di PC: {e}"))?;
        let new = Upload { uid: uid.clone(), name: name.clone(), path: path.clone(), file, done: 0, size: p.size, at: Instant::now(), to };
        if new.to.is_some() {
            return Ok(new);
        }
        // Langsung terlihat di PC, lengkap dengan kemajuannya. Baru dihitung belum dibaca setelah selesai.
        let mut m = Message::new(uid.clone(), false, name.clone(), now(), "done");
        m.sender = phone.into();
        let mut f = FileRec::new(&self.id, false, &uid, &name, p.size, &path.to_string_lossy());
        f.state = "active".into();
        self.store.add_file(&m, &f).map_err(text)?;
        (self.notify)(Event::Changed);
        Ok(new)
    }

    fn finish_upload(&self, u: Upload, phone: &str) -> Result<(), String> {
        u.file.sync_all().map_err(|e| format!("File tidak bisa disimpan di PC: {e}"))?;
        drop(u.file);
        let path = free_path(u.path.parent().ok_or("folder tidak dikenal")?, &u.name);
        fs::rename(&u.path, &path).map_err(|e| format!("File tidak bisa disimpan di PC: {e}"))?;
        from_outside(&path);
        if let Some((chat, re)) = u.to {
            return self.send_path(&chat, &path, re.as_deref()).inspect_err(|_| {
                let _ = fs::remove_file(&path);
            });
        }
        self.store.set_path(&self.id, false, &u.uid, &path.to_string_lossy()).map_err(text)?;
        self.store.close(&self.id, false, &u.uid, "done").map_err(text)?;
        self.store.mark_new(&self.id, &u.uid).map_err(text)?;
        self.from_phone(phone, crate::files::label(&u.name));
        Ok(())
    }

    fn drop_upload(&self, u: Upload, state: &str) {
        drop(u.file);
        let _ = fs::remove_file(&u.path);
        if u.to.is_none() {
            self.close_file(&self.id, false, &u.uid, state);
        }
    }

    pub(crate) fn uploading(&self) -> bool {
        !self.uploads.open.lock().unwrap().is_empty()
    }

    /// Kiriman yang ditinggalkan HP tidak dibiarkan "Menerima" selamanya.
    pub(crate) fn tidy_uploads(&self) {
        self.take_uploads("failed", |_, u| u.at.elapsed() > IDLE);
    }

    fn take_uploads(&self, state: &str, which: impl Fn(&Key, &Upload) -> bool) {
        let mut all = self.uploads.open.lock().unwrap();
        let keys: Vec<Key> = all.iter().filter(|(k, u)| which(k, u)).map(|(k, _)| k.clone()).collect();
        let list: Vec<Upload> = keys.iter().filter_map(|k| all.remove(k)).collect();
        drop(all);
        list.into_iter().for_each(|u| self.drop_upload(u, state));
    }

    /// Kiriman yang dibatalkan dari HP, atau semua kiriman HP yang diputuskan.
    pub fn stop_uploads(&self, phone: &str, no: Option<&str>) {
        self.take_uploads(if no.is_some() { "cancelled" } else { "failed" }, |k, _| k.0 == phone && no.is_none_or(|n| n == k.1));
    }

    /// Satu potongan file dari chat mana pun untuk disimpan di HP, dan ukuran seluruhnya.
    pub fn file_part(&self, chat: &str, uid: &str, me: bool, offset: u64) -> Result<(u64, Vec<u8>), String> {
        let f = self.store.file(chat, me, uid).map_err(text)?.filter(|f| me || f.state == "done").ok_or("File ini belum bisa diambil.")?;
        let mut file = File::open(&f.path).map_err(|_| "File ini sudah dipindahkan atau dihapus di PC.")?;
        if file.metadata().map_err(text)?.len() != f.size {
            return Err("File ini sudah berubah di PC. Kirim ulang dari PC.".into());
        }
        let mut data = vec![];
        file.seek(SeekFrom::Start(offset.min(f.size))).map_err(text)?;
        file.take(PART).read_to_end(&mut data).map_err(text)?;
        Ok((f.size, data))
    }

    pub fn file_taken(&self, uid: &str) -> Result<(), String> {
        if self.store.taken(&self.id, uid).map_err(text)? {
            (self.notify)(Event::Changed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};

    const HP: (&str, &str) = ("hp1", "iPhone Uji");

    fn part<'a>(no: &'a str, name: &'a str, size: u64, offset: u64, data: &'a [u8]) -> Part<'a> {
        Part { chat: "", re: None, no, name, size, offset, data }
    }
    fn parts_left(dir: &Path) -> usize {
        fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(TEMP)).count()
    }

    #[tokio::test]
    async fn catatan_tinggal_di_pc_ini() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id)).await;
        a.say(&a.id, " beli kertas ", None, false).unwrap();
        a.note_text("dari HP", None, Some("iPhone Uji")).unwrap();
        let s = a.snapshot().unwrap();
        assert_eq!((s.own.unread, s.own.last.unwrap().text.as_str(), s.people.len()), (1, "dari HP", 1));
        let list = a.messages(&a.id).unwrap();
        assert_eq!((list[0].text.as_str(), list[0].me, list[1].me, list[1].sender.as_str()), ("beli kertas", true, false, "iPhone Uji"));
        // Balas, edit, reaksi, hapus, dan dibaca tidak mengantre apa pun.
        assert_eq!(a.quote(&a.id, &list[1].uid).unwrap().from, a.id);
        a.edit_message(&a.id, &list[0].uid, "beli tinta").unwrap();
        a.react(&a.id, &list[1].uid, "👍").unwrap();
        a.mark_read(&a.id).unwrap();
        assert!(a.store.changes(&a.id).unwrap().is_empty());
        a.delete_message(&a.id, &list[0].uid, true).unwrap();
        assert_eq!(a.messages(&a.id).unwrap().len(), 1);
        assert_eq!(a.snapshot().unwrap().own.unread, 0);
        a.delete_chat(&a.id).unwrap();
        assert!(a.messages(&a.id).unwrap().is_empty() && b.messages(&a.id).unwrap().is_empty());
    }

    #[tokio::test]
    async fn file_dari_hp_utuh() {
        let d = Dir::new();
        let n = node(&d).await;
        let dir = n.phone_dir().unwrap();
        let data: Vec<u8> = (0..100_000u32).flat_map(u32::to_le_bytes).collect();
        let size = data.len() as u64;
        assert_eq!(n.upload(HP, part("1", "..\\..\\a:b.pdf", size, 0, &data[..150_000])).unwrap(), 150_000);
        assert_eq!(n.files().unwrap()[0].state, "active");
        assert!(n.received_path(&n.id, &n.files().unwrap()[0].uid).is_err());
        // Jawabannya hilang di jalan: potongan yang sama tidak ditulis dua kali.
        assert_eq!(n.upload(HP, part("1", "x", size, 0, &data[..150_000])).unwrap(), 150_000);
        assert_eq!(n.upload(HP, part("1", "x", size, 150_000, &data[150_000..])).unwrap(), size);
        // Juga potongan terakhir.
        assert_eq!(n.upload(HP, part("1", "x", size, 150_000, &data[150_000..])).unwrap(), size);
        assert_eq!((n.files().unwrap().len(), n.snapshot().unwrap().own.unread), (1, 1));
        let f = n.files().unwrap().remove(0);
        assert_eq!((f.name.as_str(), f.state.as_str()), ("a_b.pdf", "done"));
        assert_eq!(fs::read(n.received_path(&n.id, &f.uid).unwrap()).unwrap(), data);
        assert!(f.path.contains(FOLDER));
        // Nama yang sama tidak menimpa, dan file kosong tetap jadi.
        n.upload(HP, part("2", "a_b.pdf", 0, 0, b"")).unwrap();
        assert!(dir.join("a_b (1).pdf").exists());
        assert_eq!(parts_left(&dir), 0);
    }

    #[tokio::test]
    async fn kiriman_hp_yang_gagal_tidak_menyisakan_apa_pun() {
        let d = Dir::new();
        let n = node(&d).await;
        let dir = n.phone_dir().unwrap();
        let state = |i: usize| n.files().unwrap()[i].state.clone();
        assert!(n.upload(HP, part("1", "a", 10, 5, b"12345")).is_err(), "tidak dari awal");
        n.upload(HP, part("2", "a", 10, 0, b"12345")).unwrap();
        assert!(n.upload(HP, part("2", "a", 10, 7, b"123")).is_err(), "berlubang");
        assert_eq!(state(0), "failed");
        n.upload(HP, part("3", "b", 10, 0, b"12345")).unwrap();
        let uid = n.messages(&n.id).unwrap().last().unwrap().uid.clone();
        n.cancel_file(&n.id, &uid, false).unwrap();
        assert_eq!(n.upload(HP, part("3", "b", 10, 5, b"12345")).unwrap_err(), "Dibatalkan di PC.");
        n.upload(HP, part("4", "c", 10, 0, b"12345")).unwrap();
        n.stop_uploads(HP.0, Some("lain"));
        assert!(n.files().unwrap().iter().any(|f| f.name == "c" && f.open()));
        n.stop_uploads(HP.0, Some("4"));
        assert!(n.files().unwrap().iter().any(|f| f.name == "c" && f.state == "cancelled"));
        n.upload(HP, part("5", "d", 10, 0, b"12345")).unwrap();
        n.clean_uploads();
        assert!(n.files().unwrap().iter().all(|f| !f.open()));
        n.stop_uploads(HP.0, None);
        assert_eq!(parts_left(&dir), 0);
    }

    #[tokio::test]
    async fn file_dari_pc_diambil_hp() {
        let d = Dir::new();
        let n = node(&d).await;
        let data = vec![7u8; PART as usize + 9];
        let path = d.0.join("besar.zip");
        fs::write(&path, &data).unwrap();
        n.send_path(&n.id, &path, None).unwrap();
        let uid = n.messages(&n.id).unwrap()[0].uid.clone();
        let (size, a) = n.file_part(&n.id, &uid, true, 0).unwrap();
        let (_, b) = n.file_part(&n.id, &uid, true, a.len() as u64).unwrap();
        assert_eq!((size, a.len() as u64, [a, b].concat()), (data.len() as u64, PART, data));
        assert_eq!(n.file_path(&n.id, &uid, true).unwrap(), path);
        n.file_taken(&uid).unwrap();
        assert_eq!(n.files().unwrap()[0].state, "taken");
        fs::write(&path, b"lain").unwrap();
        assert!(n.file_part(&n.id, &uid, true, 0).is_err(), "berubah");
        fs::remove_file(&path).unwrap();
        assert!(n.file_part(&n.id, &uid, true, 0).is_err() && n.file_path(&n.id, &uid, true).is_err(), "hilang");
        assert!(n.file_part(&n.id, "asal", true, 0).is_err());
    }
}
