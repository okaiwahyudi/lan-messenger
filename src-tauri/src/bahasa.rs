//! Bahasa untuk yang ditulis Rust sendiri: notifikasi dan menu ikon tray. Pesan kesalahan tetap Indonesia dan
//! diterjemahkan di layar (`trPc` di ui/bahasa.js), karena HP boleh memakai bahasa lain dari PC-nya.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

type Words = HashMap<String, HashMap<String, String>>;

/// Isi ui/en.js, file yang sama dengan yang dipakai layar.
fn words() -> &'static Words {
    static WORDS: OnceLock<Words> = OnceLock::new();
    WORDS.get_or_init(|| {
        let file = include_str!("../../ui/en.js");
        let json = file.split_once("const EN = ").map_or("", |(_, rest)| rest.trim_end().trim_end_matches(';'));
        serde_json::from_str(json).unwrap_or_default()
    })
}

/// Bahasa yang jadi dipakai untuk pilihan system, id, atau en.
pub fn pick(choice: &str) -> &'static str {
    const INDONESIAN: u16 = 0x21;
    match choice {
        "id" => "id",
        "en" => "en",
        // SAFETY: tanpa argumen, hanya membaca bahasa tampilan Windows.
        _ if unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff == INDONESIAN => "id",
        _ => "en",
    }
}

pub fn apply(lang: &str) {
    ENGLISH.store(lang == "en", Ordering::Relaxed);
}

pub fn t(key: &'static str) -> &'static str {
    let found = ENGLISH.load(Ordering::Relaxed).then(|| words().get("pc")?.get(key)).flatten();
    found.map_or(key, String::as_str)
}

/// Kata pendek buatan aplikasi yang sudah berupa teks, misalnya sebutan file.
pub fn word(text: &str) -> String {
    let found = ENGLISH.load(Ordering::Relaxed).then(|| words().get("pc")?.get(text)).flatten();
    found.cloned().unwrap_or_else(|| text.into())
}

/// Kalimat dengan isian `{}`, diisi berurutan.
pub fn say(key: &'static str, parts: &[&str]) -> String {
    let mut parts = parts.iter();
    let mut out = String::new();
    for (i, piece) in t(key).split("{}").enumerate() {
        if i > 0 {
            out.push_str(parts.next().unwrap_or(&""));
        }
        out.push_str(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daftar_inggris_lengkap() {
        for part in ["ui", "pc"] {
            let list = &words()[part];
            assert!(list.len() > 90, "{part}: {}", list.len());
            for (key, text) in list {
                for one in text.split("||").filter(|_| key.contains("{}")) {
                    assert!(one.matches("{}").count() <= key.matches("{}").count(), "isian tidak sama: {key}");
                }
            }
        }
        // Setiap t("...") dan say("...") di kode ini, dan setiap tr('...') di layar, harus punya padanan.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for (dir, open, close, part) in [("src", "t(\"", '"', "pc"), ("src", "say(\"", '"', "pc"), ("../ui", "tr('", '\'', "ui"), ("../hp", "tr('", '\'', "ui")] {
            for file in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
                let path = file.path();
                if !path.extension().is_some_and(|e| e == "rs" || e == "js") || path.ends_with("bahasa.rs") {
                    continue;
                }
                let code = std::fs::read_to_string(&path).unwrap();
                for (at, _) in code.match_indices(open) {
                    if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let key = code[at + open.len()..].split(close).next().unwrap();
                    assert!(key.is_empty() || words()[part].contains_key(key), "{}: {key}", path.display());
                }
            }
        }
    }

    #[test]
    fn isian_berurutan() {
        assert_eq!(say("{} untuk: {}", &["👍", "Halo {}"]), "👍 untuk: Halo {}");
        assert_eq!((pick("id"), pick("en")), ("id", "en"));
    }
}
