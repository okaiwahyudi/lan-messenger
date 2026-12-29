const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (s) => document.querySelector(s);
// Semua teks dari pengguna/jaringan wajib lewat esc() sebelum masuk HTML.
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const PATHS = {
  chat: '<path d="M4 5h16v11H9l-5 4z"/>',
  phone: '<path d="M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a1 1 0 0 1-1 1A15 15 0 0 1 4 5a1 1 0 0 1 1-1z"/>',
  file: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v5h4"/>',
  people: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0"/><path d="M16 5a3.5 3.5 0 0 1 0 6.5M18 14.5a6.5 6.5 0 0 1 3.5 5.5"/>',
  gear: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  clip: '<path d="m20 11-8.5 8.5a5 5 0 0 1-7-7L13 4a3.3 3.3 0 0 1 4.7 4.7l-8.4 8.4a1.7 1.7 0 0 1-2.4-2.4L14.500 7"/>',
  send: '<path d="M4 12 20 4l-5 16-3.500-6.500z"/>',
  update: '<path d="M12 4v11m-5-5 5 5 5-5M5 20h14"/>',
  video: '<rect x="3" y="6" width="12" height="12" rx="2"/><path d="m15 11 6-4v10l-6-4"/>',
  screen: '<rect x="3" y="4" width="18" height="12" rx="1"/><path d="M8 20h8M12 16v4"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>',
  in: '<path d="M18 6 7 17M7 8v9h9"/>',
  out: '<path d="M6 18 17 7M8 7h9v9"/>',
  pip: '<rect x="3" y="5" width="18" height="14" rx="1"/><path d="M12 12h6v4h-6z"/>',
  newGroup: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M19 7v6M16 10h6"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.500v.5"/>',
  smile: '<circle cx="12" cy="12" r="9"/><path d="M8.500 14a4.200 4.200 0 0 0 7 0M9 9.500v.5M15 9.500v.5"/>',
  gif: '<rect x="2.500" y="5" width="19" height="14" rx="3"/><path d="M9.500 10.300A2.200 2.200 0 1 0 9.500 13.700V12H8.300M12.500 9.500v5M15.500 14.500v-5H18.500M15.500 12H18"/>',
  note: '<path d="M9 18V5l10-2v13"/><circle cx="6.500" cy="18" r="2.500"/><circle cx="16.500" cy="16" r="2.500"/>',
  play: '<path d="M7 4v16l13-8z"/>',
  cross: '<path d="M6 6l12 12M18 6 6 18"/>',
  small: '<path d="M4 14h6v6M20 10h-6V4M14 10l6-6M10 14l-6 6"/>',
  big: '<path d="M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7"/>',
  reply: '<path d="M10 5 4 11l6 6M4 11h9a7 7 0 0 1 7 7v1"/>',
  ping: '<path d="M7 16V11a5 5 0 0 1 10 0v5l1.500 2h-13zM10.500 20.500h3M3.500 9A8 8 0 0 1 6 4.500M20.500 9A8 8 0 0 0 18 4.500"/>',
  mute: '<path d="M7 16V11a5 5 0 0 1 8-4M17 11v5l1.500 2h-13M10.500 20.500h3M4 4l16 16"/>',
  more: '<path d="M12 5.500v.1M12 12v.1M12 18.500v.1"/>',
  trash: '<path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10.500 11v5M13.500 11v5"/>',
  forward: '<path d="m14 5 6 6-6 6M20 11h-9a7 7 0 0 0-7 7v1"/>',
  pencil: '<path d="M4 20l1-4.500L16 4.500l3.500 3.500L8.500 19z"/>',
  link: '<path d="M10 14a4.2 4.2 0 0 0 6 0l3-3a4.2 4.2 0 0 0-6-6l-1.2 1.2M14 10a4.2 4.2 0 0 0-6 0l-3 3a4.2 4.2 0 0 0 6 6l1.2-1.2"/>',
  browse: '<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V4H4v12h4"/>',
  horn: '<path d="M4 10v4h3l8 5V5l-8 5zM18.500 9.500a4 4 0 0 1 0 5"/>',
  pause: '<path d="M8 5v14M16 5v14"/>',
  crop: '<path d="M7 3v14h14M3 7h14v14"/>',
  arrow: '<path d="M5 19 19 5M9 5h10v10"/>',
  box: '<rect x="4" y="6" width="16" height="12"/>',
  hide: '<path d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z"/>',
  undo: '<path d="M8 5 4 9l4 4M4 9h10a5 5 0 0 1 0 10H9"/>',
  micOff: '<path d="M15 10V6a3 3 0 0 0-5.800-1M9 9v2a3 3 0 0 0 4.500 2.600M5 11a7 7 0 0 0 11 5.700M19 11a7 7 0 0 1-.6 2.800M12 18v3M4 4l16 16"/>',
  alert: '<circle cx="12" cy="12" r="9"/><path d="M12 7v6M12 16.500v.1"/>',
  back: '<path d="m15 5-7 7 7 7"/>',
  folder: '<path d="M3 6h6l2 2.500h10V19H3z"/>',
  hp: '<rect x="7" y="3" width="10" height="18" rx="2.2"/><path d="M11 18h2"/>',
};
const icon = (n) => `<svg viewBox="0 0 24 24" aria-hidden="true">${PATHS[n]}</svg>`;

const MENU = [
  ['chat', 'Chat', 'chat'], ['people', 'Kontak', 'people'], ['calls', 'Panggilan', 'phone'],
  ['files', 'File', 'file'], ['settings', 'Pengaturan', 'gear'], ['hp', 'HP', 'hp'],
];
const state = { page: 'chat', chat: null, me: null, own: null, people: [], groups: [], messages: [], upto: null };

const person = (id) => state.people.find((p) => p.id === id);
const chatWith = (id) => (isOwn(id) ? state.own : person(id) ?? group(id));
const code = (id) => id.slice(0, 16).toUpperCase().match(/.{4}/g).join('-');
const initials = (n) => n.split(/[\s._-]+/).filter(Boolean).map((w) => [...w][0]).slice(0, 2).join('').toUpperCase();
const avatar = (p) =>
  `<span class="avatar ${p.members ? 'square ' : ''}tone${parseInt(p.id.slice(0, 4), 16) % 6}">${esc(initials(p.name.replace(/ \((?:Anda|You)\)$/, '')))}${p.photo ? `<img alt="" data-media="${esc(p.photo)}" data-from="${esc(p.owner ?? p.id)}">` : ''}${'online' in p ? `<i class="${p.online ? 'on' : ''}"></i>` : ''}</span>`;
const iconBtn = (act, id, ic, label, off = false) =>
  `<button class="icon-btn" type="button" data-act="${act}" data-id="${esc(id)}" aria-label="${label}" title="${label}" ${off ? 'disabled' : ''}>${icon(ic)}</button>`;
const callBtn = (p) => iconBtn('call', p.id, 'phone', tr('Telepon'), !p.online) + iconBtn('videoCall', p.id, 'video', 'Video call', !p.online);

const hour = (ts) => new Date(ts).toLocaleTimeString(LOCALE(), { hour: '2-digit', minute: '2-digit' });
const sameDay = (a, b) => new Date(a).toDateString() === new Date(b).toDateString();
function day(ts) {
  if (sameDay(ts, Date.now())) return tr('Hari ini');
  if (sameDay(ts, Date.now() - 864e5)) return tr('Kemarin');
  return new Date(ts).toLocaleDateString(LOCALE(), { day: 'numeric', month: 'short', year: 'numeric' });
}
const when = (ts) => (sameDay(ts, Date.now()) ? hour(ts) : day(ts));

// Hanya menggambar ulang yang isinya berubah, supaya GIF tidak mulai dari awal terus.
const shown = new WeakMap();
function put(el, html) {
  if (shown.get(el) === html) return false;
  shown.set(el, html);
  el.innerHTML = html;
  return true;
}

// Daftar pesan: yang isinya sama dibiarkan, supaya gambar dan GIF di sekitarnya tidak dimuat ulang.
function putList(el, parts) {
  const old = shown.get(el) ?? [];
  let a = 0;
  while (a < old.length && a < parts.length && old[a] === parts[a]) a++;
  let z = 0;
  while (z < old.length - a && z < parts.length - a && old[old.length - 1 - z] === parts[parts.length - 1 - z]) z++;
  for (let i = old.length - z - 1; i >= a; i--) el.children[i].remove();
  const next = el.children[a] ?? null;
  for (const html of parts.slice(a, parts.length - z)) {
    const t = document.createElement('template');
    t.innerHTML = html.trim();
    el.insertBefore(t.content.firstElementChild, next);
  }
  shown.set(el, parts);
}

let toastTimer;
function toast(text) {
  $('#toast').textContent = trPc(text?.message ?? text);
  $('#toast').classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('#toast').classList.remove('show'), 4000);
}

// Versi baru yang ditemukan, dan teks kemajuan selama diunduh.
let newVersion = null;
let updating = '';
function showUpdating(text) {
  updating = text;
  document.querySelectorAll('[data-update]').forEach((el) => { el.textContent = text || 'Update'; });
}
const updateHtml = () => (newVersion
  ? `<button class="btn" data-act="update"><span data-update>${updating || 'Update'}</span> ${tr('ke {}', esc(newVersion))}</button>`
  : `<button class="btn quiet" data-act="checkUpdate">${tr('Periksa update')}</button>`);
async function findUpdate() {
  newVersion = await invoke('check_update');
  update();
}

// Yang hanya ada di layar dan hilang jika aplikasi ditutup untuk update otomatis.
const nothingToLose = () => !call && !rec && !updating && !edits.size && !$('#dialog').open
  && !Object.entries(drafts).some(([id, text]) => id !== shownChat && text.trim()) && !($('#text')?.value ?? '').trim();

function renderMenu() {
  const unread = [...state.people, ...state.groups].reduce((n, p) => n + (p.muted ? 0 : p.unread), state.own.unread);
  $('#menu').innerHTML = MENU.map(([id, label, ic]) =>
    `<button data-act="page" data-id="${id}" ${state.page === id ? 'aria-current="page"' : ''}>
      ${icon(ic)}<span>${tr(label)}</span>${id === 'chat' && unread ? `<b class="badge">${unread}</b>` : ''}</button>`).join('')
    + (newVersion ? `<button class="update" data-act="update" title="${tr('Pasang versi {}', esc(newVersion))}">${icon('update')}<span data-update>${updating || 'Update'}</span></button>` : '');
  put($('#me'), avatar({ id: state.me.id, name: state.me.name, photo: state.me.photo }));
}

/* ---------- Chat ---------- */
function chatListHtml() {
  const typed = ($('#search')?.value || '').trim();
  const q = typed.toLowerCase();
  const chats = [...state.people.filter((p) => p.last || p.id === state.chat), ...state.groups];
  // Chat ke diri sendiri selalu paling atas.
  const items = [state.own, ...chats.sort((a, b) => b.order - a.order)].filter((p) => p.name.toLowerCase().includes(q));
  const inside = q ? foundHtml(typed) : '';
  if (!items.length && !inside) return `<p class="none">${tr('Tidak ada nama atau pesan yang cocok.')}</p>`;
  return items.map((p) => `<button class="chat-item" data-act="open" data-id="${p.id}" ${state.chat === p.id ? 'aria-current="true"' : ''}>
      ${avatar(p)}
      <span class="chat-text"><strong>${esc(p.name)}${p.muted ? icon('mute') : ''}</strong>${typingHtml(p) || roomHtml(p) || songHtml(p.song) || `<small>${isOwn(p.id) ? esc(ownLast(p.last)) : p.members ? esc(groupLast(p)) : p.last ? (p.last.me ? `${tr('Anda:')} ` : '') + esc(lastText(p.last)) : tr('Belum ada pesan')}</small>`}</span>
      <span class="chat-side"><time>${p.last ? when(p.last.ts) : ''}</time>${p.unread ? `<b class="badge ${p.muted ? 'calm' : ''}">${p.unread}</b>` : ''}</span>
    </button>`).join('') + (chats.length || q ? '' : `<p class="none">${tr('Belum ada percakapan lain. Pilih orang di menu Kontak.')}</p>`) + inside;
}

// Satu elemen untuk tiap isi daftar.
function messageParts(p) {
  const typed = typing(p).length ? [`<div class="msg" role="status" aria-label="${tr('Sedang mengetik')}">${DOTS}</div>`] : [];
  if (!state.messages.length && isOwn(p.id)) return [`<p class="none">${tr('Belum ada apa-apa di sini. Tulis catatan, atau seret file ke sini.')}</p>`];
  if (!state.messages.length && !typed.length) return [`<p class="none">${tr('Belum ada pesan. Kirim pesan pertama.')}</p>`];
  const status = { sent: tr('✓ Terkirim'), read: tr('✓✓ Dibaca'), wait: p.online ? tr('Mengirim') : tr('Menunggu online') };
  let prev = 0;
  return state.messages.flatMap((m, i) => {
    const label = sameDay(m.ts, prev) ? [] : [`<p class="day">${day(m.ts)}</p>`];
    prev = m.ts;
    if (isOwn(p.id)) return [...label, ownMessageHtml(p, m)];
    if (p.members) return [...label, groupMessageHtml(p, m, label.length ? null : state.messages[i - 1])];
    if (m.file) {
      const f = { peer: p.id, uid: m.uid, me: m.me, name: m.text, ...m.file };
      return [...label, fileMessageHtml(f, m)];
    }
    return [...label, `<div class="msg ${m.me ? 'mine' : ''} ${photoOf(m.text) ? 'media' : ''}" data-uid="${esc(m.uid)}">${toolsHtml(m)}${urgentHtml(m)}${quoteHtml(m)}${m.gone ? goneHtml() : textHtml(m, p.id)}
      <small class="meta">${hour(m.ts)}${m.edited ? ` · ${tr('diedit')}` : ''}${m.me && !m.gone ? ` · ${status[m.status]}` : ''}${keepHtml(m)}</small>${reactsHtml(m)}</div>`];
  }).concat(typed);
}

// Dipanggil setiap ada perubahan. Kolom ketik tidak disentuh supaya tulisan tidak hilang.
function updateChat(toBottom) {
  // Saat aplikasi baru dibuka, kabar dari PC lain bisa datang sebelum layar pertama digambar.
  if (!$('#chat-list')) return;
  put($('#chat-list'), chatListHtml());
  const online = state.people.filter((p) => p.online).length;
  $('#net').innerHTML = `<i class="${online ? 'on' : ''}"></i><span>${tr('{} orang online', online)}<small>${state.me.ip === '-' ? tr('Tidak ada jaringan') : tr('IP Anda {}', esc(state.me.ip))}</small>${songHtml(state.me.song)}</span>`;
  const p = state.chat && chatWith(state.chat);
  // Percakapan baru dipilih, tetapi layarnya belum digambar. render() segera menyusul.
  if (!p || shownChat !== state.chat) return;
  put($('#room-head'), `<span class="back">${iconBtn('close', '', 'back', tr('Kembali'))}</span>${isOwn(p.id) ? ownHeadHtml(p) : p.members ? groupHeadHtml(p) : `${avatar(p)}
    <div class="grow"><h2>${esc(p.name)}</h2>${typingHtml(p) || songTalkHtml(p) || `<small>${p.online ? tr('Online di {}', esc(p.pc)) : tr('Terakhir online {}', when(p.last_seen))}</small>`}</div>${callBtn(p)}${p.last ? iconBtn('askDeleteChat', p.id, 'trash', tr('Hapus chat')) : ''}`}`);
  $('#notice').hidden = isOwn(p.id) || (p.members ? p.state === 'in' : p.online);
  $('#notice').textContent = p.members ? tr('Anda bukan anggota grup ini lagi.') : tr('{} sedang offline. Pesan terkirim saat Anda berdua online.', p.name);
  $('#composer').hidden = !!p.members && p.state !== 'in';
  drawReply();
  const m = $('#messages');
  const atEnd = m.scrollHeight - m.scrollTop - m.clientHeight < 80;
  putList(m, messageParts(p));
  if (toBottom || atEnd) m.scrollTop = m.scrollHeight;
}

function chatPage() {
  const room = state.chat
    ? `<header class="room-head" id="room-head"></header>
      <div class="messages" id="messages"></div>
      <p class="notice" id="notice" hidden></p>
      <div class="picker" id="picker" hidden></div>
      <div class="reply-bar" id="reply-bar" hidden></div>
      <div class="ahead" id="ahead" hidden></div>
      <form class="composer" id="composer">
        ${iconBtn('attach', state.chat, 'clip', tr('Kirim file'))}
        ${iconBtn('emoji', '', 'smile', 'Emoji')}${isOwn(state.chat) ? '' : `${iconBtn('gif', '', 'gif', 'GIF')}${iconBtn('shot', '', 'crop', 'Screenshot')}${iconBtn('urgent', '', 'alert', tr('Tandai penting'))}${iconBtn('ping', '', 'ping', 'PING!!!')}`}
        <textarea id="text" rows="1" maxlength="4000" placeholder="${tr('Tulis pesan')}" aria-label="${tr('Tulis pesan')}" title="${tr('Enter untuk mengirim, Shift+Enter untuk baris baru')}"></textarea>
        <button class="icon-btn primary" id="send" aria-label="${tr('Kirim')}" title="${tr('Kirim')}">${icon('send')}</button>
        <button class="icon-btn" id="record" type="button" data-act="record" aria-label="${tr('Rekam pesan suara')}" title="${tr('Rekam pesan suara')}">${icon('mic')}</button>
      </form>
      <div class="rec-bar" role="status"><i></i><span class="grow">${tr('Merekam')} <b id="rec-time">0.00</b></span>
        <button class="btn quiet" data-act="voiceCancel">${tr('Batal')}</button><button class="btn" data-act="voiceSend">${tr('Kirim')}</button></div>`
    : `<div class="empty"><h2>${tr('Pilih percakapan')}</h2><p>${tr('Atau mulai chat baru dari daftar kontak.')}</p>
      <button class="btn" data-act="page" data-id="people">${tr('Buka kontak')}</button></div>`;
  return `<div class="chat ${state.chat ? 'has-room' : ''}">
    <aside class="list"><header class="list-head"><h1>Chat</h1><span class="icons">${iconBtn('announce', '', 'horn', tr('Kirim pengumuman'))}${iconBtn('newGroup', '', 'newGroup', tr('Buat grup'))}</span></header>
      <input type="search" id="search" placeholder="${tr('Cari nama atau isi chat')}" aria-label="${tr('Cari nama atau isi chat')}">
      <div class="scroll" id="chat-list"></div>
      <footer class="net" id="net"></footer></aside>
    <section class="room">${room}</section></div>`;
}

/* ---------- Halaman lain ---------- */
const callsPage = () => `<div class="single"><header class="head"><h1>${tr('Panggilan')}</h1><button class="btn quiet" data-act="openTest">${tr('Tes perangkat')}</button></header><div id="calls"></div></div>`;

async function loadCalls() {
  const list = await invoke('calls');
  if (state.page !== 'calls') return;
  const text = (c) => c.result === 'done' ? clock(c.secs)
    : { missed: c.out ? tr('Tidak dijawab') : tr('Tak terjawab'), rejected: tr('Ditolak'), busy: tr('Sedang sibuk'), cancelled: tr('Dibatalkan') }[c.result];
  $('#calls').innerHTML = list.length ? `<ul>${list.map((c) => {
    const p = chatWith(c.peer) ?? { id: c.peer, name: tr('Tidak dikenal'), online: false };
    return `<li class="row">${avatar(p)}<div class="grow"><strong class="${c.result === 'missed' && !c.out ? 'bad' : ''}">${esc(p.name)}</strong>
      <small class="with-icon">${icon(c.out ? 'out' : 'in')}${tr(`${c.video ? 'Video call' : 'Telepon'}${p.members ? ' grup' : ''} ${c.out ? 'keluar' : 'masuk'}`)} · ${text(c)}</small></div>
      <time>${day(c.ts)}, ${hour(c.ts)}</time>${p.members ? roomBtns(p) : callBtn(p)}</li>`;
  }).join('')}</ul>` : `<p class="none">${tr('Belum ada panggilan. Telepon seseorang dari menu Kontak.')}</p>`;
}

// Nama perangkat baru terlihat setelah izin mikrofon pernah diberikan.
async function loadDevices() {
  const list = await navigator.mediaDevices.enumerateDevices();
  for (const [id, kind] of [['mic', 'audioinput'], ['speaker', 'audiooutput'], ['cam', 'videoinput']]) {
    const found = list.filter((d) => d.kind === kind && d.label && !['default', 'communications'].includes(d.deviceId));
    // Labelnya "Default - Microphone (Merek)". Tanpa nama, orang mengira headset-nya yang dipakai.
    const usual = list.find((d) => d.kind === kind && d.deviceId === 'default')?.label.replace(/^.*? - /, '');
    const html = `<option value="">${tr('Bawaan Windows')}${usual ? `: ${esc(usual)}` : ''}</option>` + found.map((d) =>
      `<option value="${esc(d.deviceId)}" ${localStorage[id] === d.deviceId ? 'selected' : ''}>${esc(d.label)}</option>`).join('');
    // Di Pengaturan, dan di kotak Tes perangkat.
    for (const el of [$(`#${id}`), $(`#test-${id}`)]) if (el) el.innerHTML = html;
  }
}

function groupsHtml() {
  const group = (title, list) => list.length ? `<h2 class="group">${title} (${list.length})</h2><ul>${list.map((p) =>
    `<li class="row">${avatar(p)}<div class="grow"><strong>${esc(p.name)}${p.id === state.me.main_pc ? ` ${tr('(PC utama)')}` : ''}</strong>
      <small>${esc(p.pc)} · ${esc(p.ip)} · ${tr('kode {}', code(p.id))}</small>${songTalkHtml(p)}</div>
      ${iconBtn('open', p.id, 'chat', 'Chat')}${callBtn(p)}</li>`).join('')}</ul>` : '';
  if (!state.people.length) return `<p class="none">${tr('Belum ada orang lain. Buka aplikasi ini di PC lain pada jaringan yang sama.')}</p>`;
  return group('Online', state.people.filter((p) => p.online)) + group('Offline', state.people.filter((p) => !p.online));
}

const peoplePage = () => `<div class="single"><header class="head"><h1>${tr('Kontak')}</h1></header>
    <p class="lead">${tr('Orang di jaringan yang sama muncul otomatis.')}</p>
    <div id="groups"></div>
    <form class="ip" id="ip-form"><label for="ip">${tr('Tidak muncul? Hubungkan lewat alamat IP')}</label>
      <div><input id="ip" placeholder="192.168.1.50" inputmode="decimal" autocomplete="off"><button class="btn">${tr('Hubungkan')}</button></div></form></div>`;

// Pilihan yang disimpan di PC ini. Yang pertama adalah bawaannya.
const CHOICES = ['micStart', 'camStart', 'ringView', 'callView', 'hotkeys', 'textSize'];
const choice = (key, list) => `<select id="${key}">${list.map(([v, t]) =>
  `<option value="${v}" ${(localStorage[key] ?? list[0][0]) === v ? 'selected' : ''}>${t}</option>`).join('')}</select>`;

function settingsPage() {
  const theme = localStorage.theme || 'system';
  const opt = (v, t) => `<option value="${v}" ${theme === v ? 'selected' : ''}>${t}</option>`;
  return `<div class="single"><header class="head"><h1>${tr('Pengaturan')}</h1></header>
    <h2 class="group">${tr('Profil')}</h2>
    <div id="photo-row">${photoHtml()}</div>
    <form class="set" id="name-form"><label for="name">${tr('Nama yang dilihat orang lain')}</label>
      <div><input id="name" maxlength="40" required value="${esc(state.me.name)}"><button class="btn">${tr('Simpan')}</button></div></form>
    <div class="set"><span>${tr('Komputer ini')}</span><span class="value">${esc(state.me.pc)} · ${esc(state.me.ip)}</span></div>
    <div class="set"><span>${tr('Kode PC ini')}<small class="hint">${tr('Cocokkan dengan kode di Kontak PC lain untuk memastikan orangnya benar')}</small></span>
      <span class="value">${code(state.me.id)}</span></div>
    <h2 class="group">Auto answer</h2>
    <div class="set"><label for="main-pc">${tr('PC utama')}<small class="hint">${tr('Telepon dari PC ini langsung tersambung tanpa ditekan. Mikrofon dan kamera Anda tetap mati sampai Anda menekannya. Telepon dari PC lain berdering biasa.')}</small></label>
      <select id="main-pc"><option value="">${tr('Tidak ada')}</option>${state.people.map((p) =>
        `<option value="${p.id}" ${p.id === state.me.main_pc ? 'selected' : ''}>${esc(p.name)} · ${code(p.id)}</option>`).join('')}</select></div>
    <h2 class="group">${tr('Suara dan video')}</h2>
    <div class="set"><label for="mic">${tr('Mikrofon')}</label><select id="mic"><option value="">${tr('Bawaan Windows')}</option></select></div>
    <div class="set"><label for="speaker">Speaker</label><select id="speaker"><option value="">${tr('Bawaan Windows')}</option></select></div>
    <div class="set"><label for="cam">${tr('Kamera')}</label><select id="cam"><option value="">${tr('Bawaan Windows')}</option></select></div>
    <div class="set"><span>${tr('Tes perangkat')}<small class="hint">${tr('Coba mikrofon, speaker, dan kamera sebelum menelepon')}</small></span><button class="btn quiet" data-act="openTest">${tr('Buka tes')}</button></div>
    <h2 class="group">${tr('Saat menelepon')}</h2>
    <div class="set"><label for="micStart">${tr('Mikrofon saat panggilan tersambung')}</label>${choice('micStart', [['on', tr('Langsung nyala')], ['off', tr('Mati dulu')]])}</div>
    <div class="set"><label for="camStart">${tr('Kamera saat video call tersambung')}</label>${choice('camStart', [['on', tr('Langsung nyala')], ['off', tr('Mati dulu')]])}</div>
    <div class="set"><label for="ringView">${tr('Panggilan masuk saat Anda di program lain')}<small class="hint">${tr('Bisa dikecilkan atau dibesarkan juga selama berdering')}</small></label>${choice('ringView', [['big', tr('Besar')], ['small', tr('Kecil')]])}</div>
    <div class="set"><label for="callView">${tr('Tampilan saat Anda di program lain')}<small class="hint">${tr('Suara dan dering tetap terdengar pada kedua pilihan. Selama Anda berbagi layar, panggilan selalu tampil.')}</small></label>${choice('callView', [['bar', tr('Tampil kecil di atasnya')], ['hide', tr('Disembunyikan')]])}</div>
    <h2 class="group">${tr('Tombol pintas')}</h2>
    <div class="set"><label for="hotkeys">${tr('Tombol pintas saat telepon')}<small class="hint">${tr('Berfungsi juga saat Anda di program lain atau game. Hanya aktif selama ada panggilan.')}</small></label>${choice('hotkeys', [['on', tr('Aktif')], ['off', tr('Mati')]])}</div>
    ${[[tr('Terima telepon'), 'T'], [tr('Mikrofon nyala atau mati'), 'M'], [tr('Tolak atau akhiri telepon'), 'E']].map(([t, k]) =>
      `<div class="set"><span>${t}</span><span class="keys"><kbd>Ctrl</kbd><kbd>Alt</kbd><kbd>${k}</kbd></span></div>`).join('')}
    <h2 class="group">${tr('File')}</h2>
    <div class="set"><span>${tr('Folder file diterima')}<small class="hint">${esc(state.me.folder)}</small></span>
      <button class="btn quiet" data-act="pickFolder">${tr('Ganti folder')}</button></div>
    <div class="set"><label for="autoMedia">${tr('Foto dan video langsung tampil')}<small class="hint">${tr('Sampai 25 MB diterima tanpa ditanya dulu, dan disimpan di folder di atas. File lain tetap menunggu tombol Terima.')}</small></label>
      <select id="autoMedia"><option value="on">${tr('Aktif')}</option><option value="off" ${state.me.auto_media ? '' : 'selected'}>${tr('Mati')}</option></select></div>
    <h2 class="group">${tr('Lagu')}</h2>
    <div class="set"><label for="shareSong">${tr('Tampilkan lagu yang saya dengar')}<small class="hint">${tr('Muncul di bawah nama Anda di PC lain. Dengan pilihan browser, judul video yang Anda tonton juga terlihat orang lain.')}</small><small class="hint" id="my-song"></small></label>
      <select id="shareSong">${[['off', tr('Mati')], ['music', tr('Aplikasi musik saja')], ['all', tr('Aplikasi musik dan browser')]].map(([v, t]) =>
        `<option value="${v}" ${state.me.share_song === v ? 'selected' : ''}>${t}</option>`).join('')}</select></div>
    <h2 class="group">${tr('Aplikasi')}</h2>
    <div class="set"><label for="language">${tr('Bahasa')}<small class="hint">${tr('Berlaku untuk menu, tombol, dan notifikasi. Isi chat tidak diterjemahkan.')}</small></label>
      <select id="language">${LANGUAGES.map(([v, t]) => `<option value="${v}" ${state.me.language === v ? 'selected' : ''}>${v === 'system' ? tr(t) : t}</option>`).join('')}</select></div>
    <div class="set"><span>LAN Messenger<small class="hint">${tr('Dibuat oleh')}</small></span><strong class="author">Okai Wahyudi</strong></div>
    <div class="set"><span>${tr('Versi {}', esc(state.version))}<small class="hint">${tr('Saat update, aplikasi tertutup sebentar lalu terbuka lagi. Chat dan pengaturan tetap ada.')}</small></span><span id="update-row">${updateHtml()}</span></div>
    <div class="set"><label for="autoUpdate">${tr('Update otomatis')}<small class="hint">${tr('Versi baru dipasang sendiri saat jendela ini tertutup dan tidak ada telepon, kiriman file, atau tulisan yang belum dikirim.')}</small></label>
      <select id="autoUpdate"><option value="on">${tr('Aktif')}</option><option value="off" ${state.me.auto_update ? '' : 'selected'}>${tr('Mati')}</option></select></div>
    <div class="set"><label for="searchNear">${tr('Cari orang di jaringan lain')}<small class="hint">${tr('Setiap 5 menit aplikasi memeriksa WiFi atau jaringan lain tempat kontak Anda berada, supaya pengguna baru di sana ikut muncul. Di kantor, tanyakan dulu ke tim IT.')}</small></label>
      <select id="searchNear"><option value="on">${tr('Aktif')}</option><option value="off" ${state.me.search ? '' : 'selected'}>${tr('Mati')}</option></select></div>
    <div class="set"><label for="startup">${tr('Buka otomatis saat PC menyala')}<small class="hint">${tr('Langsung siap di ikon dekat jam, tanpa menampilkan jendela')}</small></label>
      <select id="startup"><option value="on">${tr('Aktif')}</option><option value="off">${tr('Mati')}</option></select></div>
    <div class="set"><label for="notify">${tr('Notifikasi pesan baru')}<small class="hint">${tr('Pesan biasa tampil kecil di pojok layar dan hilang sendiri. Pesan penting dan PING tampil besar sampai dibuka atau ditutup.')}</small></label>
      <select id="notify">${[['full', tr('Nama dan isi pesan')], ['name', tr('Nama saja')], ['off', tr('Mati')]].map(([v, t]) =>
        `<option value="${v}" ${state.me.notify === v ? 'selected' : ''}>${t}</option>`).join('')}</select></div>
    <div class="set"><label for="sound">${tr('Bunyi pesan')}<small class="hint">${tr('Pesan penting dan PING selalu memakai Lonceng, kecuali Anda memilih Tanpa suara')}</small></label><div><button class="btn quiet" data-act="testSound">${tr('Dengarkan')}</button>
      <select id="sound">${SOUNDS.map(([v, t]) => `<option value="${v}" ${(localStorage.sound || SOUNDS[0][0]) === v ? 'selected' : ''}>${tr(t)}</option>`).join('')}</select></div></div>
    <div class="set"><label for="remind">${tr('Buka aplikasi jika pesan penting belum dibalas')}<small class="hint">${tr('Hanya untuk pesan yang ditandai penting dan PING. Jendela muncul di depan, tanpa mengganggu yang sedang Anda ketik di program lain')}</small></label>
      <select id="remind">${[[5, tr('Setelah 5 menit')], [15, tr('Setelah 15 menit')], [30, tr('Setelah 30 menit')], [60, tr('Setelah 1 jam')], [0, tr('Mati')]].map(([v, t]) =>
        `<option value="${v}" ${state.me.remind === v ? 'selected' : ''}>${t}</option>`).join('')}</select></div>
    <div class="set"><label for="theme">${tr('Tema')}</label><select id="theme">${opt('system', tr('Ikuti Windows'))}${opt('light', tr('Terang'))}${opt('dark', tr('Gelap'))}</select></div>
    <div class="set"><label for="textSize">${tr('Ukuran tulisan')}<small class="hint">${tr('Tombol dan gambar ikut menyesuaikan')}</small></label>${choice('textSize', [['1', tr('Normal')], ['0.9', tr('Kecil')], ['1.15', tr('Besar')], ['1.3', tr('Sangat besar')]])}</div></div>`;
}

const PAGES = {
  chat: chatPage,
  calls: callsPage,
  files: filesPage,
  people: peoplePage,
  settings: settingsPage,
  hp: phonePage,
};

function update(toBottom = false) {
  renderMenu();
  if (state.page === 'chat') updateChat(toBottom);
  if (state.page === 'people') put($('#groups'), groupsHtml());
  if (state.page === 'files') loadFiles().catch(toast);
  updateGroupInfo();
  updateReaders().catch(toast);
  fillImages();
  if ($('#my-song')) $('#my-song').textContent = mySong();
  if (state.page === 'settings') $('#update-row').innerHTML = updateHtml();
}
// Tulisan yang belum dikirim tidak hilang saat pindah percakapan atau halaman.
const drafts = {};
let shownChat = null;
function render() {
  if ($('#text')) drafts[shownChat] = $('#text').value;
  $('#page').innerHTML = PAGES[state.page]();
  shownChat = state.chat;
  if ($('#text')) $('#text').value = drafts[state.chat] ?? '';
  update(true);
  checkLink(0);
  if (state.page === 'calls') loadCalls().catch(toast);
  loadPhones().catch(toast);
  if (state.page === 'settings') {
    loadDevices().catch(toast);
    invoke('startup').then((on) => { if ($('#startup')) $('#startup').value = on ? 'on' : 'off'; }).catch(toast);
  }
}

/* ---------- Data ---------- */
let loading = false;
let again = false;
async function refresh() {
  if (loading) { again = true; return; }
  loading = true;
  try {
    do {
      again = false;
      const chat = state.chat;
      const [snap, messages] = await Promise.all([invoke('snapshot'), chat ? invoke('messages', { peer: chat, upto: state.upto }) : []]);
      Object.assign(state, snap);
      // Grup yang ditinggalkan lewat HP.
      if (infoOpen && !group(infoOpen)) closeDialog();
      if (state.chat && !chatWith(state.chat)) { state.chat = null; render(); }
      if (chat !== state.chat) { again = true; continue; }
      state.messages = messages;
      update();
      renderCall();
      checkCallPeer();
      markRead();
    } while (again);
  } catch (e) {
    toast(tr('Data gagal dimuat: {}', e));
  } finally {
    loading = false;
  }
}

// Hanya dianggap dibaca jika percakapannya terbuka dan jendela sedang dipakai.
function markRead() {
  // Selama panggilan, chat tertutup layar panggilan kecuali panelnya dibuka.
  if (call && !document.body.classList.contains('call-chat')) return;
  if (state.page === 'chat' && state.chat && document.hasFocus() && chatWith(state.chat)?.unread) {
    invoke('mark_read', { peer: state.chat }).catch(toast);
  }
}

/* ---------- Interaksi ---------- */
const ACTIONS = {
  page: (id) => { state.page = id; render(); markRead(); },
  open: async (id) => {
    const messages = await invoke('messages', { peer: id });
    Object.assign(state, { page: 'chat', chat: id, upto: null, messages });
    render();
    $('#text').focus();
    markRead();
  },
  close: () => { state.chat = null; render(); },
  call: (id) => startCall(id),
  videoCall: (id) => startCall(id, true),
  accept: () => accept(call),
  acceptVideo: () => accept(call, true),
  hangup,
  checkUpdate: async () => {
    toast(tr('Memeriksa update'));
    await findUpdate();
    toast(newVersion ? tr('Versi {} tersedia', newVersion) : tr('Aplikasi sudah versi terbaru'));
  },
  update: async () => {
    if (updating) return;
    showUpdating(tr('Menyiapkan'));
    try { await invoke('install_update'); } finally { showUpdating(''); }
  },
  mic: toggleMic,
  camera: () => switchVideo('camera'),
  screen: chooseScreen,
  shareScreen,
  answer,
  shrink: () => ringSize(true),
  ringBig: () => ringSize(false),
  callChat: toggleCallChat,
  mini: () => invoke('set_mini', { on: !mini }),
  testSound: () => (localStorage.sound === 'none' ? toast(tr('Bunyi pesan dimatikan')) : playSound()),
  ...FILE_ACTIONS,
  ...GROUP_ACTIONS,
  ...MEDIA_ACTIONS,
  ...PREVIEW_ACTIONS,
  ...REPLY_ACTIONS,
  ...LIVE_ACTIONS,
  ...ROOM_ACTIONS,
  ...MENU_ACTIONS,
  ...LINK_ACTIONS,
  ...FIND_ACTIONS,
  ...VOICE_ACTIONS,
  ...SHOT_ACTIONS,
  ...TEST_ACTIONS,
  ...PHONE_ACTIONS,
};
document.addEventListener('click', (e) => {
  const b = e.target.closest('[data-act]');
  if (b) Promise.resolve(ACTIONS[b.dataset.act](b.dataset.id)).catch(toast);
});
const FORMS = {
  ...GROUP_FORMS,
  ...PREVIEW_FORMS,
  ...MENU_FORMS,
  ...FIND_FORMS,
  composer: async () => {
    const input = $('#text');
    const text = input.value.trim();
    if (!text) return;
    input.value = '';
    tellTyping(false);
    showPicker('');
    const chat = state.chat;
    const editing = edits.get(chat);
    try {
      if (editing) {
        await invoke('edit_message', { chat, uid: editing, text });
        edits.delete(chat);
        return drawReply();
      }
      await sendText(chat, text);
      cuts.delete(chat);
    } catch (e) {
      input.value = text;
      throw e;
    } finally {
      checkLink(0);
    }
    $('#messages').scrollTop = $('#messages').scrollHeight;
  },
  'name-form': async () => {
    await invoke('set_name', { name: $('#name').value });
    toast(tr('Nama disimpan'));
  },
  'ip-form': async (form) => {
    const button = form.querySelector('button');
    button.disabled = true;
    button.textContent = tr('Menghubungkan');
    try {
      await invoke('add_ip', { ip: $('#ip').value });
      $('#ip').value = '';
      toast(tr('Terhubung'));
    } finally {
      button.disabled = false;
      button.textContent = tr('Hubungkan');
    }
  },
};
document.addEventListener('submit', (e) => {
  e.preventDefault();
  FORMS[e.target.id](e.target).catch(toast);
});
document.addEventListener('change', (e) => {
  const { id, value } = e.target;
  if (['mic', 'speaker', 'cam', 'sound', ...CHOICES].includes(id)) localStorage[id] = value;
  if (id === 'photo-file' && e.target.files[0]) {
    usePhoto(e.target.files[0]).catch(toast);
    e.target.value = '';
  }
  if (id === 'sound') playSound().catch(toast);
  if (id === 'textSize') setZoom();
  if (id === 'remind') invoke('set_remind', { minutes: Number(value) }).catch(toast);
  if (id === 'searchNear') invoke('set_search', { on: value === 'on' }).catch(toast);
  if (id === 'autoUpdate') invoke('set_auto_update', { on: value === 'on' }).then(refresh).catch(toast);
  if (id === 'autoMedia') invoke('set_auto_media', { on: value === 'on' }).then(refresh).catch(toast);
  if (id === 'shareSong') invoke('set_share_song', { mode: value }).then(refresh).catch(toast);
  if (id === 'startup') invoke('set_startup', { on: value === 'on' }).catch(toast);
  if (id === 'notify') invoke('set_notify', { mode: value }).catch(toast);
  if (id === 'main-pc') {
    invoke('set_main_pc', { id: value })
      .then(() => toast(value ? tr('Telepon dari {} akan tersambung otomatis', person(value).name) : tr('Auto answer dimatikan')), toast);
  }
  if (id === 'language') {
    invoke('set_language', { to: value }).then(async () => {
      Object.assign(state, await invoke('snapshot'));
      setLang(state.me.lang);
      render();
      renderCall();
      $('#language')?.focus();
    }).catch(toast);
  }
  if (id === 'theme') {
    localStorage.theme = e.target.value;
    document.documentElement.dataset.theme = e.target.value;
  }
});
window.addEventListener('focus', markRead);
// Jendela yang dimunculkan pengingat tidak selalu mendapat 'focus' saat akhirnya dipakai.
document.addEventListener('pointerdown', markRead);
document.addEventListener('keydown', markRead);
// Esc menutup chat jika tidak ada hal lain yang ditutupnya. Diperiksa paling dulu (capture), sebelum
// menu, emoji, atau balasan menutup dirinya sendiri. Tulisan yang belum dikirim tetap tersimpan.
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape' || e.isComposing || e.repeat || state.page !== 'chat' || !state.chat || call || rec) return;
  if (picker || viewer.open || $('#dialog').open || !msgMenu.hidden || replies.has(state.chat) || edits.has(state.chat)) return;
  if (e.target.id === 'search' && e.target.value) return;
  ACTIONS.close();
}, true);

// Bentuk kecil selama panggilan punya ukuran jendela tetap, jadi selalu memakai ukuran normal.
function setZoom() {
  invoke('set_zoom', { size: mini ? 1 : Number(localStorage.textSize) || 1 }).catch(toast);
}
setZoom();

document.documentElement.dataset.theme = localStorage.theme || 'system';
(async () => {
  await listen('changed', refresh);
  await listen('typing', (e) => onTyping(e.payload));
  await listen('ping', (e) => onPing(e.payload));
  await listen('progress', (e) => onProgress(e.payload));
  await listen('tauri://drag-drop', (e) => onDrop(e.payload.paths));
  await listen('update', (e) => showUpdating(e.payload.size ? `${percent(e.payload.done, e.payload.size)}%` : tr('Mengunduh')));
  await listen('may-update', () => { if (nothingToLose()) invoke('update_ready').catch(() => {}); });
  await listen('open-chat', ({ payload: id }) => {
    if (call) return showCallChat(id).catch(toast);
    if (state.chat !== id || state.page !== 'chat') ACTIONS.open(id).catch(toast);
  });
  await listen('opened', () => { markRead(); loadPhones().catch(toast); });
  await listen('hidden', leaveTest);
  await listen('phones', (e) => onPhones(e.payload));
  await listen('remind', (e) => toast(tr('Pesan dari {} belum Anda balas', person(e.payload)?.name ?? tr('seseorang'))));
  await listen('hotkey', (e) => Promise.resolve(call && ACTIONS[e.payload]()).catch(toast));
  await listen('mini', (e) => onMini(e.payload));
  await listen('room', (e) => onRoom(e.payload).catch(toast));
  await listen('call', (e) => onSignal(e.payload).catch(toast));
  state.version = await window.__TAURI__.app.getVersion();
  Object.assign(state, await invoke('snapshot'));
  setLang(state.me.lang);
  render();
  if (localStorage.version && localStorage.version !== state.version) toast(tr('Aplikasi sekarang versi {}', state.version));
  localStorage.version = state.version;
  // Diam saja jika sedang tanpa internet: chat dan telepon tidak membutuhkannya.
  const quiet = () => updating || findUpdate().catch(() => {});
  quiet();
  setInterval(quiet, 6 * 3600 * 1000);
})().catch(toast);
