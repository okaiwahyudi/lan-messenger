# LAN Messenger (nama sementara)

Aplikasi Windows untuk chat, telepon, video call, dan berbagi file antar-PC
di jaringan lokal yang sama, tanpa internet.

## Fitur yang direncanakan
- Menemukan pengguna lain secara otomatis
- Chat dengan status terkirim dan dibaca
- Telepon, video call, dan berbagi layar
- Berbagi file dengan progres
- Auto answer: hanya untuk panggilan dari PC utama
- Riwayat, pengaturan, dan koneksi terenkripsi

## Status
Sudah bisa: menemukan PC lain secara otomatis dan chat terenkripsi, termasuk
pesan tertunda untuk PC yang sedang offline, telepon, auto answer khusus dari
PC utama, berbagi file yang bisa dilanjutkan jika terputus, video call, berbagi
layar, notifikasi dengan bunyi pilihan, pengingat pesan penting yang belum dibalas,
kartu panggilan masuk dan video kecil di atas program lain, tombol pintas, chat saat panggilan, chat grup, foto profil,
balas pesan, emoji dan GIF, PING!!!, foto dan video yang langsung tampil, tanda sedang mengetik,
lagu yang sedang didengar, serta Setup dengan tombol Update. Pesan bisa diedit, dihapus,
diberi reaksi, diteruskan, dan dicari; ada pesan suara, screenshot dengan coretan, pengumuman ke semua orang, dan
file di grup. Grup bisa telepon dan video call sampai 8 orang, pesan bisa ditandai penting, dan lagu teman bisa dikomentari.

Internet hanya dipakai untuk memeriksa dan mengunduh update dari GitHub.

## Membangun
Butuh Rust dan Visual Studio Build Tools (C++).

    cd src-tauri
    cargo build --release

Untuk membuat Setup, lihat `rilis.ps1`. Setelah memasang di tiap PC,
izinkan di Windows Firewall untuk jaringan Private (UDP 47800, TCP 47801).
