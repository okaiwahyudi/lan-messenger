//! Gambar dan video yang langsung tampil di chat.
//!
//! Isinya dibaca tampilan lewat alamat `http://lihat.localhost/`. Yang bisa dibuka hanya gambar dan
//! video yang tercatat di chat, atau yang baru dipilih untuk dikirim; bukan sembarang file di PC ini.

use crate::node::Node;
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    http::{header, Request, Response, StatusCode},
    AppHandle, Manager,
};

/// Lebih besar dari ini menunggu tombol Terima seperti file biasa.
pub const AUTO_MAX: u64 = 25 * 1024 * 1024;
/// Batas per pengirim, supaya satu PC tidak bisa memenuhi disk tanpa disetujui.
const AUTO_BUDGET: u64 = 500 * 1024 * 1024;
const AUTO_WINDOW: Duration = Duration::from_secs(3600);
/// Video dikirim ke tampilan sepotong-sepotong.
const PART: u64 = 2 * 1024 * 1024;
const MAX_WHOLE: u64 = 100 * 1024 * 1024;

/// "image" atau "video", dan jenis isinya. Daftarnya sama dengan mediaKind di preview.js.
pub fn kind(name: &str) -> Option<(&'static str, &'static str)> {
    let ext = Path::new(name).extension()?.to_str()?.to_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" | "jfif" => ("image", "image/jpeg"),
        "png" => ("image", "image/png"),
        "gif" => ("image", "image/gif"),
        "webp" => ("image", "image/webp"),
        "bmp" => ("image", "image/bmp"),
        "mp4" | "m4v" | "mov" => ("video", "video/mp4"),
        "webm" => ("video", "video/webm"),
        _ => return None,
    })
}

#[derive(Default)]
pub struct Budget(Mutex<HashMap<String, (Option<Instant>, u64)>>);

impl Budget {
    pub(crate) fn take(&self, peer: &str, size: u64) -> bool {
        let mut all = self.0.lock().unwrap();
        let b = all.entry(peer.into()).or_default();
        if b.0.is_none_or(|t| t.elapsed() > AUTO_WINDOW) {
            *b = (Some(Instant::now()), 0);
        }
        let ok = b.1 + size <= AUTO_BUDGET;
        if ok {
            b.1 += size;
        }
        ok
    }
}

impl Node {
    pub fn auto_media(&self) -> bool {
        self.store.get("auto_media").ok().flatten().as_deref() != Some("off")
    }

    pub fn set_auto_media(&self, on: bool) -> Result<(), String> {
        self.store.set("auto_media", if on { "on" } else { "off" }).map_err(|e| e.to_string())
    }

    /// Tawaran baru dari `from`: gambar dan video kecil langsung diterima.
    pub(crate) fn auto_accept(&self, from: &str, chat: &str, uid: &str, name: &str, size: u64) {
        if self.auto_media() && kind(name).is_some() && size <= AUTO_MAX && self.budget.take(from, size) {
            // Jika gagal, tombol Terima tetap ada.
            let _ = self.accept_file(chat, uid);
        }
    }

    fn preview_path(&self, peer: &str, uid: &str, me: bool) -> Option<PathBuf> {
        let f = self.store.file(peer, me, uid).ok()??;
        (kind(&f.name).is_some() && (me || f.state == "done")).then(|| f.path.into())
    }

    /// Isi foto di chat untuk HP. Hanya gambar yang tercatat di chat, dan tidak lebih besar dari 25 MB.
    pub fn picture(&self, peer: &str, uid: &str, me: bool) -> Result<(&'static str, Vec<u8>), String> {
        let path = self.preview_path(peer, uid, me).ok_or("Foto ini belum bisa dilihat.")?;
        let small = path.metadata().is_ok_and(|m| m.len() <= AUTO_MAX);
        let data = small.then(|| std::fs::read(&path).ok()).flatten().ok_or("Foto ini tidak bisa dibuka.")?;
        let kind = crate::media::image_kind(&data).ok_or("Ini bukan foto.")?.0;
        Ok((kind, data))
    }
}

/// File yang baru dipilih dan belum dikirim.
#[derive(Default)]
pub struct Drafts(Mutex<(u64, HashMap<u64, PathBuf>)>);

#[derive(Serialize)]
pub struct Draft {
    /// Alamat pratinjau. Kosong jika bukan gambar atau video.
    src: String,
    name: String,
    size: u64,
    path: PathBuf,
}

#[tauri::command]
pub fn draft_files(app: AppHandle, paths: Vec<PathBuf>) -> Vec<Draft> {
    drafts(&app, paths)
}

pub fn drafts(app: &AppHandle, paths: Vec<PathBuf>) -> Vec<Draft> {
    let s = app.state::<Drafts>();
    let mut s = s.0.lock().unwrap();
    s.1.clear();
    paths.into_iter().map(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let meta = path.metadata().ok().filter(|m| m.is_file());
        let mut src = String::new();
        if meta.is_some() && kind(&name).is_some() {
            s.0 += 1;
            src = format!("d/{}", s.0);
            let n = s.0;
            s.1.insert(n, path.clone());
        }
        Draft { src, name, size: meta.map_or(0, |m| m.len()), path }
    }).collect()
}

/// Gambar dari clipboard. Isinya dikirim mentah, namanya di header.
#[tauri::command]
pub async fn save_paste(node: tauri::State<'_, Arc<Node>>, request: tauri::ipc::Request<'_>) -> Result<PathBuf, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("Gambar tidak bisa ditempel.".into()) };
    let name = request.headers().get("name").and_then(|v| v.to_str().ok()).map(percent).unwrap_or_default();
    node.save_paste(&name, data)
}

/// Kebalikan dari encodeURIComponent.
fn percent(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find(app: &AppHandle, path: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match parts[..] {
        ["f", peer, uid, me] => app.try_state::<Arc<Node>>()?.preview_path(peer, uid, me == "true"),
        ["m", hash] => app.try_state::<Arc<Node>>()?.media_file(hash),
        ["d", n] => app.state::<Drafts>().0.lock().unwrap().1.get(&n.parse().ok()?).cloned(),
        _ => None,
    }
}

/// "bytes=10-" atau "bytes=10-20" menjadi awal dan akhir (termasuk).
fn range(text: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = text.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = if a.is_empty() {
        (size.checked_sub(b.parse::<u64>().ok()?.min(size))?, size.checked_sub(1)?)
    } else {
        (a.parse().ok()?, if b.is_empty() { size.checked_sub(1)? } else { b.parse::<u64>().ok()?.min(size.checked_sub(1)?) })
    };
    (from <= to).then(|| (from, to.min(from + PART - 1)))
}

fn answer(path: &Path, want: Option<&str>) -> io::Result<Response<Vec<u8>>> {
    // Isi folder media bernama hash, tanpa ekstensi.
    let mime = kind(&path.to_string_lossy()).map(|k| k.1).or_else(|| crate::media::image_kind_of(path).map(|k| k.0)).ok_or(io::ErrorKind::Unsupported)?;
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut r = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ACCEPT_RANGES, "bytes")
        // Supaya gambarnya bisa disalin dari tampilan aplikasi ini.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "http://tauri.localhost")
        .header(header::CACHE_CONTROL, "private, max-age=3600");
    let (from, len) = match want {
        None if size <= MAX_WHOLE => (0, size),
        None => return Err(io::ErrorKind::FileTooLarge.into()),
        Some(w) => {
            let Some((a, b)) = range(w, size) else {
                return Response::builder().status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{size}")).body(vec![]).map_err(io::Error::other);
            };
            r = r.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}"));
            (a, b - a + 1)
        }
    };
    file.seek(SeekFrom::Start(from))?;
    let mut data = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut data)?;
    r.header(header::CONTENT_LENGTH, data.len()).body(data).map_err(io::Error::other)
}

pub fn serve(app: &AppHandle, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let want = req.headers().get(header::RANGE).and_then(|v| v.to_str().ok());
    find(app, req.uri().path())
        .and_then(|p| answer(&p, want).ok())
        .unwrap_or_else(|| Response::builder().status(StatusCode::NOT_FOUND).body(vec![]).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{addr, node, until, Dir};

    #[test]
    fn potongan_video_sesuai_permintaan() {
        assert_eq!(range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(range("bytes=3-5", 10), Some((3, 5)));
        assert_eq!(range("bytes=3-99", 10), Some((3, 9)));
        assert_eq!(range("bytes=-4", 10), Some((6, 9)));
        assert_eq!(range("bytes=0-", PART * 3), Some((0, PART - 1)));
        for bad in ["bytes=10-", "bytes=5-3", "bytes=a-b", "0-5", "bytes=-0"] {
            assert_eq!(range(bad, 10), None, "{bad}");
        }
        assert_eq!(range("bytes=0-", 0), None);
    }

    #[test]
    fn jatah_per_pengirim() {
        let b = Budget::default();
        assert!(b.take("a", AUTO_BUDGET) && !b.take("a", 1) && b.take("b", 1));
    }

    #[tokio::test]
    async fn gambar_langsung_diterima_file_lain_menunggu() {
        let (da, db) = (Dir::new(), Dir::new());
        let (a, b) = (node(&da).await, node(&db).await);
        a.dial(addr(&b), None).await.unwrap();
        until("online", || a.online(&b.id) && b.online(&a.id)).await;
        let send = |name: &str, len: u64| {
            let p = da.0.join(name);
            File::create(&p).unwrap().set_len(len).unwrap();
            a.send_file(&b.id, &p).unwrap();
        };
        send("rak.JPG", 200_000);
        send("program.exe", 10);
        send("besar.mp4", AUTO_MAX + 1);
        let state = |n: &str| b.files().unwrap().into_iter().find(|f| f.name == n);
        until("gambar sampai", || state("rak.JPG").is_some_and(|f| f.state == "done")).await;
        until("tawaran lain sampai", || state("besar.mp4").is_some()).await;
        assert_eq!(state("program.exe").unwrap().state, "offer");
        assert_eq!(state("besar.mp4").unwrap().state, "offer");
        // Hanya gambar dan video yang sudah diterima yang bisa dibaca tampilan.
        let path = |n: &str| b.preview_path(&a.id, &state(n).unwrap().uid, false);
        assert!(path("rak.JPG").is_some_and(|p| p.exists()));
        assert!(path("program.exe").is_none() && path("besar.mp4").is_none());
        // Dimatikan di Pengaturan.
        b.set_auto_media(false).unwrap();
        send("dua.png", 10);
        until("tawaran kedua", || state("dua.png").is_some()).await;
        assert_eq!(state("dua.png").unwrap().state, "offer");
    }
}
