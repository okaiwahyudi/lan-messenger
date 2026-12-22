# Catatan proyek

Pemilik proyek masih baru memakai GitHub. Jawab dalam Bahasa Indonesia, ringkas.

## Keadaan sekarang
Tahap 1 (penemuan, chat), 2 (telepon, auto answer), 3 (file), dan 4 (video call,
berbagi layar, notifikasi Windows) selesai dan lulus uji
beberapa jendela di satu PC. Belum pernah diuji di dua PC berbeda (firewall, VLAN).

- `ui/`: tampilan HTML/CSS/JS tanpa build. Bicara ke Rust lewat `invoke`.
- `ui/call.js`: telepon, video call, berbagi layar lewat WebRTC, tanpa STUN; sinyal lewat `Wire::Call`.
- `ui/files.js`: tampilan kirim/terima file.
- `src-tauri/src/files.rs`: file lewat koneksi chat yang sama. Penerima yang meminta
  (Get + offset), jadi bisa dilanjutkan; hash BLAKE3 dicek di akhir.
- `src-tauri/src/node.rs`: penemuan (UDP 47800), koneksi (TCP 47801), pengantaran pesan.
- `src-tauri/src/link.rs`: enkripsi Noise XX. ID PC = kunci publiknya.
- `src-tauri/src/toast.rs`: notifikasi Windows (pesan berdekatan digabung).
- `src-tauri/src/update.rs`: tombol Update lewat GitHub Releases (tauri-plugin-updater).
- `src-tauri/src/store.rs`: SQLite di `%APPDATA%/id.okai.lanmessenger`.

## Perintah (jalankan dari `src-tauri/`)
- Uji: `cargo test`
- Bangun: `cargo build --release` -> `target/release/lan-messenger.exe`
- Dua jendela di satu PC: isi `LANMSG_DATA_DIR` dengan folder berbeda untuk tiap jendela.
  Bila memakai argumen WebView2 khusus, bedakan juga `WEBVIEW2_USER_DATA_FOLDER`.

## Merilis versi baru
1. `powershell -ExecutionPolicy Bypass -File rilis.ps1 0.2.1 "Catatan"` (dari folder utama).
2. Di GitHub buat rilis bertanda `v0.2.1`, unggah kedua isi `rilis/0.2.1/`.
- Tombol Update baru bekerja jika repo (atau repo khusus rilis) publik. Jika alamatnya
  berubah, ganti di `tauri.conf.json` dan `rilis.ps1`.
- Kunci rahasia: `%USERPROFILE%\.lan-messenger\update.key`. Jangan pernah masuk ke git atau
  dikirim ke siapa pun. Jika hilang, pengguna lama tidak bisa update lagi.
- Nomor versi hanya ada di `Cargo.toml`. Jangan edit Setup setelah ditandatangani.

## Keputusan
- Teknologi: Rust + Tauri, memakai tampilan di `ui/`. Panggilan lewat WebRTC di WebView2.
- Butuh Rust (MSVC) dan Visual Studio Build Tools (C++) di tiap PC pengembangan.
- Auto answer: PC penerima memilih satu PC utama (disimpan sebagai kunci publik, bukan
  nama). Rust yang menentukan `auto`. Mikrofon penerima mati sampai menekan "Bicara";
  kamera tidak boleh pernah menyala otomatis. Jangan longgarkan aturan ini.
- Tombol X hanya menyembunyikan ke tray. Keluar lewat menu ikon tray.
- `additionalBrowserArgs` di `tauri.conf.json` wajib: suara tanpa klik dan alamat IP
  asli di WebRTC (tanpa itu auto answer gagal).
- File: harus disetujui penerima. Nama dari PC lain selalu lewat `safe_name`.

## Urutan pembuatan
1. Penemuan pengguna dan chat (selesai)
2. Telepon dan auto answer dari PC utama (selesai; pembeda dari Softros/Output Messenger)
3. Berbagi file (selesai)
4. Video call, berbagi layar, notifikasi (selesai)
5. Setup dan tombol Update (selesai)
6. Grup

## Kebiasaan
`git pull` sebelum mulai, `git push` sebelum selesai.
