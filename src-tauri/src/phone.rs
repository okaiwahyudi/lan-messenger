//! LAN Messenger di browser HP. PC ini menyajikan halamannya (folder `hp/`) di jaringan lokal, dan HP memakai
//! akun PC ini. Tidak ada server lain dan tidak ada yang lewat internet.
//!
//! Alamatnya HTTP biasa, jadi isinya disandikan sendiri: kode QR membawa kunci sekali pakai (di belakang `#`,
//! tidak pernah terkirim lewat jaringan), dan dengan kunci itu HP menerima kunci tetapnya. Semua permintaan dan
//! jawaban sesudahnya disandikan dengan XChaCha20-Poly1305.

use crate::{
    link::{hex, unhex, Res},
    media::image_kind,
    node::{clean, local_ip, now, Event, Node},
    own::Part,
    preview::AUTO_MAX,
};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    header::{self, HeaderValue},
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    convert::Infallible,
    net::{IpAddr, Ipv4Addr},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tokio::{
    net::TcpListener,
    sync::{watch, Semaphore},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

type Key = [u8; 32];

/// Kode QR yang sudah lama tampil diganti, dan yang sebelumnya masih berlaku sebentar.
const QR_FRESH: Duration = Duration::from_secs(5 * 60);
const QR_VALID: Duration = Duration::from_secs(10 * 60);
/// HP menunggu kabar selama ini, lalu bertanya lagi.
const WAIT: Duration = Duration::from_secs(25);
/// HP dianggap sedang memakai halamannya jika bertanya dalam waktu ini.
const LIVE: i64 = 40_000;
const LAST_WORD: Duration = Duration::from_secs(2);
const MAX_PHONES: usize = 10;
const MAX_CONNS: usize = 64;
/// Permintaan yang sudah dipakai diingat sampai sebanyak ini, lalu sesinya diganti.
const MAX_USED: usize = 20_000;
const SMALL: usize = 64 * 1024;
const LARGE: usize = AUTO_MAX as usize + SMALL;

#[derive(Serialize, Deserialize, Clone)]
struct Phone {
    id: String,
    name: String,
    key: String,
    /// Terakhir dipakai.
    seen: i64,
}

struct Pairing {
    key: Key,
    at: Instant,
    /// HP yang sudah terhubung dan sedang memasang ikon di Layar Utama. Ikon itu punya penyimpanan sendiri.
    phone: Option<String>,
}

/// Nomor acak yang berganti setiap aplikasi dibuka, supaya rekaman permintaan lama tidak bisa diputar ulang.
struct Session {
    no: String,
    used: HashSet<[u8; 24]>,
}

impl Session {
    fn new() -> Self {
        Session { no: hex(&random::<16>()), used: HashSet::new() }
    }
}

/// Yang perlu dilakukan di luar jaringan: `true` jika percakapannya dibalas, `false` jika hanya dibaca.
type OnUse = Box<dyn Fn(&str, bool) + Send + Sync>;
type OnPhones = Box<dyn Fn(Option<&str>) + Send + Sync>;

pub struct Phones {
    task: Mutex<Option<(u16, JoinHandle<()>)>>,
    /// Kode QR sedang tampil di PC.
    shown: AtomicBool,
    /// Hanya satu yang membuka atau menutup port pada satu waktu.
    turn: tokio::sync::Mutex<()>,
    phones: Mutex<Vec<Phone>>,
    pairing: Mutex<Vec<Pairing>>,
    sessions: Mutex<HashMap<String, Session>>,
    /// Nomor kabar terakhir, dan nomor perubahan data terakhir.
    news: watch::Sender<(i64, i64)>,
    typing: Mutex<HashMap<(String, String), Instant>>,
    /// Kiriman yang sudah dikerjakan, supaya yang diulang karena jaringan putus tidak menjadi dua pesan.
    done: Mutex<VecDeque<String>>,
    on_use: OnUse,
    on_phones: OnPhones,
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("Windows tidak memberi angka acak");
    b
}

fn seal(key: &Key, about: &str, data: &[u8]) -> Vec<u8> {
    let nonce = random::<24>();
    let mut out = nonce.to_vec();
    let sealed = XChaCha20Poly1305::new(&(*key).into()).encrypt(&XNonce::from(nonce), Payload { msg: data, aad: about.as_bytes() });
    out.extend(sealed.expect("data terlalu besar untuk disandikan"));
    out
}

fn open(key: &Key, about: &str, data: &[u8]) -> Option<([u8; 24], Vec<u8>)> {
    let (nonce, sealed) = data.split_at_checked(24)?;
    let nonce: [u8; 24] = nonce.try_into().ok()?;
    let plain = XChaCha20Poly1305::new(&(*key).into()).decrypt(&XNonce::from(nonce), Payload { msg: sealed, aad: about.as_bytes() });
    Some((nonce, plain.ok()?))
}

/// Isi yang disandikan: panjang JSON (4 byte), JSON, lalu isi foto jika ada.
fn frame(head: &Value, body: &[u8]) -> Vec<u8> {
    let head = head.to_string();
    let mut out = (head.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(body);
    out
}

fn unframe(data: &[u8]) -> Option<(Value, &[u8])> {
    let (len, rest) = data.split_first_chunk::<4>()?;
    let (head, body) = rest.split_at_checked(u32::from_be_bytes(*len) as usize)?;
    Some((serde_json::from_slice(head).ok()?, body))
}

/// Empat angka untuk dicocokkan pengguna di PC dan HP.
fn code(key: &Key) -> String {
    let h = blake3::derive_key("LAN Messenger kode HP", key);
    format!("{:04}", u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 10_000)
}

/// Murni LAN: alamat dari internet tidak dilayani, walau portnya terbuka di router.
fn is_local(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(ip) if ip.is_private() || ip.is_loopback() || ip.is_link_local())
}

/// Pengujian otomatis memakai port bebas, supaya tidak berebut dengan aplikasi yang sedang terbuka.
fn address() -> (Ipv4Addr, u16) {
    if cfg!(test) { (Ipv4Addr::LOCALHOST, 0) } else { (Ipv4Addr::UNSPECIFIED, crate::node::tcp_port() + 1) }
}

type Reply = Response<Full<Bytes>>;

fn reply(status: StatusCode, kind: &'static str, body: impl Into<Bytes>) -> Reply {
    let mut r = Response::new(Full::new(body.into()));
    *r.status_mut() = status;
    let h = r.headers_mut();
    let mut set = |k, v| drop(h.insert(k, HeaderValue::from_static(v)));
    set(header::CONTENT_TYPE, kind);
    set(header::CACHE_CONTROL, "no-store");
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::CONTENT_SECURITY_POLICY, "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; media-src blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'");
    r
}

const BYTES: &str = "application/octet-stream";

fn refuse(status: StatusCode) -> Reply {
    reply(status, "text/plain; charset=utf-8", "")
}

fn page(path: &str) -> Option<Reply> {
    let (kind, body): (_, &'static [u8]) = match path {
        "/" => ("text/html; charset=utf-8", include_bytes!("../../hp/index.html")),
        "/hp.css" => ("text/css; charset=utf-8", include_bytes!("../../hp/hp.css")),
        "/hp.js" => ("text/javascript; charset=utf-8", include_bytes!("../../hp/hp.js")),
        "/en.js" => ("text/javascript; charset=utf-8", include_bytes!("../../ui/en.js")),
        "/bahasa.js" => ("text/javascript; charset=utf-8", include_bytes!("../../ui/bahasa.js")),
        "/sandi.js" => ("text/javascript; charset=utf-8", include_bytes!("../../hp/sandi.js")),
        "/ikon.png" => ("image/png", include_bytes!("../../hp/ikon.png")),
        _ => return None,
    };
    Some(reply(StatusCode::OK, kind, body))
}

/// Yang terlihat di menu HP.
#[derive(Serialize)]
pub struct Status {
    /// Kenapa halaman HP tidak bisa dibuka. Kosong jika tidak ada masalah.
    error: String,
    url: String,
    /// Gambar kode QR: ukuran sisi dan garis SVG-nya. Kosong jika tidak diminta.
    size: i32,
    path: String,
    code: String,
    phones: Vec<Value>,
}

impl Phones {
    pub fn new(on_use: OnUse, on_phones: OnPhones) -> Arc<Self> {
        Arc::new(Phones {
            task: Default::default(),
            shown: Default::default(),
            turn: Default::default(),
            phones: Default::default(),
            pairing: Default::default(),
            sessions: Default::default(),
            news: watch::Sender::new((now(), 0)),
            typing: Default::default(),
            done: Default::default(),
            on_use,
            on_phones,
        })
    }

    /// Dipanggil untuk setiap kejadian di PC ini, supaya HP yang menunggu segera tahu.
    pub fn event(&self, e: &Event) {
        match e {
            Event::Changed | Event::NewMessage { .. } | Event::Removed { .. } => self.tell(true),
            Event::Typing { from, chat, on } => {
                let mut typing = self.typing.lock().unwrap();
                let who = (chat.clone(), from.clone());
                let _ = if *on { typing.insert(who, Instant::now()) } else { typing.remove(&who) };
                drop(typing);
                self.tell(false);
            }
            _ => {}
        }
    }

    fn tell(&self, data: bool) {
        self.news.send_modify(|(any, changed)| {
            *any += 1;
            if data {
                *changed = *any;
            }
        });
    }

    /* ---------- Membuka dan menutup ---------- */

    // Tidak ada saklar: PC hanya bisa dihubungi HP selama kode QR tampil atau ada HP yang terhubung.

    /// Dipanggil sekali saat aplikasi dibuka.
    pub async fn load(self: &Arc<Self>, node: &Arc<Node>) {
        let saved = node.store.get("phones").ok().flatten().and_then(|t| serde_json::from_str(&t).ok());
        *self.phones.lock().unwrap() = saved.unwrap_or_default();
        if let Err(e) = self.settle(node).await {
            eprintln!("halaman HP tidak bisa dibuka: {e}");
        }
    }

    fn any(&self) -> bool {
        !self.phones.lock().unwrap().is_empty()
    }

    /// Menyesuaikan port dengan keadaan: dibuka jika masih diperlukan, ditutup jika tidak.
    async fn settle(self: &Arc<Self>, node: &Arc<Node>) -> Result<(), String> {
        let _one = self.turn.lock().await;
        if self.shown.load(Ordering::SeqCst) || self.any() {
            return self.listen(node).await;
        }
        self.stop();
        Ok(())
    }

    /// Dipanggil menu HP. `open`: halamannya sedang terlihat. `more`: kode QR untuk HP tambahan diminta.
    pub async fn show(self: &Arc<Self>, node: &Arc<Node>, open: bool, more: bool) -> Status {
        let qr = open && (more || !self.any());
        self.shown.store(qr, Ordering::SeqCst);
        if !qr {
            // Kode yang sudah tidak tampil tidak berlaku lagi.
            self.pairing.lock().unwrap().clear();
        }
        let error = self.settle(node).await.err().unwrap_or_default();
        Status { error, ..self.status(qr) }
    }

    fn stop(&self) {
        if let Some((_, task)) = self.task.lock().unwrap().take() {
            task.abort();
        }
        self.pairing.lock().unwrap().clear();
    }

    fn running(&self) -> Option<u16> {
        self.task.lock().unwrap().as_ref().map(|t| t.0)
    }

    async fn listen(self: &Arc<Self>, node: &Arc<Node>) -> Result<(), String> {
        if self.running().is_some() {
            return Ok(());
        }
        let (bind, port) = address();
        // Baru saja dimatikan: port lamanya kadang belum lepas.
        let mut tries = 0;
        let listener = loop {
            match TcpListener::bind((bind, port)).await {
                Ok(l) => break l,
                Err(_) if tries < 10 => tokio::time::sleep(Duration::from_millis(100)).await,
                Err(_) => return Err(format!("Port {port} sedang dipakai program lain.")),
            }
            tries += 1;
        };
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let task = tokio::spawn(self.clone().accept(node.clone(), listener));
        *self.task.lock().unwrap() = Some((port, task));
        Ok(())
    }

    /// Koneksinya ikut putus saat tugas ini dihentikan, karena `JoinSet` ikut dibuang.
    async fn accept(self: Arc<Self>, node: Arc<Node>, listener: TcpListener) {
        let room = Arc::new(Semaphore::new(MAX_CONNS));
        let mut conns = JoinSet::new();
        loop {
            let Ok((stream, addr)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            while conns.try_join_next().is_some() {}
            if !is_local(addr.ip()) {
                continue;
            }
            let Ok(place) = room.clone().try_acquire_owned() else { continue };
            let _ = stream.set_nodelay(true);
            let (me, node) = (self.clone(), node.clone());
            conns.spawn(async move {
                let _place = place;
                let serve = service_fn(move |req| {
                    let (me, node) = (me.clone(), node.clone());
                    async move { Ok::<_, Infallible>(me.serve(node, req).await) }
                });
                let _ = http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(Duration::from_secs(60))
                    .serve_connection(TokioIo::new(stream), serve)
                    .await;
            });
        }
    }

    /* ---------- Kode QR dan daftar HP ---------- */

    /// Kunci untuk kode QR yang tampil sekarang.
    fn pairing_key(&self) -> Key {
        let mut list = self.pairing.lock().unwrap();
        list.retain(|p| p.at.elapsed() < QR_VALID);
        if let Some(p) = list.iter().rev().find(|p| p.phone.is_none() && p.at.elapsed() < QR_FRESH) {
            return p.key;
        }
        let key = random();
        list.push(Pairing { key, at: Instant::now(), phone: None });
        key
    }

    /// Kunci sekali pakai supaya ikon di Layar Utama memakai sambungan HP yang sama.
    fn icon_key(&self, id: &str) -> Key {
        let mut list = self.pairing.lock().unwrap();
        list.retain(|p| p.at.elapsed() < QR_VALID && p.phone.as_deref() != Some(id));
        let key = random();
        list.push(Pairing { key, at: Instant::now(), phone: Some(id.into()) });
        key
    }

    /// Menukar kunci ikon dengan sambungan HP-nya. `None` jika ini kode QR biasa.
    fn take_icon(&self, key: &Key) -> Option<Value> {
        let mut list = self.pairing.lock().unwrap();
        let at = list.iter().position(|p| p.key == *key && p.phone.is_some())?;
        let id = list.remove(at).phone?;
        drop(list);
        let phones = self.phones.lock().unwrap();
        let p = phones.iter().find(|p| p.id == id)?;
        Some(json!({ "id": p.id, "key": p.key, "pc": pc() }))
    }

    /// Ada HP yang sedang membuka LAN Messenger.
    pub fn in_use(&self) -> bool {
        self.phones.lock().unwrap().iter().any(|p| now() - p.seen < LIVE)
    }

    pub fn status(&self, qr: bool) -> Status {
        let list = self.phones.lock().unwrap().iter()
            .map(|p| json!({ "id": p.id, "name": p.name, "seen": p.seen, "live": now() - p.seen < LIVE })).collect();
        let Some(port) = self.running() else {
            return Status { error: String::new(), url: String::new(), size: 0, path: String::new(), code: String::new(), phones: list };
        };
        let mut s = Status { error: String::new(), url: format!("http://{}:{port}/", local_ip()), size: 0, path: String::new(), code: String::new(), phones: list };
        if qr {
            let key = self.pairing_key();
            if let Ok(q) = qrcodegen::QrCode::encode_text(&format!("{}#{}", s.url, hex(&key)), qrcodegen::QrCodeEcc::Medium) {
                (s.size, s.code) = (q.size(), code(&key));
                for (y, x) in (0..q.size()).flat_map(|y| (0..q.size()).map(move |x| (y, x))).filter(|&(y, x)| q.get_module(x, y)) {
                    s.path += &format!("M{x} {y}h1v1h-1z");
                }
            }
        }
        s
    }

    fn save(&self, node: &Node) {
        let text = serde_json::to_string(&*self.phones.lock().unwrap()).unwrap_or_default();
        let _ = node.store.set("phones", &text);
    }

    pub fn drop_phone(&self, node: &Arc<Node>, id: &str) {
        self.phones.lock().unwrap().retain(|p| p.id != id);
        self.sessions.lock().unwrap().remove(id);
        self.pairing.lock().unwrap().retain(|p| p.phone.as_deref() != Some(id));
        self.save(node);
        node.stop_uploads(id, None);
        // Yang sedang menunggu kabar dibangunkan, lalu ditolak.
        self.tell(false);
        (self.on_phones)(None);
    }

    fn key_of(&self, id: &str) -> Option<Key> {
        let list = self.phones.lock().unwrap();
        unhex(&list.iter().find(|p| p.id == id)?.key)?.try_into().ok()
    }

    /* ---------- Permintaan ---------- */

    async fn serve(self: Arc<Self>, node: Arc<Node>, req: Request<Incoming>) -> Reply {
        let path = req.uri().path().to_string();
        match *req.method() {
            Method::GET => page(&path).unwrap_or_else(|| refuse(StatusCode::NOT_FOUND)),
            Method::POST => match path.split('/').collect::<Vec<_>>()[..] {
                ["", "kenal"] => self.meet(&node, req).await,
                ["", "hp", id] => self.ask(node, req, id).await,
                _ => refuse(StatusCode::NOT_FOUND),
            },
            _ => refuse(StatusCode::METHOD_NOT_ALLOWED),
        }
    }

    /// HP yang baru memindai kode QR. `{}` hanya bertanya nama PC, `{name}` menghubungkan.
    async fn meet(&self, node: &Arc<Node>, req: Request<Incoming>) -> Reply {
        let Some(body) = read(req, SMALL).await else { return refuse(StatusCode::BAD_REQUEST) };
        let keys: Vec<Key> = self.pairing.lock().unwrap().iter().filter(|p| p.at.elapsed() < QR_VALID).map(|p| p.key).collect();
        let found = keys.into_iter().find_map(|k| Some((k, open(&k, "kenal", &body)?.1)));
        let Some((key, Some((want, _)))) = found.as_ref().map(|(k, plain)| (*k, unframe(plain))) else {
            return refuse(StatusCode::FORBIDDEN);
        };
        if let Some(answer) = self.take_icon(&key) {
            return reply(StatusCode::OK, BYTES, seal(&key, "kenal-jawab", &frame(&answer, &[])));
        }
        let answer = match want["name"].as_str().map(clean).filter(|n| !n.is_empty()) {
            None => json!({ "pc": pc(), "me": node.name(), "code": code(&key) }),
            Some(name) => {
                // Sekali pakai: dari dua permintaan bersamaan, hanya satu yang mendapat kuncinya.
                let mut list = self.pairing.lock().unwrap();
                let before = list.len();
                list.retain(|p| p.key != key);
                if list.len() == before {
                    return refuse(StatusCode::FORBIDDEN);
                }
                drop(list);
                let p = Phone { id: hex(&random::<8>()), name: name.clone(), key: hex(&random::<32>()), seen: now() };
                let answer = json!({ "id": p.id, "key": p.key, "pc": pc() });
                {
                    let mut phones = self.phones.lock().unwrap();
                    if phones.len() >= MAX_PHONES {
                        let full = frame(&json!({ "err": format!("Sudah ada {MAX_PHONES} HP. Putuskan salah satu di PC dulu.") }), &[]);
                        return reply(StatusCode::OK, BYTES, seal(&key, "kenal-jawab", &full));
                    }
                    phones.push(p);
                }
                self.save(node);
                (self.on_phones)(Some(&name));
                answer
            }
        };
        reply(StatusCode::OK, BYTES, seal(&key, "kenal-jawab", &frame(&answer, &[])))
    }

    async fn ask(self: Arc<Self>, node: Arc<Node>, req: Request<Incoming>, id: &str) -> Reply {
        let Some(key) = self.key_of(id) else { return refuse(StatusCode::UNAUTHORIZED) };
        let session = req.headers().get("sesi").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        let current = self.sessions.lock().unwrap().entry(id.into()).or_insert_with(Session::new).no.clone();
        if session != current {
            return reply(StatusCode::CONFLICT, BYTES, seal(&key, &format!("sesi|{id}"), &frame(&json!({ "sesi": current }), &[])));
        }
        let Some(body) = read(req, LARGE).await else { return refuse(StatusCode::BAD_REQUEST) };
        let Some((nonce, plain)) = open(&key, &format!("tanya|{id}|{session}"), &body) else { return refuse(StatusCode::FORBIDDEN) };
        drop(body);
        {
            let mut all = self.sessions.lock().unwrap();
            let Some(s) = all.get_mut(id).filter(|s| s.no == session) else { return refuse(StatusCode::UNAUTHORIZED) };
            // Permintaan yang sama tidak dikerjakan dua kali.
            if !s.used.insert(nonce) {
                return refuse(StatusCode::FORBIDDEN);
            }
            if s.used.len() > MAX_USED {
                *s = Session::new();
            }
        }
        self.used_now(&node, id);
        let Some((want, _)) = unframe(&plain) else { return refuse(StatusCode::BAD_REQUEST) };
        let bye = want["do"] == "bye";
        let answer = if want["do"] == "wait" {
            Ok((self.wait(want["seq"].as_i64().unwrap_or_default()).await, vec![]))
        } else {
            let (me, at, id) = (self.clone(), node.clone(), id.to_string());
            tokio::task::spawn_blocking(move || match unframe(&plain) {
                Some((want, data)) => me.act(&at, &id, &want, data),
                None => Err("Permintaan tidak dikenal.".into()),
            }).await.unwrap_or_else(|_| Err("Permintaan ini gagal di PC.".into()))
        };
        if bye {
            self.settle_later(node);
        }
        // Diputuskan selagi menunggu kabar: jangan dijawab lagi.
        if self.key_of(id).is_none() {
            return refuse(StatusCode::UNAUTHORIZED);
        }
        let plain = match &answer {
            Ok((head, data)) => frame(&json!({ "ok": head }), data),
            Err(e) => frame(&json!({ "err": e }), &[]),
        };
        reply(StatusCode::OK, BYTES, seal(&key, &format!("jawab|{}", hex(&nonce)), &plain))
    }

    /// Setelah HP diputuskan. Ditunda supaya HP itu masih menerima jawaban bahwa ia sudah diputuskan.
    fn settle_later(self: &Arc<Self>, node: Arc<Node>) {
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(LAST_WORD).await;
            let _ = me.settle(&node).await;
        });
    }

    fn name_of(&self, id: &str) -> String {
        self.phones.lock().unwrap().iter().find(|p| p.id == id).map_or("HP".into(), |p| p.name.clone())
    }

    fn used_now(&self, node: &Node, id: &str) {
        let mut list = self.phones.lock().unwrap();
        let Some(p) = list.iter_mut().find(|p| p.id == id) else { return };
        let before = std::mem::replace(&mut p.seen, now());
        drop(list);
        if now() - before > LIVE {
            self.save(node);
            (self.on_phones)(None);
        }
    }

    async fn wait(&self, seq: i64) -> Value {
        let mut news = self.news.subscribe();
        let _ = timeout(WAIT, news.wait_for(|n| n.0 != seq)).await;
        let (seq, data) = *news.borrow();
        let mut typing = self.typing.lock().unwrap();
        typing.retain(|_, at| at.elapsed() < Duration::from_secs(7));
        json!({ "seq": seq, "data": data, "typing": typing.keys().collect::<Vec<_>>() })
    }

    /// Mengerjakan satu permintaan dari HP yang sudah terbukti kuncinya.
    fn act(self: &Arc<Self>, node: &Arc<Node>, id: &str, want: &Value, data: &[u8]) -> Result<(Value, Vec<u8>), String> {
        let text = |k: &str| want[k].as_str().unwrap_or_default();
        let chat = text("chat");
        let own = chat == node.id;
        let empty = |_| (Value::Null, vec![]);
        let re = want["re"].as_str().filter(|r| !r.is_empty());
        let quote = || re.and_then(|uid| node.quote(chat, uid));
        let list = |k: &str| -> Vec<String> { want[k].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect() };
        // Perubahan grup tidak selalu dikabarkan: di PC tampilannya sendiri yang memuat ulang.
        let changed = |_| {
            (node.notify)(Event::Changed);
            empty(())
        };
        match text("do") {
            "all" => Ok((all(node)?, vec![])),
            "messages" => {
                let list = node.messages_upto(chat, None)?;
                Ok((serde_json::to_value(list).map_err(|e| e.to_string())?, vec![]))
            }
            // Yang belum dibaca di chat diri sendiri adalah kiriman HP ini untuk dibaca di PC.
            "read" if own => Ok(empty(())),
            "read" => {
                (self.on_use)(chat, false);
                node.mark_read(chat).map(empty)
            }
            "typing" => {
                node.typing(chat, want["on"] == true);
                Ok(empty(()))
            }
            "send" => self.once(text("no"), || {
                let uid = node.say_from(chat, text("text"), quote(), false, Some(&self.name_of(id)))?;
                if want["card"] != false {
                    node.add_card(vec![(chat.into(), uid)], text("text"));
                }
                if !own {
                    (self.on_use)(chat, true);
                }
                Ok(())
            }).map(empty),
            // Kartu untuk link yang sedang ditulis di HP. PC ini yang membuka situsnya.
            "card" => {
                let card = tauri::async_runtime::block_on(node.card_for(text("text")));
                Ok((serde_json::to_value(card).map_err(|e| e.to_string())?, vec![]))
            }
            "edit" => self.once(text("no"), || node.edit_message(chat, text("uid"), text("text"))).map(empty),
            "react" => self.once(text("no"), || node.react(chat, text("uid"), text("emoji"))).map(empty),
            "delete" => self.once(text("no"), || node.delete_message(chat, text("uid"), want["all"] == true)).map(empty),
            "forward" => {
                let to = list("to");
                if to.is_empty() {
                    return Err("Pilih dulu penerimanya.".into());
                }
                self.once(text("no"), || {
                    to.iter().filter(|id| **id != node.id).for_each(|id| (self.on_use)(id, true));
                    node.forward(chat, text("uid"), &to, Some(&self.name_of(id)))
                }).map(empty)
            }
            "deleteChat" => self.once(text("no"), || {
                (self.on_use)(chat, true);
                node.delete_chat(chat)
            }).map(empty),
            // Jawabannya ID grup, atau kosong jika permintaan ini ulangan.
            "newGroup" => {
                let mut group = Value::Null;
                self.once(text("no"), || node.create_group(text("name"), &list("members")).map(|id| group = json!(id)))?;
                changed(());
                Ok((group, vec![]))
            }
            "addMembers" => self.once(text("no"), || node.add_members(chat, &list("members"))).map(changed),
            "removeMember" => self.once(text("no"), || node.remove_member(chat, text("member"))).map(changed),
            "renameGroup" => node.rename_group(chat, text("name")).map(empty),
            "groupPhoto" => node.set_group_photo(chat, data).map(empty),
            "muteGroup" => {
                if want["on"] == true {
                    (self.on_use)(chat, false);
                }
                node.mute_group(chat, want["on"] == true).map(empty)
            }
            "leaveGroup" => self.once(text("no"), || {
                (self.on_use)(chat, false);
                node.leave_group(chat)
            }).map(empty),
            "announce" => self.once(text("no"), || node.broadcast(&list("to"), text("text"), want["urgent"] == true)).map(empty),
            "announces" => Ok((serde_json::to_value(node.announces()?).map_err(|e| e.to_string())?, vec![])),
            // Menerima file ke PC, atau menolak dan membatalkannya.
            "accept" => node.accept_file(chat, text("uid")).map(empty),
            "cancel" => node.cancel_file(chat, text("uid"), want["me"] == true).map(empty),
            // File sepotong demi sepotong. Jawabannya jumlah byte yang sudah diterima PC.
            "file" => {
                let (Some(size), Some(offset)) = (want["size"].as_u64(), want["offset"].as_u64()) else { return Err("Kiriman ini tidak dikenal.".into()) };
                let part = Part { chat, re, no: text("no"), name: text("name"), size, offset, data };
                let done = node.upload((id, &self.name_of(id)), part)?;
                if done == size && !own && !chat.is_empty() {
                    (self.on_use)(chat, true);
                }
                Ok((json!(done), vec![]))
            }
            "stopFile" => {
                node.stop_uploads(id, Some(text("no")));
                Ok(empty(()))
            }
            // Sepotong file untuk disimpan di HP, lalu kabar bahwa sudah tersimpan.
            "part" => node.file_part(chat, text("uid"), want["me"] == true, want["offset"].as_u64().unwrap_or_default()).map(|(size, data)| (json!(size), data)),
            "taken" => node.file_taken(text("uid")).map(empty),
            "photo" if own => Err("Muat ulang halaman ini di HP, lalu coba lagi.".into()),
            "photo" => self.once(text("no"), || {
                let (_, ext) = image_kind(data).ok_or("Ini bukan foto yang dikenal.")?;
                let name = text("name").rsplit_once('.').map_or(text("name"), |n| n.0);
                let path = node.save_paste(&format!("{}.{ext}", if name.is_empty() { "Foto" } else { name }), data)?;
                node.send_path(chat, &path, re).map(|_| (self.on_use)(chat, true))
            }).map(empty),
            "media" => {
                let data = node.media(text("from"), text("hash"))?;
                Ok((json!(image_kind(&data).map(|k| k.0)), data))
            }
            "picture" => node.picture(chat, text("uid"), want["me"] == true).map(|(kind, data)| (json!(kind), data)),
            "icon" => Ok((json!(hex(&self.icon_key(id))), vec![])),
            "bye" => {
                self.drop_phone(node, id);
                Ok(empty(()))
            }
            _ => Err("PC ini belum mengenal permintaan itu. Perbarui LAN Messenger di PC.".into()),
        }
    }

    fn once(&self, no: &str, work: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        {
            let mut done = self.done.lock().unwrap();
            if no.is_empty() || no.len() > 64 || done.iter().any(|d| d == no) {
                return Ok(());
            }
            done.push_back(no.into());
            if done.len() > 500 {
                done.pop_front();
            }
        }
        let result = work();
        if result.is_err() {
            self.done.lock().unwrap().retain(|d| d != no);
        }
        result
    }
}

fn pc() -> String {
    crate::node::env("COMPUTERNAME")
}

/// Daftar orang dan grup, tanpa hal yang tidak dibutuhkan HP seperti folder dan alamat IP.
fn all(node: &Node) -> Result<Value, String> {
    let s = node.snapshot()?;
    let mut v = json!({ "people": s.people, "groups": s.groups, "pc": s.me.pc, "me": { "id": s.me.id, "name": s.me.name, "photo": s.me.photo } });
    v["own"] = json!({ "id": s.own.id, "name": s.own.name, "photo": s.own.photo, "last": s.own.last, "order": s.own.order });
    for p in v["people"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        p.remove("ip");
    }
    Ok(v)
}

/// Seluruh isi permintaan, atau None jika terlalu besar atau terputus.
async fn read(req: Request<Incoming>, max: usize) -> Option<Bytes> {
    let body = Limited::new(req.into_body(), max).collect();
    Some(timeout(Duration::from_secs(300), body).await.ok()?.ok()?.to_bytes())
}

/* ---------- Dipakai oleh menu HP ---------- */

#[tauri::command]
pub async fn phone_status(window: WebviewWindow, phones: State<'_, Arc<Phones>>, node: State<'_, Arc<Node>>, open: bool, more: bool) -> Result<Status, String> {
    // Jendelanya disembunyikan ke tray: kode QR-nya juga tidak terlihat lagi.
    let open = open && window.is_visible().unwrap_or(true);
    Ok(phones.show(&node, open, more).await)
}

#[tauri::command]
pub async fn phone_drop(phones: State<'_, Arc<Phones>>, node: State<'_, Arc<Node>>, id: String) -> Result<(), String> {
    phones.drop_phone(&node, &id);
    phones.settle_later(node.inner().clone());
    Ok(())
}

/// Membuka folder tempat file dari HP.
#[tauri::command]
pub async fn phone_folder(node: State<'_, Arc<Node>>) -> Result<(), String> {
    tauri_plugin_opener::open_path(node.phone_dir()?, None::<&str>).map_err(|e| e.to_string())
}

/// `Phones` yang tersambung ke notifikasi dan jendela aplikasi.
pub fn for_app(app: &AppHandle) -> Arc<Phones> {
    let (a, b) = (app.clone(), app.clone());
    Phones::new(
        Box::new(move |chat, replied| if replied { crate::notice::replied(&a, chat) } else { crate::notice::seen(&a, chat) }),
        Box::new(move |name| drop(b.emit_to("main", "phones", name))),
    )
}

pub fn start(app: &AppHandle) -> Res<()> {
    let (phones, node) = (app.state::<Arc<Phones>>().inner().clone(), app.state::<Arc<Node>>().inner().clone());
    tauri::async_runtime::block_on(phones.load(&node));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nisi foto";

    async fn phones(n: &Arc<Node>) -> Arc<Phones> {
        let p = Phones::new(Box::new(|_, _| {}), Box::new(|_| {}));
        p.listen(n).await.unwrap();
        p
    }

    async fn http(p: &Phones, head: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, p.running().unwrap())).await.unwrap();
        s.write_all(format!("{head} HTTP/1.1\r\nhost: a\r\nconnection: close\r\ncontent-length: {}\r\n", body.len()).as_bytes()).await.unwrap();
        if !head.contains('\n') {
            s.write_all(b"\r\n").await.unwrap();
        }
        let _ = s.write_all(body).await;
        let mut out = vec![];
        let _ = s.read_to_end(&mut out).await;
        let at = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (std::str::from_utf8(&out[9..12]).unwrap().parse().unwrap(), out[at + 4..].to_vec())
    }

    async fn meet(p: &Phones, key: &Key, want: Value) -> Option<Value> {
        let (status, body) = http(p, "POST /kenal", &seal(key, "kenal", &frame(&want, &[]))).await;
        (status == 200).then(|| unframe(&open(key, "kenal-jawab", &body).unwrap().1).unwrap().0)
    }

    struct Hp { id: String, key: Key, session: String }

    impl Hp {
        async fn new(p: &Phones) -> Self {
            let a = meet(p, &p.pairing_key(), json!({ "name": "iPhone Uji" })).await.unwrap();
            let mut hp = Hp { id: a["id"].as_str().unwrap().into(), key: unhex(a["key"].as_str().unwrap()).unwrap().try_into().unwrap(), session: String::new() };
            let (status, body) = hp.raw(p, b"").await;
            assert_eq!(status, 409);
            hp.session = unframe(&open(&hp.key, &format!("sesi|{}", hp.id), &body).unwrap().1).unwrap().0["sesi"].as_str().unwrap().into();
            hp
        }
        async fn raw(&self, p: &Phones, body: &[u8]) -> (u16, Vec<u8>) {
            // Header tambahan disisipkan sebelum baris kosong.
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, p.running().unwrap())).await.unwrap();
            s.write_all(format!("POST /hp/{} HTTP/1.1\r\nhost: a\r\nconnection: close\r\nsesi: {}\r\ncontent-length: {}\r\n\r\n", self.id, self.session, body.len()).as_bytes()).await.unwrap();
            let _ = s.write_all(body).await;
            let mut out = vec![];
            let _ = s.read_to_end(&mut out).await;
            let at = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            (std::str::from_utf8(&out[9..12]).unwrap().parse().unwrap(), out[at + 4..].to_vec())
        }
        fn sealed(&self, want: Value, data: &[u8]) -> Vec<u8> {
            seal(&self.key, &format!("tanya|{}|{}", self.id, self.session), &frame(&want, data))
        }
        async fn ask(&self, p: &Phones, want: Value, data: &[u8]) -> Result<(Value, Vec<u8>), String> {
            let body = self.sealed(want, data);
            let (status, out) = self.raw(p, &body).await;
            if status != 200 {
                return Err(status.to_string());
            }
            let plain = open(&self.key, &format!("jawab|{}", hex(&body[..24])), &out).expect("jawaban tidak terbuka").1;
            let (head, data) = unframe(&plain).unwrap();
            match head["err"].as_str() { Some(e) => Err(e.into()), None => Ok((head["ok"].clone(), data.to_vec())) }
        }
    }

    #[test]
    fn hanya_alamat_lokal() {
        let ok = |s: &str| is_local(s.parse().unwrap());
        assert!(ok("192.168.1.5") && ok("10.0.0.9") && ok("172.16.3.3") && ok("127.0.0.1"));
        assert!(!ok("8.8.8.8") && !ok("100.64.0.1") && !ok("::1"));
    }

    #[test]
    fn bungkus_rusak_ditolak() {
        assert!(unframe(b"").is_none() && unframe(&[0, 0, 0, 9, b'{']).is_none() && unframe(&[255; 8]).is_none());
        let k = random();
        let s = seal(&k, "a", b"isi");
        assert_eq!(open(&k, "a", &s).unwrap().1, b"isi");
        assert!(open(&k, "b", &s).is_none() && open(&random(), "a", &s).is_none() && open(&k, "a", &s[..20]).is_none());
        let mut bad = s.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&k, "a", &bad).is_none());
    }

    #[tokio::test]
    async fn ikon_layar_utama() {
        let d = Dir::new();
        let n = node(&d).await;
        let p = phones(&n).await;
        let hp = Hp::new(&p).await;
        let key = p.icon_key(&hp.id);
        // Kode QR yang tampil di PC tidak pernah memakai kunci ikon.
        assert_ne!(p.pairing_key(), key);
        let a = meet(&p, &key, json!({})).await.unwrap();
        assert_eq!((a["id"].as_str().unwrap(), a["key"].as_str().unwrap()), (hp.id.as_str(), hex(&hp.key).as_str()));
        assert_eq!(p.phones.lock().unwrap().len(), 1, "tetap satu HP");
        assert!(meet(&p, &key, json!({})).await.is_none(), "sekali pakai");
        let key = p.icon_key(&hp.id);
        p.drop_phone(&n, &hp.id);
        assert!(meet(&p, &key, json!({ "name": "x" })).await.is_none(), "HP sudah diputuskan");
    }

    #[tokio::test]
    async fn qr_sekali_pakai() {
        let d = Dir::new();
        let n = node(&d).await;
        let p = phones(&n).await;
        assert!(meet(&p, &random(), json!({})).await.is_none(), "kunci asing");
        let key = p.pairing_key();
        assert_eq!(meet(&p, &key, json!({})).await.unwrap()["code"], p.status(true).code);
        assert!(meet(&p, &key, json!({ "name": "A" })).await.unwrap()["key"].is_string());
        assert!(meet(&p, &key, json!({ "name": "B" })).await.is_none(), "dipakai dua kali");
        assert_eq!(p.status(false).phones.len(), 1);
        // Tetap diingat setelah aplikasi dibuka ulang, dan kuncinya tidak pernah keluar ke tampilan.
        let again = Phones::new(Box::new(|_, _| {}), Box::new(|_| {}));
        again.load(&n).await;
        assert_eq!(again.status(false).phones[0]["name"], "A");
        assert!(again.status(false).phones[0]["key"].is_null() && again.running().is_some(), "HP yang terhubung langsung bisa masuk");
    }

    #[tokio::test]
    async fn port_hanya_terbuka_saat_diperlukan() {
        let d = Dir::new();
        let n = node(&d).await;
        let p = Phones::new(Box::new(|_, _| {}), Box::new(|_| {}));
        p.load(&n).await;
        assert!(p.running().is_none(), "belum ada HP");
        assert!(p.show(&n, false, true).await.path.is_empty() && p.running().is_none());
        // Menu HP dibuka: kode QR langsung tampil.
        assert!(!p.show(&n, true, false).await.path.is_empty() && p.running().is_some());
        let key = p.pairing_key();
        p.show(&n, false, false).await;
        assert!(p.running().is_none(), "menunya ditutup");
        // Kode yang tadi tampil tidak berlaku lagi.
        p.show(&n, true, false).await;
        assert!(meet(&p, &key, json!({ "name": "A" })).await.is_none());
        let hp = Hp::new(&p).await;
        let s = p.show(&n, true, false).await;
        assert!(s.path.is_empty() && s.phones.len() == 1, "kode QR berganti daftar HP");
        p.show(&n, false, false).await;
        hp.ask(&p, json!({ "do": "all" }), &[]).await.unwrap();
        // HP terakhir pergi: HP itu masih sempat diberi tahu, lalu portnya ditutup.
        assert_eq!(hp.ask(&p, json!({ "do": "bye" }), &[]).await.unwrap_err(), "401");
        until("tertutup", || p.running().is_none()).await;
    }

    #[tokio::test]
    async fn chat_ke_diri_sendiri_dari_hp() {
        let d = Dir::new();
        let n = node(&d).await;
        let p = phones(&n).await;
        let hp = Hp::new(&p).await;
        hp.ask(&p, json!({ "do": "send", "no": "1", "chat": n.id, "text": " resi 123 " }), &[]).await.unwrap();
        let file = |no: &str, offset: usize, data: &[u8]| (json!({ "do": "file", "no": no, "name": "daftar.pdf", "size": 10, "offset": offset }), data.to_vec());
        for (offset, data, got) in [(0, b"01234", 5), (5, b"56789", 10), (5, b"56789", 10)] {
            let (want, data) = file("2", offset, data);
            assert_eq!(hp.ask(&p, want, &data).await.unwrap().0, got);
        }
        let list = n.messages(&n.id).unwrap();
        assert_eq!(list.iter().map(|m| (m.text.as_str(), m.me, m.sender.as_str())).collect::<Vec<_>>(), [("resi 123", false, "iPhone Uji"), ("daftar.pdf", false, "iPhone Uji")]);
        // Dibuka di HP tidak berarti sudah dibaca di PC.
        hp.ask(&p, json!({ "do": "read", "chat": n.id }), &[]).await.unwrap();
        assert_eq!(n.snapshot().unwrap().own.unread, 2);
        // Dari PC ke HP.
        let path = d.0.join("harga.xlsx");
        std::fs::write(&path, b"isi harga").unwrap();
        n.send_path(&n.id, &path, None).unwrap();
        let all = hp.ask(&p, json!({ "do": "all" }), &[]).await.unwrap().0;
        assert_eq!((all["own"]["id"].as_str(), all["own"]["last"]["text"].as_str()), (Some(n.id.as_str()), Some("harga.xlsx")));
        let uid = all["own"]["last"]["uid"].clone();
        let part = |offset: u64| json!({ "do": "part", "chat": n.id, "uid": uid, "me": true, "offset": offset });
        assert_eq!(hp.ask(&p, part(4), &[]).await.unwrap(), (json!(9), b"harga".to_vec()));
        hp.ask(&p, json!({ "do": "taken", "uid": uid }), &[]).await.unwrap();
        assert_eq!(n.files().unwrap().iter().find(|f| f.me).unwrap().state, "taken");
        // HP diputus di tengah kiriman: tidak ada sisa.
        let (want, data) = file("3", 0, b"01234");
        hp.ask(&p, want, &data).await.unwrap();
        p.drop_phone(&n, &hp.id);
        assert!(n.files().unwrap().iter().all(|f| !f.open()));
        assert_eq!(std::fs::read_dir(n.phone_dir().unwrap()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn halaman_dan_permintaan_asing() {
        let d = Dir::new();
        let n = node(&d).await;
        let p = phones(&n).await;
        assert_eq!(http(&p, "GET /", b"").await.0, 200);
        assert_eq!(http(&p, "GET /messenger.db", b"").await.0, 404);
        assert_eq!(http(&p, "GET /../src/main.rs", b"").await.0, 404);
        assert_eq!(http(&p, "POST /hp/abc", b"x").await.0, 401);
        assert_eq!(http(&p, "DELETE /", b"").await.0, 405);
        assert_eq!(http(&p, "POST /kenal", &vec![0; SMALL + 1]).await.0, 400);
        p.stop();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(p.running().is_none() && p.status(true).path.is_empty());
    }

    #[tokio::test]
    async fn chat_dan_foto_dari_hp() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        let p = phones(&a).await;
        let hp = Hp::new(&p).await;
        let all = hp.ask(&p, json!({ "do": "all" }), &[]).await.unwrap().0;
        assert_eq!(all["people"][0]["id"], b.id);
        assert!(all["people"][0]["ip"].is_null() && all["me"]["folder"].is_null());
        // Kiriman yang diulang karena jaringan putus tetap menjadi satu pesan.
        for _ in 0..2 {
            hp.ask(&p, json!({ "do": "send", "no": "1", "chat": b.id, "text": "dari HP" }), &[]).await.unwrap();
        }
        hp.ask(&p, json!({ "do": "photo", "no": "2", "chat": b.id, "name": "..\\..\\IMG_1.heic" }), PNG).await.unwrap();
        until("sampai", || b.messages(&a.id).unwrap().len() == 2).await;
        until("foto selesai", || b.files().unwrap().first().is_some_and(|f| f.state == "done")).await;
        assert_eq!(b.messages(&a.id).unwrap()[0].text, "dari HP");
        assert_eq!(b.files().unwrap()[0].name, "IMG_1.png");
        assert!(hp.ask(&p, json!({ "do": "photo", "no": "3", "chat": b.id, "name": "a.png" }), b"MZ program").await.is_err());
        // Dibaca kembali di HP.
        let list = hp.ask(&p, json!({ "do": "messages", "chat": b.id }), &[]).await.unwrap().0;
        let (kind, data) = hp.ask(&p, json!({ "do": "picture", "chat": b.id, "uid": list[1]["uid"], "me": true }), &[]).await.unwrap();
        assert_eq!((kind, data), (json!("image/png"), PNG.to_vec()));
        assert!(hp.ask(&p, json!({ "do": "picture", "chat": b.id, "uid": list[0]["uid"], "me": true }), &[]).await.is_err());
        assert!(hp.ask(&p, json!({ "do": "format" }), &[]).await.is_err());
        // Balasan terlihat dibaca oleh pengirimnya.
        b.send(&a.id, "oke").unwrap();
        until("balasan", || a.messages(&b.id).unwrap().len() == 3).await;
        hp.ask(&p, json!({ "do": "read", "chat": b.id }), &[]).await.unwrap();
        until("dibaca", || b.messages(&a.id).unwrap()[2].status == "read").await;
    }

    #[tokio::test]
    async fn file_dan_perubahan_pesan_dari_hp() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        let p = phones(&a).await;
        let hp = Hp::new(&p).await;
        b.send(&a.id, "stok habis?").unwrap();
        until("pertanyaan", || a.messages(&b.id).unwrap().len() == 1).await;
        let asked = a.messages(&b.id).unwrap()[0].uid.clone();
        let list = || b.messages(&a.id).unwrap();
        // Balas, edit, dan reaksi.
        hp.ask(&p, json!({ "do": "send", "no": "1", "chat": b.id, "text": "masih", "re": asked }), &[]).await.unwrap();
        until("balasan", || list().len() == 2).await;
        assert_eq!(list()[1].re.as_ref().unwrap().text, "stok habis?");
        let mine = list()[1].uid.clone();
        hp.ask(&p, json!({ "do": "edit", "no": "2", "chat": b.id, "uid": mine, "text": "masih ada 5" }), &[]).await.unwrap();
        hp.ask(&p, json!({ "do": "react", "no": "3", "chat": b.id, "uid": asked, "emoji": "👍" }), &[]).await.unwrap();
        until("diedit dan reaksi", || list()[1].text == "masih ada 5" && list()[0].reacts.len() == 1).await;
        assert!(hp.ask(&p, json!({ "do": "edit", "no": "4", "chat": b.id, "uid": asked, "text": "palsu" }), &[]).await.is_err(), "pesan orang lain");
        // File ke orang lain, sepotong demi sepotong. Potongan yang diulang tidak mengirimnya dua kali.
        let file = |no: &str, chat: &str, offset: u64| json!({ "do": "file", "no": no, "chat": chat, "name": "..\\daftar.pdf", "size": 10, "offset": offset });
        assert_eq!(hp.ask(&p, file("5", &b.id, 0), b"01234").await.unwrap().0, 5);
        assert_eq!((a.messages(&b.id).unwrap().len(), a.messages(&a.id).unwrap().len()), (2, 0), "belum utuh");
        for _ in 0..2 {
            assert_eq!(hp.ask(&p, file("5", &b.id, 5), b"56789").await.unwrap().0, 10);
        }
        until("tawaran", || list().len() == 3).await;
        let sent = list()[2].clone();
        assert_eq!((sent.text.as_str(), sent.file.unwrap().size), ("daftar.pdf", 10));
        b.accept_file(&a.id, &sent.uid).unwrap();
        until("file sampai", || b.files().unwrap()[0].state == "done").await;
        assert_eq!(std::fs::read(&b.files().unwrap()[0].path).unwrap(), b"0123456789");
        assert!(hp.ask(&p, file("6", "orang-asing", 0), b"01234").await.is_err());
        // Dibatalkan di tengah jalan: tidak ada sisa dan tidak ada pesan.
        hp.ask(&p, file("7", &b.id, 0), b"01234").await.unwrap();
        hp.ask(&p, json!({ "do": "stopFile", "no": "7" }), &[]).await.unwrap();
        assert_eq!((std::fs::read_dir(a.phone_dir().unwrap()).unwrap().count(), a.messages(&b.id).unwrap().len()), (1, 3));
        // File dari orang lain diterima lewat HP.
        let path = db.0.join("harga.xlsx");
        std::fs::write(&path, b"isi harga").unwrap();
        b.send_path(&a.id, &path, None).unwrap();
        until("ditawari", || a.messages(&b.id).unwrap().len() == 4).await;
        let got = a.messages(&b.id).unwrap()[3].uid.clone();
        hp.ask(&p, json!({ "do": "accept", "chat": b.id, "uid": got }), &[]).await.unwrap();
        until("diterima", || a.messages(&b.id).unwrap()[3].file.as_ref().unwrap().state == "done").await;
        assert_eq!(hp.ask(&p, json!({ "do": "part", "chat": b.id, "uid": got, "me": false, "offset": 0 }), &[]).await.unwrap().1, b"isi harga");
        // Teruskan ke diri sendiri, lalu diedit dari HP.
        assert!(hp.ask(&p, json!({ "do": "forward", "no": "8", "chat": b.id, "uid": asked, "to": [] }), &[]).await.is_err());
        for _ in 0..2 {
            hp.ask(&p, json!({ "do": "forward", "no": "9", "chat": b.id, "uid": asked, "to": [a.id] }), &[]).await.unwrap();
        }
        let own = a.messages(&a.id).unwrap();
        assert_eq!((own.len(), own[0].me, own[0].sender.as_str()), (1, false, "iPhone Uji"));
        hp.ask(&p, json!({ "do": "edit", "no": "10", "chat": a.id, "uid": own[0].uid, "text": "cek stok" }), &[]).await.unwrap();
        assert_eq!(a.messages(&a.id).unwrap()[0].text, "cek stok");
        // Hapus untuk semua hanya berlaku untuk pesan sendiri.
        assert!(hp.ask(&p, json!({ "do": "delete", "no": "11", "chat": b.id, "uid": asked, "all": true }), &[]).await.is_err());
        hp.ask(&p, json!({ "do": "delete", "no": "12", "chat": b.id, "uid": mine, "all": true }), &[]).await.unwrap();
        until("terhapus", || list()[1].gone).await;
        hp.ask(&p, json!({ "do": "delete", "no": "13", "chat": b.id, "uid": asked, "all": false }), &[]).await.unwrap();
        assert!(a.messages(&b.id).unwrap().iter().all(|m| m.uid != asked) && list()[0].text == "stok habis?");
    }

    #[tokio::test]
    async fn grup_dan_pengumuman_dari_hp() {
        let d = crate::groups::tests::dirs();
        let ([a, b, c], old) = crate::groups::tests::three(&d).await;
        let p = phones(&a).await;
        let hp = Hp::new(&p).await;
        let group = |n: &Node, id: &str| n.snapshot().unwrap().groups.into_iter().find(|g| g.id == id);
        // Permintaan yang diulang tidak membuat dua grup.
        let want = json!({ "do": "newGroup", "no": "1", "name": "Gudang", "members": [b.id] });
        let id = hp.ask(&p, want.clone(), &[]).await.unwrap().0.as_str().unwrap().to_string();
        assert!(hp.ask(&p, want, &[]).await.unwrap().0.is_null());
        assert_eq!(a.snapshot().unwrap().groups.len(), 2);
        until("grup baru sampai", || group(&b, &id).is_some()).await;
        assert!(hp.ask(&p, json!({ "do": "newGroup", "no": "2", "name": " ", "members": [b.id] }), &[]).await.is_err());
        for _ in 0..2 {
            hp.ask(&p, json!({ "do": "addMembers", "no": "3", "chat": id, "members": [c.id] }), &[]).await.unwrap();
        }
        hp.ask(&p, json!({ "do": "renameGroup", "chat": id, "name": "Gudang 2" }), &[]).await.unwrap();
        until("anggota dan nama baru", || group(&c, &id).is_some_and(|g| g.name == "Gudang 2" && g.members.len() == 3)).await;
        hp.ask(&p, json!({ "do": "groupPhoto", "chat": id }), &[0xff, 0xd8, 0xff, 1]).await.unwrap();
        until("foto grup", || group(&b, &id).is_some_and(|g| !g.photo.is_empty())).await;
        assert!(hp.ask(&p, json!({ "do": "groupPhoto", "chat": id }), b"bukan foto").await.is_err());
        hp.ask(&p, json!({ "do": "muteGroup", "chat": id, "on": true }), &[]).await.unwrap();
        assert!(group(&a, &id).unwrap().muted && !group(&b, &id).unwrap().muted);
        hp.ask(&p, json!({ "do": "removeMember", "no": "4", "chat": id, "member": c.id }), &[]).await.unwrap();
        until("dikeluarkan", || group(&c, &id).unwrap().state == "out").await;
        // Hanya pengelola yang boleh mengubah grup, juga dari HP.
        let hers = phones(&b).await;
        let other = Hp::new(&hers).await;
        assert!(other.ask(&hers, json!({ "do": "renameGroup", "chat": old, "name": "x" }), &[]).await.is_err());
        assert!(other.ask(&hers, json!({ "do": "removeMember", "no": "1", "chat": old, "member": c.id }), &[]).await.is_err());
        // Pengumuman masuk ke chat setiap orang satu kali.
        for _ in 0..2 {
            hp.ask(&p, json!({ "do": "announce", "no": "5", "to": [b.id, c.id], "text": "besok libur", "urgent": true }), &[]).await.unwrap();
        }
        until("pengumuman", || b.messages(&a.id).unwrap().len() == 1 && c.messages(&a.id).unwrap().len() == 1).await;
        assert!(b.messages(&a.id).unwrap()[0].urgent);
        let sent = hp.ask(&p, json!({ "do": "announces" }), &[]).await.unwrap().0;
        assert_eq!((sent.as_array().unwrap().len(), sent[0]["text"].as_str(), sent[0]["to"].as_array().unwrap().len()), (1, Some("besok libur"), 2));
        assert!(hp.ask(&p, json!({ "do": "announce", "no": "6", "to": [], "text": "x" }), &[]).await.is_err());
        // Menghapus chat hanya berlaku di sini, dan keluar dari grup menghilangkannya dari daftar.
        hp.ask(&p, json!({ "do": "deleteChat", "no": "7", "chat": b.id }), &[]).await.unwrap();
        assert_eq!((a.messages(&b.id).unwrap().len(), b.messages(&a.id).unwrap().len()), (0, 1));
        hp.ask(&p, json!({ "do": "leaveGroup", "no": "8", "chat": id }), &[]).await.unwrap();
        assert!(group(&a, &id).is_none());
        until("pengelola baru", || group(&b, &id).unwrap().owner == b.id).await;
    }

    #[tokio::test]
    async fn rekaman_dan_hp_yang_diputus_ditolak() {
        let d = Dir::new();
        let n = node(&d).await;
        let p = phones(&n).await;
        let (hp, other) = (Hp::new(&p).await, Hp::new(&p).await);
        let body = hp.sealed(json!({ "do": "all" }), &[]);
        assert_eq!(hp.raw(&p, &body).await.0, 200);
        assert_eq!(hp.raw(&p, &body).await.0, 403, "diputar ulang");
        assert_eq!(other.raw(&p, &hp.sealed(json!({ "do": "all" }), &[])).await.0, 403, "kunci HP lain");
        // Rekaman dari sebelum aplikasi dibuka ulang.
        let old = hp.sealed(json!({ "do": "all" }), &[]);
        p.sessions.lock().unwrap().clear();
        assert_eq!(hp.raw(&p, &old).await.0, 409);
        // Diputuskan selagi menunggu kabar.
        let seq = other_seq(&p);
        let mut other = other;
        let (_, b) = other.raw(&p, b"").await;
        other.session = unframe(&open(&other.key, &format!("sesi|{}", other.id), &b).unwrap().1).unwrap().0["sesi"].as_str().unwrap().into();
        let id = other.id.clone();
        let (r, _) = tokio::join!(other.ask(&p, json!({ "do": "wait", "seq": seq }), &[]), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            p.drop_phone(&n, &id);
        });
        assert_eq!(r.unwrap_err(), "401");
        assert_eq!(other.ask(&p, json!({ "do": "all" }), &[]).await.unwrap_err(), "401");
        assert_eq!(p.status(false).phones.len(), 1);
    }

    fn other_seq(p: &Phones) -> i64 {
        p.news.borrow().0
    }
}
