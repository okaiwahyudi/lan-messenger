// Foto profil, emoji, dan GIF. Memakai $, esc, icon, state, invoke, toast, render dari app.js.

// Harus sama dengan GIF_TEXT di media.rs.
const GIF_TEXT = '[GIF] Perbarui LAN Messenger untuk melihatnya. [gif:';
const gifOf = (text) => (text.startsWith(GIF_TEXT) && /^[0-9a-f]{64}\]$/.test(text.slice(GIF_TEXT.length)) ? text.slice(GIF_TEXT.length, -1) : null);
const preview = (text) => (gifOf(text) ? 'GIF' : text);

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
const fillImages = () => document.querySelectorAll('img[data-media]:not([src])').forEach(fill);
new MutationObserver(fillImages).observe(document, { childList: true, subtree: true });

/* ---------- Isi pesan ---------- */
const BIG = /^(?:\p{Extended_Pictographic}(?:\ufe0f|\p{Emoji_Modifier}|\u200d\p{Extended_Pictographic})*\s*){1,3}$/u;
function textHtml(m, from) {
  const gif = gifOf(m.text);
  if (gif) return `<img class="gif" alt="GIF" data-media="${gif}" data-from="${esc(from)}">`;
  return `<p ${BIG.test(m.text) ? 'class="big"' : ''}>${esc(m.text)}</p>`;
}
const keepHtml = (m) => (!m.me && gifOf(m.text) ? ` · <button class="link" data-act="keepGif" data-id="${gifOf(m.text)}">Simpan GIF</button>` : '');

/* ---------- Panel emoji dan GIF ---------- */
const EMOJI = [
  ['Wajah', '😀 😃 😄 😁 😆 😅 🤣 😂 🙂 🙃 😉 😊 😇 🥰 😍 🤩 😘 😗 😚 😋 😛 😜 🤪 😝 🤑 🤗 🤭 🤫 🤔 🤐 🤨 😐 😑 😶 😏 😒 🙄 😬 😌 😔 😪 🤤 😴 😷 🤒 🤕 🤢 🤧 🥵 🥶 😵 🤯 🥳 😎 🤓 🧐 😕 😟 🙁 😮 😲 😳 🥺 😨 😰 😥 😢 😭 😱 😖 😞 😓 😩 😫 🥱 😤 😡 😠 🤬 😈 💀 💩 🤡 👻 👽 🤖'],
  ['Tangan dan orang', '👍 👎 👌 🤏 ✌️ 🤞 🤟 🤘 🤙 👈 👉 👆 👇 ☝️ ✋ 🤚 🖐️ 👋 👏 🙌 🤲 🙏 🤝 💪 ✍️ 👀 🧠 🙋 🤦 🤷 🙇 💁 🙅 🙆 🏃 💃 🕺 👨‍💻 👩‍💻 👷 👮 🧑‍🍳'],
  ['Hati dan simbol', '❤️ 🧡 💛 💚 💙 💜 🖤 🤍 🤎 💔 💕 💖 💯 ✨ ⭐ 🌟 🔥 💥 💫 💤 💬 ✅ ❌ ❗ ❓ ⚠️ 🚫 🔴 🟡 🟢 🔵 🎉 🎊 🎁 🏆 🥇 🔔'],
  ['Makanan dan alam', '☕ 🍵 🥤 🧋 🍚 🍜 🍲 🍛 🍗 🍔 🍟 🍕 🌮 🍳 🥐 🍞 🍩 🍪 🎂 🍫 🍎 🍌 🍉 🥭 🥥 🌶️ 🌞 🌙 🌈 ☁️ 🌧️ ⚡ 🌱 🌹 🌻 🐱 🐶 🐔 🐟 🦋'],
  ['Kerja dan perjalanan', '💻 🖥️ 🖨️ ⌨️ 🖱️ 📱 ☎️ 📷 🎧 🎤 📧 📦 📁 📄 📊 📈 📉 📌 📎 ✏️ 📝 📅 ⏰ ⏳ 🔍 🔒 🔑 🔧 🔨 ⚙️ 💡 💰 💳 🧾 🏠 🏢 🏭 🚗 🏍️ 🚚 ✈️ ⚽ 🎮 🎵'],
];
const recent = () => (localStorage.emoji ? localStorage.emoji.split(' ') : []);
const emojiHtml = () => [['Terakhir dipakai', recent().join(' ')], ...EMOJI].filter(([, list]) => list).map(([title, list]) =>
  `<h3>${title}</h3><div class="emojis">${list.split(' ').map((c) => `<button type="button" data-act="putEmoji" data-id="${esc(c)}">${esc(c)}</button>`).join('')}</div>`).join('');

const gifsHtml = (list) => `<div class="picker-head"><h3>GIF saya</h3><button type="button" class="btn quiet" data-act="pickGifs">Tambah GIF dari PC</button></div>
  ${list.length ? `<div class="gifs">${list.map((h) => `<span><button type="button" data-act="sendGif" data-id="${h}" aria-label="Kirim GIF"><img alt="" data-media="${h}" data-from=""></button>
    <button type="button" class="drop" data-act="dropGif" data-id="${h}" aria-label="Hapus dari GIF saya" title="Hapus dari GIF saya">×</button></span>`).join('')}</div>`
    : '<p class="none">Belum ada GIF. Tambahkan dari PC, atau simpan GIF yang dikirim orang lain.</p>'}`;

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
    await invoke('send', { peer: state.chat, text: `${GIF_TEXT}${hash}]` });
    $('#messages').scrollTop = $('#messages').scrollHeight;
  },
  pickGifs: async () => { try { await invoke('pick_gifs'); } finally { await showPicker('gif'); } },
  keepGif: async (hash) => { await invoke('keep_gif', { hash }); toast('Disimpan ke GIF saya'); },
  dropGif: async (hash) => { await invoke('drop_gif', { hash }); await showPicker('gif'); },
  pickPhoto: () => $('#photo-file').click(),
  dropPhoto: () => savePhoto([]),
};
document.addEventListener('pointerdown', (e) => {
  if (picker && !e.target.closest('#picker, #composer')) showPicker('');
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && picker) showPicker('');
});

/* ---------- Foto profil ---------- */
const photoHtml = () => `<div class="set"><span>Foto profil<small class="hint">Terlihat oleh semua orang yang tersambung dengan Anda</small></span>
  <div class="photo">${avatar({ id: state.me.id, name: state.me.name, photo: state.me.photo })}
    <input type="file" id="photo-file" accept="image/*" hidden>
    <button class="btn quiet" data-act="pickPhoto">${state.me.photo ? 'Ganti foto' : 'Pilih foto'}</button>
    ${state.me.photo ? '<button class="btn quiet" data-act="dropPhoto">Hapus</button>' : ''}</div></div>`;

async function savePhoto(data) {
  await invoke('set_photo', { data });
  Object.assign(state, await invoke('snapshot'));
  if (state.page === 'settings') $('#photo-row').innerHTML = photoHtml();
  toast(data.length ? 'Foto profil disimpan' : 'Foto profil dihapus');
}
// Diambil bagian tengahnya dan dikecilkan, jadi foto sebesar apa pun ringan dikirim.
async function usePhoto(file) {
  const image = await createImageBitmap(file).catch(() => { throw new Error('File ini bukan gambar yang bisa dibuka.'); });
  const side = Math.min(image.width, image.height);
  const canvas = Object.assign(document.createElement('canvas'), { width: 320, height: 320 });
  const g = canvas.getContext('2d');
  g.fillStyle = '#fff';
  g.fillRect(0, 0, 320, 320);
  g.imageSmoothingQuality = 'high';
  g.drawImage(image, (image.width - side) / 2, (image.height - side) / 2, side, side, 0, 0, 320, 320);
  image.close();
  const blob = await new Promise((done) => { canvas.toBlob(done, 'image/jpeg', 0.88); });
  await savePhoto([...new Uint8Array(await blob.arrayBuffer())]);
}
