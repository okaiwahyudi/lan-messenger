//! Mulai otomatis saat pengguna masuk ke Windows, langsung ke tray tanpa jendela.

use crate::{node::Node, update::Reopen};
use std::path::Path;
use windows_sys::Win32::{
    Foundation::ERROR_SUCCESS,
    System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    },
};

/// Argumen yang berarti: jangan tampilkan jendela.
pub const TRAY: &str = "--tray";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Di sini Windows mencatat program yang dimatikan lewat Task Manager.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Harus sama dengan productName: Setup menghapus nama itu saat aplikasi di-uninstall.
fn entry() -> &'static str {
    if std::env::var_os("LANMSG_DATA_DIR").is_some() { "LAN Messenger Uji" } else { "LAN Messenger" }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn read(key: &str, name: &str, kind: u32) -> Option<Vec<u8>> {
    let mut data = vec![0u8; 2048];
    let mut len = data.len() as u32;
    let done = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, std::ptr::null_mut(),
            data.as_mut_ptr().cast(), &mut len)
    };
    data.truncate(len as usize);
    (done == ERROR_SUCCESS).then_some(data)
}

fn remove(key: &str, name: &str) {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}

fn is_on(name: &str) -> bool {
    // Angka pertama yang ganjil berarti dimatikan lewat Task Manager.
    let blocked = read(APPROVED, name, RRF_RT_REG_BINARY).and_then(|d| d.first().copied()).is_some_and(|b| b & 1 == 1);
    !blocked && read(RUN, name, RRF_RT_REG_SZ).is_some()
}

fn set(name: &str, exe: &Path, on: bool) -> Result<(), String> {
    remove(APPROVED, name);
    if !on {
        remove(RUN, name);
        return Ok(());
    }
    let line = wide(&format!("\"{}\" {TRAY}", exe.display()));
    let done = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(name).as_ptr(), REG_SZ, line.as_ptr().cast(),
            (line.len() * 2) as u32)
    };
    if done == ERROR_SUCCESS { Ok(()) } else { Err("Windows menolak menyimpan mulai otomatis.".into()) }
}

/// Dinyalakan sekali setelah aplikasi dipasang. Setelah itu pilihan pengguna yang berlaku.
pub fn first_run(node: &Node) {
    let Ok(exe) = std::env::current_exe() else { return };
    let installed = exe.with_file_name("uninstall.exe").exists();
    if installed && node.once("startup") {
        let _ = set(entry(), &exe, true);
    }
}

/// Benar jika aplikasi dibuka Windows sendiri. Setup membukanya lagi dengan argumen yang sama seperti sebelumnya,
/// jadi setelah update yang menentukan adalah catatannya.
pub fn quiet(how: Reopen) -> bool {
    match how {
        Reopen::Window => false,
        Reopen::Tray => true,
        Reopen::No => std::env::args().any(|a| a == TRAY),
    }
}

#[tauri::command]
pub fn startup() -> bool {
    is_on(entry())
}

#[tauri::command]
pub fn set_startup(on: bool) -> Result<(), String> {
    set(entry(), &std::env::current_exe().map_err(|e| e.to_string())?, on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mulai_otomatis_bisa_dinyalakan_dan_dimatikan() {
        let name = "LAN Messenger Tes Otomatis";
        set(name, Path::new(r"C:\Folder Ada Spasi\a.exe"), true).unwrap();
        assert!(is_on(name));
        let text: Vec<u16> = read(RUN, name, RRF_RT_REG_SZ).unwrap().chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(String::from_utf16_lossy(&text).trim_end_matches('\0'), r#""C:\Folder Ada Spasi\a.exe" --tray"#);
        set(name, Path::new(""), false).unwrap();
        assert!(!is_on(name) && read(RUN, name, RRF_RT_REG_SZ).is_none());
    }
}
