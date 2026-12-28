//! Chat grup tanpa server: pengirim mengantar pesannya sendiri ke setiap anggota lewat koneksi
//! terenkripsi yang sama dengan chat biasa.
//!
//! Daftar anggota hanya boleh diubah oleh pengelola (`owner`), awalnya pembuat grup. Setiap
//! perubahan menaikkan `rev`, dan daftar terbaru dikirim ulang sampai penerima menjawab GroupHave.
//! Pesan dari grup yang belum dikenal tidak dijawab, jadi pengirim menyimpannya. Begitu daftarnya
//! datang, GroupSync meminta semua anggota mengirim lagi yang masih tertunda.

use crate::{
    files::{safe_name, sending},
    media::{gif_of, preview, MAX_GIF},
    link::{Res, Wire},
    node::{clean, now, Event, Link, Node, MAX_TEXT},
    store::{FileInfo, FileRec, Group, Member, Message, Quote},
};
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

/// Daftar anggota harus muat dalam satu bingkai (64 KB).
const MAX_MEMBERS: usize = 100;

/// ID grup adalah UUID, sedangkan ID PC 64 digit hex. Keduanya tidak mungkin tertukar.
pub fn is_group(id: &str) -> bool {
    id.len() == 36 && Uuid::parse_str(id).is_ok()
}

fn is_pc(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn text<E: ToString>(e: E) -> String {
    e.to_string()
}

impl Group {
    pub(crate) fn has(&self, id: &str) -> bool {
        self.members.iter().any(|m| m.id == id)
    }
    /// Semua anggota selain `me`.
    pub(crate) fn others(&self, me: &str) -> Vec<String> {
        self.members.iter().filter(|m| m.id != me).map(|m| m.id.clone()).collect()
    }
    fn wire(self) -> Wire {
        Wire::Group {
            id: self.id, name: self.name, owner: self.owner, rev: self.rev,
            members: self.members.into_iter().map(|m| (m.id, m.name)).collect(),
        }
    }
}

fn group_wire(group: String, m: Message) -> Wire {
    let (text, file) = match m.file {
        Some(f) => (format!("[File] {}. Perbarui LAN Messenger untuk membukanya.", m.text), Some((m.text, f.size))),
        None => (m.text, None),
    };
    Wire::GroupMsg { group, uid: m.uid, text, ts: m.ts, re: m.re, file, urgent: m.urgent }
}

impl Node {
    /* ---------- Dipakai oleh tampilan ---------- */

    pub fn create_group(&self, name: &str, members: &[String]) -> Result<String, String> {
        let name = clean(name);
        if name.is_empty() {
            return Err("Nama grup tidak boleh kosong.".into());
        }
        let _one = self.groups.lock().unwrap();
        let mut g = Group {
            id: Uuid::new_v4().to_string(), name, owner: self.id.clone(), rev: 1, state: "in".into(),
            members: vec![Member { id: self.id.clone(), name: self.name() }],
            ..Default::default()
        };
        self.join(&mut g, members)?;
        let others = g.others(&self.id);
        self.store.save_group(&g, &others, false, &[format!("Anda membuat grup \"{}\"", g.name)], now()).map_err(text)?;
        self.push(&others);
        Ok(g.id)
    }

    pub fn add_members(&self, group: &str, members: &[String]) -> Result<(), String> {
        let _one = self.groups.lock().unwrap();
        let mut g = self.managed(group)?;
        let added = self.join(&mut g, members)?;
        g.rev += 1;
        let notes: Vec<_> = added.iter().map(|n| format!("Anda menambahkan {n}")).collect();
        let others = g.others(&self.id);
        self.store.save_group(&g, &others, false, &notes, now()).map_err(text)?;
        self.push(&others);
        Ok(())
    }

    pub fn rename_group(&self, group: &str, name: &str) -> Result<(), String> {
        let name = clean(name);
        if name.is_empty() {
            return Err("Nama grup tidak boleh kosong.".into());
        }
        let one = self.groups.lock().unwrap();
        let mut g = self.managed(group)?;
        if g.name == name {
            return Ok(());
        }
        g.name = name;
        g.rev += 1;
        let others = g.others(&self.id);
        self.store.save_group(&g, &others, false, &[format!("Anda mengganti nama grup menjadi \"{}\"", g.name)], now()).map_err(text)?;
        self.push(&others);
        drop(one);
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn remove_member(&self, group: &str, member: &str) -> Result<(), String> {
        let _one = self.groups.lock().unwrap();
        let g = self.managed(group)?;
        if member == self.id || !g.has(member) {
            return Err("Orang itu bukan anggota grup.".into());
        }
        let note = format!("Anda mengeluarkan {}", self.member_name(&g, member));
        self.drop_member(g, member, note).map_err(text)
    }

    /// Keluar dari grup, atau menghapus grup yang sudah tidak diikuti dari daftar.
    pub fn leave_group(&self, group: &str) -> Result<(), String> {
        let one = self.groups.lock().unwrap();
        let g = self.store.group(group).map_err(text)?.filter(|g| g.state != "left").ok_or("Grup tidak ditemukan.")?;
        self.leave(g).map_err(text)?;
        drop(one);
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub(crate) fn send_group(&self, group: &str, body: &str, re: Option<Quote>, file: Option<(&Path, u64)>, urgent: bool) -> Result<String, String> {
        let one = self.groups.lock().unwrap();
        let g = self.store.group(group).map_err(text)?.filter(|g| g.state == "in").ok_or("Anda bukan anggota grup ini lagi.")?;
        let mut m = Message::new(Uuid::new_v4().to_string(), true, body.into(), now(), "sent");
        (m.re, m.urgent) = (re, urgent);
        let to = g.others(&self.id);
        let rec = file.map(|(path, size)| {
            m.file = Some(FileInfo { size, state: "shared".into() });
            FileRec { state: "shared".into(), ..FileRec::new(group, true, &m.uid, body, size, &path.to_string_lossy()) }
        });
        self.store.add_group_message(group, &m, &to, rec.as_ref()).map_err(text)?;
        for id in to {
            self.post(&id, group_wire(group.into(), m.clone()));
        }
        drop(one);
        (self.notify)(Event::Changed);
        Ok(m.uid)
    }

    pub fn muted(&self, group: &str) -> bool {
        self.store.get(&format!("mute:{group}")).ok().flatten().as_deref() == Some("1")
    }

    /// Hanya berlaku di PC ini. Pesannya tetap masuk, tanpa notifikasi dan bunyi.
    pub fn mute_group(&self, group: &str, on: bool) -> Result<(), String> {
        self.store.group(group).map_err(text)?.ok_or("Grup tidak ditemukan.")?;
        self.store.set(&format!("mute:{group}"), if on { "1" } else { "0" }).map_err(text)?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    /* ---------- Perubahan anggota. Pemanggil memegang kunci `groups`. ---------- */

    pub(crate) fn managed(&self, group: &str) -> Result<Group, String> {
        let g = self.store.group(group).map_err(text)?.filter(|g| g.state == "in").ok_or("Anda bukan anggota grup ini lagi.")?;
        if g.owner == self.id { Ok(g) } else { Err("Hanya pengelola yang bisa mengubah grup.".into()) }
    }

    /// Menambahkan kontak ke daftar. Mengembalikan nama yang benar-benar baru.
    fn join(&self, g: &mut Group, ids: &[String]) -> Result<Vec<String>, String> {
        let mut added = vec![];
        for id in ids {
            if g.has(id) {
                continue;
            }
            let name = self.store.contact_name(id).map_err(text)?.ok_or("Kontak tidak ditemukan.")?;
            g.members.push(Member { id: id.clone(), name: name.clone() });
            added.push(name);
        }
        if added.is_empty() {
            return Err("Pilih minimal satu anggota.".into());
        }
        if g.members.len() > MAX_MEMBERS {
            return Err(format!("Satu grup paling banyak {MAX_MEMBERS} orang."));
        }
        Ok(added)
    }

    fn drop_member(&self, mut g: Group, member: &str, note: String) -> Res<()> {
        g.members.retain(|m| m.id != member);
        g.rev += 1;
        // Yang dikeluarkan juga diberi tahu.
        let mut tell = g.others(&self.id);
        tell.push(member.into());
        self.store.save_group(&g, &tell, false, &[note], now())?;
        self.push(&tell);
        Ok(())
    }

    fn leave(&self, mut g: Group) -> Res<()> {
        let was_in = std::mem::replace(&mut g.state, "left".into()) == "in";
        let others = g.others(&self.id);
        let mut tell = vec![];
        g.leave_to.clear();
        if was_in && g.owner == self.id && !others.is_empty() {
            // Pengelola keluar: diteruskan ke anggota lain, sebisanya yang sedang online.
            g.owner = others.iter().find(|id| self.online(id)).unwrap_or(&others[0]).clone();
            g.members.retain(|m| m.id != self.id);
            g.rev += 1;
            tell = others;
        } else if was_in && g.owner != self.id {
            g.leave_to = g.owner.clone();
        }
        self.store.save_group(&g, &tell, false, &[], now())?;
        if !g.leave_to.is_empty() {
            self.post(&g.leave_to, Wire::GroupLeave { group: g.id });
        }
        self.push(&tell);
        Ok(())
    }

    fn push(&self, ids: &[String]) {
        for id in ids {
            self.flush_groups(id);
        }
    }

    fn member_name(&self, g: &Group, id: &str) -> String {
        let known = self.store.contact_name(id).ok().flatten();
        known.or_else(|| g.members.iter().find(|m| m.id == id).map(|m| m.name.clone())).unwrap_or_else(|| "Seseorang".into())
    }

    /* ---------- Dari PC lain. `from` sudah dibuktikan oleh jabat tangan. ---------- */

    pub(crate) fn on_group(&self, from: &str, new: Group, link: &Link) -> Res<()> {
        let distinct: HashSet<_> = new.members.iter().map(|m| &m.id).collect();
        if !is_group(&new.id) || new.name.is_empty() || new.rev < 1 || new.members.len() > MAX_MEMBERS
            || distinct.len() != new.members.len() || !new.members.iter().all(|m| is_pc(&m.id)) || !new.has(&new.owner)
        {
            return Ok(());
        }
        let one = self.groups.lock().unwrap();
        let have = Wire::GroupHave { group: new.id.clone(), rev: new.rev };
        let old = self.store.group(&new.id)?;
        if old.as_ref().is_some_and(|g| g.rev >= new.rev) {
            link.reply(have);
            return Ok(());
        }
        let mine = new.has(&self.id);
        // Sedang ikut, atau sudah pamit tetapi pengelolanya belum menjawab.
        let old = old.filter(|g| g.state == "in" || !g.leave_to.is_empty());
        let allowed = match &old {
            Some(g) => g.owner == from,
            None => new.owner == from,
        };
        if !allowed {
            return Ok(());
        }
        if old.is_none() && !mine {
            link.reply(have);
            return Ok(());
        }

        let leaving = old.as_ref().is_some_and(|g| !g.leave_to.is_empty());
        let mut g = new;
        g.state = if leaving { "left" } else if mine { "in" } else { "out" }.into();
        g.leave_to = if leaving && mine { g.owner.clone() } else { String::new() };
        let boss = self.member_name(&g, from);
        let mut notes = vec![];
        match &old {
            None => notes.push(format!("{boss} menambahkan Anda ke grup")),
            Some(_) if leaving => {}
            Some(_) if !mine => notes.push("Anda dikeluarkan dari grup".into()),
            Some(o) => {
                if g.name != o.name {
                    notes.push(format!("{boss} mengganti nama grup menjadi \"{}\"", g.name));
                }
                notes.extend(g.members.iter().filter(|m| !o.has(&m.id)).map(|m| format!("{boss} menambahkan {}", self.member_name(&g, &m.id))));
                notes.extend(o.members.iter().filter(|m| !g.has(&m.id)).map(|m| format!("{} keluar dari grup", self.member_name(o, &m.id))));
                if g.owner == self.id {
                    notes.push("Anda sekarang mengelola grup ini".into());
                } else if g.owner != o.owner {
                    notes.push(format!("{} sekarang mengelola grup ini", self.member_name(&g, &g.owner)));
                }
            }
        }
        let others = g.others(&self.id);
        // Pengelola baru ikut memastikan semua orang mendapat daftar ini.
        let tell = if mine && g.owner == self.id { others.clone() } else { vec![] };
        self.store.save_group(&g, &tell, true, &notes, now())?;
        link.reply(have);
        if leaving && mine {
            if g.owner == self.id {
                // Diserahi grup yang sedang ditinggalkan: teruskan lagi ke orang lain.
                g.state = "in".into();
                return self.leave(g);
            }
            self.post(&g.leave_to, Wire::GroupLeave { group: g.id.clone() });
        }
        if g.state == "in" {
            for id in &others {
                self.post(id, Wire::GroupSync);
            }
            self.push(&tell);
            // Notifikasi menyentuh jendela di utas utama, yang mungkin sedang menunggu kunci ini.
            drop(one);
            if old.is_none() {
                (self.notify)(Event::NewMessage { peer: g.id, name: g.name, text: notes.remove(0), urgent: false, remind: false, ping: false });
            }
        }
        Ok(())
    }

    pub(crate) fn on_group_leave(&self, from: &str, group: &str) -> Res<()> {
        let _one = self.groups.lock().unwrap();
        let Some(g) = self.store.group(group)?.filter(|g| g.state == "in" && g.owner == self.id) else { return Ok(()) };
        if g.has(from) {
            let note = format!("{} keluar dari grup", self.member_name(&g, from));
            return self.drop_member(g, from, note);
        }
        // Sudah dikeluarkan sebelumnya, tetapi kabarnya belum sampai.
        self.store.save_group(&g, &[from.into()], false, &[], now())?;
        self.flush_groups(from);
        Ok(())
    }

    pub(crate) fn on_group_msg(&self, from: &str, group: String, uid: String, body: String, ts: i64, re: Option<Quote>, file: Option<(String, u64)>, urgent: bool, link: &Link) -> Res<()> {
        if uid.len() > 64 || body.chars().count() > MAX_TEXT {
            return Err("pesan grup tidak sah".into());
        }
        if file.as_ref().is_some_and(|(_, size)| *size > i64::MAX as u64 || Uuid::parse_str(&uid).map_or(true, |u| u.to_string() != uid)) {
            return Err("file grup tidak sah".into());
        }
        let Some(g) = self.store.group(&group)?.filter(|g| g.state == "in" && g.has(from)) else { return Ok(()) };
        let mut m = Message::new(uid.clone(), false, body, ts.min(now()), "new");
        m.sender = from.into();
        m.re = re.and_then(|q| self.check_quote(&group, q));
        m.urgent = urgent;
        let file = file.map(|(name, size)| (safe_name(&name), size));
        let fresh = match &file {
            Some((name, size)) => {
                m.text = name.clone();
                self.store.add_file(&m, &FileRec::new(&group, false, &uid, name, *size, ""))?
            }
            None => self.store.add_message(&group, &m)?,
        };
        link.reply(Wire::GroupGot { group: group.clone(), uid: uid.clone() });
        if fresh {
            if let Some((name, size)) = &file {
                self.auto_accept(from, &group, &uid, name, *size);
            }
            if let Some(hash) = gif_of(&m.text) {
                self.want(from, hash, MAX_GIF);
            }
            if self.auto_media() && file.is_none() {
                self.want_photo(from, &m.text);
            }
            if self.muted(&g.id) {
                return Ok(());
            }
            let ping = self.on_ping(from, &g.id, &m.text);
            let what = if file.is_some() { sending(&m.text) } else { preview(&m.text) };
            let text = format!("{}: {what}", self.member_name(&g, from));
            (self.notify)(Event::NewMessage { peer: g.id, name: g.name, text, urgent, remind: false, ping });
        }
        Ok(())
    }

    /// Mengirim semua urusan grup yang masih tertunda untuk satu PC. Penerima membuang yang ganda.
    pub(crate) fn flush_groups(&self, id: &str) {
        if !self.online(id) {
            return;
        }
        for g in self.store.groups_to_tell(id).unwrap_or_default() {
            self.post(id, g.wire());
        }
        for group in self.store.groups_leaving(id).unwrap_or_default() {
            self.post(id, Wire::GroupLeave { group });
        }
        self.tell_group_photos(id);
        for (group, m) in self.store.group_waiting(id).unwrap_or_default() {
            self.post(id, group_wire(group, m));
        }
        self.group_receipts(id);
        self.flush_changes(id);
    }

    pub fn group_readers(&self, group: &str, uid: &str) -> Result<Vec<(String, String)>, String> {
        self.store.group_readers(group, uid).map_err(text)
    }

    /// Memberi tahu pengirim bahwa pesannya sudah dibaca. `id` boleh grup atau pengirimnya.
    pub(crate) fn group_receipts(&self, id: &str) {
        for (group, uid, sender) in self.store.group_receipts(id).unwrap_or_default() {
            if self.post(&sender, Wire::GroupRead { group: group.clone(), uid: uid.clone() }).is_some() {
                let _ = self.store.receipt_sent(&group, &uid);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};
    use std::{sync::Arc, time::Duration};
    use tokio::time::sleep;

    pub(crate) async fn meet(a: &Arc<Node>, b: &Arc<Node>) {
        a.dial(addr(b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
    }
    pub(crate) fn known(a: &Node, b: &Node, name: &str) {
        a.store.save_contact(&b.id, name, "PC", "127.0.0.1", 0).unwrap();
    }
    fn state(n: &Node, g: &str) -> String {
        n.store.group(g).unwrap().map_or("-".into(), |g| g.state)
    }
    fn size(n: &Node, g: &str) -> usize {
        n.store.group(g).unwrap().map_or(0, |g| g.members.len())
    }
    /// Isi percakapan tanpa catatan grup.
    pub(crate) fn texts(n: &Node, g: &str) -> Vec<String> {
        n.messages(g).unwrap().into_iter().filter(|m| m.status != "note").map(|m| m.text).collect()
    }
    fn tally(n: &Node, g: &str) -> (i64, i64, i64) {
        let t = n.messages(g).unwrap().into_iter().filter_map(|m| m.tally).last().unwrap();
        (t.got, t.read, t.total)
    }
    /// Tiga PC yang saling tersambung dan satu grup buatan A.
    pub(crate) async fn three(d: &[Dir; 3]) -> ([Arc<Node>; 3], String) {
        let n = [node(&d[0]).await, node(&d[1]).await, node(&d[2]).await];
        for (x, name) in n.iter().zip(["Ani", "Budi", "Cici"]) {
            x.set_name(name).unwrap();
        }
        meet(&n[0], &n[1]).await;
        meet(&n[0], &n[2]).await;
        meet(&n[1], &n[2]).await;
        let g = n[0].create_group("Tim", &[n[1].id.clone(), n[2].id.clone()]).unwrap();
        until("grup sampai", || n.iter().all(|x| size(x, &g) == 3)).await;
        (n, g)
    }
    pub(crate) fn dirs() -> [Dir; 3] {
        [Dir::new(), Dir::new(), Dir::new()]
    }

    #[tokio::test]
    async fn grup_sampai_ke_semua_dengan_hitungan_baca() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.send(&g, "rapat jam 8").unwrap();
        until("terkirim ke dua orang", || tally(&a, &g) == (2, 0, 2)).await;
        b.mark_read(&g).unwrap();
        until("dibaca satu orang", || tally(&a, &g) == (2, 1, 2)).await;
        let uid = a.messages(&g).unwrap().into_iter().find(|m| m.text == "rapat jam 8").unwrap().uid;
        let mut who = a.group_readers(&g, &uid).unwrap();
        who.sort_by(|x, y| x.1.cmp(&y.1));
        assert_eq!(who, [(b.id.clone(), "read".into()), (c.id.clone(), "sent".into())]);
        c.mark_read(&g).unwrap();
        until("dibaca semua", || tally(&a, &g) == (2, 2, 2)).await;

        // Balasan anggota sampai ke semua, dengan pengirim yang benar, bukan ke chat pribadi.
        b.send(&g, "siap").unwrap();
        until("balasan", || texts(&a, &g).len() == 2 && texts(&c, &g).len() == 2).await;
        assert_eq!(c.messages(&g).unwrap().last().unwrap().sender, b.id);
        assert!(c.messages(&b.id).unwrap().is_empty());
        let s = c.snapshot().unwrap();
        assert_eq!((s.groups[0].unread, s.people.iter().map(|p| p.unread).sum::<i64>()), (1, 0));
    }

    #[tokio::test]
    async fn anggota_offline_menyusul_berurutan() {
        let d = dirs();
        let (a, b) = (node(&d[0]).await, node(&d[1]).await);
        known(&a, &b, "Budi");
        let g = a.create_group("Tim", &[b.id.clone()]).unwrap();
        for i in 0..10 {
            a.send(&g, &format!("{i}")).unwrap();
        }
        assert_eq!(tally(&a, &g), (0, 0, 1));
        meet(&a, &b).await;
        b.dial(addr(&a), None).await.unwrap();
        until("semua menyusul", || texts(&b, &g).len() == 10 && tally(&a, &g) == (1, 0, 1)).await;
        assert_eq!(texts(&b, &g), (0..10).map(|i| i.to_string()).collect::<Vec<_>>());
        // Dibuka ulang: grup, isi, dan hitungannya tetap ada.
        drop(a);
        let again = crate::store::Store::open(&d[0].0.join("messenger.db")).unwrap();
        assert_eq!(again.group(&g).unwrap().unwrap().members.len(), 2);
    }

    #[tokio::test]
    async fn pesan_menunggu_sampai_daftar_anggota_datang() {
        let d = dirs();
        let (a, b, c) = (node(&d[0]).await, node(&d[1]).await, node(&d[2]).await);
        // B belum bisa memperkenalkan A dan C, jadi keduanya bertemu belakangan.
        b.old.store(true, std::sync::atomic::Ordering::Relaxed);
        known(&a, &c, "Cici");
        meet(&a, &b).await;
        let g = a.create_group("Tim", &[b.id.clone(), c.id.clone()]).unwrap();
        until("B ikut", || size(&b, &g) == 3).await;
        // C kenal B, tetapi belum pernah bertemu pembuat grup.
        meet(&b, &c).await;
        b.send(&g, "halo C").unwrap();
        sleep(Duration::from_millis(300)).await;
        assert_eq!(state(&c, &g), "-");
        assert!(c.online(&b.id), "pesan grup yang belum dikenal tidak boleh memutus koneksi");
        meet(&a, &c).await;
        until("pesan B menyusul tanpa sambung ulang", || texts(&c, &g) == ["halo C"]).await;
    }

    #[tokio::test]
    async fn hanya_pengelola_yang_mengubah_anggota() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        assert!(b.remove_member(&g, &c.id).is_err());
        assert!(b.rename_group(&g, "Lain").is_err() && a.rename_group(&g, " ").is_err());
        assert!(b.add_members(&g, &[c.id.clone()]).is_err());
        assert!(a.remove_member(&g, &a.id).is_err());

        // Daftar palsu dari anggota biasa: mengaku pengelola, atau mengatasnamakan A.
        for owner in [&b.id, &a.id] {
            let members = vec![(owner.clone(), "X".into()), (c.id.clone(), "C".into())];
            b.post(&c.id, Wire::Group { id: g.clone(), name: "Dibajak".into(), owner: owner.clone(), rev: 99, members });
        }
        // Orang luar tidak bisa menulis ke grup.
        let e = Dir::new();
        let e = (node(&e).await, e);
        meet(&e.0, &c).await;
        e.0.post(&c.id, Wire::GroupMsg { group: g.clone(), uid: "x".into(), text: "spam".into(), ts: 0, re: None, file: None, urgent: false });
        b.send(&g, "asli").unwrap();
        until("pesan asli", || texts(&c, &g) == ["asli"]).await;
        sleep(Duration::from_millis(200)).await;
        let now = c.store.group(&g).unwrap().unwrap();
        assert_eq!((now.name.as_str(), now.rev, now.members.len()), ("Tim", 1, 3));
        assert_eq!(texts(&c, &g), ["asli"]);
        assert!(c.online(&e.0.id));
    }

    #[tokio::test]
    async fn dikeluarkan_lalu_ditambah_lagi() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.remove_member(&g, &c.id).unwrap();
        until("kabar sampai", || state(&c, &g) == "out" && size(&b, &g) == 2).await;
        assert!(c.send(&g, "masih di sini").is_err());
        a.send(&g, "tanpa C").unwrap();
        b.send(&g, "ya").unwrap();
        until("B dan A", || texts(&b, &g).len() == 2 && texts(&a, &g).len() == 2).await;
        assert_eq!(tally(&a, &g).2, 1);
        assert!(texts(&c, &g).is_empty());

        a.add_members(&g, &[c.id.clone()]).unwrap();
        until("ikut lagi", || state(&c, &g) == "in" && size(&b, &g) == 3).await;
        c.send(&g, "kembali").unwrap();
        until("terdengar lagi", || texts(&b, &g).len() == 3 && texts(&a, &g).len() == 3).await;
    }

    #[tokio::test]
    async fn pengelola_keluar_lalu_diteruskan() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.leave_group(&g).unwrap();
        until("dua orang tersisa", || size(&b, &g) == 2 && size(&c, &g) == 2).await;
        assert!(a.snapshot().unwrap().groups.is_empty());
        let owner = b.store.group(&g).unwrap().unwrap().owner;
        assert_ne!(owner, a.id);
        assert_eq!(c.store.group(&g).unwrap().unwrap().owner, owner);
        // Pengelola baru benar-benar berkuasa, dan bisa mengajak yang lama kembali.
        let (boss, other) = if owner == b.id { (&b, &c) } else { (&c, &b) };
        boss.add_members(&g, &[a.id.clone()]).unwrap();
        until("A kembali", || state(&a, &g) == "in" && size(other, &g) == 3).await;
        a.send(&g, "halo lagi").unwrap();
        until("terdengar", || texts(&b, &g).len() == 1 && texts(&c, &g).len() == 1).await;
    }

    #[tokio::test]
    async fn pamit_saat_pengelola_offline() {
        let d = dirs();
        let (a, b) = (node(&d[0]).await, node(&d[1]).await);
        known(&a, &b, "Budi");
        let g = a.create_group("Tim", &[b.id.clone()]).unwrap();
        // B sudah menjadi anggota sebelum kehilangan koneksi dengan A.
        let mut there = a.store.group(&g).unwrap().unwrap();
        there.state = "in".into();
        b.store.save_group(&there, &[], true, &[], 0).unwrap();
        b.leave_group(&g).unwrap();
        assert_eq!(size(&a, &g), 2);
        meet(&a, &b).await;
        until("pamit sampai dan dijawab", || size(&a, &g) == 1 && b.store.groups_leaving(&a.id).unwrap().is_empty()).await;
        assert_eq!(state(&b, &g), "left");
        until("tidak ada sisa kabar", || a.store.groups_to_tell(&b.id).unwrap().is_empty()).await;
    }

    #[tokio::test]
    async fn masukan_grup_diperiksa() {
        let d = dirs();
        let (a, b) = (node(&d[0]).await, node(&d[1]).await);
        known(&a, &b, "Budi");
        assert!(a.create_group("  ", &[b.id.clone()]).is_err());
        assert!(a.create_group("Tim", &[]).is_err());
        assert!(a.create_group("Tim", &["f".repeat(64)]).is_err());
        assert!(a.send("bukan-grup", "x").is_err());
        assert!(a.send(&Uuid::new_v4().to_string(), "x").is_err());
        let full: Vec<String> = (0..MAX_MEMBERS).map(|i| format!("{i:064x}")).collect();
        for id in &full {
            a.store.save_contact(id, &"\u{1F600}".repeat(40), "PC", "127.0.0.1", 0).unwrap();
        }
        assert!(a.create_group("Tim", &full).is_err(), "melebihi batas");
        let g = a.create_group(&"\u{1F600}".repeat(40), &full[1..]).unwrap();
        let wire = serde_json::to_vec(&a.store.group(&g).unwrap().unwrap().wire()).unwrap();
        assert!(wire.len() < 60_000, "daftar terbesar harus muat dalam satu bingkai: {}", wire.len());
        // Versi lama mengabaikan jenis pesan yang belum dikenalnya.
        assert!(matches!(serde_json::from_str("{\"t\":\"masadepan\",\"x\":1}").unwrap(), Wire::Unknown));
    }

    #[tokio::test]
    async fn nama_grup_berganti_di_semua_pc() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.rename_group(&g, " Gudang ").unwrap();
        for n in [&b, &c] {
            until("nama baru", || n.store.group(&g).unwrap().unwrap().name == "Gudang").await;
            assert_eq!(n.messages(&g).unwrap().last().unwrap().text, "Ani mengganti nama grup menjadi \"Gudang\"");
        }
        // Nama yang sama tidak membuat catatan baru.
        a.rename_group(&g, "Gudang").unwrap();
        assert_eq!(a.store.group(&g).unwrap().unwrap().rev, 2);
    }

    fn png(n: u8, len: usize) -> Vec<u8> {
        [&b"\x89PNG\r\n\x1a\n"[..], &vec![n; len]].concat()
    }

    #[tokio::test]
    async fn foto_di_grup_sampai_ke_semua() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        let file = d[0].0.join("rak.png");
        std::fs::write(&file, png(1, 3_000_000)).unwrap();
        a.send_photo(&g, &file, None).unwrap();
        until("pesan sampai", || texts(&b, &g).len() == 1 && texts(&c, &g).len() == 1).await;
        let hash = crate::media::photo_of(&texts(&b, &g)[0]).unwrap().to_string();
        for n in [&b, &c] {
            until("isi sampai", || n.media_file(&hash).is_some_and(|p| std::fs::read(p).unwrap() == png(1, 3_000_000))).await;
        }
        let saved = b.save_photo(&hash, "Foto Tim").unwrap();
        assert_eq!(saved.file_name().unwrap(), "Foto Tim.png");
        // Bukan foto, walau namanya foto.
        std::fs::write(&file, "teks").unwrap();
        assert!(a.send_photo(&g, &file, None).is_err());
        // Penerimaan otomatis dimatikan: baru diambil saat diminta.
        c.set_auto_media(false).unwrap();
        std::fs::write(&file, png(2, 1000)).unwrap();
        a.send_photo(&g, &file, None).unwrap();
        until("foto kedua", || texts(&c, &g).len() == 2 && texts(&b, &g).len() == 2).await;
        let hash = crate::media::photo_of(&texts(&c, &g)[1]).unwrap().to_string();
        until("B otomatis", || b.media_file(&hash).is_some()).await;
        sleep(Duration::from_millis(200)).await;
        assert!(!c.photo_ready(&a.id, &hash, false));
        c.photo_ready(&a.id, &hash, true);
        until("C setelah diminta", || c.media_file(&hash).is_some()).await;
    }

    #[tokio::test]
    async fn foto_grup_hanya_dari_pengelola() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        let jpg = |n: u8| [&[0xff, 0xd8, 0xff][..], &vec![n; 5000]].concat();
        assert!(b.set_group_photo(&g, &jpg(1)).is_err());
        a.set_group_photo(&g, &jpg(1)).unwrap();
        let shown = |n: &Node| n.snapshot().unwrap().groups[0].photo.clone();
        let hash = shown(&a);
        for n in [&b, &c] {
            until("foto grup", || shown(n) == hash && n.media_file(&hash).is_some()).await;
        }
        // Anggota biasa tidak didengar.
        b.post(&c.id, Wire::GroupPhoto { group: g.clone(), photo: "0".repeat(64) });
        b.send(&g, "sesudah").unwrap();
        until("pesan", || texts(&c, &g).len() == 1).await;
        assert_eq!(shown(&c), hash);
        // PC yang lupa (baru diperbarui) mendapatnya lagi saat pengelola mengabari.
        c.store.set(&format!("gphoto:{g}"), "").unwrap();
        a.flush_groups(&c.id);
        until("dikabari lagi", || shown(&c) == hash).await;
        a.set_group_photo(&g, &[]).unwrap();
        until("dihapus", || shown(&b).is_empty() && shown(&c).is_empty()).await;
    }

    #[tokio::test]
    async fn balasan_membawa_kutipan_yang_benar() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        a.send(&g, "rapat jam berapa?").unwrap();
        until("sampai", || texts(&b, &g).len() == 1 && texts(&c, &g).len() == 1).await;
        let uid = b.messages(&g).unwrap().last().unwrap().uid.clone();
        b.reply(&g, "jam 8", Some(&uid)).unwrap();
        until("balasan", || texts(&c, &g).len() == 2).await;
        let q = c.messages(&g).unwrap().last().unwrap().re.clone().unwrap();
        assert_eq!(q, Quote { uid: uid.clone(), from: a.id.clone(), text: "rapat jam berapa?".into() });
        // Kutipan palsu untuk pesan yang ada di sini diganti dengan isi aslinya.
        let fake = Quote { uid: uid.clone(), from: c.id.clone(), text: "bohong".into() };
        assert_eq!(c.check_quote(&g, fake), Some(q));
        // Chat biasa, dua arah, juga jika pesan aslinya tidak ada di penerima.
        a.send(&b.id, "halo").unwrap();
        until("halo", || b.messages(&a.id).unwrap().len() == 1).await;
        b.reply(&a.id, "hai", Some(&b.messages(&a.id).unwrap()[0].uid)).unwrap();
        until("hai", || a.messages(&b.id).unwrap().len() == 2).await;
        assert_eq!(a.messages(&b.id).unwrap()[1].re.as_ref().unwrap().from, a.id);
        let gone = Quote { uid: "x".into(), from: a.id.clone(), text: "lama\u{7}".into() };
        assert_eq!(c.check_quote(&g, gone).unwrap().text, "lama");
        // Pesan dari versi lama tidak punya kutipan.
        assert!(matches!(serde_json::from_str("{\"t\":\"msg\",\"uid\":\"1\",\"text\":\"a\",\"ts\":1}").unwrap(), Wire::Msg { re: None, .. }));
    }

    #[tokio::test]
    async fn ping_dibatasi_dan_grup_bisa_dibisukan() {
        use std::sync::Mutex;
        let (da, db) = (Dir::new(), Dir::new());
        let a = node(&da).await;
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        let b = Node::start(&db.0, std::net::Ipv4Addr::LOCALHOST, false, db.0.join("terima"), move |e| {
            if let Event::NewMessage { text, ping, .. } = e {
                h.lock().unwrap().push((text, ping));
            }
        }).await.unwrap();
        meet(&a, &b).await;
        let last = || heard.lock().unwrap().last().cloned().unwrap_or_default();
        a.send(&b.id, "PING!!!").unwrap();
        until("PING", || last() == ("PING!!!".into(), true)).await;
        assert!(a.send(&b.id, "PING!!!").unwrap_err().contains("detik"));
        a.send(&b.id, "biasa").unwrap();
        until("biasa", || last() == ("biasa".into(), false)).await;

        let g = a.create_group("Tim", &[b.id.clone()]).unwrap();
        until("grup", || size(&b, &g) == 2).await;
        b.mute_group(&g, true).unwrap();
        a.send(&g, "PING!!!").unwrap();
        a.send(&g, "senyap").unwrap();
        until("tetap masuk", || texts(&b, &g).len() == 2).await;
        assert!(!heard.lock().unwrap().iter().any(|(t, _)| t.contains("senyap") || t.contains(": PING")));
        assert!(b.snapshot().unwrap().groups[0].muted);
        b.mute_group(&g, false).unwrap();
        a.send(&g, "bunyi").unwrap();
        until("berbunyi lagi", || last().0.ends_with(": bunyi")).await;
    }

    #[tokio::test]
    async fn tempelan_yang_tidak_dikirim_dibersihkan() {
        let d = Dir::new();
        let a = node(&d).await;
        a.store.save_contact(&"b".repeat(64), "Budi", "PC", "127.0.0.1", 0).unwrap();
        let sent = a.save_paste("..\\Gambar 1.png", &png(1, 9)).unwrap();
        let left = a.save_paste("Gambar 1.png", &png(2, 9)).unwrap();
        assert!(sent.starts_with(&a.pastes) && sent != left);
        a.send_file(&"b".repeat(64), &sent).unwrap();
        a.clean_pastes();
        assert!(sent.exists() && !left.exists());
    }

    #[test]
    fn database_versi_lama_tetap_terbaca() {
        let d = Dir::new();
        std::fs::create_dir_all(&d.0).unwrap();
        let p = d.0.join("messenger.db");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE messages(n INTEGER PRIMARY KEY AUTOINCREMENT, peer TEXT NOT NULL, uid TEXT NOT NULL,
               mine INTEGER NOT NULL, text TEXT NOT NULL, ts INTEGER NOT NULL, status TEXT NOT NULL, UNIQUE(peer, mine, uid));
             CREATE TABLE contacts(id TEXT PRIMARY KEY, name TEXT NOT NULL, pc TEXT NOT NULL, ip TEXT NOT NULL, last_seen INTEGER NOT NULL);
             INSERT INTO contacts VALUES('p','Budi','PC','1.1.1.1',0);
             INSERT INTO messages(peer, uid, mine, text, ts, status) VALUES('p','1',0,'pesan lama',5,'new');",
        )
        .unwrap();
        drop(c);
        let s = crate::store::Store::open(&p).unwrap();
        assert_eq!(s.messages("p", None).unwrap()[0].text, "pesan lama");
        let c = &s.contacts().unwrap()[0];
        assert_eq!((c.unread, c.order, c.last.as_ref().unwrap().ts), (1, 1, 5));
        assert!(s.groups().unwrap().is_empty());
    }
}
