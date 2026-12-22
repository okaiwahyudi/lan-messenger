//! Update lewat internet: rilis terbaru di GitHub, alamatnya di tauri.conf.json.
//! Setup hanya dijalankan jika tanda tangannya cocok dengan `pubkey` di sana.

use crate::{call_window::in_call, node::Node};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let updater = app.updater_builder().timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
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
    Ok(find(&app).await?.map(|u| u.version))
}

/// Mengunduh, memeriksa tanda tangan, lalu menjalankan Setup. Setup membuka aplikasinya lagi.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let free = || if in_call(&app) { Err("Selesaikan panggilan dulu, lalu update.".to_string()) } else { Ok(()) };
    free()?;
    let mut update = find(&app).await?.ok_or("Aplikasi sudah versi terbaru.")?;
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
    node.set_reopen(true);
    update.install(setup).map_err(|e| {
        node.set_reopen(false);
        format!("Setup tidak bisa dijalankan: {e}")
    })
}
