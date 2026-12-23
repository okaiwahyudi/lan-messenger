// Gambar dan video yang langsung tampil di chat. Memakai $, esc, icon, state, invoke, toast, person dari app.js.

// Daftarnya sama dengan `kind` di preview.rs.
const mediaKind = (name) => (/\.(jpe?g|jfif|png|gif|webp|bmp)$/i.test(name) ? 'image' : /\.(mp4|m4v|mov|webm)$/i.test(name) ? 'video' : '');
const AUTO_MAX = 25 * 1024 * 1024; // sama dengan preview.rs
const lookAt = (path) => `http://lihat.localhost/${path}`;
// Isi pesan terakhir untuk daftar chat.
const lastText = (m) => (m.file ? { image: 'Foto', video: 'Video' }[mediaKind(m.text)] ?? m.text : preview(m.text));

// Yang tidak bisa ditampilkan (dipindahkan, atau formatnya tidak dikenal) kembali menjadi kartu file.
const broken = new Set();
const showable = (f) => mediaKind(f.name) && (f.me || f.state === 'done') && !broken.has(fileKey(f.peer, f.uid, f.me));

// f: { peer, uid, me, name, size, state }
function mediaMessageHtml(f, ts) {
  const key = esc(fileKey(f.peer, f.uid, f.me));
  const src = lookAt(`f/${key}`);
  const video = mediaKind(f.name) === 'video';
  const live = ['offer', 'active', 'paused'].includes(f.state);
  const done = progress[fileKey(f.peer, f.uid, f.me)] ?? 0;
  const moving = f.state === 'active' ? ` <span data-percent="${f.uid}/${f.me}">${percent(done, f.size)}%</span>` : '';
  return `<div class="msg media ${f.me ? 'mine' : ''}"><button class="shot" data-act="view" data-id="${key}" aria-label="${video ? 'Putar video' : 'Lihat gambar'} ${esc(f.name)}">
      ${video ? `<video src="${src}#t=0.1" preload="metadata" muted playsinline></video><span class="play">${icon('play')}</span><span class="long" hidden></span>` : `<img src="${src}" alt="${esc(f.name)}" decoding="async">`}</button>
    <small class="meta">${hour(ts)}${f.me ? ` · ${f.state === 'done' ? '✓ Terkirim' : fileText(f, person(f.peer)?.online)}${moving}` : ''}${f.me && live ? ` · <button class="link" data-act="fileCancel" data-id="${key}">Batalkan</button>` : ''}</small></div>`;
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
const closeBtn = () => `<button class="icon-btn" type="button" data-act="closeView" aria-label="Tutup" title="Tutup">${icon('cross')}</button>`;

function view(key) {
  const { peer, uid, me } = fromKey(key);
  const m = state.messages.find((x) => x.uid === uid && x.me === me);
  if (!m) return;
  const src = lookAt(`f/${esc(key)}`);
  const btn = (act, label) => `<button class="btn quiet" data-act="${act}" data-id="${esc(key)}">${label}</button>`;
  showViewer(`<header><div class="grow"><strong>${me ? 'Anda' : esc(person(peer)?.name ?? 'Tidak dikenal')}</strong><small>${esc(m.text)} · ${day(m.ts)}, ${hour(m.ts)}</small></div>
      ${me ? '' : btn('fileOpen', 'Buka di aplikasi lain') + btn('fileFolder', 'Lihat di folder')}${closeBtn()}</header>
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
  showViewer(`<header><div class="grow"><strong>Kirim ke ${esc(person(peer)?.name ?? 'Tidak dikenal')}</strong><small>${list.length > 1 ? `${list.length} file` : `${esc(list[0].name)} · ${size(list[0].size)}`}</small></div>${closeBtn()}</header>
    <main class="${list.length > 1 ? 'many' : ''}">${list.map((f, i) => `<figure>${pic(f)}${list.length > 1 ? `<figcaption>${esc(f.name)}</figcaption><button class="drop" type="button" data-act="dropDraft" data-id="${i}" aria-label="Jangan kirim ${esc(f.name)}" title="Jangan kirim">×</button>` : ''}</figure>`).join('')}</main>
    <form id="draft-form"><input id="caption" maxlength="4000" autocomplete="off" placeholder="Tambah keterangan" aria-label="Keterangan"><button class="btn">Kirim</button></form>`);
  $('#caption').focus();
}

const PREVIEW_ACTIONS = {
  view,
  closeView: () => viewer.close(),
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
    await invoke('send_files', { peer, paths: list.map((f) => f.path) });
    if (text) await invoke('send', { peer, text });
  },
};
