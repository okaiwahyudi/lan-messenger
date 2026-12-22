//! Mesin jaringan: menemukan PC lain, menjaga koneksi, dan mengantar pesan.
//!
//! Siaran UDP hanya memberi tahu "ID ini ada di alamat ini". Seseorang baru
//! dianggap online setelah jabat tangan membuktikan ID-nya.

use crate::{
    files::Transfers,
    groups::is_group,
    link::{self, handshake, Out, Res, Wire},
    store::{Call, Contact, FileRec, Group, Member, Message, Store},
    upstream,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket as StdUdp},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::{TcpListener, TcpStream, UdpSocket},
    sync::mpsc,
    time::{interval, sleep, timeout},
};

pub const UDP_PORT: u16 = 47800;
pub const TCP_PORT: u16 = 47801;
pub const MAX_TEXT: usize = 4000;
const MAX_NAME: usize = 40;

const BEACON_EVERY: Duration = Duration::from_secs(3);
/// Jeda bertanya ke jaringan di atas router sendiri.
const ASK_EVERY: Duration = Duration::from_secs(60);
const PING_EVERY: Duration = Duration::from_secs(5);
/// Tanpa kabar selama ini, koneksi dianggap putus.
const SILENCE: Duration = Duration::from_secs(16);
const REDIAL: Duration = Duration::from_secs(5);

pub enum Event {
    /// Ada data yang berubah. Tampilan perlu mengambil ulang.
    Changed,
    /// `peer` boleh orang atau grup. `remind`: diingatkan jika terlalu lama belum dibalas.
    NewMessage { peer: String, name: String, text: String, remind: bool },
    Call(CallSignal),
    Progress { peer: String, uid: String, me: bool, done: u64 },
}

#[derive(Serialize, Clone, Debug)]
pub struct CallSignal {
    pub from: String,
    pub call: String,
    pub kind: String,
    pub data: String,
    /// Benar hanya jika penelepon adalah PC utama yang dipilih di PC ini.
    pub auto: bool,
}

const CALL_KINDS: [&str; 7] = ["offer", "answer", "reject", "busy", "end", "mic", "video"];
const MAX_SDP: usize = 30_000;

struct Conn {
    no: u64,
    ip: IpAddr,
    tx: mpsc::UnboundedSender<Wire>,
}

/// Koneksi yang sedang membawa sebuah pesan masuk.
pub(crate) struct Link {
    no: u64,
    ip: IpAddr,
    tx: mpsc::UnboundedSender<Wire>,
    /// Jalur lambat untuk isi file. Chat dan sinyal telepon selalu didahulukan.
    pub(crate) bulk: mpsc::Sender<Out>,
}

impl Link {
    pub(crate) fn reply(&self, m: Wire) {
        let _ = self.tx.send(m);
    }
}

#[derive(Serialize, Deserialize)]
struct Beacon {
    app: String,
    id: String,
    port: u16,
    /// Kosong untuk siaran biasa. Versi 0.4.1 ke bawah mengabaikan isinya.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    kind: String,
}

/// Pertanyaan dari balik router lain. Penanya tidak bisa dihubungi, jadi cukup dijawab.
const ASK: &str = "ask";
/// Jawabannya. Penanya yang membuka koneksi.
const HERE: &str = "here";

#[derive(Serialize)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub pc: String,
    pub ip: String,
    /// ID PC yang panggilannya tersambung otomatis. Kosong berarti tidak ada.
    pub main_pc: String,
    pub folder: String,
    /// Notifikasi Windows: full, name, atau off.
    pub notify: String,
    /// Menit sebelum aplikasi terbuka karena pesan belum dibalas. 0 berarti mati.
    pub remind: u64,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub me: Me,
    pub people: Vec<Contact>,
    pub groups: Vec<Group>,
}

pub struct Node {
    pub id: String,
    key: Vec<u8>,
    port: u16,
    pub(crate) store: Store,
    pub(crate) transfers: Transfers,
    pub(crate) downloads: PathBuf,
    /// Hanya satu perubahan grup pada satu waktu.
    pub(crate) groups: Mutex<()>,
    conns: Mutex<HashMap<String, Vec<Conn>>>,
    dialed: Mutex<HashMap<SocketAddr, Instant>>,
    heard: Mutex<HashMap<String, Instant>>,
    next: AtomicU64,
    pub(crate) notify: Box<dyn Fn(Event) + Send + Sync>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| "PC".into())
}

pub(crate) fn clean(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    s.trim().to_string()
}

/// IP yang dipakai Windows untuk keluar ke jaringan. Tidak mengirim paket apa pun.
fn local_ip() -> String {
    StdUdp::bind("0.0.0.0:0")
        .and_then(|s| s.connect("10.255.255.255:1").and_then(|_| s.local_addr()))
        .map_or_else(|_| "-".into(), |a| a.ip().to_string())
}

impl Node {
    /// `bind` dan `discover` hanya dibedakan oleh pengujian otomatis.
    pub async fn start(
        dir: &Path,
        bind: Ipv4Addr,
        discover: bool,
        downloads: PathBuf,
        notify: impl Fn(Event) + Send + Sync + 'static,
    ) -> Res<Arc<Node>> {
        std::fs::create_dir_all(dir)?;
        let store = Store::open(&dir.join("messenger.db"))?;
        let saved = store.get("key")?.zip(store.get("id")?).and_then(|(k, id)| Some((link::unhex(&k)?, id)));
        let (key, id) = match saved {
            Some(v) => v,
            None => {
                let (secret, public) = link::new_keys()?;
                store.set("key", &link::hex(&secret))?;
                store.set("id", &link::hex(&public))?;
                (secret, link::hex(&public))
            }
        };
        // Port tetap supaya "hubungkan lewat IP" bisa bekerja. Jika terpakai, ambil port bebas.
        let listener = match TcpListener::bind((bind, if discover { TCP_PORT } else { 0 })).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind((bind, 0)).await?,
        };
        let node = Arc::new(Node {
            id,
            key,
            port: listener.local_addr()?.port(),
            store,
            transfers: Default::default(),
            downloads,
            groups: Default::default(),
            conns: Default::default(),
            dialed: Default::default(),
            heard: Default::default(),
            next: AtomicU64::new(0),
            notify: Box::new(notify),
        });
        tokio::spawn(node.clone().accept(listener));
        if discover {
            let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
            s.set_reuse_address(true)?;
            s.set_broadcast(true)?;
            s.set_nonblocking(true)?;
            s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, UDP_PORT)).into())?;
            let udp = Arc::new(UdpSocket::from_std(s.into())?);
            tokio::spawn(node.clone().announce(udp.clone()));
            tokio::spawn(node.clone().ask_upstream(udp.clone()));
            tokio::spawn(node.clone().listen(udp));
        }
        Ok(node)
    }

    /* ---------- Menemukan PC lain ---------- */

    fn beacon(&self, kind: &str) -> Vec<u8> {
        serde_json::to_vec(&Beacon { app: "lan-messenger".into(), id: self.id.clone(), port: self.port, kind: kind.into() }).unwrap()
    }

    /// PC di balik router lain bisa menghubungi jaringan di atasnya, tetapi tidak sebaliknya.
    async fn ask_upstream(self: Arc<Self>, udp: Arc<UdpSocket>) {
        let mut tick = interval(ASK_EVERY);
        loop {
            tick.tick().await;
            let own: Vec<_> = if_addrs::get_if_addrs().unwrap_or_default().iter()
                .filter_map(|i| match i.ip() { IpAddr::V4(ip) => Some(ip), _ => None }).collect();
            let hosts = tokio::task::spawn_blocking(move || upstream::find(&own)).await.unwrap_or_default();
            self.ask(&udp, hosts.into_iter().map(|ip| (ip, UDP_PORT).into())).await;
        }
    }

    async fn ask(&self, udp: &UdpSocket, to: impl Iterator<Item = SocketAddr>) {
        let data = self.beacon(ASK);
        for (i, addr) in to.enumerate() {
            let _ = udp.send_to(&data, addr).await;
            // Sedikit demi sedikit, supaya router kecil tidak kewalahan.
            if i % 8 == 7 {
                sleep(Duration::from_millis(30)).await;
            }
        }
    }

    async fn announce(self: Arc<Self>, udp: Arc<UdpSocket>) {
        let data = self.beacon("");
        let mut tick = interval(BEACON_EVERY);
        loop {
            tick.tick().await;
            let _ = udp.send_to(&data, (Ipv4Addr::BROADCAST, UDP_PORT)).await;
            // Kirim lewat setiap kartu jaringan (LAN dan WiFi), bukan hanya yang utama.
            for i in if_addrs::get_if_addrs().unwrap_or_default() {
                if let if_addrs::IfAddr::V4(if_addrs::Ifv4Addr { broadcast: Some(b), .. }) = i.addr {
                    let _ = udp.send_to(&data, (b, UDP_PORT)).await;
                }
            }
            for ip in self.store.ips().unwrap_or_default() {
                if let Ok(ip) = ip.parse::<IpAddr>() {
                    if !self.connected_ip(ip) {
                        self.dial_later((ip, TCP_PORT).into(), None);
                    }
                }
            }
        }
    }

    async fn listen(self: Arc<Self>, udp: Arc<UdpSocket>) {
        let mut buf = [0; 1024];
        loop {
            let (n, from) = match udp.recv_from(&mut buf).await {
                Ok(got) => got,
                // Windows melaporkan alamat yang tidak punya aplikasi ini sebagai galat di sini.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
                Err(_) => {
                    sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
            let Ok(b) = serde_json::from_slice::<Beacon>(&buf[..n]) else { continue };
            if b.app != "lan-messenger" || b.id == self.id || b.id.len() != 64 {
                continue;
            }
            if b.kind == ASK {
                let _ = udp.send_to(&self.beacon(HERE), from).await;
                continue;
            }
            if self.online(&b.id) {
                continue;
            }
            if b.kind == HERE {
                self.dial_later((from.ip(), b.port).into(), Some(b.id));
                continue;
            }
            // ID yang lebih kecil menelepon dulu supaya tidak terbentuk dua koneksi.
            // Yang lain menyusul jika setelah beberapa detik belum tersambung.
            let waited = {
                let mut heard = self.heard.lock().unwrap();
                if heard.len() > 2000 {
                    heard.clear();
                }
                heard.entry(b.id.clone()).or_insert_with(Instant::now).elapsed()
            };
            if self.id < b.id || waited > Duration::from_secs(6) {
                self.dial_later((from.ip(), b.port).into(), Some(b.id));
            }
        }
    }

    fn dial_later(self: &Arc<Self>, addr: SocketAddr, expect: Option<String>) {
        {
            let mut d = self.dialed.lock().unwrap();
            if d.get(&addr).is_some_and(|t| t.elapsed() < REDIAL) {
                return;
            }
            d.retain(|_, t| t.elapsed() < REDIAL);
            d.insert(addr, Instant::now());
        }
        let me = self.clone();
        tokio::spawn(async move {
            let _ = me.dial(addr, expect).await;
        });
    }

    pub async fn dial(self: &Arc<Self>, addr: SocketAddr, expect: Option<String>) -> Res<String> {
        let stream = timeout(Duration::from_secs(4), TcpStream::connect(addr)).await??;
        let (id, r, w) = handshake(stream, &self.key, true).await?;
        if id == self.id {
            return Err("Itu alamat PC ini sendiri.".into());
        }
        if expect.is_some_and(|e| e != id) {
            return Err("Identitas PC tidak cocok.".into());
        }
        tokio::spawn(self.clone().session(id.clone(), addr.ip(), r, w));
        Ok(id)
    }

    pub async fn add_ip(self: &Arc<Self>, ip: &str) -> Result<(), String> {
        let ip: Ipv4Addr = ip.trim().parse().map_err(|_| "Alamat IP belum benar. Contoh: 192.168.1.50")?;
        match self.dial((ip, TCP_PORT).into(), None).await {
            Ok(_) => self.store.add_ip(&ip.to_string()).map_err(|e| e.to_string()),
            Err(e) if e.to_string().starts_with("Itu alamat") => Err(e.to_string()),
            Err(_) => Err(format!("{ip} tidak menjawab. Pastikan aplikasinya terbuka di PC itu dan diizinkan Windows Firewall.")),
        }
    }

    async fn accept(self: Arc<Self>, listener: TcpListener) {
        loop {
            let Ok((stream, addr)) = listener.accept().await else {
                sleep(Duration::from_millis(200)).await;
                continue;
            };
            let me = self.clone();
            tokio::spawn(async move {
                if let Ok((id, r, w)) = handshake(stream, &me.key, false).await {
                    if id != me.id {
                        me.session(id, addr.ip(), r, w).await;
                    }
                }
            });
        }
    }

    /* ---------- Koneksi ---------- */

    fn hello(&self) -> Wire {
        Wire::Hello { name: self.name(), pc: env("COMPUTERNAME") }
    }

    async fn session(self: Arc<Self>, id: String, ip: IpAddr, mut r: link::Reader, mut w: link::Writer) {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (bulk, mut bulk_rx) = mpsc::channel(8);
        let _ = tx.send(self.hello());
        tokio::spawn(async move {
            let mut ping = interval(PING_EVERY);
            loop {
                let m = tokio::select! {
                    biased;
                    m = rx.recv() => match m { Some(m) => Out::Wire(m), None => break },
                    _ = ping.tick() => Out::Wire(Wire::Ping),
                    Some(m) = bulk_rx.recv() => m,
                };
                if !matches!(timeout(SILENCE, w.send(&m)).await, Ok(Ok(()))) {
                    break;
                }
            }
        });

        let no = self.next.fetch_add(1, Ordering::Relaxed);
        let link = Link { no, ip, tx, bulk };
        let mut joined = false;
        while let Ok(Ok(m)) = timeout(SILENCE, r.recv()).await {
            let m = match m {
                Out::Wire(m) => m,
                Out::Chunk { uid, offset, data } if joined => {
                    self.on_chunk(&id, no, uid, offset, &data);
                    continue;
                }
                Out::Chunk { .. } => break,
            };
            // Perkenalan harus datang sebelum isi lainnya.
            if !joined && !matches!(m, Wire::Hello { .. } | Wire::Ping) {
                break;
            }
            let hello = matches!(m, Wire::Hello { .. });
            if self.handle(&id, m, &link).is_err() {
                break;
            }
            if hello && !joined {
                joined = true;
                self.conns.lock().unwrap().entry(id.clone()).or_default().push(Conn { no, ip, tx: link.tx.clone() });
                // Diulang karena nama bisa saja diganti selama koneksi ini dibuat.
                let _ = link.tx.send(self.hello());
                self.flush(&id);
                (self.notify)(Event::Changed);
            }
        }

        if joined {
            let mut conns = self.conns.lock().unwrap();
            if let Some(list) = conns.get_mut(&id) {
                list.retain(|c| c.no != no);
                if list.is_empty() {
                    conns.remove(&id);
                }
            }
            drop(conns);
            self.conn_lost(&id, no);
            self.heard.lock().unwrap().remove(&id);
            let _ = self.store.seen_now(&id, now());
            (self.notify)(Event::Changed);
        }
    }

    fn handle(self: &Arc<Self>, from: &str, m: Wire, link: &Link) -> Res<()> {
        match m {
            Wire::Ping | Wire::Unknown => return Ok(()),
            Wire::Call { call, kind, data } => {
                if call.len() > 64 || !CALL_KINDS.contains(&kind.as_str()) || data.len() > MAX_SDP {
                    return Err("sinyal panggilan tidak sah".into());
                }
                // `from` sudah dibuktikan oleh jabat tangan, jadi tidak bisa dipalsukan.
                let auto = kind == "offer" && self.main_pc() == from;
                (self.notify)(Event::Call(CallSignal { from: from.into(), call, kind, data, auto }));
                return Ok(());
            }
            Wire::Hello { name, pc } => {
                let name = Some(clean(&name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Tanpa nama".into());
                self.store.save_contact(from, &name, &clean(&pc), &link.ip.to_string(), now())?;
            }
            Wire::Msg { uid, text, ts } => {
                if uid.len() > 64 || text.chars().count() > MAX_TEXT {
                    return Err("pesan tidak sah".into());
                }
                let m = Message::new(uid.clone(), false, text.clone(), ts.min(now()), "new");
                let fresh = self.store.add_message(from, &m)?;
                let _ = link.tx.send(Wire::Ack { uid });
                if fresh {
                    self.new_message(from, text);
                }
            }
            Wire::File { uid, name, size, ts } => {
                let fresh = self.on_offer(from, &uid, &name, size, ts)?;
                let _ = link.tx.send(Wire::Ack { uid });
                if fresh {
                    self.new_message(from, format!("Mengirim file: {}", crate::files::safe_name(&name)));
                }
            }
            Wire::Get { uid, offset } => self.on_get(from, uid, offset, link)?,
            Wire::Sum { uid, hash } => self.on_sum(from, link.no, uid, hash),
            Wire::Got { uid } => drop(self.store.close(from, true, &uid, "done")?),
            Wire::Stop { uid, reason, sender } => self.on_stop(from, &uid, &reason, sender),
            Wire::Ack { uid } => self.store.delivered(from, &uid)?,
            Wire::Read { uid } => self.store.read_by_peer(from, &uid)?,
            Wire::Group { id, name, owner, rev, members } => {
                let members = members.into_iter().map(|(id, name)| Member { id, name: clean(&name) }).collect();
                self.on_group(from, Group { id, name: clean(&name), owner, rev, members, ..Default::default() }, link)?
            }
            Wire::GroupHave { group, rev } => self.store.group_told(&group, from, rev)?,
            Wire::GroupLeave { group } => self.on_group_leave(from, &group)?,
            Wire::GroupSync => {
                self.flush_groups(from);
                return Ok(());
            }
            Wire::GroupMsg { group, uid, text, ts } => self.on_group_msg(from, group, uid, text, ts, link)?,
            Wire::GroupGot { group, uid } => self.store.group_got(&group, &uid, from)?,
            Wire::GroupRead { group, uid } => self.store.group_read(&group, &uid, from)?,
        }
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn online(&self, id: &str) -> bool {
        self.conns.lock().unwrap().contains_key(id)
    }

    fn connected_ip(&self, ip: IpAddr) -> bool {
        self.conns.lock().unwrap().values().flatten().any(|c| c.ip == ip)
    }

    /// Mengirim lewat koneksi terbaru. Mengembalikan nomor koneksinya, atau None jika offline.
    pub(crate) fn post(&self, id: &str, m: Wire) -> Option<u64> {
        let conns = self.conns.lock().unwrap();
        let c = conns.get(id)?.last()?;
        c.tx.send(m).ok().map(|_| c.no)
    }

    /// Mengirim pesan yang tertunda. Penerima membuang kiriman ganda berdasarkan uid.
    fn flush(&self, id: &str) {
        for m in self.store.waiting(id).unwrap_or_default() {
            self.post(id, match m.file {
                Some(f) => Wire::File { uid: m.uid, name: m.text, size: f.size, ts: m.ts },
                None => Wire::Msg { uid: m.uid, text: m.text, ts: m.ts },
            });
        }
        self.send_receipts(id);
        self.resume_files(id);
        self.flush_groups(id);
    }

    fn send_receipts(&self, id: &str) {
        for uid in self.store.unsent_receipts(id).unwrap_or_default() {
            if self.post(id, Wire::Read { uid: uid.clone() }).is_some() {
                let _ = self.store.receipt_sent(id, &uid);
            }
        }
    }

    /* ---------- Dipakai oleh tampilan ---------- */

    pub fn name(&self) -> String {
        self.store.get("name").ok().flatten().unwrap_or_else(|| clean(&env("USERNAME")))
    }

    pub fn set_name(&self, name: &str) -> Result<(), String> {
        let name = clean(name);
        if name.is_empty() {
            return Err("Nama tidak boleh kosong.".into());
        }
        self.store.set("name", &name).map_err(|e| e.to_string())?;
        let ids: Vec<String> = self.conns.lock().unwrap().keys().cloned().collect();
        for id in ids {
            self.post(&id, self.hello());
        }
        (self.notify)(Event::Changed);
        Ok(())
    }

    fn new_message(&self, from: &str, text: String) {
        let name = self.store.contact_name(from).ok().flatten().unwrap_or_default();
        (self.notify)(Event::NewMessage { peer: from.into(), name, text, remind: true });
    }

    pub fn notify_mode(&self) -> String {
        self.store.get("notify").ok().flatten().unwrap_or_else(|| "full".into())
    }

    /// Benar hanya pada panggilan pertama untuk `key`, juga setelah aplikasi dibuka ulang.
    pub fn once(&self, key: &str) -> bool {
        matches!(self.store.get(key), Ok(None)) && self.store.set(key, "1").is_ok()
    }

    /// Aplikasi akan dibuka lagi oleh Setup, dan jendelanya harus tampil.
    pub fn set_reopen(&self, on: bool) {
        let _ = self.store.set("reopen", if on { "1" } else { "0" });
    }

    pub fn take_reopen(&self) -> bool {
        let on = self.store.get("reopen").ok().flatten().as_deref() == Some("1");
        if on {
            self.set_reopen(false);
        }
        on
    }

    pub fn remind(&self) -> u64 {
        self.store.get("remind").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(15)
    }

    pub fn set_remind(&self, minutes: u64) -> Result<(), String> {
        self.store.set("remind", &minutes.min(24 * 60).to_string()).map_err(|e| e.to_string())?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn set_notify_mode(&self, mode: &str) -> Result<(), String> {
        if !["full", "name", "off"].contains(&mode) {
            return Err("Pilihan notifikasi tidak dikenal.".into());
        }
        self.store.set("notify", mode).map_err(|e| e.to_string())?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn main_pc(&self) -> String {
        self.store.get("main_pc").ok().flatten().unwrap_or_default()
    }

    pub fn set_main_pc(&self, id: &str) -> Result<(), String> {
        if !id.is_empty() && !self.store.has_contact(id).map_err(|e| e.to_string())? {
            return Err("Kontak tidak ditemukan.".into());
        }
        self.store.set("main_pc", id).map_err(|e| e.to_string())?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn signal(&self, peer: &str, call: String, kind: String, data: String) -> Result<(), String> {
        if data.len() > MAX_SDP {
            return Err("Data panggilan terlalu besar.".into());
        }
        if self.post(peer, Wire::Call { call, kind, data }).is_some() {
            Ok(())
        } else {
            Err("PC tujuan sedang offline.".into())
        }
    }

    pub fn files(&self) -> Result<Vec<FileRec>, String> {
        self.store.files().map_err(|e| e.to_string())
    }

    /// Lokasi file yang sudah selesai diterima.
    pub fn received_path(&self, peer: &str, uid: &str) -> Result<PathBuf, String> {
        let f = self.store.file(peer, false, uid).map_err(|e| e.to_string())?;
        let f = f.filter(|f| f.state == "done").ok_or("File belum selesai diterima.")?;
        let path = PathBuf::from(f.path);
        if path.exists() { Ok(path) } else { Err("File sudah dipindahkan atau dihapus.".into()) }
    }

    pub fn log_call(&self, call: &Call) -> Result<(), String> {
        self.store.add_call(call).map_err(|e| e.to_string())
    }

    pub fn calls(&self) -> Result<Vec<Call>, String> {
        self.store.calls().map_err(|e| e.to_string())
    }

    pub fn snapshot(&self) -> Result<Snapshot, String> {
        let mut people = self.store.contacts().map_err(|e| e.to_string())?;
        for p in &mut people {
            p.online = self.online(&p.id);
        }
        let groups = self.store.groups().map_err(|e| e.to_string())?;
        Ok(Snapshot { me: Me { id: self.id.clone(), name: self.name(), pc: env("COMPUTERNAME"), ip: local_ip(), main_pc: self.main_pc(), folder: self.folder().to_string_lossy().into(), notify: self.notify_mode(), remind: self.remind() }, people, groups })
    }

    pub fn messages(&self, peer: &str) -> Result<Vec<Message>, String> {
        let mut list = self.store.messages(peer).map_err(|e| e.to_string())?;
        if is_group(peer) {
            let mut tallies = self.store.tallies(peer).map_err(|e| e.to_string())?;
            for m in list.iter_mut().filter(|m| m.me && m.status != "note") {
                m.tally = Some(tallies.remove(&m.uid).unwrap_or_default());
            }
        }
        Ok(list)
    }

    pub fn send(&self, peer: &str, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_TEXT {
            return Err(format!("Pesan harus 1 sampai {MAX_TEXT} karakter."));
        }
        if is_group(peer) {
            return self.send_group(peer, text);
        }
        if !self.store.has_contact(peer).map_err(|e| e.to_string())? {
            return Err("Kontak tidak ditemukan.".into());
        }
        let m = Message::new(uuid::Uuid::new_v4().to_string(), true, text.into(), now(), "wait");
        self.store.add_message(peer, &m).map_err(|e| e.to_string())?;
        self.post(peer, Wire::Msg { uid: m.uid, text: m.text, ts: m.ts });
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn mark_read(&self, peer: &str) -> Result<(), String> {
        if self.store.mark_seen(peer).map_err(|e| e.to_string())? {
            if is_group(peer) {
                self.group_receipts(peer);
            } else {
                self.send_receipts(peer);
            }
            (self.notify)(Event::Changed);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub(crate) fn new() -> Self {
            Dir(std::env::temp_dir().join(format!("lanmsg-{}", uuid::Uuid::new_v4())))
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) async fn node(d: &Dir) -> Arc<Node> {
        Node::start(&d.0, Ipv4Addr::LOCALHOST, false, d.0.join("terima"), |_| {}).await.unwrap()
    }
    pub(crate) fn addr(n: &Node) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, n.port).into()
    }
    pub(crate) async fn until(what: &str, f: impl Fn() -> bool) {
        for _ in 0..200 {
            if f() {
                return;
            }
            sleep(Duration::from_millis(25)).await;
        }
        panic!("tidak tercapai: {what}");
    }

    #[tokio::test]
    async fn pc_di_atas_router_ditemukan_dengan_bertanya() {
        for _ in 0..3 {
            let (da, db) = (Dir::new(), Dir::new());
            let (a, b) = (node(&da).await, node(&db).await);
            let udp = || async { Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap()) };
            let (ua, ub) = (udp().await, udp().await);
            let empty = udp().await.local_addr().unwrap();
            tokio::spawn(a.clone().listen(ua.clone()));
            tokio::spawn(b.clone().listen(ub.clone()));
            // Kebanyakan alamat tidak punya aplikasi ini. Itu tidak boleh mengganggu.
            a.ask(&ua, [empty, empty, ub.local_addr().unwrap(), empty].into_iter()).await;
            until("tersambung", || a.online(&b.id) && b.online(&a.id)).await;
            // Yang ditanyai tidak mencoba menghubungi balik.
            assert!(b.dialed.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn pesan_terkirim_lalu_dibaca() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.set_name("Okai").unwrap();
        assert_eq!(a.dial(addr(&b), Some(b.id.clone())).await.unwrap(), b.id);
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        assert_eq!(b.snapshot().unwrap().people[0].name, "Okai");

        a.send(&b.id, "halo <b>").unwrap();
        until("terkirim", || a.messages(&b.id).unwrap()[0].status == "sent").await;
        assert_eq!(b.messages(&a.id).unwrap()[0].text, "halo <b>");
        assert_eq!(b.snapshot().unwrap().people[0].unread, 1);

        b.mark_read(&a.id).unwrap();
        until("dibaca", || a.messages(&b.id).unwrap()[0].status == "read").await;
        assert_eq!(b.snapshot().unwrap().people[0].unread, 0);
    }

    #[tokio::test]
    async fn pesan_offline_menyusul_berurutan_tanpa_ganda() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        // Kontak sudah dikenal, tetapi belum tersambung.
        a.store.save_contact(&b.id, "Budi", "PC-B", "127.0.0.1", 0).unwrap();
        for i in 0..20 {
            a.send(&b.id, &format!("pesan {i}")).unwrap();
        }
        assert!(a.messages(&b.id).unwrap().iter().all(|m| m.status == "wait"));
        a.dial(addr(&b), None).await.unwrap();
        // Koneksi kedua ke PC yang sama tidak boleh menggandakan pesan.
        b.dial(addr(&a), None).await.unwrap();
        until("semua terkirim", || a.messages(&b.id).unwrap().iter().all(|m| m.status == "sent")).await;
        let got: Vec<_> = b.messages(&a.id).unwrap().into_iter().map(|m| m.text).collect();
        assert_eq!(got, (0..20).map(|i| format!("pesan {i}")).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn auto_answer_hanya_dari_pc_utama() {
        let (da, db, dc) = (Dir::new(), Dir::new(), Dir::new());
        let got: Arc<Mutex<Vec<CallSignal>>> = Default::default();
        let log = got.clone();
        let b = Node::start(&db.0, Ipv4Addr::LOCALHOST, false, db.0.join("terima"), move |e| {
            if let Event::Call(c) = e {
                log.lock().unwrap().push(c);
            }
        })
        .await
        .unwrap();
        let (main, other) = (node(&da).await, node(&dc).await);
        // Nama sama dengan PC utama tidak memberi hak apa pun.
        main.set_name("PC Utama").unwrap();
        other.set_name("PC Utama").unwrap();
        for n in [&main, &other] {
            n.dial(addr(&b), None).await.unwrap();
            until("online", || n.online(&b.id) && b.online(&n.id)).await;
        }
        let ring = |n: &Node, call: &str| n.signal(&b.id, call.into(), "offer".into(), "sdp".into()).unwrap();

        ring(&main, "1");
        until("sinyal 1", || got.lock().unwrap().len() == 1).await;
        b.set_main_pc(&main.id).unwrap();
        ring(&main, "2");
        until("sinyal 2", || got.lock().unwrap().len() == 2).await;
        ring(&other, "3");
        until("sinyal 3", || got.lock().unwrap().len() == 3).await;
        b.set_main_pc("").unwrap();
        ring(&main, "4");
        until("sinyal 4", || got.lock().unwrap().len() == 4).await;

        let auto: Vec<bool> = got.lock().unwrap().iter().map(|c| c.auto).collect();
        assert_eq!(auto, [false, true, false, false]);
        assert!(b.set_main_pc("tidak-dikenal").is_err());
        assert!(b.signal("tidak-dikenal", "5".into(), "offer".into(), String::new()).is_err());
    }

    fn state(n: &Node, peer: &str) -> String {
        n.files().unwrap().iter().find(|f| f.peer == peer).map(|f| f.state.clone()).unwrap_or_default()
    }
    fn sample(d: &Dir, name: &str, len: usize) -> (PathBuf, Vec<u8>) {
        let data: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
        let p = d.0.join(name);
        std::fs::write(&p, &data).unwrap();
        (p, data)
    }

    #[tokio::test]
    async fn file_utuh_setelah_disetujui() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        for (i, len) in [0, 1, 60_000, 3_000_001].into_iter().enumerate() {
            let (p, data) = sample(&da, "laporan.pdf", len);
            a.send_file(&b.id, &p).unwrap();
            until("tawaran", || b.files().unwrap().len() == i + 1).await;
            let f = b.files().unwrap().into_iter().find(|f| f.state == "offer").unwrap();
            assert!(!db.0.join("terima").exists() || i > 0, "belum disetujui, tidak boleh ada yang tersimpan");
            b.accept_file(&a.id, &f.uid).unwrap();
            until("selesai", || a.files().unwrap().iter().all(|f| f.state == "done")).await;
            let path = b.received_path(&a.id, &f.uid).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), data);
            let name = if i == 0 { "laporan.pdf".to_string() } else { format!("laporan ({i}).pdf") };
            assert_eq!(path.file_name().unwrap().to_str().unwrap(), name);
        }
        assert!(std::fs::read_dir(db.0.join("terima")).unwrap().all(|e| !e.unwrap().path().ends_with(".part")));
    }

    #[tokio::test]
    async fn file_dilanjutkan_dan_kerusakan_ketahuan() {
        for rusak in [false, true] {
            let (da, db) = (Dir::new(), Dir::new());
            let (a, b) = (node(&da).await, node(&db).await);
            let (p, data) = sample(&da, "besar.bin", 1_000_000);
            a.store.save_contact(&b.id, "B", "B", "127.0.0.1", 0).unwrap();
            a.send_file(&b.id, &p).unwrap();
            let uid = a.files().unwrap()[0].uid.clone();
            // B sudah menyetujui dan menerima 400.000 byte sebelum koneksi putus.
            b.on_offer(&a.id, &uid, "besar.bin", 1_000_000, 0).unwrap();
            b.accept_file(&a.id, &uid).unwrap();
            assert_eq!(state(&b, &a.id), "paused");
            let mut part = data[..400_000].to_vec();
            if rusak {
                part[7] ^= 1;
            }
            std::fs::write(&b.files().unwrap()[0].path, part).unwrap();

            a.dial(addr(&b), None).await.unwrap();
            let want = if rusak { "failed" } else { "done" };
            until("berakhir di kedua sisi", || state(&a, &b.id) == want && state(&b, &a.id) == want).await;
            if !rusak {
                assert_eq!(std::fs::read(b.received_path(&a.id, &uid).unwrap()).unwrap(), data);
            }
        }
    }

    #[tokio::test]
    async fn file_ditolak_dibatalkan_dan_dikabarkan_belakangan() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.store.save_contact(&b.id, "B", "B", "127.0.0.1", 0).unwrap();
        let (p, _) = sample(&da, "a.txt", 10);
        a.send_file(&b.id, &p).unwrap();
        let uid = a.files().unwrap()[0].uid.clone();
        // Ditolak saat pengirim offline: kabarnya menyusul.
        b.on_offer(&a.id, &uid, "a.txt", 10, 0).unwrap();
        b.cancel_file(&a.id, &uid, false).unwrap();
        a.dial(addr(&b), None).await.unwrap();
        until("penolakan menyusul", || state(&a, &b.id) == "declined").await;
        // Dibatalkan pengirim sebelum dijawab.
        a.send_file(&b.id, &p).unwrap();
        until("tawaran kedua", || b.files().unwrap().len() == 2).await;
        let uid = a.files().unwrap().into_iter().find(|f| f.state == "offer").unwrap().uid;
        a.cancel_file(&b.id, &uid, true).unwrap();
        until("dibatalkan", || b.files().unwrap().iter().any(|f| f.state == "cancelled")).await;
        assert!(p.exists(), "file asli pengirim tidak boleh terhapus");
        assert!(a.send_file(&b.id, &da.0).is_err(), "folder ditolak");
    }

    #[test]
    fn nama_file_aman() {
        use crate::files::safe_name;
        for (raw, want) in [
            ("..\\..\\Startup\\x.exe", "x.exe"), ("/etc/passwd", "passwd"), ("C:\\a\\b.txt", "b.txt"),
            ("a.txt:rahasia", "a.txt_rahasia"), ("..", "file"), ("", "file"), ("NUL", "_NUL"), ("con.txt", "_con.txt"),
            ("laporan\u{202e}fdp.exe", "laporanfdp.exe"), ("Foto Liburan.JPG", "Foto Liburan.JPG"), ("a. . ", "a"),
        ] {
            assert_eq!(safe_name(raw), want, "{raw}");
        }
        assert!(safe_name(&("x".repeat(500) + ".pdf")).ends_with("x.pdf"));
    }

    #[tokio::test]
    async fn nama_yang_diganti_saat_menyambung_tetap_sampai() {
        let d = Dir::new();
        let a = node(&d).await;
        let stream = TcpStream::connect(addr(&a)).await.unwrap();
        let (_, mut r, mut w) = handshake(stream, &link::new_keys().unwrap().0, true).await.unwrap();
        let mut next_name = async || loop {
            if let Out::Wire(Wire::Hello { name, .. }) = timeout(Duration::from_secs(3), r.recv()).await.unwrap().unwrap() {
                return name;
            }
        };
        next_name().await;
        // Perkenalan pertama sudah terkirim, tetapi koneksinya belum resmi.
        a.set_name("Nama Baru").unwrap();
        w.send(&Out::Wire(Wire::Hello { name: "Uji".into(), pc: "UJI".into() })).await.unwrap();
        assert_eq!(next_name().await, "Nama Baru");
    }

    #[tokio::test]
    async fn identitas_palsu_dan_diri_sendiri_ditolak() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        assert!(a.dial(addr(&b), Some("0".repeat(64))).await.is_err());
        assert!(a.dial(addr(&a), None).await.is_err());
        sleep(Duration::from_millis(200)).await;
        assert!(a.snapshot().unwrap().people.is_empty());
    }

    #[tokio::test]
    async fn identitas_tetap_setelah_dibuka_ulang() {
        let d = Dir::new();
        let first = node(&d).await.id.clone();
        assert_eq!(node(&d).await.id, first);
    }

    #[test]
    fn masukan_dibatasi() {
        assert_eq!(clean("  A\nB\u{7}  "), "AB");
        assert_eq!(clean(&"x".repeat(100)).len(), MAX_NAME);
        assert!(link::unhex("zz").is_none() && link::unhex("é").is_none());
    }
}
