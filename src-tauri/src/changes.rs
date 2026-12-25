//! Perubahan pada pesan yang sudah ada: diedit, dihapus untuk semua orang, atau diberi reaksi.
//! Juga menghapus di PC ini saja, meneruskan, dan pengumuman.
//!
//! Setiap perubahan mengantre per penerima dan diulang saat tersambung, sampai dijawab ChangeGot.
//! Versi lama tidak mengenalnya dan tidak menjawab, jadi perubahannya menyusul setelah mereka memperbarui.
//! Yang boleh mengedit dan menghapus hanya penulisnya: penerima mencocokkan `from` dengan pengirim pesan.

use crate::{
    bahasa::{say, t, word},
    groups::is_group,
    link::{Res, Wire},
    live::PING,
    media::{gif_of, photo_of, short},
    node::{now, Event, Link, Node, MAX_TEXT},
    site::{first_link, fits},
    store::{Announce, Change, Db, Found, Message},
};
use std::{path::PathBuf, sync::Arc};
use uuid::Uuid;

pub const GONE: &str = "Pesan dihapus";
/// Baris pertama pengumuman. Versi lama menampilkannya sebagai teks biasa.
const ANNOUNCE: &str = "📢 Pengumuman\n";

/// Judul pengumuman dalam bahasa pengguna. Yang disimpan dan dikirim tetap Indonesia.
pub fn headline(text: &str) -> String {
    text.strip_prefix(ANNOUNCE).map_or_else(|| text.into(), |rest| format!("📢 {}\n{rest}", t("Pengumuman")))
}

fn text<E: ToString>(e: E) -> String {
    e.to_string()
}

fn is_reaction(s: &str) -> bool {
    s.is_empty() || (s.len() <= 40 && s.chars().all(|c| !c.is_ascii() && !c.is_control() && !c.is_alphanumeric()))
}

/// Foto, GIF, dan PING adalah teks khusus yang tidak bisa diedit.
fn plain(m: &Message) -> bool {
    m.file.is_none() && gif_of(&m.text).is_none() && photo_of(&m.text).is_none() && m.text != PING
}

impl Node {
    /// Mengantre satu perubahan untuk semua orang di percakapan itu, lalu mengirimnya ke yang online.
    pub(crate) fn change(&self, chat: &str, uid: &str, kind: &str, body: &str) -> Result<(), String> {
        if chat == self.id {
            // Chat ke diri sendiri: tidak ada orang lain yang perlu diberi tahu.
            (self.notify)(Event::Changed);
            return Ok(());
        }
        let (group, to) = if is_group(chat) {
            let g = self.store.group(chat).map_err(text)?.filter(|g| g.state == "in").ok_or("Anda bukan anggota grup ini lagi.")?;
            (chat.to_string(), g.others(&self.id))
        } else {
            (String::new(), vec![chat.to_string()])
        };
        let c = Change { id: Uuid::new_v4().to_string(), group, uid: uid.into(), kind: kind.into(), text: body.into() };
        self.store.queue_change(&to, &c).map_err(text)?;
        for id in to {
            self.post(&id, c.clone().wire());
        }
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub(crate) fn flush_changes(&self, id: &str) {
        for c in self.store.changes(id).unwrap_or_default() {
            self.post(id, c.wire());
        }
    }

    /// Di chat diri sendiri, yang ditulis dari HP juga milik sendiri.
    fn own(&self, chat: &str, uid: &str) -> Result<Message, String> {
        self.store.message(chat, uid).map_err(text)?.filter(|m| m.me || chat == self.id).ok_or("Hanya pesan Anda sendiri yang bisa diubah.".into())
    }

    pub fn edit_message(self: &Arc<Self>, chat: &str, uid: &str, body: &str) -> Result<(), String> {
        let body = body.trim();
        if body.is_empty() || body.chars().count() > MAX_TEXT {
            return Err(format!("Pesan harus 1 sampai {MAX_TEXT} karakter."));
        }
        let m = self.own(chat, uid)?;
        if !plain(&m) {
            return Err("Hanya pesan teks yang bisa diedit.".into());
        }
        if m.text == body {
            return Ok(());
        }
        self.can_change(chat)?;
        self.store.edit(chat, uid, m.me, &m.sender, body).map_err(text)?;
        self.fit_card(chat, uid, &m, body).map_err(text)?;
        self.change(chat, uid, "edit", body)?;
        // Link yang sama tidak diambil lagi: mungkin memang dikirim tanpa kartu.
        if first_link(&m.text) != first_link(body) {
            self.add_card(vec![(chat.into(), uid.into())], body);
        }
        Ok(())
    }

    /// Kartu dari link yang sudah tidak ada di pesannya ikut hilang.
    fn fit_card(&self, chat: &str, uid: &str, m: &Message, body: &str) -> Db<()> {
        if m.card.as_ref().is_some_and(|c| !fits(body, c)) { self.store.set_card(chat, uid, m.me, &m.sender, None) } else { Ok(()) }
    }

    /// Diperiksa sebelum mengubah apa pun di PC ini.
    fn can_change(&self, chat: &str) -> Result<(), String> {
        let ok = !is_group(chat) || self.store.group(chat).map_err(text)?.is_some_and(|g| g.state == "in");
        if ok { Ok(()) } else { Err("Anda bukan anggota grup ini lagi.".into()) }
    }

    /// Kontak yang dikenal, atau grup yang masih diikuti.
    pub(crate) fn can_send(&self, chat: &str) -> Result<(), String> {
        if is_group(chat) || self.store.has_contact(chat).map_err(text)? { self.can_change(chat) } else { Err("Kontak tidak ditemukan.".into()) }
    }

    /// Emoji kosong mencabut reaksi.
    pub fn react(&self, chat: &str, uid: &str, emoji: &str) -> Result<(), String> {
        if !is_reaction(emoji) {
            return Err("Reaksi harus berupa emoji.".into());
        }
        self.store.message(chat, uid).map_err(text)?.ok_or("Pesan itu sudah tidak ada.")?;
        self.can_change(chat)?;
        self.store.react(chat, uid, &self.id, emoji).map_err(text)?;
        self.change(chat, uid, "react", emoji)
    }

    /// `all`: hapus untuk semua orang. Selain itu hanya hilang di PC ini.
    pub fn delete_message(&self, chat: &str, uid: &str, all: bool) -> Result<(), String> {
        if all && chat != self.id {
            self.own(chat, uid)?;
            self.can_change(chat)?;
            self.stop_file(chat, uid, true);
            self.store.retract(chat, uid, true, "").map_err(text)?;
            return self.change(chat, uid, "del", "");
        }
        self.stop_file(chat, uid, false);
        self.store.hide(chat, Some(uid)).map_err(text)?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    /// Mengosongkan percakapan di PC ini. Kontak, grup, dan file yang sudah tersimpan tidak disentuh.
    /// Pesan yang belum sampai tetap dikirim.
    pub fn delete_chat(&self, chat: &str) -> Result<(), String> {
        for uid in self.store.open_incoming(chat).map_err(text)? {
            self.stop_file(chat, &uid, false);
        }
        self.store.hide(chat, None).map_err(text)?;
        // Grup yang sudah bukan milik kita tidak perlu tetap ada di daftar.
        if self.store.group(chat).map_err(text)?.is_some_and(|g| g.state == "out") {
            self.leave_group(chat)?;
        }
        (self.notify)(Event::Changed);
        Ok(())
    }

    /// Menghentikan kiriman milik pesan yang akan dihapus dan memberi tahu lawan.
    fn stop_file(&self, chat: &str, uid: &str, mine: bool) {
        if self.store.file(chat, mine, uid).ok().flatten().is_some_and(|f| f.open()) {
            let _ = self.cancel_file(chat, uid, mine);
        }
        if mine {
            self.transfers.stop_all(uid);
        }
    }

    pub(crate) fn on_change(&self, from: &str, c: Change, link: &Link) -> Res<()> {
        if c.id.len() > 64 || c.uid.len() > 64 || c.text.chars().count() > MAX_TEXT {
            return Err("perubahan pesan tidak sah".into());
        }
        let (chat, sender) = if c.group.is_empty() { (from, "") } else { (c.group.as_str(), from) };
        let mut group = None;
        if !c.group.is_empty() {
            // Grup yang belum dikenal tidak dijawab: daftarnya sedang menyusul, lalu ini dikirim lagi.
            let Some(g) = self.store.group(chat)? else { return Ok(()) };
            if g.state != "in" || !g.has(from) {
                link.reply(Wire::ChangeGot { id: c.id });
                return Ok(());
            }
            group = Some(g);
        }
        match c.kind.as_str() {
            "edit" if !c.text.trim().is_empty() => {
                if let Some(m) = self.store.message_from(chat, &c.uid, sender)?.filter(plain) {
                    self.store.edit(chat, &c.uid, false, sender, &c.text)?;
                    self.fit_card(chat, &c.uid, &m, &c.text)?;
                }
            }
            "card" => {
                if let Some(m) = self.store.message_from(chat, &c.uid, sender)?.filter(plain) {
                    self.on_card(from, chat, &c.uid, sender, &m.text, &c.text)?;
                }
            }
            "del" => {
                if self.store.message_from(chat, &c.uid, sender)?.is_some() {
                    self.forget_file(chat, &c.uid);
                    self.store.retract(chat, &c.uid, false, sender)?;
                    (self.notify)(Event::Removed { peer: chat.into() });
                }
            }
            "react" if is_reaction(&c.text) => {
                self.store.react(chat, &c.uid, from, &c.text)?;
                let mine = self.store.message(chat, &c.uid)?.filter(|m| m.me);
                if let (Some(m), false, false) = (mine, c.text.is_empty(), self.muted(chat)) {
                    let who = self.store.contact_name(from)?.unwrap_or_else(|| "Seseorang".into());
                    let what = if m.file.is_some() { crate::files::label(&m.text) } else { short(&m.text).into() };
                    let what = if what == m.text { crate::changes::headline(&what) } else { word(&what) };
                    let body = say("{} untuk: {}", &[&c.text, &what.chars().take(80).collect::<String>()]);
                    let (name, body) = match group {
                        Some(g) => (g.name, format!("{who}: {body}")),
                        None => (who, body),
                    };
                    (self.notify)(Event::NewMessage { peer: chat.into(), name, text: body, urgent: false, remind: false, ping: false });
                }
            }
            _ => {}
        }
        link.reply(Wire::ChangeGot { id: c.id });
        Ok(())
    }

    /* ---------- Teruskan ---------- */

    /// `phone`: nama HP yang meneruskannya, atau None jika dari PC ini.
    pub fn forward(self: &Arc<Self>, chat: &str, uid: &str, to: &[String], phone: Option<&str>) -> Result<(), String> {
        let m = self.store.message(chat, uid).map_err(text)?.ok_or("Pesan itu sudah tidak ada.")?;
        let mut path = None;
        if m.file.is_some() {
            let f = self.store.file(chat, m.me, uid).map_err(text)?.ok_or("File tidak ditemukan.")?;
            if !m.me && f.state != "done" {
                return Err("File ini belum selesai diterima.".into());
            }
            path = Some(PathBuf::from(f.path));
        } else if let Some(hash) = gif_of(&m.text).or(photo_of(&m.text)) {
            self.media_file(hash).ok_or("Gambar ini belum selesai diunduh.")?;
        }
        let card = m.card.clone().map(|mut c| {
            if self.media_file(&c.image).is_none() {
                c.image.clear();
            }
            c
        });
        let errors: Vec<String> = to.iter().filter_map(|id| match &path {
            Some(p) => self.send_path(id, p, None).err(),
            None => match self.say_from(id, &m.text, None, false, phone) {
                // Kartunya ikut diteruskan. Situsnya tidak dibuka lagi.
                Ok(new) => card.as_ref().and_then(|c| self.put_card(id, &new, c).err()),
                Err(e) => Some(e),
            },
        }).collect();
        if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
    }

    /* ---------- Cari dan pengumuman ---------- */

    pub fn search_messages(&self, q: &str) -> Result<Vec<Found>, String> {
        let q = q.trim();
        if q.chars().count() < 2 { Ok(vec![]) } else { self.store.search(q).map_err(text) }
    }

    /// Dikirim sebagai pesan biasa ke chat setiap orang, jadi tetap sampai ke yang sedang offline.
    pub fn broadcast(self: &Arc<Self>, to: &[String], body: &str, urgent: bool) -> Result<(), String> {
        let body = body.trim();
        let full = format!("{ANNOUNCE}{body}");
        if body.is_empty() || full.chars().count() > MAX_TEXT {
            return Err(format!("Pengumuman harus 1 sampai {} karakter.", MAX_TEXT - ANNOUNCE.chars().count()));
        }
        if to.is_empty() {
            return Err("Pilih minimal satu orang.".into());
        }
        let (id, ts) = (Uuid::new_v4().to_string(), now());
        let mut sent = vec![];
        for peer in to {
            if !self.store.has_contact(peer).map_err(text)? {
                continue;
            }
            let mut m = Message::new(Uuid::new_v4().to_string(), true, full.clone(), ts, "wait");
            m.urgent = urgent;
            self.store.add_message(peer, &m).map_err(text)?;
            self.store.add_announce(&id, peer, &m.uid, body, ts).map_err(text)?;
            sent.push((peer.clone(), m.uid.clone()));
            self.post(peer, Wire::Msg { uid: m.uid, text: m.text, ts, re: None, urgent });
        }
        self.add_card(sent, body);
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn announces(&self) -> Result<Vec<Announce>, String> {
        self.store.announces().map_err(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::tests::{dirs, known, meet, texts, three};
    use crate::node::tests::{node, until, Dir};
    use std::time::Duration;
    use tokio::time::sleep;

    fn last(n: &Node, chat: &str) -> Message {
        n.messages(chat).unwrap().pop().unwrap()
    }

    #[tokio::test]
    async fn edit_hapus_dan_reaksi_di_grup() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.send(&g, "rapat jam 8").unwrap();
        until("sampai", || texts(&b, &g).len() == 1 && texts(&c, &g).len() == 1).await;
        let uid = last(&a, &g).uid;
        b.reply(&g, "siap", Some(&uid)).unwrap();
        until("balasan", || texts(&c, &g).len() == 2 && texts(&a, &g).len() == 2).await;

        a.edit_message(&g, &uid, "rapat jam 9").unwrap();
        until("diedit", || [&b, &c].iter().all(|n| texts(n, &g)[0] == "rapat jam 9")).await;
        assert!(b.messages(&g).unwrap().iter().any(|m| m.uid == uid && m.edited));
        // Bukan penulisnya: ditolak di sini, dan diabaikan oleh yang lain.
        assert!(b.edit_message(&g, &uid, "palsu").is_err() && b.delete_message(&g, &uid, true).is_err());
        b.change(&g, &uid, "edit", "palsu").unwrap();
        b.change(&g, &uid, "del", "").unwrap();

        b.react(&g, &uid, "👍").unwrap();
        c.react(&g, &uid, "❤️").unwrap();
        c.react(&g, &uid, "😂").unwrap();
        let find = |n: &Node| n.messages(&g).unwrap().into_iter().find(|m| m.uid == uid).unwrap();
        let mut want = vec![(b.id.clone(), "👍".to_string()), (c.id.clone(), "😂".to_string())];
        want.sort();
        for n in [&a, &b, &c] {
            until("reaksi", || { let mut r = find(n).reacts; r.sort(); r == want }).await;
        }
        assert_eq!((find(&a).text, find(&c).text), ("rapat jam 9".into(), "rapat jam 9".into()));
        assert!(b.react(&g, &uid, "<b>").is_err() && b.react(&g, &uid, "ok").is_err());
        b.react(&g, &uid, "").unwrap();
        until("reaksi dicabut", || find(&c).reacts.len() == 1).await;

        a.delete_message(&g, &uid, true).unwrap();
        for n in [&a, &b, &c] {
            until("terhapus", || { let m = find(n); m.gone && m.text.is_empty() && m.reacts.is_empty() }).await;
            // Kutipannya ikut dikosongkan.
            until("kutipan", || last(n, &g).re.unwrap().text == GONE).await;
        }
        assert!(b.store.search("rapat").unwrap().is_empty());
        until("antrean kosong", || [&a, &b, &c].iter().all(|x| [&a, &b, &c].iter().all(|y| x.store.changes(&y.id).unwrap().is_empty()))).await;
    }

    #[tokio::test]
    async fn perubahan_menyusul_yang_offline() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        known(&a, &b, "Budi");
        for t in ["satu", "dua", "tiga"] {
            a.send(&b.id, t).unwrap();
        }
        let uids: Vec<String> = a.messages(&b.id).unwrap().into_iter().map(|m| m.uid).collect();
        a.edit_message(&b.id, &uids[0], "satu!").unwrap();
        a.edit_message(&b.id, &uids[0], "satu!!").unwrap();
        a.delete_message(&b.id, &uids[1], true).unwrap();
        // Hanya disembunyikan di sini: tetap dikirim.
        a.delete_message(&b.id, &uids[2], false).unwrap();
        assert_eq!(a.store.changes(&b.id).unwrap().len(), 2);
        meet(&a, &b).await;
        until("menyusul", || texts(&b, &a.id) == ["satu!!", "tiga"] && a.store.changes(&b.id).unwrap().is_empty()).await;
        assert_eq!(a.messages(&b.id).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn chat_yang_dihapus_tidak_muncul_lagi() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        meet(&a, &b).await;
        let file = da.0.join("a.pdf");
        std::fs::write(&file, "isi").unwrap();
        a.send(&b.id, "rahasia").unwrap();
        a.send_file(&b.id, &file).unwrap();
        until("sampai", || b.messages(&a.id).unwrap().len() == 2).await;
        let uid = b.messages(&a.id).unwrap()[0].uid.clone();
        b.delete_chat(&a.id).unwrap();
        assert!(b.messages(&a.id).unwrap().is_empty() && b.files().unwrap().is_empty());
        let p = b.snapshot().unwrap().people.remove(0);
        assert!(p.last.is_none() && p.unread == 0);
        until("ditolak", || a.files().unwrap()[0].state == "declined").await;
        assert!(b.store.search("rahasia").unwrap().is_empty());
        // Kiriman ulang dari pengirim bukan pesan baru.
        a.post(&b.id, Wire::Msg { uid, text: "rahasia".into(), ts: 0, re: None, urgent: false });
        a.send(&b.id, "baru").unwrap();
        until("pesan baru", || texts(&b, &a.id) == ["baru"]).await;
    }

    #[tokio::test]
    async fn file_di_grup_diambil_tiap_anggota() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        let (doc, clip) = (d[0].0.join("denah.pdf"), d[0].0.join("klip.mp4"));
        std::fs::write(&doc, vec![7u8; 400_000]).unwrap();
        std::fs::write(&clip, vec![9u8; 900_000]).unwrap();
        a.send_path(&g, &doc, None).unwrap();
        until("tawaran", || [&b, &c].iter().all(|n| texts(n, &g) == ["denah.pdf"])).await;
        let uid = last(&a, &g).uid;
        assert_eq!((last(&a, &g).file.unwrap().state, last(&b, &g).file.unwrap().state), ("shared".into(), "offer".into()));
        // Dokumen menunggu disetujui, dan tiap anggota memutuskan sendiri.
        b.accept_file(&g, &uid).unwrap();
        until("B selesai", || last(&b, &g).file.unwrap().state == "done").await;
        assert_eq!(std::fs::read(b.received_path(&g, &uid).unwrap()).unwrap(), vec![7u8; 400_000]);
        assert_eq!(last(&c, &g).file.unwrap().state, "offer");
        // Bukan anggota tidak bisa mengambilnya.
        a.remove_member(&g, &c.id).unwrap();
        c.accept_file(&g, &uid).unwrap();
        sleep(Duration::from_millis(300)).await;
        assert_ne!(c.store.file(&g, false, &uid).unwrap().unwrap().state, "done");
        // Chat grup yang sudah ditinggalkan hilang dari daftar, yang masih diikuti tetap ada.
        until("dikeluarkan", || c.store.group(&g).unwrap().unwrap().state == "out").await;
        c.delete_chat(&g).unwrap();
        assert!(c.snapshot().unwrap().groups.is_empty());

        // Video kecil langsung diterima.
        a.send_path(&g, &clip, None).unwrap();
        until("video otomatis", || last(&b, &g).file.is_some_and(|f| f.state == "done")).await;
        // Diteruskan ke chat pribadi oleh penerimanya.
        let clip_uid = last(&b, &g).uid;
        b.forward(&g, &clip_uid, &[a.id.clone()], None).unwrap();
        until("diteruskan", || last_name(&a, &b.id) == "klip.mp4").await;
        // Dihapus untuk semua: pesannya hilang, file yang sudah tersimpan tetap ada.
        let saved = b.received_path(&g, &clip_uid).unwrap();
        a.delete_message(&g, &clip_uid, true).unwrap();
        until("terhapus", || last(&b, &g).gone).await;
        assert!(saved.exists() && clip.exists());
    }
    fn last_name(n: &Node, chat: &str) -> String {
        n.messages(chat).unwrap().pop().map_or(String::new(), |m| m.text)
    }

    #[tokio::test]
    async fn file_grup_dilanjutkan_setelah_putus() {
        let d = dirs();
        let (a, b) = (node(&d[0]).await, node(&d[1]).await);
        known(&a, &b, "Budi");
        let g = a.create_group("Tim", &[b.id.clone()]).unwrap();
        let doc = d[0].0.join("x.zip");
        std::fs::write(&doc, vec![1u8; 300_000]).unwrap();
        // Dikirim saat B offline.
        a.send_path(&g, &doc, None).unwrap();
        meet(&a, &b).await;
        until("tawaran menyusul", || b.messages(&g).unwrap().last().is_some_and(|m| m.file.is_some())).await;
        let uid = last(&b, &g).uid;
        // Seperti terputus di tengah: potongannya ada, statusnya terhenti.
        let part = d[1].0.join("x.zip.part");
        std::fs::write(&part, vec![1u8; 100_000]).unwrap();
        b.store.set_path(&g, false, &uid, &part.to_string_lossy()).unwrap();
        b.store.pause(&g, false, &uid).unwrap();
        b.resume_files(&a.id);
        until("selesai", || last(&b, &g).file.unwrap().state == "done").await;
        assert_eq!(std::fs::read(b.received_path(&g, &uid).unwrap()).unwrap().len(), 300_000);
    }

    #[tokio::test]
    async fn pengumuman_dan_pencarian() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.broadcast(&[b.id.clone(), c.id.clone()], "Besok libur 100%", false).unwrap();
        until("sampai", || [&b, &c].iter().all(|n| texts(n, &a.id).len() == 1)).await;
        b.mark_read(&a.id).unwrap();
        until("dibaca B", || a.announces().unwrap()[0].to.iter().any(|(id, s)| *id == b.id && s == "read")).await;
        let one = a.announces().unwrap().remove(0);
        assert_eq!((one.text.as_str(), one.to.len()), ("Besok libur 100%", 2));
        assert!(a.broadcast(&[], "x", false).is_err() && a.broadcast(&[b.id.clone()], " ", false).is_err());

        a.send(&g, "ambil di Gudang_B").unwrap();
        until("grup", || texts(&b, &g).len() == 1).await;
        let hits = |q: &str| b.search_messages(q).unwrap().into_iter().map(|f| f.peer).collect::<Vec<_>>();
        assert_eq!(hits("gudang_b"), [g.clone()]);
        assert_eq!(hits("100%"), [a.id.clone()]);
        assert!(hits("gudang%b").is_empty() && hits("a").is_empty());
        // Pesan lama ikut termuat jika dicari.
        for i in 0..230 {
            b.store.add_message(&a.id, &Message::new(format!("n{i}"), false, format!("no {i}"), 0, "done")).unwrap();
        }
        assert_eq!(b.messages_upto(&a.id, None).unwrap().len(), 200);
        assert!(b.messages_upto(&a.id, Some("n5")).unwrap().iter().any(|m| m.uid == "n5"));
    }
}
