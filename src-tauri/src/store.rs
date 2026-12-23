//! Penyimpanan lokal (SQLite): identitas, kontak, dan pesan.
//!
//! Status pesan keluar : wait (belum diterima) -> sent (diterima) -> read (dibaca)
//! Status pesan masuk  : new (belum dibaca) -> seen (dibaca, tanda baca belum dikirim) -> done
//!
//! Pesan grup memakai tabel yang sama dengan `peer` = ID grup dan `sender` = pengirimnya. Status per
//! anggota ada di group_out. Status 'note' berarti catatan grup, misalnya "Anda menambahkan Budi".

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{collections::HashMap, path::Path, sync::Mutex};

pub type Db<T> = rusqlite::Result<T>;

pub struct Store(Mutex<Connection>);

#[derive(Serialize, Clone, Debug)]
pub struct Message {
    pub uid: String,
    pub me: bool,
    pub text: String,
    pub ts: i64,
    pub status: String,
    /// Terisi jika pesan ini adalah file. `text` berisi namanya.
    pub file: Option<FileInfo>,
    /// ID pengirim pesan grup dari orang lain. Kosong untuk chat biasa.
    pub sender: String,
    /// Hanya untuk pesan grup dari PC ini.
    pub tally: Option<Tally>,
}

/// Dari `total` anggota, berapa yang sudah menerima dan membaca.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub got: i64,
    pub read: i64,
    pub total: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Member {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub rev: i64,
    /// in (anggota), out (dikeluarkan, riwayat masih terlihat), atau left (keluar, disembunyikan)
    pub state: String,
    /// Pengelola yang belum tahu bahwa PC ini keluar. Kosong jika tidak ada.
    #[serde(skip)]
    pub leave_to: String,
    pub members: Vec<Member>,
    pub unread: i64,
    pub order: i64,
    pub last: Option<Message>,
}

#[derive(Serialize, Clone, Debug)]
pub struct FileInfo {
    pub size: u64,
    pub state: String,
}

impl Message {
    pub fn new(uid: String, me: bool, text: String, ts: i64, status: &str) -> Self {
        Message { uid, me, text, ts, status: status.into(), file: None, sender: String::new(), tally: None }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct FileRec {
    pub peer: String,
    pub me: bool,
    pub uid: String,
    pub name: String,
    pub size: u64,
    /// File asal (pengirim), atau file .part lalu file jadi (penerima).
    pub path: String,
    pub state: String,
    pub ts: i64,
}

impl FileRec {
    pub fn new(peer: &str, me: bool, uid: &str, name: &str, size: u64, path: &str) -> Self {
        FileRec {
            peer: peer.into(), me, uid: uid.into(), name: name.into(), size,
            path: path.into(), state: "offer".into(), ts: 0,
        }
    }
    pub fn open(&self) -> bool {
        matches!(self.state.as_str(), "offer" | "active" | "paused")
    }
}

fn file_rec(r: &rusqlite::Row) -> Db<FileRec> {
    Ok(FileRec {
        peer: r.get(0)?, me: r.get(1)?, uid: r.get(2)?, name: r.get(3)?, size: r.get::<_, i64>(4)? as u64,
        path: r.get(5)?, state: r.get(6)?, ts: r.get(7)?,
    })
}

const FILE_COLS: &str = "peer, mine, uid, name, size, path, state, ts";

#[derive(Serialize, Clone, Debug)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub pc: String,
    pub ip: String,
    pub last_seen: i64,
    /// Hash foto profil, atau kosong.
    pub photo: String,
    /// Lagu yang sedang didengar. Tidak disimpan.
    pub song: String,
    pub online: bool,
    pub unread: i64,
    /// Urutan pesan terakhir, untuk mengurutkan daftar chat.
    pub order: i64,
    pub last: Option<Message>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Call {
    pub peer: String,
    pub out: bool,
    /// done, missed, rejected, busy, atau cancelled
    pub result: String,
    pub ts: i64,
    pub secs: i64,
    pub video: bool,
}

const MSG_COLS: &str = "m.uid, m.mine, m.text, m.ts, m.status, f.size, f.state, m.sender";
const MSG_FROM: &str = "messages m LEFT JOIN files f ON f.peer=m.peer AND f.mine=m.mine AND f.uid=m.uid";

fn message(r: &rusqlite::Row) -> Db<Message> {
    let size: Option<i64> = r.get(5)?;
    let file = match size {
        Some(n) => Some(FileInfo { size: n as u64, state: r.get(6)? }),
        None => None,
    };
    Ok(Message { uid: r.get(0)?, me: r.get(1)?, text: r.get(2)?, ts: r.get(3)?, status: r.get(4)?, file, sender: r.get(7)?, tally: None })
}

impl Store {
    pub fn open(path: &Path) -> Db<Self> {
        let c = Connection::open(path)?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS manual_ips(ip TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS contacts(
               id TEXT PRIMARY KEY, name TEXT NOT NULL, pc TEXT NOT NULL,
               ip TEXT NOT NULL, last_seen INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS messages(
               n INTEGER PRIMARY KEY AUTOINCREMENT, peer TEXT NOT NULL, uid TEXT NOT NULL,
               mine INTEGER NOT NULL, text TEXT NOT NULL, ts INTEGER NOT NULL, status TEXT NOT NULL,
               UNIQUE(peer, mine, uid));
             CREATE TABLE IF NOT EXISTS calls(
               n INTEGER PRIMARY KEY AUTOINCREMENT, peer TEXT NOT NULL, out INTEGER NOT NULL,
               result TEXT NOT NULL, ts INTEGER NOT NULL, secs INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS files(
               peer TEXT NOT NULL, mine INTEGER NOT NULL, uid TEXT NOT NULL, name TEXT NOT NULL,
               size INTEGER NOT NULL, path TEXT NOT NULL, state TEXT NOT NULL, ts INTEGER NOT NULL,
               told INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(peer, mine, uid));
             CREATE TABLE IF NOT EXISTS groups(
               id TEXT PRIMARY KEY, name TEXT NOT NULL, owner TEXT NOT NULL, rev INTEGER NOT NULL,
               state TEXT NOT NULL, leave_to TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS group_members(
               gid TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, pos INTEGER NOT NULL, PRIMARY KEY(gid, id));
             CREATE TABLE IF NOT EXISTS group_tell(gid TEXT NOT NULL, member TEXT NOT NULL, PRIMARY KEY(gid, member));
             CREATE TABLE IF NOT EXISTS group_out(
               gid TEXT NOT NULL, uid TEXT NOT NULL, member TEXT NOT NULL, state TEXT NOT NULL, PRIMARY KEY(gid, uid, member));
             CREATE INDEX IF NOT EXISTS group_out_wait ON group_out(member, state);
             CREATE TABLE IF NOT EXISTS gifs(n INTEGER PRIMARY KEY AUTOINCREMENT, hash TEXT NOT NULL UNIQUE);
             UPDATE files SET state='paused' WHERE state='active';
             CREATE INDEX IF NOT EXISTS messages_peer ON messages(peer, n);",
        )?;
        // Database dari versi sebelum ada video call.
        if c.prepare("SELECT video FROM calls").is_err() {
            c.execute_batch("ALTER TABLE calls ADD COLUMN video INTEGER NOT NULL DEFAULT 0")?;
        }
        // Database dari versi sebelum ada grup.
        if c.prepare("SELECT sender FROM messages").is_err() {
            c.execute_batch("ALTER TABLE messages ADD COLUMN sender TEXT NOT NULL DEFAULT ''")?;
        }
        // Database dari versi sebelum ada foto profil.
        if c.prepare("SELECT photo FROM contacts").is_err() {
            c.execute_batch("ALTER TABLE contacts ADD COLUMN photo TEXT NOT NULL DEFAULT ''")?;
        }
        Ok(Store(Mutex::new(c)))
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap()
    }

    pub fn get(&self, key: &str) -> Db<Option<String>> {
        self.db().query_row("SELECT value FROM settings WHERE key=?", [key], |r| r.get(0)).optional()
    }

    pub fn set(&self, key: &str, value: &str) -> Db<()> {
        self.db().execute("INSERT OR REPLACE INTO settings VALUES(?,?)", [key, value]).map(drop)
    }

    pub fn add_ip(&self, ip: &str) -> Db<()> {
        self.db().execute("INSERT OR IGNORE INTO manual_ips VALUES(?)", [ip]).map(drop)
    }

    pub fn ips(&self) -> Db<Vec<String>> {
        let db = self.db();
        let mut q = db.prepare("SELECT ip FROM manual_ips")?;
        let rows = q.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    pub fn save_contact(&self, id: &str, name: &str, pc: &str, ip: &str, now: i64) -> Db<()> {
        self.db()
            .execute(
                "INSERT INTO contacts(id, name, pc, ip, last_seen) VALUES(?1,?2,?3,?4,?5)
                 ON CONFLICT(id) DO UPDATE SET name=?2, pc=?3, ip=?4, last_seen=?5",
                params![id, name, pc, ip, now],
            )
            .map(drop)
    }

    pub fn set_contact_photo(&self, id: &str, hash: &str) -> Db<()> {
        self.db().execute("UPDATE contacts SET photo=? WHERE id=?", [hash, id]).map(drop)
    }

    /// Koleksi GIF, yang terbaru di depan.
    pub fn gifs(&self) -> Db<Vec<String>> {
        let db = self.db();
        let mut q = db.prepare("SELECT hash FROM gifs ORDER BY n DESC")?;
        let rows = q.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    pub fn keep_gif(&self, hash: &str) -> Db<()> {
        self.db().execute("INSERT OR IGNORE INTO gifs(hash) VALUES(?)", [hash]).map(drop)
    }

    pub fn drop_gif(&self, hash: &str) -> Db<()> {
        self.db().execute("DELETE FROM gifs WHERE hash=?", [hash]).map(drop)
    }

    pub fn seen_now(&self, id: &str, now: i64) -> Db<()> {
        self.db().execute("UPDATE contacts SET last_seen=? WHERE id=?", params![now, id]).map(drop)
    }

    pub fn contact_name(&self, id: &str) -> Db<Option<String>> {
        self.db().query_row("SELECT name FROM contacts WHERE id=?", [id], |r| r.get(0)).optional()
    }

    pub fn has_contact(&self, id: &str) -> Db<bool> {
        self.db().query_row("SELECT EXISTS(SELECT 1 FROM contacts WHERE id=?)", [id], |r| r.get(0))
    }

    /// Menyimpan pesan. Mengembalikan false jika pesan itu sudah pernah disimpan.
    pub fn add_message(&self, peer: &str, m: &Message) -> Db<bool> {
        self.db()
            .execute(
                "INSERT OR IGNORE INTO messages(peer, uid, mine, text, ts, status, sender) VALUES(?,?,?,?,?,?,?)",
                params![peer, m.uid, m.me, m.text, m.ts, m.status, m.sender],
            )
            .map(|n| n > 0)
    }

    /// 200 pesan terakhir, dari yang paling lama.
    pub fn messages(&self, peer: &str) -> Db<Vec<Message>> {
        let db = self.db();
        let mut q = db.prepare(&format!(
            "SELECT * FROM (SELECT {MSG_COLS}, m.n AS n FROM {MSG_FROM} WHERE m.peer=? ORDER BY m.n DESC LIMIT 200) ORDER BY n"
        ))?;
        let rows = q.query_map([peer], message)?;
        rows.collect()
    }

    pub fn waiting(&self, peer: &str) -> Db<Vec<Message>> {
        let db = self.db();
        let mut q = db.prepare(&format!(
            "SELECT {MSG_COLS} FROM {MSG_FROM} WHERE m.peer=? AND m.mine=1 AND m.status='wait'
             AND (f.state IS NULL OR f.state='offer') ORDER BY m.n"
        ))?;
        let rows = q.query_map([peer], message)?;
        rows.collect()
    }

    pub fn delivered(&self, peer: &str, uid: &str) -> Db<()> {
        self.db()
            .execute("UPDATE messages SET status='sent' WHERE peer=? AND mine=1 AND uid=? AND status='wait'", [peer, uid])
            .map(drop)
    }

    pub fn read_by_peer(&self, peer: &str, uid: &str) -> Db<()> {
        self.db().execute("UPDATE messages SET status='read' WHERE peer=? AND mine=1 AND uid=?", [peer, uid]).map(drop)
    }

    /// Menandai semua pesan masuk sudah dibaca. Mengembalikan true jika ada yang berubah.
    pub fn mark_seen(&self, peer: &str) -> Db<bool> {
        self.db()
            .execute("UPDATE messages SET status='seen' WHERE peer=? AND mine=0 AND status='new'", [peer])
            .map(|n| n > 0)
    }

    /// Pesan yang sudah dibaca tetapi pengirimnya belum diberi tahu.
    pub fn unsent_receipts(&self, peer: &str) -> Db<Vec<String>> {
        let db = self.db();
        let mut q = db.prepare("SELECT uid FROM messages WHERE peer=? AND mine=0 AND status='seen'")?;
        let rows = q.query_map([peer], |r| r.get(0))?;
        rows.collect()
    }

    pub fn receipt_sent(&self, peer: &str, uid: &str) -> Db<()> {
        self.db().execute("UPDATE messages SET status='done' WHERE peer=? AND mine=0 AND uid=?", [peer, uid]).map(drop)
    }

    /* ---------- File ---------- */

    /// Menyimpan pesan beserta filenya sekaligus. false jika sudah pernah ada.
    pub fn add_file(&self, m: &Message, f: &FileRec) -> Db<bool> {
        let mut db = self.db();
        let t = db.transaction()?;
        let fresh = t.execute(
            "INSERT OR IGNORE INTO messages(peer, uid, mine, text, ts, status) VALUES(?,?,?,?,?,?)",
            params![f.peer, m.uid, m.me, m.text, m.ts, m.status],
        )? > 0;
        if fresh {
            t.execute(
                "INSERT INTO files(peer, mine, uid, name, size, path, state, ts) VALUES(?,?,?,?,?,?,?,?)",
                params![f.peer, f.me, f.uid, f.name, f.size as i64, f.path, f.state, m.ts],
            )?;
        }
        t.commit()?;
        Ok(fresh)
    }

    pub fn file(&self, peer: &str, me: bool, uid: &str) -> Db<Option<FileRec>> {
        self.db()
            .query_row(
                &format!("SELECT {FILE_COLS} FROM files WHERE peer=? AND mine=? AND uid=?"),
                params![peer, me, uid],
                file_rec,
            )
            .optional()
    }

    /// 200 file terakhir, dari yang paling baru.
    pub fn files(&self) -> Db<Vec<FileRec>> {
        let db = self.db();
        let mut q = db.prepare(&format!("SELECT {FILE_COLS} FROM files ORDER BY ts DESC LIMIT 200"))?;
        let rows = q.query_map([], file_rec)?;
        rows.collect()
    }

    /// Mengubah status kiriman yang belum berakhir. false jika sudah berakhir.
    pub fn set_state(&self, peer: &str, me: bool, uid: &str, state: &str) -> Db<bool> {
        self.db()
            .execute(
                "UPDATE files SET state=? WHERE peer=? AND mine=? AND uid=? AND state IN('offer','active','paused')",
                params![state, peer, me, uid],
            )
            .map(|n| n > 0)
    }

    pub fn close(&self, peer: &str, me: bool, uid: &str, state: &str) -> Db<bool> {
        self.set_state(peer, me, uid, state)
    }

    pub fn pause(&self, peer: &str, me: bool, uid: &str) -> Db<bool> {
        self.set_state(peer, me, uid, "paused")
    }

    pub fn pause_outgoing(&self, peer: &str) -> Db<()> {
        self.db().execute("UPDATE files SET state='paused' WHERE peer=? AND mine=1 AND state='active'", [peer]).map(drop)
    }

    pub fn set_path(&self, peer: &str, me: bool, uid: &str, path: &str) -> Db<()> {
        self.db().execute("UPDATE files SET path=? WHERE peer=? AND mine=? AND uid=?", params![path, peer, me, uid]).map(drop)
    }

    pub fn set_told(&self, peer: &str, me: bool, uid: &str, told: bool) -> Db<()> {
        self.db().execute("UPDATE files SET told=? WHERE peer=? AND mine=? AND uid=?", params![told, peer, me, uid]).map(drop)
    }

    pub fn untold(&self, peer: &str) -> Db<Vec<FileRec>> {
        let db = self.db();
        let mut q = db.prepare(&format!("SELECT {FILE_COLS} FROM files WHERE peer=? AND told=0"))?;
        let rows = q.query_map([peer], file_rec)?;
        rows.collect()
    }

    pub fn paused_incoming(&self, peer: &str) -> Db<Vec<String>> {
        let db = self.db();
        let mut q = db.prepare("SELECT uid FROM files WHERE peer=? AND mine=0 AND state='paused' ORDER BY ts")?;
        let rows = q.query_map([peer], |r| r.get(0))?;
        rows.collect()
    }

    pub fn add_call(&self, c: &Call) -> Db<()> {
        self.db()
            .execute(
                "INSERT INTO calls(peer, out, result, ts, secs, video) VALUES(?,?,?,?,?,?)",
                params![c.peer, c.out, c.result, c.ts, c.secs, c.video],
            )
            .map(drop)
    }

    /// 100 panggilan terakhir, dari yang paling baru.
    pub fn calls(&self) -> Db<Vec<Call>> {
        let db = self.db();
        let mut q = db.prepare("SELECT peer, out, result, ts, secs, video FROM calls ORDER BY n DESC LIMIT 100")?;
        let rows = q.query_map([], |r| {
            Ok(Call { peer: r.get(0)?, out: r.get(1)?, result: r.get(2)?, ts: r.get(3)?, secs: r.get(4)?, video: r.get(5)? })
        })?;
        rows.collect()
    }

    pub fn contacts(&self) -> Db<Vec<Contact>> {
        let db = self.db();
        let mut q = db.prepare("SELECT id, name, pc, ip, last_seen, photo FROM contacts ORDER BY name COLLATE NOCASE")?;
        let mut list = q
            .query_map([], |r| {
                Ok(Contact {
                    id: r.get(0)?, name: r.get(1)?, pc: r.get(2)?, ip: r.get(3)?, last_seen: r.get(4)?, photo: r.get(5)?,
                    song: String::new(), online: false, unread: 0, order: 0, last: None,
                })
            })?
            .collect::<Db<Vec<_>>>()?;
        for c in &mut list {
            (c.last, c.order, c.unread) = summary(&db, &c.id)?;
        }
        Ok(list)
    }

    /* ---------- Grup ---------- */

    pub fn group(&self, id: &str) -> Db<Option<Group>> {
        load_group(&self.db(), id)
    }

    /// Grup yang terlihat di daftar chat.
    pub fn groups(&self) -> Db<Vec<Group>> {
        let db = self.db();
        let mut list = load_groups(&db, "SELECT id FROM groups WHERE state<>'left' ORDER BY name COLLATE NOCASE", "")?;
        for g in &mut list {
            (g.last, g.order, g.unread) = summary(&db, &g.id)?;
        }
        Ok(list)
    }

    /// Menyimpan daftar anggota, siapa yang perlu diberi tahu, dan catatannya sekaligus.
    /// `reset` melupakan pemberitahuan lama: daftar ini datang dari pengelola lain.
    pub fn save_group(&self, g: &Group, tell: &[String], reset: bool, notes: &[String], now: i64) -> Db<()> {
        let mut db = self.db();
        let t = db.transaction()?;
        t.execute("INSERT OR REPLACE INTO groups(id, name, owner, rev, state, leave_to) VALUES(?,?,?,?,?,?)",
            params![g.id, g.name, g.owner, g.rev, g.state, g.leave_to])?;
        t.execute("DELETE FROM group_members WHERE gid=?", [&g.id])?;
        for (i, m) in g.members.iter().enumerate() {
            t.execute("INSERT INTO group_members(gid, id, name, pos) VALUES(?,?,?,?)", params![g.id, m.id, m.name, i as i64])?;
        }
        if reset {
            t.execute("DELETE FROM group_tell WHERE gid=?", [&g.id])?;
        }
        for id in tell {
            t.execute("INSERT OR IGNORE INTO group_tell(gid, member) VALUES(?,?)", [&g.id, id])?;
        }
        // Pesan yang belum sampai tidak lagi dikirim ke bekas anggota, atau oleh bekas anggota.
        t.execute(
            "DELETE FROM group_out WHERE gid=?1 AND state='wait'
             AND (?2<>'in' OR member NOT IN (SELECT id FROM group_members WHERE gid=?1))",
            [&g.id, &g.state],
        )?;
        for text in notes {
            t.execute("INSERT INTO messages(peer, uid, mine, text, ts, status) VALUES(?,?,1,?,?,'note')",
                params![g.id, uuid::Uuid::new_v4().to_string(), text, now])?;
        }
        t.commit()
    }

    /// Grup yang daftar terbarunya belum diterima orang ini.
    pub fn groups_to_tell(&self, member: &str) -> Db<Vec<Group>> {
        load_groups(&self.db(), "SELECT gid FROM group_tell WHERE member=?1", member)
    }

    pub fn group_told(&self, group: &str, member: &str, rev: i64) -> Db<()> {
        self.db()
            .execute(
                "DELETE FROM group_tell WHERE gid=?1 AND member=?2 AND (SELECT rev FROM groups WHERE id=?1)<=?3",
                params![group, member, rev],
            )
            .map(drop)
    }

    pub fn groups_leaving(&self, owner: &str) -> Db<Vec<String>> {
        let db = self.db();
        let mut q = db.prepare("SELECT id FROM groups WHERE leave_to=?")?;
        let rows = q.query_map([owner], |r| r.get(0))?;
        rows.collect()
    }

    pub fn add_group_message(&self, group: &str, m: &Message, to: &[String]) -> Db<()> {
        let mut db = self.db();
        let t = db.transaction()?;
        t.execute("INSERT INTO messages(peer, uid, mine, text, ts, status) VALUES(?,?,1,?,?,?)",
            params![group, m.uid, m.text, m.ts, m.status])?;
        for id in to {
            t.execute("INSERT INTO group_out(gid, uid, member, state) VALUES(?,?,?,'wait')", [group, &m.uid, id])?;
        }
        t.commit()
    }

    /// Pesan grup dari PC ini yang belum diterima orang ini: (grup, pesan).
    pub fn group_waiting(&self, member: &str) -> Db<Vec<(String, Message)>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT m.peer, m.uid, m.text, m.ts FROM group_out o JOIN messages m ON m.peer=o.gid AND m.mine=1 AND m.uid=o.uid
             WHERE o.member=? AND o.state='wait' ORDER BY m.n",
        )?;
        let rows = q.query_map([member], |r| Ok((r.get(0)?, Message::new(r.get(1)?, true, r.get(2)?, r.get(3)?, "sent"))))?;
        rows.collect()
    }

    pub fn group_got(&self, group: &str, uid: &str, member: &str) -> Db<()> {
        self.db()
            .execute("UPDATE group_out SET state='sent' WHERE gid=? AND uid=? AND member=? AND state='wait'", [group, uid, member])
            .map(drop)
    }

    pub fn group_read(&self, group: &str, uid: &str, member: &str) -> Db<()> {
        self.db().execute("UPDATE group_out SET state='read' WHERE gid=? AND uid=? AND member=?", [group, uid, member]).map(drop)
    }

    pub fn tallies(&self, group: &str) -> Db<HashMap<String, Tally>> {
        let db = self.db();
        let mut q = db.prepare("SELECT uid, SUM(state<>'wait'), SUM(state='read'), COUNT(*) FROM group_out WHERE gid=? GROUP BY uid")?;
        let rows = q.query_map([group], |r| Ok((r.get(0)?, Tally { got: r.get(1)?, read: r.get(2)?, total: r.get(3)? })))?;
        rows.collect()
    }

    /// Pesan grup yang sudah dibaca tetapi pengirimnya belum diberi tahu: (grup, uid, pengirim).
    pub fn group_receipts(&self, group_or_sender: &str) -> Db<Vec<(String, String, String)>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT peer, uid, sender FROM messages WHERE mine=0 AND status='seen' AND sender<>'' AND (peer=?1 OR sender=?1)",
        )?;
        let rows = q.query_map([group_or_sender], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect()
    }
}

/// Pesan terakhir, urutannya, dan jumlah yang belum dibaca di satu percakapan.
fn summary(db: &Connection, peer: &str) -> Db<(Option<Message>, i64, i64)> {
    let last = db
        .prepare_cached(&format!("SELECT {MSG_COLS}, m.n FROM {MSG_FROM} WHERE m.peer=? ORDER BY m.n DESC LIMIT 1"))?
        .query_row([peer], |r| Ok((message(r)?, r.get(8)?)))
        .optional()?;
    let unread = db
        .prepare_cached("SELECT COUNT(*) FROM messages WHERE peer=? AND mine=0 AND status='new'")?
        .query_row([peer], |r| r.get(0))?;
    let (last, order) = last.map_or((None, 0), |(m, n)| (Some(m), n));
    Ok((last, order, unread))
}

fn load_group(db: &Connection, id: &str) -> Db<Option<Group>> {
    let g = db
        .query_row("SELECT id, name, owner, rev, state, leave_to FROM groups WHERE id=?", [id], |r| {
            Ok(Group {
                id: r.get(0)?, name: r.get(1)?, owner: r.get(2)?, rev: r.get(3)?, state: r.get(4)?, leave_to: r.get(5)?,
                ..Default::default()
            })
        })
        .optional()?;
    let Some(mut g) = g else { return Ok(None) };
    let mut q = db.prepare_cached("SELECT id, name FROM group_members WHERE gid=? ORDER BY pos")?;
    g.members = q.query_map([id], |r| Ok(Member { id: r.get(0)?, name: r.get(1)? }))?.collect::<Db<_>>()?;
    Ok(Some(g))
}

/// `ids` adalah kueri yang menghasilkan ID grup. `arg` dipakai jika kuerinya punya ?1.
fn load_groups(db: &Connection, ids: &str, arg: &str) -> Db<Vec<Group>> {
    let mut q = db.prepare(ids)?;
    let args: &[&str] = if q.parameter_count() == 0 { &[] } else { &[arg] };
    let ids = q.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(0))?.collect::<Db<Vec<_>>>()?;
    ids.iter().filter_map(|id| load_group(db, id).transpose()).collect()
}
