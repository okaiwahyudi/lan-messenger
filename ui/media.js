// Foto profil, emoji, dan GIF. Memakai $, esc, icon, state, invoke, toast, render dari app.js.

// Harus sama dengan GIF_TEXT di media.rs.
const GIF_TEXT = '[GIF] Perbarui LAN Messenger untuk melihatnya. [gif:';
const gifOf = (text) => (text.startsWith(GIF_TEXT) && /^[0-9a-f]{64}\]$/.test(text.slice(GIF_TEXT.length)) ? text.slice(GIF_TEXT.length, -1) : null);
// Harus sama dengan PHOTO_TEXT di media.rs.
const PHOTO_TEXT = '[Foto] Perbarui LAN Messenger untuk melihatnya. [foto:';
const photoOf = (text) => (text.startsWith(PHOTO_TEXT) && /^[0-9a-f]{64}\]$/.test(text.slice(PHOTO_TEXT.length)) ? text.slice(PHOTO_TEXT.length, -1) : null);
const preview = (text) => (gifOf(text) ? 'GIF' : photoOf(text) ? tr('Foto') : trHead(text));

/* ---------- Mengisi gambar ---------- */
// Gambar ditulis sebagai <img data-media="hash" data-from="ID PC">, lalu isinya diambil dari Rust.
const urls = new Map(); // hash -> alamat gambar, atau Promise selama diambil
async function fill(img) {
  const { media, from } = img.dataset;
  const known = urls.get(media);
  if (typeof known === 'string') { img.src = known; return; }
  try {
    if (!known) urls.set(media, invoke('media', { from, hash: media }).then((data) => URL.createObjectURL(new Blob([data]))));
    const url = await urls.get(media);
    urls.set(media, url);
    img.src = url;
  } catch {
    // Belum sampai di PC ini. Dicoba lagi saat ada kabar baru.
    urls.delete(media);
  }
}
// Foto di grup bisa besar, jadi dibaca lewat alamat `lihat` seperti foto di chat biasa.
async function fillPhoto(img, ask) {
  const { photo, from } = img.dataset;
  const go = ask || state.me.auto_media;
  if (await invoke('photo_ready', { from, hash: photo, ask: go })) {
    if (!img.src) img.src = lookAt(`m/${photo}`);
    return;
  }
  const note = img.nextElementSibling;
  const text = !go ? tr('Tampilkan foto') : person(from)?.online ? tr('Memuat foto') : tr('Menunggu pengirimnya online');
  // Hanya ditulis jika berubah: setiap perubahan memanggil fillImages lagi.
  if (note && note.textContent !== text) note.textContent = text;
}
const fillImages = () => {
  document.querySelectorAll('img[data-media]:not([src])').forEach(fill);
  document.querySelectorAll('img[data-photo]:not([src])').forEach((img) => fillPhoto(img).catch(() => {}));
  if (playing) paintVoice();
};
new MutationObserver(fillImages).observe(document, { childList: true, subtree: true });

/* ---------- Isi pesan ---------- */
const BIG = /^(?:\p{Extended_Pictographic}(?:\ufe0f|\p{Emoji_Modifier}|\u200d\p{Extended_Pictographic})*\s*){1,3}$/u;
function textHtml(m, from) {
  const gif = gifOf(m.text);
  if (gif) return `<img class="gif" alt="GIF" data-media="${gif}" data-from="${esc(from)}">`;
  const photo = photoOf(m.text);
  if (photo) return `<button class="shot" data-act="viewPhoto" data-id="${photo}" aria-label="${tr('Lihat foto')}"><img alt="${tr('Foto')}" data-photo="${photo}" data-from="${esc(from)}" decoding="async"><span class="wait"></span></button>`;
  if (m.text === PING) return `<p class="ping">${PING}</p>`;
  return `${siteHtml(m, from)}<p ${BIG.test(m.text) ? 'class="big"' : ''}>${linked(trHead(m.text))}</p>`;
}
const keepHtml = (m) => (!m.me && gifOf(m.text) ? ` · <button class="link" data-act="keepGif" data-id="${gifOf(m.text)}">${tr('Simpan GIF')}</button>` : '');

/* ---------- Panel emoji dan GIF ---------- */
const recent = () => (localStorage.emoji ? localStorage.emoji.split(' ') : []);
const emojiGroups = (q) => (q ? [[tr('Hasil pencarian'), findEmoji(q)]] : [[tr('Terakhir dipakai'), recent()], ...EMOJI.map(([title, list]) => [tr(title), list.map(([c]) => c)])]);
const emojiListHtml = (q) => emojiGroups(q).filter(([, list]) => list.length).map(([title, list]) =>
  `<h3>${title}</h3><div class="emojis">${list.map((c) => `<button type="button" data-act="putEmoji" data-id="${esc(c)}">${esc(c)}</button>`).join('')}</div>`).join('')
  || `<p class="none">${tr('Tidak ada emoji yang cocok. Coba kata lain, misalnya "senang" atau "makan".')}</p>`;
const emojiHtml = () => `<div class="emoji-search"><input type="search" id="emoji-search" placeholder="${tr('Cari emoji, misalnya ketawa')}" aria-label="${tr('Cari emoji')}" autocomplete="off"></div><div id="emoji-list">${emojiListHtml('')}</div>`;

const gifsHtml = (list) => `<div class="picker-head"><h3>${tr('GIF saya')}</h3><button type="button" class="btn quiet" data-act="pickGifs">${tr('Tambah GIF dari PC')}</button></div>
  ${list.length ? `<div class="gifs">${list.map((h) => `<span><button type="button" data-act="sendGif" data-id="${h}" aria-label="${tr('Kirim GIF')}"><img alt="" data-media="${h}" data-from=""></button>
    <button type="button" class="drop" data-act="dropGif" data-id="${h}" aria-label="${tr('Hapus dari GIF saya')}" title="${tr('Hapus dari GIF saya')}">×</button></span>`).join('')}</div>`
    : `<p class="none">${tr('Belum ada GIF. Tambahkan dari PC, atau simpan GIF yang dikirim orang lain.')}</p>`}`;

let picker = '';
async function showPicker(kind) {
  const html = kind === 'gif' ? gifsHtml(await invoke('gifs')) : kind ? emojiHtml() : '';
  if (!$('#picker')) return;
  const same = picker === kind;
  const list = $('#messages');
  const atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
  picker = kind;
  const top = $('#picker').scrollTop;
  $('#picker').innerHTML = html;
  $('#picker').hidden = !kind;
  $('#picker').scrollTop = same ? top : 0;
  if (atEnd) list.scrollTop = list.scrollHeight;
  if (kind === 'emoji') $('#emoji-search').focus();
}
const isOpen = (kind) => picker === kind && $('#picker') && !$('#picker').hidden;

const MEDIA_ACTIONS = {
  emoji: () => showPicker(isOpen('emoji') ? '' : 'emoji'),
  gif: () => showPicker(isOpen('gif') ? '' : 'gif'),
  // Panel tetap terbuka supaya bisa memilih beberapa emoji.
  putEmoji: (c) => {
    const input = $('#text');
    if (input.value.length + c.length > input.maxLength) return;
    input.setRangeText(c, input.selectionStart, input.selectionEnd, 'end');
    input.focus();
    localStorage.emoji = [c, ...recent().filter((x) => x !== c)].slice(0, 16).join(' ');
  },
  sendGif: async (hash) => {
    showPicker('');
    await sendText(state.chat, `${GIF_TEXT}${hash}]`);
    $('#messages').scrollTop = $('#messages').scrollHeight;
  },
  pickGifs: async () => { try { await invoke('pick_gifs'); } finally { await showPicker('gif'); } },
  keepGif: async (hash) => { await invoke('keep_gif', { hash }); toast(tr('Disimpan ke GIF saya')); },
  dropGif: async (hash) => { await invoke('drop_gif', { hash }); await showPicker('gif'); },
  pickPhoto: () => $('#photo-file').click(),
  dropPhoto: () => savePhoto([]),
};
document.addEventListener('input', (e) => {
  if (e.target.id !== 'emoji-search') return;
  $('#emoji-list').innerHTML = emojiListHtml(e.target.value.trim());
  $('#picker').scrollTop = 0;
});
// Enter memasukkan hasil pertama.
document.addEventListener('keydown', (e) => {
  if (e.target.id !== 'emoji-search' || e.key !== 'Enter' || !e.target.value.trim()) return;
  e.preventDefault();
  $('#emoji-list button')?.click();
});
document.addEventListener('pointerdown', (e) => {
  if (picker && !e.target.closest('#picker, #composer')) showPicker('');
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && picker) showPicker('');
});

/* ---------- Foto profil ---------- */
const photoHtml = () => `<div class="set"><span>${tr('Foto profil')}<small class="hint">${tr('Terlihat oleh semua orang yang tersambung dengan Anda')}</small></span>
  <div class="photo">${avatar({ id: state.me.id, name: state.me.name, photo: state.me.photo })}
    <input type="file" id="photo-file" accept="image/*" hidden>
    <button class="btn quiet" data-act="pickPhoto">${state.me.photo ? tr('Ganti foto') : tr('Pilih foto')}</button>
    ${state.me.photo ? `<button class="btn quiet" data-act="dropPhoto">${tr('Hapus')}</button>` : ''}</div></div>`;

async function savePhoto(data) {
  await invoke('set_photo', { data });
  Object.assign(state, await invoke('snapshot'));
  if (state.page === 'settings') $('#photo-row').innerHTML = photoHtml();
  toast(data.length ? tr('Foto profil disimpan') : tr('Foto profil dihapus'));
}
// Diambil bagian tengahnya dan dikecilkan, jadi foto sebesar apa pun ringan dikirim.
async function cropPhoto(file) {
  const image = await createImageBitmap(file).catch(() => { throw new Error(tr('File ini bukan gambar yang bisa dibuka.')); });
  const side = Math.min(image.width, image.height);
  const canvas = Object.assign(document.createElement('canvas'), { width: 320, height: 320 });
  const g = canvas.getContext('2d');
  g.fillStyle = '#fff';
  g.fillRect(0, 0, 320, 320);
  g.imageSmoothingQuality = 'high';
  g.drawImage(image, (image.width - side) / 2, (image.height - side) / 2, side, side, 0, 0, 320, 320);
  image.close();
  const blob = await new Promise((done) => { canvas.toBlob(done, 'image/jpeg', 0.88); });
  return [...new Uint8Array(await blob.arrayBuffer())];
}
const usePhoto = async (file) => savePhoto(await cropPhoto(file));
