//! Penyimpanan lokal (SQLite): identitas, kontak, dan pesan.
//!
//! Status pesan keluar : wait (belum diterima) -> sent (diterima) -> read (dibaca)
//! Status pesan masuk  : new (belum dibaca) -> seen (dibaca, tanda baca belum dikirim) -> done

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{path::Path, sync::Mutex};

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
}

#[derive(Serialize, Clone, Debug)]
pub struct FileInfo {
    pub size: u64,
    pub state: String,
}

impl Message {
    pub fn new(uid: String, me: bool, text: String, ts: i64, status: &str) -> Self {
        Message { uid, me, text, ts, status: status.into(), file: None }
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

const MSG_COLS: &str = "m.uid, m.mine, m.text, m.ts, m.status, f.size, f.state";
const MSG_FROM: &str = "messages m LEFT JOIN files f ON f.peer=m.peer AND f.mine=m.mine AND f.uid=m.uid";

fn message(r: &rusqlite::Row) -> Db<Message> {
    let size: Option<i64> = r.get(5)?;
    let file = match size {
        Some(n) => Some(FileInfo { size: n as u64, state: r.get(6)? }),
        None => None,
    };
    Ok(Message { uid: r.get(0)?, me: r.get(1)?, text: r.get(2)?, ts: r.get(3)?, status: r.get(4)?, file })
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
             UPDATE files SET state='paused' WHERE state='active';
             CREATE INDEX IF NOT EXISTS messages_peer ON messages(peer, n);",
        )?;
        // Database dari versi sebelum ada video call.
        if c.prepare("SELECT video FROM calls").is_err() {
            c.execute_batch("ALTER TABLE calls ADD COLUMN video INTEGER NOT NULL DEFAULT 0")?;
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
                "INSERT INTO contacts VALUES(?1,?2,?3,?4,?5)
                 ON CONFLICT(id) DO UPDATE SET name=?2, pc=?3, ip=?4, last_seen=?5",
                params![id, name, pc, ip, now],
            )
            .map(drop)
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
                "INSERT OR IGNORE INTO messages(peer, uid, mine, text, ts, status) VALUES(?,?,?,?,?,?)",
                params![peer, m.uid, m.me, m.text, m.ts, m.status],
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
        let mut q = db.prepare("SELECT id, name, pc, ip, last_seen FROM contacts ORDER BY name COLLATE NOCASE")?;
        let mut list = q
            .query_map([], |r| {
                Ok(Contact {
                    id: r.get(0)?, name: r.get(1)?, pc: r.get(2)?, ip: r.get(3)?, last_seen: r.get(4)?,
                    online: false, unread: 0, order: 0, last: None,
                })
            })?
            .collect::<Db<Vec<_>>>()?;
        let mut last = db.prepare(&format!("SELECT {MSG_COLS}, m.n FROM {MSG_FROM} WHERE m.peer=? ORDER BY m.n DESC LIMIT 1"))?;
        let mut unread = db.prepare("SELECT COUNT(*) FROM messages WHERE peer=? AND mine=0 AND status='new'")?;
        for c in &mut list {
            if let Some((m, n)) = last.query_row([&c.id], |r| Ok((message(r)?, r.get(7)?))).optional()? {
                c.last = Some(m);
                c.order = n;
            }
            c.unread = unread.query_row([&c.id], |r| r.get(0))?;
        }
        Ok(list)
    }
}
