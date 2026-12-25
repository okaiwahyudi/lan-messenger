//! Mesin jaringan: menemukan PC lain, menjaga koneksi, dan mengantar pesan.
//!
//! Siaran UDP hanya memberi tahu "ID ini ada di alamat ini". Seseorang baru
//! dianggap online setelah jabat tangan membuktikan ID-nya.

use crate::{
    files::Transfers,
    groups::is_group,
    link::{self, handshake, Out, Res, Wire},
    live::Live,
    media::{gif_of, is_hash, preview, Media, MAX_GIF, MAX_PHOTO},
    store::{Call, Change, Contact, FileRec, Group, Member, Message, Quote, Store},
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

/// Uji otomatis memakai port lain, supaya PC uji tidak masuk ke kontak orang sungguhan.
fn test_ports() -> u16 {
    static N: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        let set = std::env::var_os("LANMSG_DATA_DIR").and(std::env::var("LANMSG_UJI_PORT").ok());
        set.and_then(|v| v.parse().ok()).unwrap_or(0)
    })
}
fn udp_port() -> u16 {
    47800 + test_ports()
}
pub(crate) fn tcp_port() -> u16 {
    47801 + test_ports()
}
pub const MAX_TEXT: usize = 4000;
const MAX_NAME: usize = 40;
const MAX_QUOTE: usize = 200;

const BEACON_EVERY: Duration = Duration::from_secs(3);
/// Jeda bertanya ke jaringan di atas router sendiri.
const ASK_EVERY: Duration = Duration::from_secs(60);
/// Jeda mencoba alamat terakhir kontak yang offline.
const RETRY_EVERY: Duration = Duration::from_secs(15);
/// Kontak yang lebih lama tidak terlihat tidak dicoba lagi: alamatnya mungkin sudah milik orang lain.
const RETRY_DAYS: i64 = 30;
/// Jeda mencari di sekitar alamat lama kontak, dan berapa kelompok 254 alamat sekali jalan.
const SEARCH_EVERY: Duration = Duration::from_secs(300);
const SEARCH_NETS: usize = 4;
/// Jumlah alamat dalam satu kiriman `Peers`.
const PEERS: usize = 200;
const PING_EVERY: Duration = Duration::from_secs(5);
/// Tanpa kabar selama ini, koneksi dianggap putus.
const SILENCE: Duration = Duration::from_secs(16);
const REDIAL: Duration = Duration::from_secs(5);

pub enum Event {
    /// Ada data yang berubah. Tampilan perlu mengambil ulang.
    Changed,
    /// `peer` boleh orang atau grup. `urgent`: ditandai penting oleh pengirimnya. `remind`: diingatkan jika
    /// terlalu lama belum dibalas. `ping`: getarkan layar.
    NewMessage { peer: String, name: String, text: String, urgent: bool, remind: bool, ping: bool },
    /// Pesan masuk di percakapan ini dihapus pengirimnya.
    Removed { peer: String },
    Call(CallSignal),
    Room(crate::rooms::RoomSignal),
    Progress { peer: String, uid: String, me: bool, done: u64 },
    /// `chat`: percakapan tempatnya tampil, orang atau grup.
    Typing { from: String, chat: String, on: bool },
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
pub(crate) const MAX_SDP: usize = 30_000;

struct Conn {
    no: u64,
    /// Alamat untuk menghubungi PC ini, bukan port sementara dari koneksi masuk.
    addr: SocketAddr,
    tx: mpsc::UnboundedSender<Wire>,
}

/// Koneksi yang sedang membawa sebuah pesan masuk.
pub(crate) struct Link {
    pub(crate) no: u64,
    ip: IpAddr,
    tx: mpsc::UnboundedSender<Wire>,
    /// Jalur lambat untuk isi file. Chat dan sinyal telepon selalu didahulukan.
    pub(crate) bulk: mpsc::Sender<Out>,
}

/// Alamat dari kontak hanya dipercaya jika mengarah ke aplikasi ini di jaringan lokal.
fn is_lan(addr: &SocketAddr) -> bool {
    matches!(addr.ip(), IpAddr::V4(ip) if ip.is_private()) && addr.port() == tcp_port()
}

/// Alamat di sekitar `known` (yang terbaru dilihat di depan). `own`: IP dan netmask PC ini.
/// Jaringan sendiri sudah terjangkau siaran. Kelompok alamat yang berbeda (misalnya 192.168 saat
/// berada di jaringan 10.x) berarti tempat lain, seperti rumah, jadi tidak dicari.
///
/// Jaringan di kantor yang sama biasanya sama lebarnya, jadi jaringan /23 atau /22 dicari seluruhnya.
fn nearby(known: &[Ipv4Addr], own: &[(Ipv4Addr, Ipv4Addr)]) -> Vec<Ipv4Addr> {
    let wide = own.iter().filter(|(o, _)| o.is_private()).map(|(_, m)| u32::from(*m).count_ones()).filter(|n| (22..=24).contains(n)).min().unwrap_or(24);
    let blocks = 1u8 << (24 - wide);
    let beside = (0..blocks).flat_map(|n| known.iter().map(move |ip| { let [a, b, c, d] = ip.octets(); Ipv4Addr::new(a, b, c ^ n, d) }));
    let mut nets: Vec<[u8; 3]> = vec![];
    for ip in beside {
        let [a, b, c, _] = ip.octets();
        let same_net = own.iter().any(|(o, mask)| u32::from(*o) & u32::from(*mask) == u32::from(ip) & u32::from(*mask));
        let same_place = own.iter().any(|(o, _)| o.is_private() && o.octets()[0] == a);
        if ip.is_private() && same_place && !same_net && !nets.contains(&[a, b, c]) {
            nets.push([a, b, c]);
        }
    }
    nets.truncate(SEARCH_NETS);
    nets.iter().flat_map(|&[a, b, c]| (1..=254).map(move |d| Ipv4Addr::new(a, b, c, d))).collect()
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
    /// Port untuk menanyakan alamat balik ke lawan bicara. Lihat stun.rs.
    pub udp: u16,
    /// ID PC yang panggilannya tersambung otomatis. Kosong berarti tidak ada.
    pub main_pc: String,
    pub folder: String,
    /// Notifikasi Windows: full, name, atau off.
    pub notify: String,
    /// Pilihan pengguna (system, id, en), dan bahasa yang jadi dipakai (id, en).
    pub language: String,
    pub lang: &'static str,
    /// Menit sebelum aplikasi terbuka karena pesan belum dibalas. 0 berarti mati.
    pub remind: u64,
    pub search: bool,
    pub photo: String,
    pub auto_media: bool,
    /// off, music, atau all.
    pub share_song: String,
    pub song: String,
}

/// Chat ke diri sendiri. Lihat own.rs.
#[derive(Serialize)]
pub struct Own {
    pub id: String,
    pub name: String,
    pub photo: String,
    pub unread: i64,
    pub order: i64,
    pub last: Option<Message>,
    /// Nama HP yang terhubung.
    pub phones: Vec<String>,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub me: Me,
    pub own: Own,
    pub people: Vec<Contact>,
    pub groups: Vec<Group>,
}

pub struct Node {
    pub id: String,
    key: Vec<u8>,
    port: u16,
    pub(crate) store: Store,
    pub(crate) transfers: Transfers,
    pub(crate) media: Media,
    pub(crate) budget: crate::preview::Budget,
    pub(crate) uploads: crate::own::Uploads,
    pub(crate) sites: crate::site::Sites,
    pub(crate) live: Live,
    pub(crate) downloads: PathBuf,
    /// Tempat gambar yang ditempel ke chat.
    pub(crate) pastes: PathBuf,
    /// Hanya satu perubahan grup pada satu waktu.
    pub(crate) groups: Mutex<()>,
    conns: Mutex<HashMap<String, Vec<Conn>>>,
    dialed: Mutex<HashMap<SocketAddr, Instant>>,
    heard: Mutex<HashMap<String, Instant>>,
    /// IP yang terakhir diberikan ke tampilan.
    shown_ip: Mutex<String>,
    /// Meniru versi 0.4.2 ke bawah, yang tidak memperkenalkan kontaknya.
    #[cfg(test)]
    pub(crate) old: std::sync::atomic::AtomicBool,
    next: AtomicU64,
    pub(crate) notify: Box<dyn Fn(Event) + Send + Sync>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub(crate) fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| "PC".into())
}

fn existing(path: String) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if path.exists() { Ok(path) } else { Err("File sudah dipindahkan atau dihapus.".into()) }
}

pub(crate) fn clean(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    s.trim().to_string()
}

/// IP yang dipakai Windows untuk keluar ke jaringan. Tidak mengirim paket apa pun.
pub(crate) fn local_ip() -> String {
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
        let listener = match TcpListener::bind((bind, if discover { tcp_port() } else { 0 })).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind((bind, 0)).await?,
        };
        let node = Arc::new(Node {
            id,
            key,
            port: listener.local_addr()?.port(),
            store,
            transfers: Default::default(),
            media: Media::new(dir.join("media")),
            budget: Default::default(),
            uploads: Default::default(),
            sites: Default::default(),
            live: Default::default(),
            downloads,
            pastes: dir.join("tempel"),
            groups: Default::default(),
            conns: Default::default(),
            dialed: Default::default(),
            heard: Default::default(),
            shown_ip: Default::default(),
            #[cfg(test)]
            old: Default::default(),
            next: AtomicU64::new(0),
            notify: Box::new(notify),
        });
        tokio::spawn(node.clone().accept(listener));
        if discover {
            let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
            s.set_reuse_address(true)?;
            s.set_broadcast(true)?;
            s.set_nonblocking(true)?;
            s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, udp_port())).into())?;
            let udp = Arc::new(UdpSocket::from_std(s.into())?);
            tokio::spawn(node.clone().announce(udp.clone()));
            tokio::spawn(node.clone().ask_upstream(udp.clone()));
            tokio::spawn(node.clone().listen(udp));
            tokio::spawn(node.clone().search());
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
            self.ask(&udp, hosts.into_iter().map(|ip| (ip, udp_port()).into())).await;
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
        let mut last_ip = String::new();
        let mut retried = Instant::now();
        loop {
            tick.tick().await;
            let ip = local_ip();
            // WiFi atau kabel berganti tanpa kejadian lain yang memperbarui tampilan.
            if *self.shown_ip.lock().unwrap() != ip {
                (self.notify)(Event::Changed);
            }
            let moved = last_ip != ip;
            // Tanpa jaringan ("-") tunggu dulu sampai ada alamat baru.
            if ip != "-" && (moved || retried.elapsed() >= RETRY_EVERY) {
                last_ip = ip;
                retried = Instant::now();
                self.redial_contacts(tcp_port(), moved);
            }
            self.tidy_uploads();
            let _ = udp.send_to(&data, (Ipv4Addr::BROADCAST, udp_port())).await;
            // Kirim lewat setiap kartu jaringan (LAN dan WiFi), bukan hanya yang utama.
            for i in if_addrs::get_if_addrs().unwrap_or_default() {
                if let if_addrs::IfAddr::V4(if_addrs::Ifv4Addr { broadcast: Some(b), .. }) = i.addr {
                    let _ = udp.send_to(&data, (b, udp_port())).await;
                }
            }
            for ip in self.store.ips().unwrap_or_default() {
                if let Ok(ip) = ip.parse::<IpAddr>() {
                    if !self.connected_ip(ip) {
                        self.dial_later((ip, tcp_port()).into(), None);
                    }
                }
            }
        }
    }

    /// Siaran tidak menembus ke jaringan lain, misalnya WiFi kantor yang berbeda, tetapi koneksi
    /// langsung sering bisa. Alamat bisa sudah berpindah ke PC lain, jadi siapa pun yang menjawab
    /// dicatat menurut kuncinya sendiri, sama seperti yang ditemukan lewat siaran.
    /// `moved`: IP PC ini baru berubah. Koneksi lama sudah mati walaupun belum ketahuan, jadi yang
    /// tampak online pun dihubungi lagi. Dengan begitu lawan langsung tahu alamat yang baru.
    fn redial_contacts(self: &Arc<Self>, port: u16, moved: bool) {
        if moved {
            self.dialed.lock().unwrap().clear();
        }
        let since = now() - RETRY_DAYS * 24 * 3600 * 1000;
        for c in self.store.contacts().unwrap_or_default() {
            let Ok(ip) = c.ip.parse::<IpAddr>() else { continue };
            if c.last_seen >= since && (moved || !self.online(&c.id) && !self.connected_ip(ip)) {
                self.dial_later((ip, port).into(), None);
            }
        }
    }

    /// Jaringan lain tempat kontak berada diperiksa: siaran tidak sampai ke sana, jadi pengguna baru
    /// dan kontak yang alamatnya berubah hanya bisa ditemukan dengan mencoba alamatnya.
    async fn search(self: Arc<Self>) {
        let mut tick = interval(Duration::from_secs(15));
        let mut last: Option<(Instant, Vec<Ipv4Addr>)> = None;
        tick.tick().await;
        loop {
            tick.tick().await;
            if !self.search_on() {
                continue;
            }
            let since = now() - RETRY_DAYS * 24 * 3600 * 1000;
            let mut known = self.store.contacts().unwrap_or_default();
            known.retain(|c| c.last_seen >= since);
            known.sort_by_key(|c| std::cmp::Reverse(c.last_seen));
            let known: Vec<_> = known.iter().filter_map(|c| c.ip.parse().ok()).collect();
            let own: Vec<_> = if_addrs::get_if_addrs().unwrap_or_default().into_iter()
                .filter_map(|i| match i.addr { if_addrs::IfAddr::V4(a) => Some((a.ip, a.netmask)), _ => None }).collect();
            let hosts = nearby(&known, &own);
            // Jaringan yang baru dikenal langsung diperiksa, yang lama menunggu gilirannya.
            let done = last.as_ref().is_some_and(|(t, old)| t.elapsed() < SEARCH_EVERY && hosts.iter().all(|h| old.contains(h)));
            if !hosts.is_empty() && !done {
                last = Some((Instant::now(), hosts.clone()));
                self.probe(hosts.into_iter().map(|ip| (ip, tcp_port()).into()).collect()).await;
            }
        }
    }

    /// Sedikit demi sedikit, supaya tidak membebani jaringan.
    async fn probe(self: &Arc<Self>, addrs: Vec<SocketAddr>) {
        for some in addrs.chunks(16) {
            let tries: Vec<_> = some.iter().filter(|a| !self.connected_ip(a.ip())).map(|&addr| {
                let me = self.clone();
                tokio::spawn(async move {
                    if let Ok(Ok(stream)) = timeout(Duration::from_secs(1), TcpStream::connect(addr)).await {
                        let _ = timeout(Duration::from_secs(4), me.greet(stream, addr, None)).await;
                    }
                })
            }).collect();
            for t in tries {
                let _ = t.await;
            }
        }
    }

    /// Memperkenalkan PC yang baru tersambung ke PC lain yang tersambung di sini, dan sebaliknya.
    fn introduce(&self, id: &str) {
        #[cfg(test)]
        if self.old.load(Ordering::Relaxed) {
            return;
        }
        let conns = self.conns.lock().unwrap();
        let last = |list: &Vec<Conn>| list.last().map(|c| (c.addr, c.tx.clone()));
        let Some((addr, tx)) = conns.get(id).and_then(last) else { return };
        let mut others = vec![];
        for (other, list) in conns.iter().filter(|(k, _)| *k != id) {
            let Some((a, t)) = last(list) else { continue };
            others.push((other.clone(), a));
            let _ = t.send(Wire::Peers { list: vec![(id.to_string(), addr)] });
        }
        for part in others.chunks(PEERS) {
            let _ = tx.send(Wire::Peers { list: part.to_vec() });
        }
    }

    fn on_peers(self: &Arc<Self>, list: Vec<(String, SocketAddr)>) {
        for (id, addr) in list.into_iter().take(PEERS) {
            let ok = is_lan(&addr) || cfg!(test) && addr.ip().is_loopback();
            if !ok || id.len() != 64 || id == self.id || self.online(&id) {
                continue;
            }
            let me = self.clone();
            tokio::spawn(async move {
                // Kedua PC diberi tahu bersamaan. ID yang lebih kecil menelepon dulu.
                if me.id > id {
                    sleep(Duration::from_secs(6)).await;
                }
                if !me.online(&id) {
                    me.dial_later(addr, Some(id));
                }
            });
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
            if let SocketAddr::V4(from) = from {
                if let Some(reply) = crate::stun::answer(&buf[..n], from) {
                    let _ = udp.send_to(&reply, from).await;
                    continue;
                }
            }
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
        self.greet(stream, addr, expect).await
    }

    async fn greet(self: &Arc<Self>, stream: TcpStream, addr: SocketAddr, expect: Option<String>) -> Res<String> {
        let (id, r, w) = handshake(stream, &self.key, true).await?;
        if id == self.id {
            return Err("Itu alamat PC ini sendiri.".into());
        }
        if expect.is_some_and(|e| e != id) {
            return Err("Identitas PC tidak cocok.".into());
        }
        tokio::spawn(self.clone().session(id.clone(), addr, r, w));
        Ok(id)
    }

    pub async fn add_ip(self: &Arc<Self>, ip: &str) -> Result<(), String> {
        let ip: Ipv4Addr = ip.trim().parse().map_err(|_| "Alamat IP belum benar. Contoh: 192.168.1.50")?;
        match self.dial((ip, tcp_port()).into(), None).await {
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
                        me.session(id, (addr.ip(), tcp_port()).into(), r, w).await;
                    }
                }
            });
        }
    }

    /* ---------- Koneksi ---------- */

    fn hello(&self) -> Wire {
        Wire::Hello { name: self.name(), pc: env("COMPUTERNAME"), photo: self.photo() }
    }

    async fn session(self: Arc<Self>, id: String, addr: SocketAddr, mut r: link::Reader, mut w: link::Writer) {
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
        let link = Link { no, ip: addr.ip(), tx, bulk };
        let mut joined = false;
        while let Ok(Ok(m)) = timeout(SILENCE, r.recv()).await {
            let m = match m {
                Out::Wire(m) => m,
                Out::Chunk { uid, offset, data } if joined => {
                    if !self.on_media_chunk(&id, uid, offset, &data) {
                        self.on_chunk(&id, no, uid, offset, &data);
                    }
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
                let fresh = {
                    let mut conns = self.conns.lock().unwrap();
                    let list = conns.entry(id.clone()).or_default();
                    let fresh = list.last().is_none_or(|c| c.addr.ip() != addr.ip());
                    list.push(Conn { no, addr, tx: link.tx.clone() });
                    fresh
                };
                // Diulang karena nama bisa saja diganti selama koneksi ini dibuat.
                let _ = link.tx.send(self.hello());
                if fresh {
                    self.introduce(&id);
                }
                self.flush(&id);
                self.tell_song(&id);
                (self.notify)(Event::Changed);
            }
        }

        if joined {
            let mut conns = self.conns.lock().unwrap();
            if let Some(list) = conns.get_mut(&id) {
                list.retain(|c| c.no != no);
                if list.is_empty() {
                    conns.remove(&id);
                    self.forget_song(&id);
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
            Wire::Hello { name, pc, photo } => {
                let name = Some(clean(&name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Tanpa nama".into());
                self.store.save_contact(from, &name, &clean(&pc), &link.ip.to_string(), now())?;
                let photo = if is_hash(&photo) { photo } else { String::new() };
                self.store.set_contact_photo(from, &photo)?;
                // Pada perkenalan pertama koneksinya belum terdaftar. Yang diulang oleh lawan yang berhasil.
                self.want(from, &photo, MAX_PHOTO);
            }
            Wire::Msg { uid, text, ts, re, urgent } => {
                if uid.len() > 64 || text.chars().count() > MAX_TEXT {
                    return Err("pesan tidak sah".into());
                }
                let mut m = Message::new(uid.clone(), false, text.clone(), ts.min(now()), "new");
                m.re = re.and_then(|q| self.check_quote(from, q));
                m.urgent = urgent;
                let fresh = self.store.add_message(from, &m)?;
                let _ = link.tx.send(Wire::Ack { uid });
                if fresh {
                    if let Some(hash) = gif_of(&text) {
                        self.want(from, hash, MAX_GIF);
                    }
                    if self.auto_media() {
                        self.want_photo(from, &text);
                    }
                    self.new_message(from, text, urgent);
                }
            }
            Wire::File { uid, name, size, ts } => {
                let fresh = self.on_offer(from, &uid, &name, size, ts)?;
                let _ = link.tx.send(Wire::Ack { uid: uid.clone() });
                if fresh {
                    let name = crate::files::safe_name(&name);
                    self.auto_accept(from, from, &uid, &name, size);
                    self.new_message(from, crate::files::sending(&name), false);
                }
            }
            Wire::Want { hash } => {
                self.on_want(hash, link);
                return Ok(());
            }
            Wire::Media { hash, size } => {
                self.on_media(from, &hash, size);
                return Ok(());
            }
            Wire::Typing { group, on } => {
                self.on_typing(from, group, on);
                return Ok(());
            }
            Wire::Room { group, kind, data } => {
                self.on_room(from, group, kind, data);
                return Ok(());
            }
            Wire::Song { text } => self.on_song(from, &text),
            Wire::Peers { list } => {
                self.on_peers(list);
                return Ok(());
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
            Wire::GroupMsg { group, uid, text, ts, re, file, urgent } => self.on_group_msg(from, group, uid, text, ts, re, file, urgent, link)?,
            Wire::Change { id, group, uid, kind, text } => self.on_change(from, Change { id, group, uid, kind, text }, link)?,
            Wire::ChangeGot { id } => {
                self.store.change_got(from, &id)?;
                return Ok(());
            }
            Wire::GroupPhoto { group, photo } => self.on_group_photo(from, &group, &photo)?,
            Wire::GroupGot { group, uid } => self.store.group_got(&group, &uid, from)?,
            Wire::GroupRead { group, uid } => self.store.group_read(&group, &uid, from)?,
        }
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn online(&self, id: &str) -> bool {
        self.conns.lock().unwrap().contains_key(id)
    }

    pub(crate) fn online_ids(&self) -> Vec<String> {
        self.conns.lock().unwrap().keys().cloned().collect()
    }

    fn connected_ip(&self, ip: IpAddr) -> bool {
        self.conns.lock().unwrap().values().flatten().any(|c| c.addr.ip() == ip)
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
                None => Wire::Msg { uid: m.uid, text: m.text, ts: m.ts, re: m.re, urgent: m.urgent },
            });
        }
        self.send_receipts(id);
        self.resume_files(id);
        self.flush_groups(id);
        self.missing_photos(id);
        self.missing_cards(id);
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
        self.hello_all();
        Ok(())
    }

    /// Nama atau foto berubah: semua yang tersambung diberi tahu.
    pub(crate) fn hello_all(&self) {
        for id in self.online_ids() {
            self.post(&id, self.hello());
        }
        (self.notify)(Event::Changed);
    }

    fn new_message(&self, from: &str, text: String, urgent: bool) {
        let name = self.store.contact_name(from).ok().flatten().unwrap_or_default();
        let ping = self.on_ping(from, from, &text);
        (self.notify)(Event::NewMessage { peer: from.into(), name, text: preview(&text), urgent, remind: urgent || ping, ping });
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

    pub fn search_on(&self) -> bool {
        self.store.get("search").ok().flatten().as_deref() != Some("off")
    }

    pub fn set_search(&self, on: bool) -> Result<(), String> {
        self.store.set("search", if on { "on" } else { "off" }).map_err(|e| e.to_string())?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    pub fn set_remind(&self, minutes: u64) -> Result<(), String> {
        self.store.set("remind", &minutes.min(24 * 60).to_string()).map_err(|e| e.to_string())?;
        (self.notify)(Event::Changed);
        Ok(())
    }

    /// system, id, atau en.
    pub fn language(&self) -> String {
        self.store.get("language").ok().flatten().unwrap_or_else(|| "system".into())
    }

    pub fn set_language(&self, to: &str) -> Result<(), String> {
        if !["system", "id", "en"].contains(&to) {
            return Err("Pilihan bahasa tidak dikenal.".into());
        }
        self.store.set("language", to).map_err(|e| e.to_string())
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
        existing(f.path)
    }

    /// Lokasi file di chat: yang sudah diterima, atau file asli yang dikirim dari PC ini.
    pub fn file_path(&self, peer: &str, uid: &str, me: bool) -> Result<PathBuf, String> {
        if !me {
            return self.received_path(peer, uid);
        }
        existing(self.store.file(peer, true, uid).map_err(|e| e.to_string())?.ok_or("File tidak ditemukan.")?.path)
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
            p.song = self.song_of(&p.id);
        }
        let mut groups = self.store.groups().map_err(|e| e.to_string())?;
        for g in &mut groups {
            g.photo = self.group_photo(&g.id).unwrap_or_default();
            g.muted = self.muted(&g.id);
        }
        let ip = local_ip();
        self.shown_ip.lock().unwrap().clone_from(&ip);
        Ok(Snapshot { own: self.own_chat()?, me: Me { id: self.id.clone(), name: self.name(), pc: env("COMPUTERNAME"), ip, udp: udp_port(), main_pc: self.main_pc(), folder: self.folder().to_string_lossy().into(), notify: self.notify_mode(), language: self.language(), lang: crate::bahasa::pick(&self.language()), remind: self.remind(), search: self.search_on(), photo: self.photo(), auto_media: self.auto_media(), share_song: self.share_song(), song: self.song() }, people, groups })
    }

    #[cfg(test)]
    pub fn messages(&self, peer: &str) -> Result<Vec<Message>, String> {
        self.messages_upto(peer, None)
    }

    pub fn messages_upto(&self, peer: &str, upto: Option<&str>) -> Result<Vec<Message>, String> {
        let mut list = self.store.messages(peer, upto).map_err(|e| e.to_string())?;
        if is_group(peer) {
            let mut tallies = self.store.tallies(peer).map_err(|e| e.to_string())?;
            for m in list.iter_mut().filter(|m| m.me && m.status != "note") {
                m.tally = Some(tallies.remove(&m.uid).unwrap_or_default());
            }
        }
        Ok(list)
    }

    #[cfg(test)]
    pub fn send(&self, peer: &str, text: &str) -> Result<(), String> {
        self.reply(peer, text, None)
    }

    /// Kutipan dari pesan yang ada di PC ini.
    pub(crate) fn quote(&self, chat: &str, uid: &str) -> Option<Quote> {
        let m = self.store.message(chat, uid).ok()??;
        let from = if m.me || chat == self.id { self.id.clone() } else if m.sender.is_empty() { chat.into() } else { m.sender };
        let text = if m.file.is_some() { crate::files::label(&m.text) } else { crate::media::short(&m.text).into() };
        Some(Quote { uid: m.uid, from, text: text.chars().take(MAX_QUOTE).collect() })
    }

    /// Kutipan dari PC lain. Jika pesan aslinya ada di sini, isinya diambil dari sini supaya tidak bisa dipalsukan.
    pub(crate) fn check_quote(&self, chat: &str, q: Quote) -> Option<Quote> {
        if q.uid.len() > 64 || !is_hash(&q.from) {
            return None;
        }
        if self.store.is_gone(chat, &q.uid).unwrap_or(false) {
            return Some(Quote { text: crate::changes::GONE.into(), ..q });
        }
        self.quote(chat, &q.uid).or_else(|| {
            let text = q.text.chars().filter(|c| !c.is_control() || *c == '\n').take(MAX_QUOTE).collect();
            Some(Quote { text, ..q })
        })
    }

    /// `re`: uid pesan yang dibalas.
    pub fn reply(&self, peer: &str, text: &str, re: Option<&str>) -> Result<(), String> {
        self.say(peer, text, re.and_then(|uid| self.quote(peer, uid)), false).map(drop)
    }

    /// Jawabannya uid pesan yang baru.
    pub fn say(&self, peer: &str, text: &str, re: Option<Quote>, urgent: bool) -> Result<String, String> {
        self.say_from(peer, text, re, urgent, None)
    }

    /// `phone`: nama HP yang menulisnya. Hanya dicatat di chat diri sendiri; bagi orang lain sama saja.
    pub(crate) fn say_from(&self, peer: &str, text: &str, re: Option<Quote>, urgent: bool, phone: Option<&str>) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_TEXT {
            return Err(format!("Pesan harus 1 sampai {MAX_TEXT} karakter."));
        }
        if peer == self.id {
            return self.note_text(text, re, phone);
        }
        if is_group(peer) {
            self.may_ping(peer, text)?;
            return self.send_group(peer, text, re, None, urgent);
        }
        if !self.store.has_contact(peer).map_err(|e| e.to_string())? {
            return Err("Kontak tidak ditemukan.".into());
        }
        self.may_ping(peer, text)?;
        let mut m = Message::new(uuid::Uuid::new_v4().to_string(), true, text.into(), now(), "wait");
        (m.re, m.urgent) = (re, urgent);
        self.store.add_message(peer, &m).map_err(|e| e.to_string())?;
        self.post(peer, Wire::Msg { uid: m.uid.clone(), text: m.text, ts: m.ts, re: m.re, urgent });
        (self.notify)(Event::Changed);
        Ok(m.uid)
    }

    pub fn mark_read(&self, peer: &str) -> Result<(), String> {
        if self.store.mark_seen(peer).map_err(|e| e.to_string())? {
            if is_group(peer) {
                self.group_receipts(peer);
            } else if peer != self.id {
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
    async fn kontak_di_jaringan_lain_disambung_ulang() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        // Terlalu lama tidak terlihat: tidak dicoba.
        a.store.save_contact(&b.id, "Budi", "PC-B", "127.0.0.1", now() - (RETRY_DAYS + 1) * 24 * 3600 * 1000).unwrap();
        a.redial_contacts(b.port, false);
        assert!(a.dialed.lock().unwrap().is_empty());
        // Tanpa siaran apa pun, pesan yang tertunda tetap sampai.
        a.store.seen_now(&b.id, now()).unwrap();
        a.send(&b.id, "dari WiFi lain").unwrap();
        // Alamat yang sama juga tercatat pada kontak lama. Itu tidak boleh menghalangi.
        a.store.save_contact(&"0".repeat(64), "Ani", "PC-LAMA", "127.0.0.1", now()).unwrap();
        a.redial_contacts(b.port, false);
        until("tersambung", || a.online(&b.id) && b.online(&a.id)).await;
        until("terkirim", || a.messages(&b.id).unwrap()[0].status == "sent").await;
        // Yang sudah tersambung tidak dihubungi lagi.
        a.dialed.lock().unwrap().clear();
        a.redial_contacts(b.port, false);
        assert!(a.dialed.lock().unwrap().is_empty());
        // Kecuali IP PC ini baru berubah: langsung menyambung lagi, tanpa menunggu yang lama putus.
        a.redial_contacts(b.port, true);
        let count = |n: &Node, id: &str| n.conns.lock().unwrap().get(id).map_or(0, |l| l.len());
        until("koneksi baru", || count(&a, &b.id) == 2 && count(&b, &a.id) == 2).await;
        a.send(&b.id, "sesudah pindah").unwrap();
        until("lewat koneksi baru", || a.messages(&b.id).unwrap()[1].status == "sent").await;
    }

    #[tokio::test]
    async fn kontak_saling_memperkenalkan() {
        let (da, db, dc) = (Dir::new(), Dir::new(), Dir::new());
        let (hub, a, b) = (node(&dc).await, node(&da).await, node(&db).await);
        hub.dial(addr(&a), None).await.unwrap();
        until("hub dan a", || a.online(&hub.id) && hub.online(&a.id)).await;
        assert!(!a.online(&b.id));
        hub.dial(addr(&b), None).await.unwrap();
        until("a dan b saling kenal", || a.online(&b.id) && b.online(&a.id)).await;
        // Alamat yang ternyata milik PC lain ditolak karena kuncinya berbeda.
        let d = Dir::new();
        let stranger = node(&d).await;
        let fake = if a.id < "f".repeat(64) { "f".repeat(64) } else { unreachable!() };
        a.on_peers(vec![(fake.clone(), addr(&stranger))]);
        sleep(Duration::from_millis(500)).await;
        assert!(!a.online(&fake) && !a.online(&stranger.id));
    }

    #[test]
    fn alamat_dari_kontak_dibatasi() {
        let ok = |s: &str| is_lan(&s.parse().unwrap());
        assert!(ok("10.50.0.75:47801") && ok("192.168.1.9:47801"));
        for s in ["8.8.8.8:47801", "127.0.0.1:47801", "169.254.1.1:47801", "10.50.0.75:22", "[::1]:47801"] {
            assert!(!ok(s), "{s}");
        }
    }

    #[test]
    fn pencarian_hanya_di_sekitar_alamat_lama() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let own = [(ip("10.60.0.254"), ip("255.255.254.0")), (ip("127.0.0.1"), ip("255.0.0.0"))];
        let find = |l: &[&str]| nearby(&l.iter().map(|s| ip(s)).collect::<Vec<_>>(), &own);
        let got = find(&["10.50.0.75", "10.50.0.80"]);
        assert_eq!((got.len(), got[0], got[253], got[507]), (508, ip("10.50.0.1"), ip("10.50.0.254"), ip("10.50.1.254")));
        // Jaringan sendiri, rumah, dan internet tidak dicari.
        assert!(find(&["10.60.1.7", "192.168.1.5", "8.8.8.8", "127.0.0.1"]).is_empty());
        assert_eq!(find(&["10.1.1.1", "10.1.2.1", "10.1.3.1", "10.1.4.1", "10.1.5.1"]).len(), SEARCH_NETS * 254);
        assert!(nearby(&[ip("10.50.0.75")], &[]).is_empty());
        let small = [(ip("10.60.0.254"), ip("255.255.255.0"))];
        assert_eq!(nearby(&[ip("10.50.0.75")], &small).len(), 254);
    }

    #[tokio::test]
    async fn pc_yang_pindah_alamat_ditemukan() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        let closed = { let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap(); l.local_addr().unwrap() };
        // Program lain yang memakai port itu dan tidak pernah menjawab.
        let mute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        a.probe(vec![closed, mute.local_addr().unwrap(), addr(&b)]).await;
        until("ditemukan", || a.online(&b.id) && b.online(&a.id)).await;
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
        w.send(&Out::Wire(Wire::Hello { name: "Uji".into(), pc: "UJI".into(), photo: String::new() })).await.unwrap();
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
