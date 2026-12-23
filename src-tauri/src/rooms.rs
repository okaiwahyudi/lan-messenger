//! Sinyal telepon dan video call grup. Tidak ada server dan tidak ada yang disimpan: yang sedang ikut mengabarkan
//! dirinya berkala ("here"), dan tiap pasangan menyambung langsung. Alurnya ada di rooms.js.

use crate::{link::Wire, node::{Event, Node, MAX_SDP}};
use serde::Serialize;

const KINDS: [&str; 6] = ["ring", "here", "offer", "answer", "leave", "decline"];

#[derive(Serialize, Clone, Debug)]
pub struct RoomSignal {
    pub group: String,
    pub from: String,
    pub kind: String,
    pub data: String,
    /// Grup yang dibisukan tidak berdering.
    pub muted: bool,
}

impl Node {
    /// Mengirim ke satu anggota, atau semua yang online. Mengembalikan jumlah yang menerima.
    pub fn room_signal(&self, group: &str, to: Option<&str>, kind: &str, data: &str) -> Result<usize, String> {
        if data.len() > MAX_SDP {
            return Err("Data panggilan terlalu besar.".into());
        }
        let g = self.store.group(group).map_err(|e| e.to_string())?.filter(|g| g.state == "in").ok_or("Anda bukan anggota grup ini lagi.")?;
        let wire = || Wire::Room { group: group.into(), kind: kind.into(), data: data.into() };
        Ok(g.members.iter().filter(|m| m.id != self.id && to.is_none_or(|t| t == m.id)).filter(|m| self.post(&m.id, wire()).is_some()).count())
    }

    pub(crate) fn on_room(&self, from: &str, group: String, kind: String, data: String) {
        let known = KINDS.contains(&kind.as_str()) && data.len() <= MAX_SDP;
        let g = self.store.group(&group).ok().flatten();
        if !known || !g.is_some_and(|g| g.state == "in" && g.members.iter().any(|m| m.id == from)) {
            return;
        }
        let muted = self.muted(&group);
        (self.notify)(Event::Room(RoomSignal { group, from: from.into(), kind, data, muted }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn telepon_grup_hanya_antar_anggota() {
        let (da, db) = (Dir::new(), Dir::new());
        let got: Arc<Mutex<Vec<RoomSignal>>> = Default::default();
        let log = got.clone();
        let a = node(&da).await;
        let b = Node::start(&db.0, std::net::Ipv4Addr::LOCALHOST, false, db.0.clone(), move |e| {
            if let Event::Room(r) = e { log.lock().unwrap().push(r) }
        }).await.unwrap();
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        let g = a.create_group("Tim", &[b.id.clone()]).unwrap();
        until("grup sampai", || b.store.group(&g).unwrap().is_some()).await;
        assert_eq!(a.room_signal(&g, None, "ring", "{}").unwrap(), 1);
        until("berdering", || got.lock().unwrap().len() == 1).await;
        let first = got.lock().unwrap()[0].clone();
        assert_eq!((first.from.as_str(), first.kind.as_str(), first.muted), (a.id.as_str(), "ring", false));
        assert_eq!(a.room_signal(&g, Some("orang lain"), "offer", "x").unwrap(), 0);
        // Jenis asing, grup asing, dan orang luar diabaikan tanpa memutus koneksi.
        b.on_room(&a.id, g.clone(), "aneh".into(), String::new());
        b.on_room(&a.id, "grup lain".into(), "ring".into(), String::new());
        b.on_room("orang luar", g.clone(), "ring".into(), String::new());
        b.mute_group(&g, true).unwrap();
        a.room_signal(&g, None, "here", "{}").unwrap();
        until("kabar kedua", || got.lock().unwrap().len() == 2).await;
        assert!(got.lock().unwrap()[1].muted);
        b.leave_group(&g).unwrap();
        assert!(b.room_signal(&g, None, "ring", "{}").is_err());
    }
}
