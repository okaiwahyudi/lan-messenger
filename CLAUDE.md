# Catatan proyek

Pemilik proyek masih baru memakai GitHub. Jawab dalam Bahasa Indonesia, ringkas.

## Keadaan sekarang
Tahap 1 (penemuan, chat), 2 (telepon, auto answer), 3 (file), dan 4 (video call,
berbagi layar, notifikasi, bar kecil,
chat saat panggilan) selesai dan lulus uji
beberapa jendela di satu PC. Chat grup juga selesai dan lulus uji yang sama. Belum pernah diuji di dua PC berbeda (firewall, VLAN).

- `ui/`: tampilan HTML/CSS/JS tanpa build. Bicara ke Rust lewat `invoke`.
- `ui/call.js`: telepon, video call, berbagi layar lewat WebRTC; sinyal lewat `Wire::Call`. Yang diangkat dijawab dulu,
  mikrofon dan kamera menyusul (`turnOn`): kotak izin WebView2 yang belum ditekan tidak boleh menahan panggilan.
- `src-tauri/src/stun.rs`: alamat balik untuk telepon antar-router. Yang ditanyai hanya PC lawan bicara, lewat port UDP
  penemuan; tidak ada server STUN di internet. Kedua PC perlu 0.8.2 ke atas.
- `ui/files.js`: tampilan kirim/terima file.
- `src-tauri/src/files.rs`: file lewat koneksi chat yang sama. Penerima yang meminta
  (Get + offset), jadi bisa dilanjutkan; hash BLAKE3 dicek di akhir.
- `src-tauri/src/node.rs`: penemuan (UDP 47800), koneksi (TCP 47801), pengantaran pesan.
- `src-tauri/src/groups.rs` + `ui/groups.js`: chat grup tanpa server. Pengirim mengantar sendiri ke
  tiap anggota (`group_out`); daftar anggota dari pengelola ber-`rev` dan dikirim ulang sampai
  dijawab (`group_tell`). Pesan grup ada di tabel `messages` dengan `peer` = ID grup (UUID).
- `src-tauri/src/media.rs` + `ui/media.js`: foto profil, emoji, GIF. Isi foto dan GIF disimpan di
  `%APPDATA%/.../media/<hash BLAKE3>`; yang dikirim hanya hash-nya, lalu penerima meminta isinya (`Want`,
  `Media`, potongan). GIF adalah pesan teks biasa berakhiran `[gif:<hash>]` supaya jalan juga di grup,
  antrean offline, dan terbaca di versi lama. `gifs/` berisi GIF awal buatan sendiri.
- Foto di grup juga pesan teks (`[foto:<hash>]`), isinya lewat jalur media yang sama sampai 25 MB. Foto grup
  (`GroupPhoto`) dikabarkan pengelola setiap kali tersambung, supaya PC yang baru diperbarui juga mendapatnya.
- `ui/reply.js`: balas pesan. `Quote` ikut dikirim bersama pesan; penerima memakai isi pesan aslinya jika punya.
- `src-tauri/src/changes.rs` + `ui/menu.js`: edit, hapus, reaksi, teruskan. Perubahan (`Wire::Change`) mengantre di tabel
  `changes` sampai dijawab; hanya penulis pesan yang boleh mengedit dan menghapus untuk semua. Pesan yang dihapus tetap
  punya baris (`gone`: 1 untuk semua, 2 di PC ini saja) supaya kiriman ulang tidak muncul lagi.
- `ui/find.js`: cari isi chat dan pengumuman. Pengumuman adalah pesan biasa ke tiap orang, dicatat di tabel `announce`.
- File di grup: `GroupMsg.file`. `files.peer` = ID grup, tetapi isinya diminta ke pengirim pesan; di pengirim statusnya
  tetap `shared` karena tiap anggota mengambil sendiri.
- `ui/test.js`: Tes perangkat (mikrofon, speaker, kamera). Hanya menyala dari tombolnya, dan mati sendiri saat kotaknya ditutup,
  jendelanya disembunyikan (`hidden`), atau ada panggilan (`leaveTest`). CSP melarang `blob:`, jadi rekamannya diputar lewat AudioContext.
- Info pesan grup (`updateReaders` di `groups.js`) membaca `group_out` di PC pengirim. Di HP belum ada.
- `call_window.rs::fit`: jendela yang dibuka lagi selalu muat di atas taskbar, supaya kotak tulisnya terlihat di layar kecil.
- `ui/voice.js`: pesan suara adalah file `Pesan suara <waktu> (<lama>).webm`. `ui/shot.js`: screenshot dan coret.
  Fungsi yang dipanggil dari pengamat DOM di `media.js` hanya boleh mengganti isi jika berubah, kalau tidak jendela macet.
- PING adalah pesan teks biasa berisi `PING!!!` (`live.rs`), dibatasi 10 detik di pengirim dan 8 detik di penerima.
- `ui/emoji.js`: daftar emoji dan kata pencariannya.
- Gambar yang ditempel disimpan di `%APPDATA%/.../tempel`; yang tidak jadi dikirim dihapus saat aplikasi dibuka.
- `src-tauri/src/preview.rs` + `ui/preview.js`: foto dan video di chat. Tampilan membacanya lewat protokol
  `lihat`, yang hanya membuka gambar/video yang tercatat di chat atau baru dipilih untuk dikirim.
- `src-tauri/src/site.rs` + `ui/link.js`: link di chat bisa diklik dan punya kartu pratinjau. Pesannya dikirim dulu; kartunya
  menyusul sebagai `Wire::Change` jenis `card`, jadi jalan juga di grup, antrean offline, dan diabaikan versi lama. Sebagian
  situs (Tokopedia) menolak dibaca selain dari browser; linknya lalu tampil tanpa kartu.
- `ui/bahasa.js` + `ui/en.js` + `src-tauri/src/bahasa.rs`: bahasa tampilan. Kalimat Indonesia di kode adalah kuncinya:
  `tr('Kirim ke {}', nama)`. Setiap tulisan baru di layar harus lewat `tr` dan punya padanan di `en.js` (diperiksa `cargo test`).
  Kesalahan dari Rust tetap Indonesia dan diterjemahkan saat tampil (`trPc`, bagian `pc`). Tulisan di tetapan tingkat atas
  diterjemahkan di tempat dipakai, supaya ikut berganti. HP memakai kedua file yang sama.
- `src-tauri/src/live.rs` + `ui/live.js`: "sedang mengetik" dan lagu yang sedang didengar (dari kontrol media
  Windows). Tidak disimpan, tidak diulang; versi lama mengabaikannya.
- `src-tauri/src/link.rs`: enkripsi Noise XX. ID PC = kunci publiknya.
- `src-tauri/src/rooms.rs` + `ui/rooms.js`: telepon dan video call grup, paling banyak 8 orang, tiap pasangan menyambung
  langsung. Satu grup punya paling banyak satu panggilan. Yang ikut mengabarkan diri tiap 4 detik (`here`) ke semua
  anggota, jadi yang lain bisa Gabung; tanpa kabar 15 detik dianggap keluar. Yang ID-nya lebih kecil yang menawarkan.
  Memakai objek `call` dan tombol yang sama dengan `call.js`. Jenis baru harus lewat `Wire::Room`: jenis asing di
  `Wire::Call` membuat versi lama memutus koneksi.
- Pesan penting: `urgent` di `Msg`/`GroupMsg`. Komentar lagu: kutipan biasa dengan uid `lagu`.
- `src-tauri/src/notice.rs` + `ui/notice.*`: pesan biasa muncul di kotak kecil yang menutup sendiri setelah 3 detik;
  pesan penting dan PING di kotak besar yang harus ditutup. Hanya keduanya yang memicu pengingat yang membuka
  aplikasi jika belum dibalas (bawaan 15 menit). Bunyi ada di `ui/sounds/`: bawaannya Embun, dan pesan penting serta PING selalu Lonceng (keputusan pemilik).
- `src-tauri/src/call_window.rs`: jendela kecil di atas program lain dan tombol pintas selama panggilan. Bentuknya
  (`Look`: kartu panggilan masuk, video kecil, atau bar) dipilih `lookOf` di `call.js`.
- `src-tauri/src/screen.rs`: mengambil gambar layar (GDI) untuk Bagikan layar. `getDisplayMedia`
  tidak dipakai: jendela pilihannya tidak pernah muncul di WebView2 159 dan mengunci tombol.
- `src-tauri/src/upstream.rs`: jaringan di atas router sendiri (dua router bertingkat). PC di dalam bertanya
  lewat UDP setiap menit, PC di luar menjawab, lalu yang di dalam menyambung. Hanya 192.168.x.x: jaringan
  penyedia internet tidak boleh ditanyai.
- `src-tauri/src/startup.rs`: mulai otomatis bersama Windows (registry HKCU Run, argumen `--tray`).
  Dinyalakan sekali untuk aplikasi yang dipasang lewat Setup, lalu mengikuti pilihan di Pengaturan.
- `src-tauri/src/update.rs`: tombol Update lewat GitHub Releases (tauri-plugin-updater).
  Update otomatis (`start_auto`) memeriksa 1 menit setelah dibuka lalu tiap 6 jam, mengunduh diam-diam, dan memasang tanpa
  jendela hanya jika `calm` dan layar menjawab `may-update` (`nothingToLose` di app.js). Tiap versi dicoba paling banyak dua kali.
- `src-tauri/src/phone.rs` + `hp/` + `ui/phone.js`: LAN Messenger di browser HP (Safari/Chrome), tanpa aplikasi dan
  tanpa internet. PC melayani halaman `hp/` di TCP 47802 (`tcp_port() + 1`), hanya untuk alamat lokal, dan hanya
  terbuka selama kode QR tampil di menu HP atau ada HP yang terhubung (`settle`), tanpa saklar. HP masuk lewat kode QR sekali pakai; setelah itu semua isi disandikan dengan kunci HP itu
  (XChaCha20-Poly1305), karena alamatnya masih http. `hp/sandi.js` adalah `@noble/ciphers` yang sudah dibungkus.
  Bentuk pesan di `hp/hp.js` (`seal`, `ask`) harus sama dengan `phone.rs`. CSP melarang gaya dan skrip di dalam HTML.
  Tahap 1 (chat, foto, chat ke diri sendiri), 2 (file ke orang lain, balas, reaksi, edit, hapus, teruskan), dan 3 (grup,
  pengumuman, kontak, pengaturan, hapus chat) selesai; berikutnya panggilan. `state.page` = menu bawah, `state.info` = info
  grup. Pilihan di Pengaturan HP (tema, bunyi, ukuran foto) hanya disimpan di HP itu (`localStorage`). Titik tiga, ketuk, atau tekan tahan pesan di HP membuka menunya (`ACTIONS.menu`).
  Ikon Layar Utama iPhone punya penyimpanan sendiri: alamatnya membawa kunci sekali pakai (`icon_key`) yang ditukar dengan
  sambungan HP yang sama. Jika alamatnya hilang, kunci itu ditempel sebagai kode di layar ikon. Safari 27 menggeser halaman
  saat keyboard muncul dan menyisakan ruang kosong; `fit` dan `focusOn` di `hp.js` mencegahnya. Dari ikon, halaman harus
  setinggi layar (`html.icon` di `hp.css`), kalau tidak bagian bawahnya kosong (WebKit 301108). Video dari Galeri selalu
  dikecilkan iPhone sebelum sampai ke halaman web; ukuran asli hanya lewat aplikasi File.
- `src-tauri/src/own.rs`: chat ke diri sendiri (`peer` = ID PC ini, selalu paling atas). `mine` = ditulis di PC, selain itu
  dari HP dan `sender` = nama HP. Tidak ada yang dikirim ke PC lain. File dari HP datang sepotong demi sepotong ke
  folder "Dari HP", juga yang ditujukan ke orang lain (`Upload.to`), yang baru dikirim setelah utuh; file dari PC tidak disalin, statusnya `done` (bisa diambil di HP) lalu `taken`.
- `src-tauri/src/store.rs`: SQLite di `%APPDATA%/id.okai.lanmessenger`.

## Perintah (jalankan dari `src-tauri/`)
- Uji: `cargo test`
- Bangun: `cargo build --release` -> `target/release/lan-messenger.exe`
- Dua jendela di satu PC: isi `LANMSG_DATA_DIR` dengan folder berbeda untuk tiap jendela.
  Isi juga `LANMSG_UJI_PORT` (misalnya 100) supaya PC uji tidak masuk ke kontak orang di kantor.
  Bila memakai argumen WebView2 khusus, bedakan juga `WEBVIEW2_USER_DATA_FOLDER`.

## Merilis versi baru
1. `powershell -ExecutionPolicy Bypass -File rilis.ps1 0.2.1 "Catatan"` (dari folder utama).
2. Di GitHub buat rilis bertanda `v0.2.1`, unggah kedua isi `rilis/0.2.1/`.
- Tombol Update baru bekerja jika repo (atau repo khusus rilis) publik. Jika alamatnya
  berubah, ganti di `tauri.conf.json` dan `rilis.ps1`.
- Kunci rahasia: `%USERPROFILE%\.lan-messenger\update.key`. Jangan pernah masuk ke git atau
  dikirim ke siapa pun. Jika hilang, pengguna lama tidak bisa update lagi.
- Memasang ulang nomor versi yang sama: pakai `/S /R`. Dengan `/P`, Setup mencoba mencopot dulu, gagal, dan menghapus pilihan mulai otomatis.
- Nomor versi hanya ada di `Cargo.toml`. Jangan edit Setup setelah ditandatangani.

## Keputusan
- Teknologi: Rust + Tauri, memakai tampilan di `ui/`. Panggilan lewat WebRTC di WebView2.
- Butuh Rust (MSVC) dan Visual Studio Build Tools (C++) di tiap PC pengembangan.
- Telepon grup tidak pernah dijawab otomatis, juga dari PC utama. Tombol Gabung tidak menyalakan kamera.
- Auto answer: PC penerima memilih satu PC utama (disimpan sebagai kunci publik, bukan
  nama). Rust yang menentukan `auto`. Mikrofon penerima mati sampai menekan "Bicara";
  kamera tidak boleh pernah menyala otomatis. Jangan longgarkan aturan ini.
- Pilihan "Langsung nyala" (bawaan) hanya untuk panggilan yang ditekan pengguna: menelepon,
  Terima, atau Ctrl+Alt+T. Tidak berlaku untuk auto answer.
- Pratinjau link selalu nyala, tanpa pilihan di Pengaturan (keputusan pemilik). Hanya PC pengirim yang membuka situsnya;
  penerima dan HP tidak menghubungi situs sebelum linknya diklik. Alamat di jaringan sendiri tidak pernah dihubungi.
  Selain Update, hanya ini yang memakai internet.
- Bahasa: bawaannya ikut Windows (selain Indonesia menjadi Inggris), dan HP punya pilihannya sendiri. Yang disimpan dan dikirim ke
  PC lain (catatan grup, kutipan, judul pengumuman, penanda foto dan GIF) harus tetap Indonesia. Isi chat tidak diterjemahkan.
- Update otomatis bawaannya Aktif (keputusan pemilik) dan bisa dimatikan. Tidak boleh memotong panggilan atau kiriman file, menghapus tulisan
  yang belum dikirim, atau memunculkan jendela. Karena versi baru langsung menyebar, coba semua fitur barunya sebelum terbit.
- Tombol X hanya menyembunyikan ke tray. Keluar lewat menu ikon tray. Selama panggilan,
  X dan minimize berarti bentuk kecil, atau minimize biasa jika pengguna memilih "Disembunyikan".
- Bar tidak boleh merebut fokus dari game (`set_focusable(false)`), dan selalu tampil selama
  layar dibagikan. Tombol pintas hanya dipesan selama panggilan.
- Kotak notifikasi dan pengingat tidak boleh merebut ketikan dari program lain. Untuk tahu
  jendela sedang dipakai, pakai `in_use`, bukan `is_focused` atau `document.hasFocus`.
- Lagu: bawaannya nyala, termasuk browser (keputusan pemilik). Karena judul video ikut terlihat, penjelasannya
  di Pengaturan harus tetap ada.
- Chat saat panggilan memakai halaman chat yang sama (kelas `call-chat`), bukan salinan.
- `additionalBrowserArgs` di `tauri.conf.json` wajib: suara tanpa klik dan alamat IP
  asli di WebRTC (tanpa itu auto answer gagal).
- Grup: hanya pengelola yang mengubah anggota, nama, dan foto, dan penerima hanya percaya daftar dari pengelola
  yang dikenalnya. Jika pengelola keluar, grup diteruskan ke anggota lain. PC versi 0.3.0 ke
  bawah tidak menampilkan grup sampai diperbarui. Grup tidak memicu pengingat belum dibalas.
- Jangan memanggil `notify` saat memegang kunci `groups`: notifikasi menunggu utas utama.
- PC di WiFi atau VLAN lain tidak terdengar siarannya. Alamat terakhir kontak dicoba tiap 15 detik
  (`redial_contacts`), PC yang tersambung saling memperkenalkan kontaknya (`Wire::Peers`, hanya ID
  dan alamat), dan jaringan tempat kontak berada diperiksa lewat TCP tiap 5 menit, juga saat kontaknya online (`search`, bisa dimatikan).
  Cukup satu PC penghubung antar jaringan; yang pertama perlu diisi IP-nya sekali di Kontak.
- HP: murni LAN (keputusan pemilik). Tidak memakai Tailscale, server, domain, atau notifikasi lewat Google/Apple.
  Setelan router juga tidak boleh diubah (keputusan pemilik): beda router harus diatasi dari aplikasi.
- File: harus disetujui penerima, kecuali foto dan video sampai 25 MB (bisa dimatikan; paling banyak 500 MB
  per jam dari satu orang). Nama dari PC lain selalu lewat `safe_name`.

## Urutan pembuatan
1. Penemuan pengguna dan chat (selesai)
2. Telepon dan auto answer dari PC utama (selesai; pembeda dari Softros/Output Messenger)
3. Berbagi file (selesai)
4. Video call, berbagi layar, notifikasi (selesai)
5. Setup dan tombol Update (selesai)
6. Chat grup, teks saja (selesai)
7. File di grup dan panggilan grup (selesai)

## Kebiasaan
`git pull` sebelum mulai, `git push` sebelum selesai.
