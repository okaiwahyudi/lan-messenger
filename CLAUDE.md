# Catatan proyek

Pemilik proyek masih baru memakai GitHub. Jawab dalam Bahasa Indonesia, ringkas.

## Keadaan sekarang
Tahap 1 (penemuan, chat), 2 (telepon, auto answer), 3 (file), dan 4 (video call,
berbagi layar, notifikasi, bar kecil,
chat saat panggilan) selesai dan lulus uji
beberapa jendela di satu PC. Chat grup (teks) juga selesai dan lulus uji yang sama. Belum pernah diuji di dua PC berbeda (firewall, VLAN).

- `ui/`: tampilan HTML/CSS/JS tanpa build. Bicara ke Rust lewat `invoke`.
- `ui/call.js`: telepon, video call, berbagi layar lewat WebRTC, tanpa STUN; sinyal lewat `Wire::Call`.
- `ui/files.js`: tampilan kirim/terima file.
- `src-tauri/src/files.rs`: file lewat koneksi chat yang sama. Penerima yang meminta
  (Get + offset), jadi bisa dilanjutkan; hash BLAKE3 dicek di akhir.
- `src-tauri/src/node.rs`: penemuan (UDP 47800), koneksi (TCP 47801), pengantaran pesan.
- `src-tauri/src/groups.rs` + `ui/groups.js`: chat grup tanpa server. Pengirim mengantar sendiri ke
  tiap anggota (`group_out`); daftar anggota dari pengelola ber-`rev` dan dikirim ulang sampai
  dijawab (`group_tell`). Pesan grup ada di tabel `messages` dengan `peer` = ID grup (UUID).
- `src-tauri/src/link.rs`: enkripsi Noise XX. ID PC = kunci publiknya.
- `src-tauri/src/notice.rs` + `ui/notice.*`: kotak notifikasi kuning, dan pengingat yang membuka
  aplikasi jika pesan belum dibalas (bawaan 15 menit). Bunyi ada di `ui/sounds/`.
- `src-tauri/src/call_window.rs`: bar kecil di atas program lain dan tombol pintas selama panggilan.
- `src-tauri/src/screen.rs`: mengambil gambar layar (GDI) untuk Bagikan layar. `getDisplayMedia`
  tidak dipakai: jendela pilihannya tidak pernah muncul di WebView2 159 dan mengunci tombol.
- `src-tauri/src/upstream.rs`: jaringan di atas router sendiri (dua router bertingkat). PC di dalam bertanya
  lewat UDP setiap menit, PC di luar menjawab, lalu yang di dalam menyambung. Hanya 192.168.x.x: jaringan
  penyedia internet tidak boleh ditanyai.
- `src-tauri/src/startup.rs`: mulai otomatis bersama Windows (registry HKCU Run, argumen `--tray`).
  Dinyalakan sekali untuk aplikasi yang dipasang lewat Setup, lalu mengikuti pilihan di Pengaturan.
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
- Pilihan "Langsung nyala" (bawaan) hanya untuk panggilan yang ditekan pengguna: menelepon,
  Terima, atau Ctrl+Alt+T. Tidak berlaku untuk auto answer.
- Tombol X hanya menyembunyikan ke tray. Keluar lewat menu ikon tray. Selama panggilan,
  X dan minimize berarti bar kecil, atau minimize biasa jika pengguna memilih "Disembunyikan".
- Bar tidak boleh merebut fokus dari game (`set_focusable(false)`), dan selalu tampil selama
  layar dibagikan. Tombol pintas hanya dipesan selama panggilan.
- Kotak notifikasi dan pengingat tidak boleh merebut ketikan dari program lain. Untuk tahu
  jendela sedang dipakai, pakai `in_use`, bukan `is_focused` atau `document.hasFocus`.
- Chat saat panggilan memakai halaman chat yang sama (kelas `call-chat`), bukan salinan.
- `additionalBrowserArgs` di `tauri.conf.json` wajib: suara tanpa klik dan alamat IP
  asli di WebRTC (tanpa itu auto answer gagal).
- Grup: hanya pengelola yang mengubah anggota, dan penerima hanya percaya daftar dari pengelola
  yang dikenalnya. Jika pengelola keluar, grup diteruskan ke anggota lain. PC versi 0.3.0 ke
  bawah tidak menampilkan grup sampai diperbarui. Grup tidak memicu pengingat belum dibalas.
- Jangan memanggil `notify` saat memegang kunci `groups`: notifikasi menunggu utas utama.
- File: harus disetujui penerima. Nama dari PC lain selalu lewat `safe_name`.

## Urutan pembuatan
1. Penemuan pengguna dan chat (selesai)
2. Telepon dan auto answer dari PC utama (selesai; pembeda dari Softros/Output Messenger)
3. Berbagi file (selesai)
4. Video call, berbagi layar, notifikasi (selesai)
5. Setup dan tombol Update (selesai)
6. Chat grup, teks saja (selesai)
7. File dan panggilan grup

## Kebiasaan
`git pull` sebelum mulai, `git push` sebelum selesai.
