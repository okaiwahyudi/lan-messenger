//! Notifikasi Windows untuk pesan baru.

use std::{collections::HashMap, path::Path, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter};
use tauri_winrt_notification::Toast;

const APP_ID: &str = "id.okai.lanmessenger";

/// Pesan yang menunggu ditampilkan: jumlah dan isi terakhir, per pengirim.
#[derive(Default)]
pub struct Pending(Mutex<HashMap<String, (usize, String)>>);

/// Mendaftarkan nama dan ikon aplikasi, supaya notifikasi tidak muncul tanpa identitas.
pub fn register(dir: &Path) -> std::io::Result<()> {
    let icon = dir.join("icon.png");
    std::fs::write(&icon, include_bytes!("../icons/icon.png"))?;
    let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(format!("Software\\Classes\\AppUserModelId\\{APP_ID}"))?;
    key.set_value("DisplayName", &"LAN Messenger")?;
    key.set_value("IconUri", &icon.to_string_lossy().as_ref())
}

fn body(count: usize, last: &str, show_text: bool) -> String {
    let short: String = last.chars().take(150).collect();
    match (count, show_text) {
        (1, true) => short,
        (1, false) => "Pesan baru".into(),
        (n, true) => format!("{n} pesan baru. Terakhir: {short}"),
        (n, false) => format!("{n} pesan baru"),
    }
}

impl Pending {
    /// Pesan yang datang berdekatan digabung menjadi satu notifikasi.
    pub fn add(&'static self, app: AppHandle, peer: String, name: String, text: String, show_text: bool) {
        {
            let mut all = self.0.lock().unwrap();
            let e = all.entry(peer.clone()).or_default();
            *e = (e.0 + 1, text);
            if e.0 > 1 {
                return;
            }
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            let Some((count, last)) = self.0.lock().unwrap().remove(&peer) else { return };
            let shown = Toast::new(APP_ID)
                .title(&name)
                .text1(&body(count, &last, show_text))
                .on_activated(move |_| {
                    crate::open_window(&app);
                    let _ = app.emit("open-chat", &peer);
                    Ok(())
                })
                .show();
            if let Err(e) = shown {
                eprintln!("notifikasi gagal: {e}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::body;

    #[test]
    fn isi_notifikasi() {
        assert_eq!(body(1, "halo", true), "halo");
        assert_eq!(body(1, "rahasia", false), "Pesan baru");
        assert_eq!(body(5, "halo", true), "5 pesan baru. Terakhir: halo");
        assert_eq!(body(5, "rahasia", false), "5 pesan baru");
        assert_eq!(body(1, &"é".repeat(400), true).chars().count(), 150);
    }
}
