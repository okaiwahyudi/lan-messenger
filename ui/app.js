const $ = (s) => document.querySelector(s);
// Semua teks dari pengguna/jaringan wajib lewat esc() sebelum masuk HTML.
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const PATHS = {
  chat: '<path d="M4 5h16v11H9l-5 4z"/>',
  phone: '<path d="M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a1 1 0 0 1-1 1A15 15 0 0 1 4 5a1 1 0 0 1 1-1z"/>',
  file: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v5h4"/>',
  people: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0"/><path d="M16 5a3.5 3.5 0 0 1 0 6.5M18 14.5a6.5 6.5 0 0 1 3.5 5.5"/>',
  gear: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  video: '<rect x="3" y="6" width="12" height="12" rx="2"/><path d="m15 11 6-4v10l-6-4"/>',
  clip: '<path d="m20 11-8.5 8.5a5 5 0 0 1-7-7L13 4a3.3 3.3 0 0 1 4.7 4.7l-8.4 8.4a1.7 1.7 0 0 1-2.4-2.4L14.500 7"/>',
  send: '<path d="M4 12 20 4l-5 16-3.500-6.500z"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>',
  screen: '<rect x="3" y="4" width="18" height="12" rx="1"/><path d="M8 20h8M12 16v4"/>',
  back: '<path d="m15 5-7 7 7 7"/>',
  in: '<path d="M18 6 7 17M7 8v9h9"/>',
  out: '<path d="M6 18 17 7M8 7h9v9"/>',
};
const icon = (n) => `<svg viewBox="0 0 24 24" aria-hidden="true">${PATHS[n]}</svg>`;

const MENU = [
  ['chat', 'Chat', 'chat'], ['calls', 'Panggilan', 'phone'], ['files', 'File', 'file'],
  ['people', 'Kontak', 'people'], ['settings', 'Pengaturan', 'gear'],
];
const state = { page: 'chat', chat: null, filter: 'all', call: null, theme: 'system' };

const person = (id) => DATA.people.find((p) => p.id === id);
const now = () => new Date().toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' });
const initials = (n) => n.split(/\s+/).map((w) => w[0]).slice(0, 2).join('').toUpperCase();
const avatar = (p, big = '') =>
  `<span class="avatar tone${p.tone || 0} ${big}">${esc(initials(p.name))}${'online' in p && !big ? `<i class="${p.online ? 'on' : ''}"></i>` : ''}</span>`;
const iconBtn = (act, id, ic, label, off = false) =>
  `<button class="icon-btn" data-act="${act}" data-id="${esc(id)}" aria-label="${label}" title="${label}" ${off ? 'disabled' : ''}>${icon(ic)}</button>`;
const callBtns = (p) => iconBtn('audio', p.id, 'phone', 'Telepon', !p.online) + iconBtn('video', p.id, 'video', 'Video call', !p.online);

let toastTimer;
function toast(text) {
  $('#toast').textContent = text;
  $('#toast').classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('#toast').classList.remove('show'), 2600);
}

function renderMenu() {
  const unread = Object.values(DATA.chats).reduce((n, c) => n + c.unread, 0);
  $('#menu').innerHTML = MENU.map(([id, label, ic]) =>
    `<button data-act="page" data-id="${id}" ${state.page === id ? 'aria-current="page"' : ''}>
      ${icon(ic)}<span>${label}</span>${id === 'chat' && unread ? `<b class="badge">${unread}</b>` : ''}</button>`).join('');
  $('#me').innerHTML = avatar({ name: DATA.me.name });
}

/* ---------- Chat ---------- */
const preview = (m) => (m.me ? 'Anda: ' : '') + (m.file ? m.file.name : m.text);

function chatListHtml(q = '') {
  const items = DATA.people.filter((p) => DATA.chats[p.id] && p.name.toLowerCase().includes(q.toLowerCase()));
  const lastTime = (p) => DATA.chats[p.id].messages.at(-1)?.time || '';
  items.sort((a, b) => lastTime(b).localeCompare(lastTime(a)));
  if (!items.length) return '<p class="none">Tidak ada percakapan dengan nama itu.</p>';
  return items.map((p) => {
    const c = DATA.chats[p.id];
    const last = c.messages.at(-1);
    return `<button class="chat-item" data-act="open" data-id="${p.id}" ${state.chat === p.id ? 'aria-current="true"' : ''}>
      ${avatar(p)}
      <span class="chat-text"><strong>${esc(p.name)}</strong><small>${last ? esc(preview(last)) : 'Belum ada pesan'}</small></span>
      <span class="chat-side"><time>${last ? last.time : ''}</time>${c.unread ? `<b class="badge">${c.unread}</b>` : ''}</span>
    </button>`;
  }).join('');
}

const STATUS = { sent: '✓ Terkirim', read: '✓✓ Dibaca', wait: 'Menunggu online' };
function messageHtml(m) {
  const body = m.file
    ? `<span class="file-card">${icon('file')}<span><strong>${esc(m.file.name)}</strong><small>${esc(m.file.size)}</small></span></span>`
    : `<p>${esc(m.text)}</p>`;
  return `<div class="msg ${m.me ? 'mine' : ''}">${body}<small class="meta">${m.time}${m.me ? ` · ${STATUS[m.status]}` : ''}</small></div>`;
}

function roomHtml() {
  const p = state.chat && person(state.chat);
  if (!p) return `<div class="empty"><h2>Pilih percakapan</h2><p>Atau mulai chat baru dari daftar kontak.</p>
    <button class="btn" data-act="page" data-id="people">Buka kontak</button></div>`;
  return `<header class="room-head">
      <span class="back">${iconBtn('close', '', 'back', 'Kembali')}</span>${avatar(p)}
      <div class="grow"><h2>${esc(p.name)}</h2><small>${p.online ? `Online di ${esc(p.pc)}` : esc(p.seen)}</small></div>
      ${callBtns(p)}
    </header>
    <div class="messages" id="messages">${DATA.chats[p.id].messages.map(messageHtml).join('') || '<p class="none">Belum ada pesan. Kirim pesan pertama.</p>'}</div>
    ${p.online ? '' : `<p class="notice">${esc(p.name)} sedang offline. Pesan terkirim saat Anda berdua online.</p>`}
    <form class="composer" id="composer">
      ${iconBtn('attach', p.id, 'clip', 'Kirim file')}
      <input id="text" autocomplete="off" placeholder="Tulis pesan" aria-label="Tulis pesan">
      <button class="icon-btn primary" aria-label="Kirim" title="Kirim">${icon('send')}</button>
    </form>`;
}

function chatPage() {
  const online = DATA.people.filter((p) => p.online).length;
  return `<div class="chat ${state.chat ? 'has-room' : ''}">
    <aside class="list">
      <h1>Chat</h1>
      <input type="search" id="search" placeholder="Cari nama" aria-label="Cari nama">
      <div class="scroll" id="chat-list">${chatListHtml()}</div>
      <footer class="net"><i></i><span>${online} orang online<small>IP Anda ${DATA.me.ip}</small></span></footer>
    </aside>
    <section class="room">${roomHtml()}</section>
  </div>`;
}

function send(msg) {
  const p = person(state.chat);
  DATA.chats[p.id].messages.push({ me: true, time: now(), status: p.online ? 'sent' : 'wait', ...msg });
}

/* ---------- Halaman lain ---------- */
function callsPage() {
  const rows = DATA.calls.map((c) => {
    const p = person(c.who);
    return `<li class="row">${avatar(p)}
      <div class="grow"><strong class="${c.dir === 'missed' ? 'bad' : ''}">${esc(p.name)}</strong>
        <small class="with-icon">${icon(c.dir === 'out' ? 'out' : 'in')}${c.type === 'video' ? 'Video call' : 'Telepon'} · ${esc(c.note)}</small></div>
      <time>${esc(c.when)}</time>${callBtns(p)}</li>`;
  }).join('');
  return `<div class="single"><header class="head"><h1>Panggilan</h1>
    <button class="btn quiet" data-act="incoming">Coba panggilan masuk</button></header><ul>${rows}</ul></div>`;
}

function filesPage() {
  const files = DATA.files.filter((f) => state.filter === 'all' || f.dir === state.filter);
  const rows = files.map((f) => `<li class="row"><span class="file-icon">${icon('file')}</span>
    <div class="grow"><strong>${esc(f.name)}</strong>
      <small>${esc(f.size)} · ${f.dir === 'in' ? 'dari' : 'ke'} ${esc(person(f.who).name)}</small>
      ${f.progress ? `<progress max="100" value="${f.progress}" aria-label="Kemajuan"></progress>` : ''}</div>
    <time>${f.progress ? `${f.progress}%` : esc(f.when)}</time>
    ${f.progress ? `<button class="btn quiet" data-act="cancel" data-id="${DATA.files.indexOf(f)}">Batalkan</button>`
      : '<button class="btn quiet" data-act="soon">Buka</button>'}</li>`).join('');
  const tab = (id, t) => `<button data-act="filter" data-id="${id}" aria-pressed="${state.filter === id}">${t}</button>`;
  return `<div class="single"><header class="head"><h1>File</h1>
    <div class="seg">${tab('all', 'Semua')}${tab('in', 'Diterima')}${tab('out', 'Dikirim')}</div></header>
    <ul>${rows || '<p class="none">Belum ada file di sini.</p>'}</ul></div>`;
}

function peoplePage() {
  const group = (title, list) => list.length ? `<h2 class="group">${title} (${list.length})</h2><ul>${list.map((p) =>
    `<li class="row">${avatar(p)}<div class="grow"><strong>${esc(p.name)}</strong><small>${esc(p.pc)} · ${esc(p.ip)}</small></div>
      ${iconBtn('open', p.id, 'chat', 'Chat')}${callBtns(p)}</li>`).join('')}</ul>` : '';
  return `<div class="single"><header class="head"><h1>Kontak</h1></header>
    <p class="lead">Orang di jaringan yang sama muncul otomatis.</p>
    ${group('Online', DATA.people.filter((p) => p.online))}${group('Offline', DATA.people.filter((p) => !p.online))}
    <form class="ip" id="ip-form"><label for="ip">Tidak muncul? Hubungkan lewat alamat IP</label>
      <div><input id="ip" placeholder="192.168.1.50" inputmode="decimal" autocomplete="off"><button class="btn">Hubungkan</button></div></form></div>`;
}

function settingsPage() {
  const opt = (v, t) => `<option value="${v}" ${state.theme === v ? 'selected' : ''}>${t}</option>`;
  return `<div class="single"><header class="head"><h1>Pengaturan</h1></header>
    <h2 class="group">Profil</h2>
    <form class="set" id="name-form"><label for="name">Nama yang dilihat orang lain</label>
      <div><input id="name" maxlength="40" required value="${esc(DATA.me.name)}"><button class="btn">Simpan</button></div></form>
    <div class="set"><span>Komputer ini</span><span class="value">${DATA.me.pc} · ${DATA.me.ip}</span></div>
    <h2 class="group">Suara dan video</h2>
    <div class="set"><label for="mic">Mikrofon</label><select id="mic"><option>Bawaan Windows</option></select></div>
    <div class="set"><label for="cam">Kamera</label><select id="cam"><option>Bawaan Windows</option></select></div>
    <h2 class="group">Aplikasi</h2>
    <div class="set"><label for="theme">Tema</label><select id="theme">${opt('system', 'Ikuti Windows')}${opt('light', 'Terang')}${opt('dark', 'Gelap')}</select></div>
    <div class="set"><span>Folder file diterima</span><button class="btn quiet" data-act="soon">Pilih folder</button></div>
    <div class="set"><label for="notif">Notifikasi pesan baru</label><input type="checkbox" class="switch" id="notif" checked></div>
    <div class="set"><label for="boot">Buka saat Windows menyala</label><input type="checkbox" class="switch" id="boot"></div></div>`;
}

const PAGES = { chat: chatPage, calls: callsPage, files: filesPage, people: peoplePage, settings: settingsPage };
function render() {
  renderMenu();
  $('#page').innerHTML = PAGES[state.page]();
  const m = $('#messages');
  if (m) m.scrollTop = m.scrollHeight;
}

/* ---------- Layar panggilan (simulasi) ---------- */
let callTimer;
function startCall(id, type, phase) {
  clearTimeout(callTimer);
  state.call = { id, type, phase, seconds: 0, mic: true, cam: type === 'video', share: false };
  renderCall();
  if (phase === 'ringing') callTimer = setTimeout(connectCall, 2500);
}
function connectCall() {
  clearTimeout(callTimer);
  state.call.phase = 'active';
  renderCall();
  callTimer = setInterval(() => {
    state.call.seconds++;
    $('#call-status').textContent = clock(state.call.seconds);
  }, 1000);
}
function endCall() {
  clearTimeout(callTimer);
  const c = state.call;
  const missed = c.phase !== 'active';
  DATA.calls.unshift({ who: c.id, type: c.type, dir: c.phase === 'incoming' ? 'missed' : c.incoming ? 'in' : 'out',
    when: `Hari ini, ${now()}`, note: missed ? (c.phase === 'incoming' ? 'Ditolak' : 'Dibatalkan') : clock(c.seconds) });
  state.call = null;
  $('#call').hidden = true;
  if (state.page === 'calls') render();
}
const clock = (s) => `${String(Math.floor(s / 60)).padStart(2, '0')}.${String(s % 60).padStart(2, '0')}`;

function renderCall() {
  const c = state.call;
  const p = person(c.id);
  const kind = c.type === 'video' ? 'Video call' : 'Telepon';
  const status = { ringing: 'Memanggil', incoming: `${kind} masuk`, active: clock(c.seconds) }[c.phase];
  const ctl = (act, ic, label, on) =>
    `<button data-act="${act}" class="ctl" aria-pressed="${on}"><span>${icon(ic)}</span>${label}</button>`;
  const controls = c.phase === 'incoming'
    ? `<button class="ctl end" data-act="hangup"><span>${icon('phone')}</span>Tolak</button>
       <button class="ctl accept" data-act="accept"><span>${icon(c.type === 'video' ? 'video' : 'phone')}</span>Terima</button>`
    : `${ctl('mic', 'mic', c.mic ? 'Mikrofon aktif' : 'Mikrofon mati', c.mic)}
       ${ctl('cam', 'video', c.cam ? 'Kamera aktif' : 'Kamera mati', c.cam)}
       ${ctl('share', 'screen', c.share ? 'Layar dibagikan' : 'Bagikan layar', c.share)}
       <button class="ctl end" data-act="hangup"><span>${icon('phone')}</span>Akhiri</button>`;
  $('#call').innerHTML = `<div class="call-body">${avatar(p, 'big')}<h2>${esc(p.name)}</h2><p id="call-status">${status}</p></div>
    ${c.cam && c.phase !== 'incoming' ? `<div class="self">${avatar({ name: DATA.me.name })}<small>Kamera Anda</small></div>` : ''}
    <div class="controls">${controls}</div>`;
  $('#call').hidden = false;
}

/* ---------- Interaksi ---------- */
const ACTIONS = {
  page: (id) => { state.page = id; render(); },
  open: (id) => {
    DATA.chats[id] ??= { unread: 0, messages: [] };
    DATA.chats[id].unread = 0;
    Object.assign(state, { page: 'chat', chat: id });
    render();
    $('#text').focus();
  },
  close: () => { state.chat = null; render(); },
  attach: () => $('#picker').click(),
  audio: (id) => startCall(id, 'audio', 'ringing'),
  video: (id) => startCall(id, 'video', 'ringing'),
  incoming: () => { startCall('sari', 'video', 'incoming'); state.call.incoming = true; },
  accept: connectCall,
  hangup: endCall,
  mic: () => { state.call.mic = !state.call.mic; renderCall(); },
  cam: () => { state.call.cam = !state.call.cam; renderCall(); },
  share: () => { state.call.share = !state.call.share; renderCall(); },
  filter: (id) => { state.filter = id; render(); },
  cancel: (i) => { DATA.files.splice(i, 1); render(); toast('Pengiriman file dibatalkan'); },
  soon: () => toast('Fungsi ini aktif setelah aplikasi dipasang di Windows'),
};
document.addEventListener('click', (e) => {
  const b = e.target.closest('[data-act]');
  if (b) ACTIONS[b.dataset.act](b.dataset.id);
});
document.addEventListener('input', (e) => {
  if (e.target.id === 'search') $('#chat-list').innerHTML = chatListHtml(e.target.value);
});
document.addEventListener('submit', (e) => {
  e.preventDefault();
  if (e.target.id === 'composer') {
    const text = $('#text').value.trim();
    if (!text) return;
    send({ text });
    render();
    $('#text').focus();
  } else if (e.target.id === 'name-form') {
    const name = $('#name').value.trim();
    if (!name) return;
    DATA.me.name = name;
    renderMenu();
    toast('Nama disimpan');
  } else if (e.target.id === 'ip-form') {
    const ip = $('#ip').value.trim();
    const ok = /^(\d{1,3}\.){3}\d{1,3}$/.test(ip) && ip.split('.').every((n) => n <= 255);
    toast(ok ? 'Koneksi IP aktif setelah mesin jaringan dibuat' : 'Alamat IP belum benar. Contoh: 192.168.1.50');
  }
});
document.addEventListener('change', (e) => {
  if (e.target.id === 'theme') {
    state.theme = e.target.value;
    document.documentElement.dataset.theme = state.theme;
  } else if (e.target.id === 'picker') {
    for (const f of e.target.files) {
      const mb = f.size / 1048576;
      const size = mb >= 1 ? `${mb.toFixed(1).replace('.', ',')} MB` : `${Math.max(1, Math.round(f.size / 1024))} KB`;
      send({ file: { name: f.name, size } });
      DATA.files.unshift({ name: f.name, size, who: state.chat, dir: 'out', when: `Hari ini, ${now()}` });
    }
    e.target.value = '';
    render();
  }
});

render();
