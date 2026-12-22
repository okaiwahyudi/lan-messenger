# Catatan proyek

Pemilik proyek masih baru memakai GitHub. Jawab dalam Bahasa Indonesia, ringkas.

## Keadaan sekarang
- `ui/` berisi tampilan HTML/CSS/JS dengan data contoh (`ui/data.js`).
- Belum ada kode jaringan.
- Auto answer belum ada di tampilan.

## Sudah dibahas, belum diputuskan
- Teknologi: saran terakhir Rust + Tauri (memakai `ui/` yang ada).
  Alternatif: Electron, atau Rust + egui (tampilan harus ditulis ulang).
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
