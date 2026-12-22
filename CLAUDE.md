# Catatan proyek

Pemilik proyek masih baru memakai GitHub. Jawab dalam Bahasa Indonesia, ringkas.

## Keadaan sekarang
- `ui/` berisi tampilan HTML/CSS/JS dengan data contoh (`ui/data.js`).
- Belum ada kode jaringan.
- Auto answer belum ada di tampilan.

## Keputusan
- Teknologi: Rust + Tauri, memakai tampilan di `ui/`. Panggilan lewat WebRTC di WebView2.
- Butuh Rust (MSVC) dan Visual Studio Build Tools (C++) di tiap PC pengembangan.

## Sudah dibahas, belum diputuskan
- Auto answer: penerima yang memverifikasi kunci PC utama. Usulan: speaker
  langsung aktif, mikrofon penerima tetap mati sampai menekan "Bicara",
  kamera tidak pernah otomatis.

## Urutan pembuatan
1. Penemuan pengguna dan chat
2. Berbagi file
3. Telepon, lalu video call
4. Auto answer, grup, installer

## Kebiasaan
`git pull` sebelum mulai, `git push` sebelum selesai.
