//! Update lewat internet: rilis terbaru di GitHub, alamatnya di tauri.conf.json.
//! Setup hanya dijalankan jika tanda tangannya cocok dengan `pubkey` di sana.
//!
//! Update otomatis (`start_auto`) mengunduh diam-diam, lalu memasang hanya jika tidak ada yang terganggu (`calm`, dan
//! layar menjawab lewat `update_ready` bahwa tidak ada tulisan yang belum dikirim).

use crate::{call_window::in_call, node::Node, notice, phone::Phones};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::{
    sync::Notify,
    time::{sleep, timeout},
};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// Jeda sebelum pemeriksaan pertama, supaya tidak berebut dengan program lain saat PC baru menyala.
const FIRST: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// Seberapa sering dilihat apakah sudah boleh memasang, dan berapa kali berturut-turut harus boleh.
const LOOK: Duration = Duration::from_secs(20);
const CALM_LOOKS: u32 = 3;

/// `silent`: Setup berjalan tanpa jendela.
async fn find(app: &AppHandle, silent: bool) -> Result<Option<Update>, String> {
    let mut updater = app.updater_builder().timeout(Duration::from_secs(20));
    if silent {
        updater = updater.installer_arg("/S");
    }
    let updater = updater.build().map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(u) => Ok(u),
        // Belum ada rilis sama sekali.
        Err(Error::ReleaseNotFound) => Ok(None),
        Err(_) => Err("Tidak bisa memeriksa update. Pastikan PC ini terhubung ke internet.".into()),
    }
}

/// Versi lebih baru yang tersedia, jika ada.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    Ok(find(&app, false).await?.map(|u| u.version))
}

/// Mengunduh, memeriksa tanda tangan, lalu menjalankan Setup. Setup membuka aplikasinya lagi.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let free = || if in_call(&app) { Err("Selesaikan panggilan dulu, lalu update.".to_string()) } else { Ok(()) };
    free()?;
    let mut update = find(&app, false).await?.ok_or("Aplikasi sudah versi terbaru.")?;
    // Batas 20 detik hanya untuk pemeriksaan. Unduhan boleh lama di internet yang lambat.
    update.timeout = Some(Duration::from_secs(30 * 60));
    let (mut done, mut shown) = (0, Instant::now());
    let setup = update
        .download(
            |n, size| {
                done += n as u64;
                if shown.elapsed() > Duration::from_millis(150) {
                    shown = Instant::now();
                    let _ = app.emit("update", serde_json::json!({ "done": done, "size": size }));
                }
            },
            || {},
        )
        .await
        .map_err(|e| match e {
            Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => "Update ditolak karena tanda tangannya tidak sah.".into(),
            _ => format!("Update gagal diunduh. Coba lagi. ({e})"),
        })?;
    free()?;
    // Jika berhasil, aplikasi ini langsung ditutup oleh Setup.
    let node = app.state::<Arc<Node>>();
    node.set_reopen(Reopen::Window);
    update.install(setup).map_err(|e| {
        node.set_reopen(Reopen::No);
        format!("Setup tidak bisa dijalankan: {e}")
    })
}

/* ---------- Otomatis ---------- */

/// Yang dilakukan setelah Setup membuka aplikasi lagi.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reopen {
    No,
    /// Tombol Update ditekan: jendelanya tampil lagi.
    Window,
    /// Update otomatis: tetap di tray, cukup notifikasi kecil.
    Tray,
}

static READY: Notify = Notify::const_new();

/// Jawaban layar untuk `may-update`: tidak ada yang hilang jika aplikasi ditutup sekarang.
#[tauri::command]
pub fn update_ready() {
    READY.notify_waiters();
}

/// Tidak ada yang terganggu jika aplikasi ditutup beberapa detik.
fn calm(app: &AppHandle) -> bool {
    let hidden = app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true));
    hidden && !in_call(app) && !notice::pending(app) && !app.state::<Arc<Node>>().moving_files() && !app.state::<Arc<Phones>>().in_use()
}

async fn agreed(app: &AppHandle) -> bool {
    let answer = READY.notified();
    tokio::pin!(answer);
    // Mulai mendengarkan sebelum bertanya.
    answer.as_mut().enable();
    app.emit_to("main", "may-update", ()).is_ok() && timeout(Duration::from_secs(5), answer).await.is_ok()
}

/// Menunggu saat yang tepat, paling lama sampai pemeriksaan berikutnya.
async fn wait_calm(app: &AppHandle, node: &Node) -> bool {
    let (from, mut still) = (Instant::now(), 0);
    while from.elapsed() < EVERY && node.auto_update() {
        still = if calm(app) { still + 1 } else { 0 };
        if still >= CALM_LOOKS && agreed(app).await && calm(app) && node.auto_update() {
            return true;
        }
        sleep(LOOK).await;
    }
    false
}

/// Mengembalikan `true` jika sudah menunggu selama `EVERY`.
async fn try_auto(app: &AppHandle, node: &Node, held: &mut Option<(Update, Vec<u8>)>) -> Result<bool, String> {
    let Some(mut update) = find(app, true).await? else { return Ok(false) };
    if !node.may_try(&update.version) {
        return Ok(false);
    }
    if held.as_ref().is_none_or(|(u, _)| u.version != update.version) {
        update.timeout = Some(Duration::from_secs(30 * 60));
        let setup = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
        *held = Some((update, setup));
    }
    if !wait_calm(app, node).await {
        return Ok(node.auto_update());
    }
    let (update, setup) = held.as_ref().ok_or("unduhan tidak ada")?;
    // Dicatat dulu: jika berhasil, aplikasi ini langsung ditutup oleh Setup.
    node.tried(&update.version);
    node.set_reopen(Reopen::Tray);
    update.install(setup).map_err(|e| {
        node.set_reopen(Reopen::No);
        e.to_string()
    })?;
    Ok(false)
}

pub fn start_auto(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let node = app.state::<Arc<Node>>().inner().clone();
        let mut held = None;
        sleep(FIRST).await;
        loop {
            // Gagal karena tanpa internet itu biasa: dicoba lagi nanti.
            let waited = node.auto_update() && try_auto(&app, &node, &mut held).await.unwrap_or(false);
            if !waited {
                // Jika baru dinyalakan di Pengaturan, tidak perlu menunggu berjam-jam.
                timeout(EVERY, node.auto_on.notified()).await.ok();
            }
        }
    });
}

/// Setiap versi hanya dicoba dua kali secara otomatis, supaya Setup yang gagal tidak menutup aplikasi terus-menerus.
const TRIES: u32 = 2;

impl Node {
    pub fn auto_update(&self) -> bool {
        self.store.get("auto_update").ok().flatten().as_deref() != Some("off")
    }

    pub fn set_auto_update(&self, on: bool) -> Result<(), String> {
        self.store.set("auto_update", if on { "on" } else { "off" }).map_err(|e| e.to_string())?;
        if on {
            self.auto_on.notify_waiters();
        }
        Ok(())
    }

    fn tries(&self, version: &str) -> u32 {
        let saved = self.store.get("update_tried").ok().flatten().unwrap_or_default();
        saved.split_once(' ').filter(|(v, _)| *v == version).and_then(|(_, n)| n.parse().ok()).unwrap_or(0)
    }

    fn may_try(&self, version: &str) -> bool {
        self.tries(version) < TRIES
    }

    fn tried(&self, version: &str) {
        let _ = self.store.set("update_tried", &format!("{version} {}", self.tries(version) + 1));
    }

    pub fn set_reopen(&self, how: Reopen) {
        let _ = self.store.set("reopen", match how { Reopen::No => "0", Reopen::Window => "1", Reopen::Tray => "tray" });
    }

    /// Hanya berlaku untuk satu kali buka.
    pub fn take_reopen(&self) -> Reopen {
        let how = match self.store.get("reopen").ok().flatten().as_deref() {
            Some("1") => Reopen::Window,
            Some("tray") => Reopen::Tray,
            _ => return Reopen::No,
        };
        self.set_reopen(Reopen::No);
        how
    }

    /// Versi ini baru saja dipasang secara otomatis.
    pub fn just_updated(&self, version: &str) -> bool {
        self.tries(version) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::tests::{node, Dir};

    #[tokio::test]
    async fn setup_yang_gagal_tidak_diulang_terus() {
        let d = Dir::new();
        let n = node(&d).await;
        assert!(n.auto_update() && n.may_try("1.0.0") && !n.just_updated("1.0.0"));
        n.tried("1.0.0");
        assert!(n.may_try("1.0.0") && n.just_updated("1.0.0"));
        n.tried("1.0.0");
        assert!(!n.may_try("1.0.0") && n.may_try("1.0.1"), "versi berikutnya boleh dicoba");
        n.set_auto_update(false).unwrap();
        assert!(!n.auto_update());
    }

    #[tokio::test]
    async fn cara_membuka_lagi_hanya_berlaku_sekali() {
        let d = Dir::new();
        let n = node(&d).await;
        for how in [Reopen::Window, Reopen::Tray] {
            n.set_reopen(how);
            assert_eq!((n.take_reopen(), n.take_reopen()), (how, Reopen::No));
        }
    }
}
