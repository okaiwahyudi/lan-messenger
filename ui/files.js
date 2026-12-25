// Tampilan berbagi file. Memakai esc, icon, avatar, person, state, invoke, toast, day, hour dari app.js.

const progress = {}; // "peer/uid/me" -> byte yang sudah lewat
const fileKey = (peer, uid, me) => `${peer}/${uid}/${me}`;

function size(n) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1000 && i < 4) { n /= 1024; i++; }
  return `${n.toLocaleString(LOCALE(), { maximumFractionDigits: i > 1 && n < 100 ? 1 : 0 })} ${units[i]}`;
}
const percent = (done, total) => (total ? Math.floor((done / total) * 100) : 100);

function fileText(f, online) {
  if (isOwn(f.peer)) return ownFileText(f);
  const wait = online ? tr('Melanjutkan') : tr('Terputus, dilanjutkan saat keduanya online');
  return {
    offer: f.me ? (online ? tr('Menunggu diterima') : tr('Menunggu online')) : mediaKind(f.name) && f.size > AUTO_MAX ? tr('Lebih dari 25 MB, perlu disetujui') : tr('Ingin mengirim file ini'),
    active: f.me ? tr('Mengirim') : tr('Menerima'),
    paused: wait, shared: tr('Dikirim ke grup'), done: f.me ? tr('Terkirim') : tr('Tersimpan'), declined: tr('Ditolak'), cancelled: tr('Dibatalkan'), failed: tr('Gagal. Minta dikirim ulang'),
  }[f.state];
}

// f: { peer, uid, me, name, size, state }
function fileHtml(f) {
  const online = f.from ? isOnline(f.from) : group(f.peer) ? true : person(f.peer)?.online;
  const done = progress[fileKey(f.peer, f.uid, f.me)] ?? 0;
  const live = f.state === 'active' || (f.state === 'paused' && done);
  const btn = (act, label, quiet = true) =>
    `<button class="btn ${quiet ? 'quiet' : ''}" data-act="${act}" data-id="${esc(fileKey(f.peer, f.uid, f.me))}">${label}</button>`;
  let buttons = '';
  if (f.state === 'offer' && !f.me) buttons = btn('fileAccept', tr('Terima'), false) + btn('fileCancel', tr('Tolak'));
  else if (['offer', 'active', 'paused'].includes(f.state)) buttons = btn('fileCancel', tr('Batalkan'));
  else if (f.state === 'done' && !f.me) buttons = btn('fileOpen', tr('Buka'), false) + (isOwn(f.peer) && state.page === 'chat' ? '' : btn('fileFolder', tr('Lihat di folder')));
  return `<span class="file-icon">${icon('file')}</span>
    <div class="file-body"><strong>${esc(f.name)}</strong>
      <small>${[size(f.size), fileText(f, online)].filter(Boolean).join(' · ')}${live ? ` <span data-percent="${f.uid}/${f.me}">${percent(done, f.size)}%</span>` : ''}</small>
      ${live ? `<progress max="${f.size || 1}" value="${done}" data-bar="${f.uid}/${f.me}" aria-label="${tr('Kemajuan')}"></progress>` : ''}
      ${buttons ? `<div class="file-buttons">${buttons}</div>` : ''}</div>`;
}

// Kemajuan hanya mengubah angka dan garis, tanpa menggambar ulang halaman.
function onProgress({ peer, uid, me, done }) {
  progress[fileKey(peer, uid, me)] = done;
  document.querySelectorAll(`[data-bar="${CSS.escape(`${uid}/${me}`)}"]`).forEach((bar) => {
    bar.value = done;
    const label = bar.parentElement.querySelector('[data-percent]');
    if (label) label.textContent = `${percent(done, bar.max)}%`;
  });
}

let fileFilter = 'all';
const filesPage = () => {
  const tab = (id, t) => `<button data-act="fileFilter" data-id="${id}" aria-pressed="${fileFilter === id}">${t}</button>`;
  return `<div class="single"><header class="head"><h1>${tr('File')}</h1>
    <div class="seg">${tab('all', tr('Semua'))}${tab('in', tr('Diterima'))}${tab('out', tr('Dikirim'))}</div></header><ul id="files"></ul></div>`;
};
async function loadFiles() {
  const list = (await invoke('files')).filter((f) => fileFilter === 'all' || f.me === (fileFilter === 'out'));
  if (state.page !== 'files') return;
  $('#files').innerHTML = list.map((f) => `<li class="row file-row">${fileHtml(f)}
    <time>${f.me ? 'ke' : 'dari'} ${esc(chatWith(f.peer)?.name ?? tr('Tidak dikenal'))}<br>${day(f.ts)}, ${hour(f.ts)}</time></li>`).join('')
    || `<p class="none">${tr('Belum ada file di sini. Kirim file dari percakapan lewat ikon klip, atau seret ke jendela chat.')}</p>`;
}

const fromKey = (id) => { const [peer, uid, me] = id.split('/'); return { peer, uid, me: me === 'true' }; };
const FILE_ACTIONS = {
  attach: async (peer) => offerFiles(peer, await invoke('pick_files')),
  fileAccept: (id) => invoke('accept_file', fromKey(id)),
  fileCancel: (id) => invoke('cancel_file', fromKey(id)),
  fileOpen: (id) => invoke('open_file', { ...fromKey(id), folder: false }),
  fileFolder: (id) => invoke('open_file', { ...fromKey(id), folder: true }),
  fileFilter: (id) => { fileFilter = id; render(); },
  pickFolder: async () => {
    await invoke('pick_folder');
    Object.assign(state, await invoke('snapshot'));
    if (state.page === 'settings') render();
  },
};

// File yang diseret ke percakapan yang terbuka langsung ditawarkan.
function onDrop(paths) {
  if (!paths?.length) return;
  if (state.page !== 'chat' || !state.chat) return toast(tr('Buka percakapan dulu, lalu seret filenya ke sana.'));
  const peer = state.chat;
  invoke('draft_files', { paths }).then((list) => offerFiles(peer, list)).catch(toast);
}
