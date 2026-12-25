//! Kartu untuk link di chat: judul, keterangan, dan gambar dari situsnya.
//!
//! Hanya PC pengirim yang membuka situsnya. Pesannya terkirim lebih dulu, lalu kartunya menyusul sebagai perubahan
//! pesan jenis "card", jadi antrean offline dan grup ikut jalan, dan versi lama mengabaikannya. Gambarnya lewat jalur
//! media seperti foto profil. Alamat di jaringan sendiri tidak pernah dihubungi, juga lewat pengalihan atau DNS.

use crate::{
    link::Res,
    media::is_hash,
    node::Node,
};
use image::{codecs::jpeg::JpegEncoder, ImageReader, Limits};
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_TYPE, LOCATION},
    Client, Response, Url,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::Cursor,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::time::timeout;

/// Gambar kartu yang diterima dari PC lain.
pub const MAX_IMAGE: usize = 512 * 1024;
const MAX_URL: usize = 1000;
const MAX_TITLE: usize = 200;
const MAX_ABOUT: usize = 300;
const MAX_PAGE: usize = 2 * 1024 * 1024;
const MAX_SOURCE: usize = 6 * 1024 * 1024;
const WIDTH: u32 = 600;
const PATIENCE: Duration = Duration::from_secs(12);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Card {
    /// Persis seperti tertulis di pesannya.
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub about: String,
    /// Hash gambarnya, atau kosong.
    #[serde(default)]
    pub image: String,
}

/// Yang baru saja diambil, supaya pratinjau di kolom ketik tidak diambil dua kali saat dikirim.
#[derive(Default)]
pub struct Sites {
    known: Mutex<HashMap<String, (Instant, Option<Card>)>>,
    /// Pengujian memakai situs di PC sendiri.
    #[cfg(test)]
    pub(crate) near: std::sync::atomic::AtomicBool,
}

impl Sites {
    fn known(&self, url: &str) -> Option<Option<Card>> {
        let mut known = self.known.lock().unwrap();
        // Yang gagal dicoba lagi lebih cepat: internetnya mungkin sudah kembali.
        known.retain(|_, (at, card)| at.elapsed() < Duration::from_secs(if card.is_some() { 900 } else { 30 }));
        known.get(url).map(|(_, card)| card.clone())
    }

    #[cfg(test)]
    fn near(&self) -> bool {
        self.near.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(test))]
    fn near(&self) -> bool {
        false
    }
}

/* ---------- Link di dalam teks ---------- */

/// Link pertama di pesan. Aturannya harus sama dengan `LINKS` dan `cutLink` di link.js dan hp.js.
pub fn first_link(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let starts = |i: usize, p: &str| bytes.len() >= i + p.len() && bytes[i..i + p.len()].eq_ignore_ascii_case(p.as_bytes());
    (0..bytes.len()).find_map(|i| {
        let head = ["https://", "http://", "www."].into_iter().find(|p| starts(i, p))?;
        if i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') {
            return None;
        }
        let rest = &text[i..];
        let mut url = &rest[..rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).unwrap_or(rest.len())];
        while let Some(c) = url.chars().last().filter(|c| "'.,;:!?)]}*".contains(*c)) {
            if c == ')' && url.matches('(').count() >= url.matches(')').count() {
                break;
            }
            url = &url[..url.len() - 1];
        }
        (url.len() > head.len()).then_some(url)
    })
}

/// Alamat lengkap untuk dibuka. Hanya http dan https.
pub fn full(url: &str) -> Option<Url> {
    let lower = url.get(..4).unwrap_or_default().to_ascii_lowercase();
    let url = Url::parse(&if lower == "www." { format!("https://{url}") } else { url.into() }).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

/* ---------- Hanya situs di internet ---------- */

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(a == 0 || a == 10 || a == 127 || a >= 224 || (a, b) == (169, 254) || (a, b) == (192, 168)
                || (a == 172 && (16..32).contains(&b)) || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (b == 18 || b == 19)) || (a, b, c) == (192, 0, 0))
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return public(v4.into());
            }
            let s = v.segments();
            // Hanya 2000::/3 yang ada di internet. 2002::/16 dan 2001::/32 membungkus alamat IPv4.
            s[0] & 0xe000 == 0x2000 && s[0] != 0x2002 && !(s[0] == 0x2001 && s[1] == 0)
        }
    }
}

fn inside(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    !h.contains('.') || [".local", ".lan", ".localhost", ".internal", ".intranet", ".home", ".home.arpa", ".corp"].iter().any(|s| h.ends_with(s))
}

/// Nama situs yang ternyata menunjuk ke jaringan sendiri tidak dihubungi. Nama lain, yaitu proxy kantor, dibiarkan.
struct Guard(String);

impl Resolve for Guard {
    fn resolve(&self, name: Name) -> Resolving {
        let (name, guarded) = (name.as_str().to_string(), name.as_str().eq_ignore_ascii_case(&self.0));
        Box::pin(async move {
            let list: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| !guarded || public(a.ip())).collect();
            if list.is_empty() {
                return Err("alamat ini tidak ada di internet".into());
            }
            Ok(Box::new(list.into_iter()) as Addrs)
        })
    }
}

/// Mengikuti pengalihan satu per satu, supaya setiap alamatnya diperiksa.
async fn open(mut url: Url, near: bool) -> Res<Response> {
    for _ in 0..6 {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("bukan alamat web".into());
        }
        let host = url.host_str().ok_or("tanpa nama situs")?.trim_matches(['[', ']']).to_string();
        let mut build = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(6))
            .user_agent("Mozilla/5.0 (compatible; LANMessenger; link preview)");
        if !near {
            match host.parse::<IpAddr>() {
                Ok(ip) if !public(ip) => return Err("alamat di jaringan sendiri".into()),
                Ok(_) => {}
                Err(_) if inside(&host) => return Err("alamat di jaringan sendiri".into()),
                Err(_) => {
                    // Lewat proxy, nama situsnya tidak dicari oleh PC ini. Jadi diperiksa juga di sini.
                    if let Ok(mut list) = tokio::net::lookup_host((host.as_str(), 0)).await {
                        if list.any(|a| !public(a.ip())) {
                            return Err("alamat di jaringan sendiri".into());
                        }
                    }
                    build = build.dns_resolver(Arc::new(Guard(host)));
                }
            }
        }
        let answer = build.build()?.get(url.clone()).header("Accept-Language", "id,en;q=0.8").send().await?;
        if !answer.status().is_redirection() {
            return Ok(answer.error_for_status()?);
        }
        url = url.join(answer.headers().get(LOCATION).ok_or("pengalihan tanpa tujuan")?.to_str()?)?;
    }
    Err("terlalu banyak pengalihan".into())
}

fn kind(answer: &Response) -> String {
    answer.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase()
}

/// Isi jawaban sampai `max`, atau sampai `until` ditemukan.
async fn body(mut answer: Response, max: usize, until: Option<&[u8]>) -> Res<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(part) = answer.chunk().await? {
        let from = data.len().saturating_sub(16);
        data.extend_from_slice(&part);
        match until {
            Some(end) if data.len() >= max || data[from..].windows(end.len()).any(|w| w.eq_ignore_ascii_case(end)) => break,
            None if data.len() > max => return Err("terlalu besar".into()),
            _ => {}
        }
    }
    Ok(data)
}

/* ---------- Membaca halamannya ---------- */

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => n.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ', "ndash" => '–', "mdash" => '—',
        "hellip" => '…', "lsquo" => '‘', "rsquo" => '’', "ldquo" => '“', "rdquo" => '”', "middot" => '·', "bull" => '•',
        "raquo" => '»', "laquo" => '«', "copy" => '©', "reg" => '®', "trade" => '™', "eacute" => 'é',
        _ => return None,
    })
}

/// Teks HTML menjadi satu baris biasa.
fn plain(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        match end.and_then(|e| Some((e, entity(&rest[1..e])?))) {
            Some((e, c)) => { out.push(c); rest = &rest[e + 1..]; }
            None => { out.push('&'); rest = &rest[1..]; }
        }
    }
    out.push_str(rest);
    tidy(&out, max)
}

/// Tanpa baris baru, spasi ganda, dan karakter yang membalik arah tulisan.
fn tidy(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end()) }
}

/// Atribut satu tag, setelah namanya.
fn attrs(mut s: &str) -> HashMap<String, &str> {
    let mut all = HashMap::new();
    loop {
        s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let end = s.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(s.len());
        if s.is_empty() {
            return all;
        }
        let name = s[..end].to_ascii_lowercase();
        s = s[end..].trim_start();
        let mut value = "";
        if let Some(v) = s.strip_prefix('=') {
            let v = v.trim_start();
            (value, s) = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split_once(q).unwrap_or((&v[1..], "")),
                _ => v.split_at(v.find(char::is_whitespace).unwrap_or(v.len())),
            };
        } else if end == 0 {
            // Tanda yang tidak pada tempatnya.
            s = &s[s.chars().next().map_or(0, char::len_utf8)..];
        }
        all.entry(name).or_insert(value);
    }
}

/// Akhir tag yang dimulai di awal `s`: '>' yang tidak di dalam tanda kutip.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

#[derive(Default, Debug, PartialEq)]
struct Page {
    title: String,
    about: String,
    image: String,
}

fn page(html: &str) -> Page {
    let find = |s: &str, what: &str| s.as_bytes().windows(what.len()).position(|w| w.eq_ignore_ascii_case(what.as_bytes()));
    let (mut meta, mut title, mut rest) = (HashMap::<String, &str>::new(), "", html);
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(note) = rest.strip_prefix("!--") {
            rest = note.find("-->").map_or("", |e| &note[e + 3..]);
            continue;
        }
        let name = rest[..rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len())].to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let (tag, after) = (&rest[name.len()..end], &rest[end + 1..]);
        rest = after;
        match name.as_str() {
            "meta" => {
                let a = attrs(tag);
                if let (Some(key), Some(value)) = (a.get("property").or(a.get("name")), a.get("content").filter(|v| !v.trim().is_empty())) {
                    meta.entry(key.trim().to_ascii_lowercase()).or_insert(value);
                }
            }
            "title" | "script" | "style" | "svg" | "noscript" => {
                let close = find(after, &format!("</{name}")).unwrap_or(after.len());
                if name == "title" && title.is_empty() {
                    title = &after[..close];
                }
                rest = &after[close..];
            }
            "body" => break,
            _ => {}
        }
    }
    let first = |keys: &[&str]| keys.iter().find_map(|k| meta.get(*k)).copied();
    Page {
        title: plain(first(&["og:title", "twitter:title"]).unwrap_or(title), MAX_TITLE),
        about: plain(first(&["og:description", "twitter:description", "description"]).unwrap_or_default(), MAX_ABOUT),
        image: plain(first(&["og:image:secure_url", "og:image", "og:image:url", "twitter:image", "twitter:image:src"]).unwrap_or_default(), 4000),
    }
}

/// Halaman lama yang bukan UTF-8 dibaca huruf demi huruf.
fn decode(data: &[u8]) -> String {
    let cut = match std::str::from_utf8(data) {
        Ok(s) => return s.into(),
        Err(e) => e,
    };
    // Terpotong di tengah satu huruf karena batas ukuran.
    if cut.error_len().is_none() { String::from_utf8_lossy(data).into() } else { data.iter().map(|b| *b as char).collect() }
}

/// Dikecilkan dan disimpan ulang sebagai JPEG, jadi yang sampai ke PC lain bukan berkas asli dari situsnya.
fn shrink(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(10_000), Some(10_000), Some(200 * 1024 * 1024));
    reader.limits(limits);
    let mut img = reader.decode().ok()?;
    // Ikon kecil lebih buruk daripada tanpa gambar.
    if img.width() < 100 || img.height() < 60 {
        return None;
    }
    if img.width() > WIDTH {
        img = img.thumbnail(WIDTH, WIDTH * 4);
    }
    // Bagian yang tembus pandang menjadi putih.
    let mut flat = image::RgbImage::from_pixel(img.width(), img.height(), image::Rgb([255; 3]));
    for (to, from) in flat.pixels_mut().zip(img.to_rgba8().pixels()) {
        let a = from[3] as u32;
        for i in 0..3 {
            to[i] = ((from[i] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 80).encode_image(&flat).ok()?;
    (out.len() <= MAX_IMAGE).then_some(out)
}

async fn picture(url: Url, near: bool) -> Res<Vec<u8>> {
    let data = body(open(url, near).await?, MAX_SOURCE, None).await?;
    Ok(tokio::task::spawn_blocking(move || shrink(&data)).await?.ok_or("gambarnya tidak bisa dipakai")?)
}

impl Node {
    async fn read_site(&self, link: &str) -> Res<Card> {
        let (url, near) = (full(link).ok_or("bukan alamat web")?, self.sites.near());
        let answer = open(url, near).await?;
        let (at, kind) = (answer.url().clone(), kind(&answer));
        let (page, image) = if kind.starts_with("image/") {
            let name = at.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default().to_string();
            (Page { title: tidy(&name, MAX_TITLE), ..Default::default() }, Some(at))
        } else if kind.is_empty() || kind.contains("html") {
            let page = page(&decode(&body(answer, MAX_PAGE, Some(b"</head>")).await?));
            let image = Some(&page.image).filter(|i| !i.is_empty()).and_then(|i| at.join(i).ok());
            (page, image)
        } else {
            return Err("bukan halaman web".into());
        };
        if page.title.is_empty() {
            return Err("tanpa judul".into());
        }
        let mut card = Card { url: link.into(), title: page.title, about: page.about, image: String::new() };
        if card.about == card.title {
            card.about.clear();
        }
        // Tanpa gambar pun kartunya tetap berguna.
        if let Some(url) = image {
            if let Ok(Ok(data)) = timeout(PATIENCE, picture(url, near)).await {
                card.image = self.media.save(&data)?;
            }
        }
        Ok(card)
    }

    /// Kartu untuk link pertama di teks ini. None jika tidak ada, di jaringan sendiri, atau internet mati.
    pub async fn card_for(&self, text: &str) -> Option<Card> {
        let link = first_link(text).filter(|l| l.len() <= MAX_URL)?;
        if let Some(known) = self.sites.known(link) {
            return known;
        }
        let card = timeout(PATIENCE * 2, self.read_site(link)).await.ok().and_then(Result::ok);
        self.sites.known.lock().unwrap().insert(link.into(), (Instant::now(), card.clone()));
        card
    }

    /// Mengambil kartunya di belakang layar, lalu memasangnya ke pesan yang baru saja dikirim.
    pub fn add_card(self: &Arc<Self>, to: Vec<(String, String)>, text: &str) {
        if first_link(text).is_none() {
            return;
        }
        let (node, text) = (self.clone(), text.to_string());
        tauri::async_runtime::spawn(async move {
            if let Some(card) = node.card_for(&text).await {
                for (chat, uid) in to {
                    let _ = node.put_card(&chat, &uid, &card);
                }
            }
        });
    }

    pub(crate) fn put_card(&self, chat: &str, uid: &str, card: &Card) -> Result<(), String> {
        let Some(m) = self.store.message(chat, uid).map_err(|e| e.to_string())? else { return Ok(()) };
        // Bisa saja sudah diedit selama kartunya diambil.
        if !(m.me || chat == self.id) || !fits(&m.text, card) {
            return Ok(());
        }
        self.store.set_card(chat, uid, m.me, &m.sender, Some(card)).map_err(|e| e.to_string())?;
        self.change(chat, uid, "card", &serde_json::to_string(card).unwrap_or_default())
    }

    /// Kartu dari PC lain, untuk pesan yang ditulis PC itu sendiri.
    pub(crate) fn on_card(&self, from: &str, chat: &str, uid: &str, sender: &str, text: &str, body: &str) -> Res<()> {
        let Ok(card) = serde_json::from_str::<Card>(body) else { return Ok(()) };
        let card = Card { title: tidy(&card.title, MAX_TITLE), about: tidy(&card.about, MAX_ABOUT), ..card };
        if card.title.is_empty() || !fits(text, &card) || !(card.image.is_empty() || is_hash(&card.image)) {
            return Ok(());
        }
        self.store.set_card(chat, uid, false, sender, Some(&card))?;
        self.want(from, &card.image, MAX_IMAGE);
        Ok(())
    }
}

/// Kartu hanya sah untuk link pertama di pesannya.
pub fn fits(text: &str, card: &Card) -> bool {
    card.url.len() <= MAX_URL && full(&card.url).is_some() && first_link(text) == Some(card.url.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{groups::tests::{dirs, three}, node::tests::{addr, node, until, Dir}, store::Change};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 128])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Situs kecil di PC ini. Mengembalikan alamatnya dan jumlah permintaan yang masuk.
    async fn site() -> (String, Arc<AtomicUsize>) {
        let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let (base, hits) = (format!("http://{}", l.local_addr().unwrap()), Arc::new(AtomicUsize::new(0)));
        let count = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                let mut b = vec![0; 4096];
                let n = s.read(&mut b).await.unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
                let (head, data) = match path.as_str() {
                    "/pindah" => ("302 Found\r\nLocation: /toko".to_string(), vec![]),
                    "/putar" => ("302 Found\r\nLocation: /putar".to_string(), vec![]),
                    "/file" => ("200 OK\r\nContent-Type: application/pdf".to_string(), b"%PDF".to_vec()),
                    "/kertas.png" => ("200 OK\r\nContent-Type: image/png".to_string(), png(1200, 630)),
                    "/hilang" => ("404 Not Found\r\nContent-Type: text/html".to_string(), b"<title>Tidak ada</title>".to_vec()),
                    _ => ("200 OK\r\nContent-Type: text/html".to_string(), b"<html><head><title>x</title><meta property=\"og:title\" content=\"Kertas A4 &amp; F4\">\
                        <meta name=description content='Harga grosir'><meta property=og:image content=/kertas.png></head><body>".to_vec()),
                };
                let _ = s.write_all(format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()).as_bytes()).await;
                let _ = s.write_all(&data).await;
                let _ = s.shutdown().await;
            }
        });
        (base, hits)
    }

    #[test]
    fn link_pertama_dikenali() {
        for (text, link) in [
            ("cek https://a.id/x?y=1&z=2.", Some("https://a.id/x?y=1&z=2")),
            ("(www.toko.id/a)", Some("www.toko.id/a")),
            ("https://id.wikipedia.org/wiki/Kertas_(bahan), ya", Some("https://id.wikipedia.org/wiki/Kertas_(bahan)")),
            ("HTTP://A.ID/é baru", Some("HTTP://A.ID/é")),
            ("a\nhttps://b.id\nwww.c.id", Some("https://b.id")),
            ("awww.lucu", None), ("https://", None), ("www.", None), ("ftp://a.id javascript:alert(1)", None), ("", None), ("📎 www", None),
        ] {
            assert_eq!(first_link(text), link, "{text}");
        }
        assert_eq!(full("www.a.id").unwrap().as_str(), "https://www.a.id/");
        assert!(full("javascript:alert(1)").is_none() && full("file:///C:/a").is_none() && full("é").is_none());
    }

    #[test]
    fn jaringan_sendiri_dikenali() {
        for ip in ["10.1.2.3", "127.0.0.1", "192.168.1.1", "172.20.0.1", "169.254.1.1", "100.64.0.1", "0.0.0.0", "255.255.255.255", "224.0.0.1",
            "::1", "::", "fe80::1", "fd00::1", "::ffff:192.168.1.1", "2002:c0a8:101::1", "64:ff9b::c0a8:101"] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
        assert!(["server", "nas.local", "PRINTER.LAN", "a.localhost."].iter().all(|h| inside(h)) && !inside("okai.id"));
    }

    #[test]
    fn halaman_dibaca() {
        let p = page("<!doctype html><!-- <title>bukan</title> --><script>var a='<meta property=\"og:title\" content=\"salah\">'</script>\
            <TITLE>Judul\n  lama</TITLE><meta content=\"a > b &#8211; c &tidak; &#x27;d&#x27;\" property='og:description'/><meta name=\"twitter:image\" content=\"/x.jpg?a=1&amp;b=2\">");
        assert_eq!(p, Page { title: "Judul lama".into(), about: "a > b – c &tidak; 'd'".into(), image: "/x.jpg?a=1&b=2".into() });
        // Halaman yang rusak tidak boleh membuat macet atau galat.
        for s in ["", "<", "<meta", "<meta =\"a\" = content", "<title>", "<meta content=\"é", "<!--", "</", "<é>", "<meta a='", "< title>x"] {
            page(s);
        }
        assert_eq!(page(&format!("<title>{}</title>", "é".repeat(500))).title.chars().count(), MAX_TITLE);
        assert_eq!(decode(b"caf\xe9 x"), "café x");
        assert_eq!(tidy("a\u{202e}b\n\tc", 9), "ab c");
    }

    #[test]
    fn gambar_dikecilkan() {
        let jpg = shrink(&png(1200, 630)).unwrap();
        let img = image::load_from_memory(&jpg).unwrap();
        assert_eq!((img.width(), img.height()), (600, 315));
        // Separuh tembus pandang menjadi merah muda, bukan gelap.
        assert!(img.to_rgb8().get_pixel(5, 5)[1] > 120);
        assert!(shrink(&png(32, 32)).is_none() && shrink(b"<svg>").is_none() && shrink(&jpg[..40]).is_none());
    }

    #[tokio::test]
    async fn situs_di_jaringan_sendiri_tidak_dihubungi() {
        let d = Dir::new();
        let (a, (base, hits)) = (node(&d).await, site().await);
        let port = base.rsplit(':').next().unwrap();
        for host in ["127.0.0.1", "localhost", "[::1]", "2130706433", "0x7f.1", "[::ffff:127.0.0.1]"] {
            assert!(a.card_for(&format!("http://{host}:{port}/toko")).await.is_none());
        }
        // Nama biasa yang DNS-nya menunjuk ke PC sendiri juga ditolak oleh penjaganya.
        assert!(Guard("localhost".into()).resolve("localhost".parse().unwrap()).await.is_err());
        assert!(Guard("lain.id".into()).resolve("localhost".parse().unwrap()).await.is_ok());
        assert_eq!(hits.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn kartu_sampai_dan_hanya_pengirim_yang_membuka_situs() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        let (base, hits) = site().await;
        a.sites.near.store(true, Ordering::Relaxed);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        let text = format!("harga di {base}/pindah ya");
        let uid = a.say(&b.id, &text, None, false).unwrap();
        a.add_card(vec![(b.id.clone(), uid.clone())], &text);
        let got = || b.messages(&a.id).unwrap().pop().and_then(|m| m.card);
        until("kartu sampai", || got().is_some()).await;
        let card = got().unwrap();
        assert_eq!((card.url.as_str(), card.title.as_str(), card.about.as_str()), (format!("{base}/pindah").as_str(), "Kertas A4 & F4", "Harga grosir"));
        until("gambar sampai", || b.media_file(&card.image).is_some()).await;
        assert!(b.messages(&a.id).unwrap()[0].text == text && !b.messages(&a.id).unwrap()[0].edited);
        // Halaman pengalihan, halamannya, dan gambarnya. Yang kedua kali memakai simpanan.
        assert_eq!(hits.load(Ordering::Relaxed), 3);
        assert_eq!(a.card_for(&text).await, Some(card.clone()));
        assert_eq!(hits.load(Ordering::Relaxed), 3);
        // Diteruskan bersama kartunya, tanpa membuka situsnya lagi.
        b.forward(&a.id, &uid, &[a.id.clone()], None).unwrap();
        until("diteruskan", || a.messages(&b.id).unwrap().last().is_some_and(|m| !m.me && m.card.as_ref() == Some(&card))).await;
        assert_eq!(hits.load(Ordering::Relaxed), 3);
        // Link-nya diedit: kartu lama hilang, yang baru menyusul.
        let mine = || b.messages(&a.id).unwrap().into_iter().find(|m| m.uid == uid).unwrap();
        a.edit_message(&b.id, &uid, "tidak jadi").unwrap();
        until("kartu hilang", || mine().text == "tidak jadi" && mine().card.is_none()).await;
        a.edit_message(&b.id, &uid, &format!("{base}/kertas.png")).unwrap();
        until("kartu baru", || mine().card.is_some_and(|c| c.title == "kertas.png")).await;
        a.delete_message(&b.id, &uid, true).unwrap();
        until("dihapus", || mine().gone && mine().card.is_none()).await;
        for path in ["hilang", "file", "putar"] {
            assert!(a.card_for(&format!("{base}/{path}")).await.is_none(), "{path}");
        }
    }

    #[tokio::test]
    async fn kartu_menyusul_ke_yang_offline_dan_ke_grup() {
        let d = dirs();
        let ([a, b, c], g) = three(&d).await;
        let (base, _) = site().await;
        a.sites.near.store(true, Ordering::Relaxed);
        let text = format!("{base}/toko");
        let uid = a.say(&g, &text, None, false).unwrap();
        a.add_card(vec![(g.clone(), uid)], &text);
        until("grup", || [&b, &c].iter().all(|n| n.messages(&g).unwrap().last().and_then(|m| m.card.clone()).is_some_and(|c| n.media_file(&c.image).is_some()))).await;
        // Belum pernah bertemu lagi: kartunya menunggu bersama pesannya.
        let (dx, dy) = (Dir::new(), Dir::new());
        let (x, y) = (node(&dx).await, node(&dy).await);
        x.sites.near.store(true, Ordering::Relaxed);
        x.store.save_contact(&y.id, "Y", "PC", "127.0.0.1", 1).unwrap();
        let uid = x.say(&y.id, &text, None, false).unwrap();
        x.add_card(vec![(y.id.clone(), uid)], &text);
        until("siap", || x.messages(&y.id).unwrap()[0].card.is_some()).await;
        x.dial(addr(&y), None).await.unwrap();
        until("menyusul", || y.messages(&x.id).unwrap().last().and_then(|m| m.card.clone()).is_some_and(|c| y.media_file(&c.image).is_some())).await;
    }

    #[tokio::test]
    async fn kartu_palsu_ditolak() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        let uid = a.say(&b.id, "lihat https://bank.id/masuk", None, false).unwrap();
        b.send(&a.id, "https://b.id").unwrap();
        until("sampai", || b.messages(&a.id).unwrap().len() == 2 && a.messages(&b.id).unwrap().len() == 2).await;
        let other = b.messages(&a.id).unwrap().into_iter().find(|m| m.me).unwrap().uid;
        let send = |uid: &str, card: &str| {
            let c = Change { id: uuid::Uuid::new_v4().to_string(), group: String::new(), uid: uid.into(), kind: "card".into(), text: card.into() };
            a.store.queue_change(&[b.id.clone()], &c).unwrap();
            a.post(&b.id, c.wire());
        };
        let done = || a.store.changes(&b.id).unwrap().is_empty();
        for (uid, card) in [
            (&uid, r#"{"url":"https://lain.id","title":"x"}"#), (&uid, r#"{"url":"https://bank.id/masuk","title":" "}"#), (&uid, "bukan json"),
            (&uid, r#"{"url":"https://bank.id/masuk","title":"x","image":"../../messenger.db"}"#), (&other, r#"{"url":"https://b.id","title":"x"}"#),
        ] {
            send(uid, card);
            until("dijawab", done).await;
            assert!(b.messages(&a.id).unwrap().iter().all(|m| m.card.is_none()), "{card}");
        }
        send(&uid, &format!(r#"{{"url":"https://bank.id/masuk","title":"{}","baru":1}}"#, "a\\n".repeat(400)));
        until("dijawab", done).await;
        let card = b.messages(&a.id).unwrap().into_iter().find_map(|m| m.card).unwrap();
        assert!(card.title.chars().count() <= MAX_TITLE && !card.title.contains('\n'));
    }
}
