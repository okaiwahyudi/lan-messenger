// Gambar dan video yang langsung tampil di chat. Memakai $, esc, icon, state, invoke, toast, person dari app.js.

// Daftarnya sama dengan `kind` di preview.rs.
const mediaKind = (name) => (/\.(jpe?g|jfif|png|gif|webp|bmp)$/i.test(name) ? 'image' : /\.(mp4|m4v|mov|webm)$/i.test(name) ? 'video' : '');
const AUTO_MAX = 25 * 1024 * 1024; // sama dengan preview.rs
const lookAt = (path) => `http://lihat.localhost/${path}`;
// Isi pesan terakhir untuk daftar chat.
const lastText = (m) => (m.gone ? tr('Pesan dihapus') : m.file && isVoice(m.text) ? tr('Pesan suara') : m.file ? { image: tr('Foto'), video: 'Video' }[mediaKind(m.text)] ?? m.text : preview(m.text));

// Yang tidak bisa ditampilkan (dipindahkan, atau formatnya tidak dikenal) kembali menjadi kartu file.
const broken = new Set();
const showable = (f) => mediaKind(f.name) && (f.me || f.state === 'done') && !broken.has(fileKey(f.peer, f.uid, f.me));

// f: { peer, uid, me, name, size, state }
// m: pesannya. `name`: nama pengirim di grup, sudah berupa HTML.
function fileMessageHtml(f, m, name = '') {
  const own = isOwn(f.peer);
  const shell = (cls, body, meta) => `<div class="msg ${cls} ${m.me ? 'mine' : ''}" data-uid="${esc(m.uid)}">${toolsHtml(m)}${name}${quoteHtml(m)}${body}
    <small class="meta">${own ? ownFrom(m) : ''}${hour(m.ts)}${meta}</small>${reactsHtml(m)}</div>`;
  const tally = m.tally ? ` · ${groupStatus(m.tally, m.uid)}` : '';
  if (!showable(f)) return shell('file-msg', `<div class="file-card">${fileHtml(f)}</div>`, tally);
  const key = esc(fileKey(f.peer, f.uid, f.me));
  if (own) {
    const text = f.me && fileText(f);
    return shell(isVoice(f.name) ? 'voice-msg' : 'media', isVoice(f.name) ? voiceHtml(f) : shotHtml(f), text ? ` · ${text}` : '');
  }
  const live = ['offer', 'active', 'paused'].includes(f.state);
  const done = progress[fileKey(f.peer, f.uid, f.me)] ?? 0;
  const moving = f.state === 'active' ? ` <span data-percent="${f.uid}/${f.me}">${percent(done, f.size)}%</span>` : '';
  const status = !f.me ? '' : tally || ` · ${f.state === 'done' ? tr('✓ Terkirim') : fileText(f, person(f.peer)?.online)}${moving}`;
  const stop = f.me && live ? ` · <button class="link" data-act="fileCancel" data-id="${key}">${tr('Batalkan')}</button>` : '';
  return isVoice(f.name) ? shell('voice-msg', voiceHtml(f), status + stop) : shell('media', shotHtml(f), status + stop);
}

function shotHtml(f) {
  const key = esc(fileKey(f.peer, f.uid, f.me));
  const src = lookAt(`f/${key}`);
  const video = mediaKind(f.name) === 'video';
  return `<button class="shot" data-act="view" data-id="${key}" aria-label="${video ? tr('Putar video') : tr('Lihat gambar')} ${esc(f.name)}">
      ${video ? `<video src="${src}#t=0.1" preload="metadata" muted playsinline></video><span class="play">${icon('play')}</span><span class="long" hidden></span>` : `<img src="${src}" alt="${esc(f.name)}" decoding="async">`}</button>`;
}

const seconds = (s) => `${Math.floor(s / 60)}.${String(Math.floor(s % 60)).padStart(2, '0')}`;
// Ukurannya baru diketahui setelah dimuat. Yang sedang melihat pesan terakhir tetap di bawah.
function mediaReady(e) {
  const el = e.target;
  const list = $('#messages');
  if (!list?.contains(el) || !el.matches('.gif, .shot > img, .shot > video')) return;
  const before = list.scrollHeight - list.scrollTop - list.clientHeight;
  const was = el.offsetHeight;
  const shot = el.closest('.shot');
  shot?.classList.add('ready');
  const long = shot?.querySelector('.long');
  if (long && Number.isFinite(el.duration)) {
    long.textContent = seconds(el.duration);
    long.hidden = false;
  }
  if (before < Math.max(80, shot ? was + 80 : el.offsetHeight + 80)) list.scrollTop = list.scrollHeight;
}
document.addEventListener('load', mediaReady, true);
document.addEventListener('loadedmetadata', mediaReady, true);
document.addEventListener('error', (e) => {
  const shot = e.target.closest?.('.shot');
  if (!shot || shot.dataset.act !== 'view') return;
  broken.add(shot.dataset.id);
  if (state.page === 'chat') updateChat();
}, true);

/* ---------- Dilihat besar ---------- */
const viewer = document.getElementById('viewer');
const showViewer = (html) => { viewer.innerHTML = html; if (!viewer.open) viewer.showModal(); };
// Isinya dibuang supaya video berhenti.
viewer.addEventListener('close', () => { viewer.innerHTML = ''; outbox = null; });
const closeBtn = () => `<button class="icon-btn" type="button" data-act="closeView" aria-label="${tr('Tutup')}" title="${tr('Tutup')}">${icon('cross')}</button>`;

function view(key) {
  const { peer, uid, me } = fromKey(key);
  const m = state.messages.find((x) => x.uid === uid && x.me === me);
  if (!m) return;
  const src = lookAt(`f/${esc(key)}`);
  const btn = (act, label) => `<button class="btn quiet" data-act="${act}" data-id="${esc(key)}">${label}</button>`;
  showViewer(`<header><div class="grow"><strong>${esc(me ? tr('Anda') : nameIn(peer, m.sender || peer))}</strong><small>${esc(m.text)} · ${day(m.ts)}, ${hour(m.ts)}</small></div>
      ${me ? '' : btn('fileOpen', tr('Buka di aplikasi lain')) + btn('fileFolder', tr('Lihat di folder'))}${closeBtn()}</header>
    <main>${mediaKind(m.text) === 'video' ? `<video src="${src}" controls autoplay></video>` : `<img src="${src}" alt="${esc(m.text)}">`}</main>`);
}

/* ---------- Sebelum dikirim ---------- */
let outbox = null; // { peer, list: [{ src, name, size, path }] }
async function offerFiles(peer, list) {
  if (!list.length) return;
  if (!list.some((f) => f.src)) return invoke('send_files', { peer, paths: list.map((f) => f.path) });
  outbox = { peer, list };
  drawDrafts();
}
function drawDrafts() {
  const { peer, list } = outbox;
  const pic = (f) => (f.src ? (mediaKind(f.name) === 'video' ? `<video src="${lookAt(f.src)}" ${list.length > 1 ? 'preload="metadata" muted' : 'controls'}></video>` : `<img src="${lookAt(f.src)}" alt="${esc(f.name)}">`)
    : `<span class="file-icon">${icon('file')}</span>`);
  showViewer(`<header><div class="grow"><strong>${tr('Kirim ke {}', esc(chatWith(peer)?.name ?? tr('Tidak dikenal')))}</strong><small>${list.length > 1 ? tr('{} file', list.length) : `${esc(list[0].name)} · ${size(list[0].size)}`}</small></div>${closeBtn()}</header>
    <main class="${list.length > 1 ? 'many' : ''}">${list.map((f, i) => `<figure>${pic(f)}${list.length > 1 ? `<figcaption>${esc(f.name)}</figcaption><button class="drop" type="button" data-act="dropDraft" data-id="${i}" aria-label="${tr('Jangan kirim {}', esc(f.name))}" title="${tr('Jangan kirim')}">×</button>` : ''}</figure>`).join('')}</main>
    <form id="draft-form"><input id="caption" maxlength="4000" autocomplete="off" placeholder="${tr('Tambah keterangan')}" aria-label="${tr('Keterangan')}"><button class="btn">${tr('Kirim')}</button></form>`);
  $('#caption').focus();
}

/* ---------- Ditempel dengan Ctrl+V ---------- */
const PASTE_MAX = 50 * 1024 * 1024;
const stamp = () => new Date().toLocaleString('sv-SE').replaceAll(':', '.'); // 2026-12-23 10.15.30
async function pasteFiles(peer, files) {
  if (files.some((f) => f.size > PASTE_MAX)) return toast(tr('Terlalu besar untuk ditempel. Seret filenya ke chat, atau pakai ikon klip.'));
  const paths = [];
  for (const f of files) {
    // Screenshot dan gambar dari browser selalu bernama image.png.
    const name = f.name === 'image.png' ? `Gambar ${stamp()}.png` : f.name;
    paths.push(await invoke('save_paste', new Uint8Array(await f.arrayBuffer()), { headers: { name: encodeURIComponent(name) } }));
  }
  await offerFiles(peer, await invoke('draft_files', { paths }));
}
document.addEventListener('paste', (e) => {
  const files = [...(e.clipboardData?.files ?? [])];
  // Salinan dari Word atau Excel berisi teks sekaligus gambarnya. Yang dimaksud adalah teksnya.
  if (!files.length || e.clipboardData.getData('text/plain').trim() || viewer.open || $('#dialog').open) return;
  if (e.target.matches?.('input') && e.target.id !== 'text') return;
  e.preventDefault();
  if (state.page !== 'chat' || !state.chat || $('#composer').hidden) return toast(tr('Buka percakapan dulu, lalu tempel gambarnya di sana.'));
  pasteFiles(state.chat, files).catch(toast);
});

const PREVIEW_ACTIONS = {
  view,
  closeView: () => viewer.close(),
  viewPhoto: (hash) => {
    const m = state.messages.find((x) => photoOf(x.text) === hash);
    const img = $(`#messages img[data-photo="${hash}"]`);
    if (!m || !img) return;
    if (!img.src) return fillPhoto(img, true);
    showViewer(`<header><div class="grow"><strong>${esc(m.me ? tr('Anda') : nameIn(state.chat, m.sender || state.chat))}</strong><small>${esc(chatWith(state.chat).name)} · ${day(m.ts)}, ${hour(m.ts)}</small></div>
        <button class="btn quiet" data-act="savePhoto" data-id="${hash}">${tr('Simpan ke folder')}</button>${closeBtn()}</header>
      <main><img src="${lookAt(`m/${hash}`)}" alt="${tr('Foto')}"></main>`);
  },
  savePhoto: (hash) => invoke('save_photo', { hash, name: `Foto ${stamp()}` }),
  dropDraft: (i) => {
    const caption = $('#caption').value;
    outbox.list.splice(Number(i), 1);
    drawDrafts();
    $('#caption').value = caption;
  },
};
const PREVIEW_FORMS = {
  'draft-form': async () => {
    const { peer, list } = outbox;
    const text = $('#caption').value.trim();
    viewer.close();
    // Di grup, file pertama membawa kutipan balasannya. Di chat biasa, keterangannya.
    const re = group(peer) && replies.get(peer);
    await invoke('send_files', { peer, paths: list.map((f) => f.path), re: re || null });
    if (re) setReply(peer, null);
    if (text) await sendText(peer, text);
  },
};
