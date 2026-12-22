// DATA CONTOH. Nanti diganti data asli dari mesin LAN dan database lokal.
const DATA = {
  me: { name: 'Okai', pc: 'PC-OKAI', ip: '192.168.1.20' },
  people: [
    { id: 'budi', name: 'Budi Santoso', pc: 'PC-GUDANG', ip: '192.168.1.24', online: true, tone: 1 },
    { id: 'sari', name: 'Sari Melati', pc: 'LAPTOP-SARI', ip: '192.168.1.31', online: true, tone: 2 },
    { id: 'dimas', name: 'Dimas Pratama', pc: 'PC-DESAIN', ip: '192.168.1.42', online: true, tone: 3 },
    { id: 'rina', name: 'Rina Kusuma', pc: 'PC-KEUANGAN', ip: '192.168.1.18', online: false, seen: 'Terakhir online 09.12', tone: 4 },
    { id: 'agus', name: 'Agus Wijaya', pc: 'LAPTOP-AGUS', ip: '192.168.1.55', online: false, seen: 'Terakhir online kemarin', tone: 5 },
  ],
  // status: sent = terkirim, read = dibaca, wait = menunggu penerima online
  chats: {
    budi: { unread: 2, messages: [
      { me: true, text: 'Bud, stok kabel LAN masih ada?', time: '10.02', status: 'read' },
      { text: 'Masih, sekitar 12 roll.', time: '10.04' },
      { text: 'Ini daftar lengkapnya ya.', time: '10.05' },
      { file: { name: 'Stok Gudang Desember.xlsx', size: '248 KB' }, time: '10.05' },
    ] },
    sari: { unread: 0, messages: [
      { text: 'Rapat jadi jam 2 siang?', time: '09.40' },
      { me: true, text: 'Jadi. Nanti saya video call dari sini.', time: '09.41', status: 'read' },
      { text: 'Oke, saya siapkan presentasinya.', time: '09.43' },
    ] },
    dimas: { unread: 0, messages: [
      { me: true, file: { name: 'Brief Banner.pdf', size: '1,4 MB' }, time: '08.55', status: 'read' },
      { me: true, text: 'Revisinya ada di halaman 2.', time: '08.56', status: 'sent' },
    ] },
    rina: { unread: 0, messages: [
      { me: true, text: 'Rin, tolong cek invoice nomor 118.', time: '09.30', status: 'wait' },
    ] },
  },
  calls: [
    { who: 'sari', type: 'video', dir: 'out', when: 'Hari ini, 09.15', note: '12 menit' },
    { who: 'budi', type: 'audio', dir: 'missed', when: 'Hari ini, 08.47', note: 'Tak terjawab' },
    { who: 'dimas', type: 'audio', dir: 'in', when: 'Kemarin, 16.20', note: '3 menit' },
    { who: 'agus', type: 'video', dir: 'in', when: 'Kemarin, 11.05', note: '27 menit' },
  ],
  files: [
    { name: 'Video Profil Gudang.mp4', size: '1,2 GB', who: 'dimas', dir: 'in', progress: 64, when: 'Sedang diterima' },
    { name: 'Stok Gudang Desember.xlsx', size: '248 KB', who: 'budi', dir: 'in', when: 'Hari ini, 10.05' },
    { name: 'Brief Banner.pdf', size: '1,4 MB', who: 'dimas', dir: 'out', when: 'Hari ini, 08.55' },
    { name: 'Foto Kegiatan.zip', size: '86 MB', who: 'sari', dir: 'in', when: 'Kemarin, 15.32' },
  ],
};
