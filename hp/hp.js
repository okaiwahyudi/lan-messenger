// LAN Messenger di browser HP. Semua data diminta ke PC lewat ask(), dan disandikan dengan kunci HP ini.

const $ = (s) => document.querySelector(s);
// Semua teks dari pengguna/jaringan wajib lewat esc() sebelum masuk HTML.
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const PATHS = {
  chat: '<path d="M4 5h16v11H9l-5 4z"/>', file: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v5h4"/>',
  gear: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  send: '<path d="M4 12 20 4l-5 16-3.500-6.500z"/>', back: '<path d="m15 5-7 7 7 7"/>', cross: '<path d="M6 6l12 12M18 6 6 18"/>', plus: '<path d="M12 5v14M5 12h14"/>',
  camera: '<path d="M4 8h3.500L9 5.500h6L16.500 8H20a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z"/><circle cx="12" cy="13" r="3.500"/>',
  image: '<rect x="3" y="5" width="18" height="14" rx="2.500"/><circle cx="8.500" cy="10" r="1.600"/><path d="M4 17l5-4 3 2.500L16 11l5 5"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/>', mute: '<path d="M6 16V10a6 6 0 0 1 9-5.200M18 10v6l2 2H8M10 21h4M4 4l16 16"/>',
  people: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0"/><path d="M16 5a3.5 3.5 0 0 1 0 6.5M18 14.5a6.5 6.5 0 0 1 3.5 5.5"/>',
  newGroup: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M19 7v6M16 10h6"/>',
  horn: '<path d="M4 10v4h3l8 5V5l-8 5zM18.500 9.500a4 4 0 0 1 0 5"/>', info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.500v.5"/>',
  phone: '<rect x="7" y="3" width="10" height="18" rx="2.200"/><path d="M11 18h2"/>',
  reply: '<path d="M10 5 4 11l6 6M4 11h9a7 7 0 0 1 7 7v1"/>', forward: '<path d="m14 5 6 6-6 6M20 11h-9a7 7 0 0 0-7 7v1"/>',
  pencil: '<path d="M4 20l1-4.500L16 4.500l3.500 3.500L8.500 19z"/>', link: '<path d="M10 14a4.2 4.2 0 0 0 6 0l3-3a4.2 4.2 0 0 0-6-6l-1.2 1.2M14 10a4.2 4.2 0 0 0-6 0l-3 3a4.2 4.2 0 0 0 6 6l1.2-1.2"/>', browse: '<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>', copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V4H4v12h4"/>',
  down: '<path d="M12 4v11M7 11l5 5 5-5M5 20h14"/>', more: '<path d="M12 5.500v.1M12 12v.1M12 18.500v.1"/>',
  nowifi: '<path d="M3 3l18 18M5 12.500a10 10 0 0 1 4-2.300M2 9a15 15 0 0 1 4.500-2.800M10.500 5.100A15 15 0 0 1 22 9M8.500 16a5 5 0 0 1 7 0M12 19.500v.1"/>',
};
const icon = (n) => `<svg viewBox="0 0 24 24" aria-hidden="true">${PATHS[n]}</svg>`;
const iconBtn = (act, ic, label, cls = '', type = 'button') => `<button type="${type}" class="ib ${cls}" data-act="${act}" aria-label="${label}">${icon(ic)}</button>`;

/* ---------- Sandi dan permintaan ---------- */
const utf8 = new TextEncoder();
const hex = (b) => [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
const unhex = (s) => Uint8Array.from(s.match(/../g) ?? [], (h) => parseInt(h, 16));
const random = (n) => crypto.getRandomValues(new Uint8Array(n));

// Isinya: panjang JSON (4 byte), JSON, lalu isi foto jika ada. Harus sama dengan frame() di phone.rs.
function seal(key, about, head, data = new Uint8Array()) {
  const json = utf8.encode(JSON.stringify(head));
  const plain = new Uint8Array(4 + json.length + data.length);
  new DataView(plain.buffer).setUint32(0, json.length);
  plain.set(json, 4);
  plain.set(data, 4 + json.length);
  const nonce = random(24);
  const sealed = sandi(key, nonce, utf8.encode(about)).encrypt(plain);
  const out = new Uint8Array(24 + sealed.length);
  out.set(nonce);
  out.set(sealed, 24);
  return { out, nonce };
}
function unseal(key, about, bytes) {
  const plain = sandi(key, bytes.subarray(0, 24), utf8.encode(about)).decrypt(bytes.subarray(24));
  const len = new DataView(plain.buffer, plain.byteOffset).getUint32(0);
  return { head: JSON.parse(new TextDecoder().decode(plain.subarray(4, 4 + len))), data: plain.subarray(4 + len) };
}

class Offline extends Error {}
class Cut extends Error {}
// XMLHttpRequest, karena fetch tidak memberi tahu kemajuan kirim.
const post = (path, body, { headers = {}, wait = 20000, onSent } = {}) => new Promise((done, fail) => {
  const x = new XMLHttpRequest();
  x.open('POST', path);
  x.responseType = 'arraybuffer';
  x.timeout = wait;
  for (const [k, v] of Object.entries(headers)) x.setRequestHeader(k, v);
  if (onSent) x.upload.onprogress = (e) => onSent(e.loaded / e.total);
  x.onload = () => done({ status: x.status, bytes: new Uint8Array(x.response) });
  x.onerror = x.ontimeout = x.onabort = () => fail(new Offline(tr('PC tidak terjangkau.')));
  x.send(body);
});

let me = null; // { id, key, pc }
try { me = JSON.parse(localStorage.hp ?? 'null'); } catch { /* rusak: hubungkan ulang */ }
let session = '';
async function ask(want, data, options = {}) {
  const { id, key: text } = me;
  const key = unhex(text);
  for (let i = 0; i < 3; i++) {
    const { out, nonce } = seal(key, `tanya|${id}|${session}`, want, data);
    // Tanpa sesi, isinya tidak perlu dikirim dulu.
    const r = await post(`hp/${id}`, session ? out : new Uint8Array(), { ...options, headers: { sesi: session } });
    if (r.status === 401) throw new Cut(tr('HP ini sudah diputuskan.'));
    if (r.status === 409) {
      session = unseal(key, `sesi|${id}`, r.bytes).head.sesi;
      continue;
    }
    if (r.status !== 200) throw new Error(tr('PC menolak permintaan ini. Coba lagi.'));
    const { head, data: extra } = unseal(key, `jawab|${hex(nonce)}`, r.bytes);
    if (head.err) throw new Error(head.err);
    return extra.length ? { kind: head.ok, data: extra } : head.ok;
  }
  throw new Offline(tr('PC tidak terjangkau.'));
}
// Dicoba sekali lagi jika jaringan putus. Nomornya sama, jadi PC tidak mengirimnya dua kali.
async function sendOnce(want, data, options) {
  const one = { ...want, no: hex(random(12)) };
  try { return await ask(one, data, options); } catch (e) {
    if (!(e instanceof Offline)) throw e;
    await new Promise((r) => { setTimeout(r, 1500); });
    return ask(one, data, options);
  }
}

/* ---------- Isi layar ---------- */
const state = { gate: '', page: 'chat', info: false, chat: null, own: null, people: [], groups: [], messages: [], me: {}, typing: [], q: '', online: true };
const sending = []; // foto dan file yang sedang dikirim: { chat, no, part, url } atau { chat, no, part, name, size }
const saving = new Map(); // file yang sedang disimpan ke HP: uid -> bagian yang sudah sampai
const chats = () => [state.own, ...state.people, ...state.groups].filter(Boolean);
const person = (id) => state.people.find((p) => p.id === id);
// Chat ke diri sendiri: di sini yang dikirim dari HP ada di kanan, dan yang dari PC di kiri.
const isOwn = (id) => !!id && id === state.own?.id;
const inside = (p) => !p?.members || p.state === 'in';
const chatWith = (id) => (isOwn(id) ? state.own : null) ?? person(id) ?? state.groups.find((g) => g.id === id);
const nameIn = (chat, id) => (id === state.me.id || isOwn(chat) ? tr('Anda') : person(id)?.name ?? chatWith(chat)?.members?.find((m) => m.id === id)?.name ?? tr('Tidak dikenal'));
const tone = (id) => parseInt(id.slice(0, 4), 16) % 6;
const initials = (n) => n.replace(/ \((?:Anda|You)\)$/, '').split(/[\s._-]+/).filter(Boolean).map((w) => [...w][0]).slice(0, 2).join('').toUpperCase();
// Alamat gambarnya diisi watchPics, bukan di HTML, supaya pesan tidak digambar ulang saat fotonya datang.
const picHtml = (want, alt) => `<img alt="${esc(alt)}" data-pic="${esc(JSON.stringify(want))}">`;
const avatar = (p, cls = '') => `<span class="av ${cls} ${p.members ? 'square' : ''} tone${tone(p.id)}">${esc(initials(p.name))}${p.photo ? picHtml({ do: 'media', hash: p.photo, from: p.owner ?? p.id }, '') : ''}${'online' in p ? `<i class="${p.online ? 'on' : ''}"></i>` : ''}</span>`;

const hour = (ts) => new Date(ts).toLocaleTimeString(LOCALE(), { hour: '2-digit', minute: '2-digit' });
const sameDay = (a, b) => new Date(a).toDateString() === new Date(b).toDateString();
const day = (ts) => (sameDay(ts, Date.now()) ? tr('Hari ini') : sameDay(ts, Date.now() - 864e5) ? tr('Kemarin') : new Date(ts).toLocaleDateString(LOCALE(), { day: 'numeric', month: 'short', year: 'numeric' }));
const size = (n) => { const u = ['B', 'KB', 'MB', 'GB']; let i = 0; while (n >= 1000 && i < 3) { n /= 1024; i++; } return `${n.toLocaleString(LOCALE(), { maximumFractionDigits: i > 1 && n < 100 ? 1 : 0 })} ${u[i]}`; };

// Harus sama dengan media.js, preview.js, dan voice.js di versi PC.
const GIF = /^\[GIF\] Perbarui LAN Messenger untuk melihatnya\. \[gif:([0-9a-f]{64})\]$/;
const FOTO = /^\[Foto\] Perbarui LAN Messenger untuk melihatnya\. \[foto:([0-9a-f]{64})\]$/;
const isImage = (name) => /\.(jpe?g|jfif|png|gif|webp|bmp)$/i.test(name);
const isVideo = (name) => /\.(mp4|m4v|mov|webm)$/i.test(name);
const isVoice = (name) => /^Pesan suara .*\((\d+)\.(\d\d)\)(?: \(\d+\))?\.webm$/.test(name);
const kindName = (name) => (isVoice(name) ? tr('Pesan suara') : isImage(name) ? tr('Foto') : isVideo(name) ? 'Video' : name);
const brief = (m) => (m.gone ? tr('Pesan dihapus') : m.file ? kindName(m.text) : GIF.test(m.text) ? 'GIF' : FOTO.test(m.text) ? tr('Foto') : trHead(m.text));
const PING = 'PING!!!';
// Foto, GIF, dan PING adalah teks khusus yang tidak bisa disalin atau diedit.
const special = (m) => !!m.file || GIF.test(m.text) || FOTO.test(m.text) || m.text === PING;
// Harus sama dengan link.js di versi PC dan site.rs.
const LINKS = /\b(?:https?:\/\/|www\.)[^\s<>"]+/gi;
function cutLink(url) {
  while (/['.,;:!?)\]}*]$/.test(url) && !(url.endsWith(')') && url.split('(').length >= url.split(')').length)) url = url.slice(0, -1);
  return /^(?:https?:\/\/|www\.)./i.test(url) ? url : '';
}
const firstLink = (text) => (text.match(LINKS) ?? []).map(cutLink).find(Boolean) ?? '';
const fullLink = (url) => (/^www\./i.test(url) ? `https://${url}` : url);
const siteName = (url) => { try { return new URL(fullLink(url)).hostname.replace(/^www\./, ''); } catch { return url; } };
const toSite = (url) => `href="${esc(fullLink(url))}" target="_blank" rel="noopener noreferrer"`;
function linked(text) {
  let out = '';
  let at = 0;
  for (const m of text.matchAll(LINKS)) {
    const url = cutLink(m[0]);
    if (!url) continue;
    out += `${esc(text.slice(at, m.index))}<a ${toSite(url)}>${esc(url)}</a>`;
    at = m.index + url.length;
  }
  return out + esc(text.slice(at));
}
// Kartu dari PC pengirim. HP baru membuka situsnya jika kartunya diketuk.
const siteHtml = (c, from) => `<a class="site" ${toSite(c.url)}>${c.image ? `<span class="site-pic">${picHtml({ do: 'media', hash: c.image, from }, '')}</span>` : ''}
  <span class="site-text"><strong>${esc(c.title)}</strong>${c.about ? `<span>${esc(c.about)}</span>` : ''}<small>${icon('link')}${esc(siteName(c.url))}</small></span></a>`;

const typingIn = (id) => state.typing.filter(([chat]) => chat === id).map(([, from]) => from);
function rowHtml(p) {
  const who = typingIn(p.id);
  const said = isOwn(p.id) ? (p.last ? (p.last.me ? `${tr('Dari PC:')} ` : '') + brief(p.last) : tr('Catatan, foto, dan file untuk diri sendiri'))
    : p.last?.status === 'note' ? trPc(p.last.text) : p.last && `${p.last.me ? `${tr('Anda:')} ` : p.members && p.last.sender ? `${nameIn(p.id, p.last.sender)}: ` : ''}${brief(p.last)}`;
  const line = who.length ? `<small class="live">${p.members ? tr('{} sedang mengetik', esc(nameIn(p.id, who[0]))) : tr('sedang mengetik')}</small>`
    : p.song && !p.unread ? `<small class="song">♪ ${esc(p.song)}</small>` : `<small>${esc(said || (p.members ? tr('{} anggota', p.members.length) : p.pc))}</small>`;
  return `<button class="row" data-act="open" data-id="${esc(p.id)}">${avatar(p)}<span class="grow"><strong>${esc(p.name)}${p.muted ? icon('mute') : ''}</strong>${line}</span>
    <span class="end"><time>${p.last ? (sameDay(p.last.ts, Date.now()) ? hour(p.last.ts) : day(p.last.ts)) : ''}</time>${p.unread ? `<b class="badge ${p.muted ? 'calm' : ''}">${p.unread}</b>` : ''}</span></button>`;
}
function listHtml() {
  const q = state.q.trim().toLowerCase();
  const all = [...state.people, ...state.groups].filter((p) => p.name.toLowerCase().includes(q));
  const talks = all.filter((p) => p.last || p.members).sort((a, b) => b.order - a.order);
  const rest = all.filter((p) => !p.last && !p.members);
  const own = state.own?.name.toLowerCase().includes(q) ? rowHtml(state.own) : '';
  if (!all.length) return own || !q ? `${own}${q ? '' : `<p class="none">${tr('Belum ada orang lain di jaringan ini.')}</p>`}` : `<p class="none">${tr('Tidak ada nama yang cocok.')}</p>`;
  return own + talks.map(rowHtml).join('') + (rest.length ? `<h2 class="head2">${talks.length ? tr('Kontak lain') : tr('Kontak')}</h2>${rest.map(rowHtml).join('')}` : '');
}

/* ---------- Kontak, pengaturan, dan grup ---------- */
const TABS = [['chat', 'Chat', 'chat'], ['people', 'Kontak', 'people'], ['settings', 'Pengaturan', 'gear']];
const unreadAll = () => chats().reduce((n, x) => n + (x.muted ? 0 : x.unread), 0);
const tabsHtml = () => TABS.map(([id, label, ic]) => `<button data-act="page" data-id="${id}" ${state.page === id ? 'aria-current="page"' : ''}>${icon(ic)}${tr(label)}${id === 'chat' && unreadAll() ? `<b class="badge">${unreadAll()}</b>` : ''}</button>`).join('');
function peopleHtml() {
  const part = (title, list) => (list.length ? `<h2 class="head2">${title} (${list.length})</h2>${list.map((p) => `<button class="row" data-act="open" data-id="${esc(p.id)}">${avatar(p)}<span class="grow"><strong>${esc(p.name)}</strong><small>${esc(p.pc)}</small>${p.song ? `<small class="song">♪ ${esc(p.song)}</small>` : ''}</span>${icon('chat')}</button>`).join('')}` : '');
  return part('Online', state.people.filter((p) => p.online)) + part('Offline', state.people.filter((p) => !p.online)) || `<p class="none">${tr('Belum ada orang lain di jaringan ini.')}</p>`;
}
const setRow = (label, hint, control) => `<label class="set"><span>${label}${hint ? `<small>${hint}</small>` : ''}</span>${control}</label>`;
const switchHtml = (id, on) => `<input type="checkbox" class="sw" id="${id}" ${on ? 'checked' : ''}>`;
// Pilihan yang disimpan di HP ini saja.
const THEMES = [['', 'Ikuti HP'], ['light', 'Terang'], ['dark', 'Gelap']];
function useTheme() {
  for (const t of ['light', 'dark']) document.documentElement.classList.toggle(t, localStorage.theme === t);
}
useTheme();
function useLang() {
  const own = localStorage.language ?? 'system';
  setLang(own === 'system' ? (/^(id|in)\b/i.test(navigator.language) ? 'id' : 'en') : own);
}
useLang();
const settingsHtml = () => `<div class="who">${avatar({ id: state.me.id, name: state.me.name, photo: state.me.photo }, 'big')}<h2>${esc(state.me.name)}</h2><small>${tr('Nama dan foto diatur di PC')}</small></div>
  <h2 class="head2">${tr('Tampilan di HP ini')}</h2>
  ${setRow(tr('Bahasa'), tr('Isi chat tidak diterjemahkan'), `<select id="language">${LANGUAGES.map(([v, t]) => `<option value="${v}" ${(localStorage.language ?? 'system') === v ? 'selected' : ''}>${v === 'system' ? tr('Ikuti HP') : t}</option>`).join('')}</select>`)}
  ${setRow(tr('Tema'), '', `<select id="theme">${THEMES.map(([v, t]) => `<option value="${v}" ${(localStorage.theme ?? '') === v ? 'selected' : ''}>${tr(t)}</option>`).join('')}</select>`)}
  ${setRow(tr('Bunyi pesan'), tr('Hanya saat LAN Messenger terbuka di HP'), switchHtml('sound', localStorage.sound !== 'off'))}
  <h2 class="head2">${tr('Foto')}</h2>
  ${setRow(tr('Kirim kualitas asli'), tr('Jika mati, foto dikecilkan supaya lebih cepat terkirim'), switchHtml('fullPhoto', localStorage.photo !== 'small'))}
  <h2 class="head2">${tr('Sambungan')}</h2>
  <div class="set"><span>${esc(me.pc)}<small>${state.online ? tr('Terhubung. Chat tetap tersimpan di PC.') : tr('PC tidak terjangkau')}</small></span><i class="dot ${state.online ? '' : 'lost'}"></i></div>
  <div class="pad">${navigator.standalone || matchMedia('(display-mode: standalone)').matches ? '' : `<button class="btn quiet" data-act="toHome">${tr('Pasang di Layar Utama')}</button>`}<button class="btn quiet bad" data-act="askBye">${tr('Putuskan HP ini')}</button></div>`;

const isBoss = (g) => inside(g) && g.owner === state.me.id;
const outsiders = (g) => state.people.filter((p) => !g.members.some((m) => m.id === p.id));
const pickHtml = (list, on = false) => list.map((p) => `<label class="row">${avatar(p)}<span class="grow"><strong>${esc(p.name)}</strong><small>${isOwn(p.id) ? tr('Catatan untuk diri sendiri') : p.members ? tr('Grup, {} anggota', p.members.length) : esc(p.pc)}</small></span><input type="checkbox" value="${esc(p.id)}" ${on ? 'checked' : ''}></label>`).join('');
const ticked = (form) => [...form.querySelectorAll('.row input:checked')].map((i) => i.value);
function infoHtml(g) {
  const boss = isBoss(g);
  const on = (id) => id === state.me.id || !!person(id)?.online;
  const act = (name, label, cls = '') => `<button class="btn quiet ${cls}" data-act="${name}">${label}</button>`;
  return `<div class="who">${avatar(g, 'big')}<h2>${esc(g.name)}</h2><small>${inside(g) ? tr('{} anggota, {} online', g.members.length, g.members.filter((m) => on(m.id)).length) : tr('Anda bukan anggota lagi. Riwayat chat masih bisa dibaca.')}</small></div>
    ${boss ? `<div class="acts">${act('askRename', tr('Ganti nama'))}${act('pickFace', g.photo ? tr('Ganti foto') : tr('Pilih foto'))}${g.photo ? act('dropFace', tr('Hapus foto')) : ''}</div>` : ''}
    ${inside(g) ? `${setRow(tr('Bisukan grup'), tr('Pesan tetap masuk, tanpa bunyi. Berlaku juga di PC.'), switchHtml('mute', g.muted))}<h2 class="head2">${tr('Anggota')}</h2>
      ${g.members.map(({ id }) => `<div class="row">${avatar({ id, name: id === state.me.id ? state.me.name : nameIn(g.id, id), online: on(id), photo: id === state.me.id ? state.me.photo : person(id)?.photo })}<span class="grow"><strong>${esc(nameIn(g.id, id))}</strong></span>${id === g.owner ? `<small>${tr('Pengelola')}</small>` : boss ? `<button class="btn quiet slim" data-act="askRemove" data-id="${esc(id)}">${tr('Keluarkan')}</button>` : ''}</div>`).join('')}
      ${boss && outsiders(g).length ? `<button class="item" data-act="askAdd">${icon('newGroup')}${tr('Tambah anggota')}</button>` : ''}` : ''}
    <div class="pad">${act('askLeave', inside(g) ? tr('Keluar dari grup') : tr('Hapus dari daftar'), 'bad')}</div>`;
}
function sentHtml(a) {
  const label = { wait: tr('Menunggu online'), sent: tr('Terkirim'), read: tr('Dibaca') };
  return `<details><summary><strong>${esc(a.text)}</strong><small>${day(a.ts)}, ${hour(a.ts)} · ${tr('Dibaca {} dari {}', a.to.filter(([, s]) => s === 'read').length, a.to.length)}</small></summary>
    <ul>${a.to.map(([id, s]) => `<li><span>${esc(person(id)?.name ?? tr('Tidak dikenal'))}</span><small>${label[s]}</small></li>`).join('')}</ul></details>`;
}

const STATUS = { sent: '✓ Terkirim', read: '✓✓ Dibaca' };
function statusOf(p, m) {
  if (m.tally) return m.tally.read ? tr('Dibaca {} dari {}', m.tally.read, m.tally.total) : m.tally.got ? tr('Terkirim ke {} dari {}', m.tally.got, m.tally.total) : tr('Mengirim');
  if (!m.file) return tr(STATUS[m.status] ?? '') || (p.online ? tr('Mengirim') : tr('Menunggu online'));
  return { done: tr('✓ Terkirim'), declined: tr('Ditolak'), cancelled: tr('Dibatalkan'), failed: tr('Gagal'), paused: p.online ? tr('Melanjutkan') : tr('Menunggu online') }[m.file.state]
    ?? (!p.online ? tr('Menunggu online') : m.file.state === 'offer' ? tr('Menunggu diterima') : tr('Mengirim'));
}
function fileText(m) {
  if (m.me) return '';
  return { offer: tr('Ingin mengirim file ini'), active: tr('Menerima'), paused: tr('Menunggu dilanjutkan'), done: tr('Tersimpan di PC'), declined: tr('Ditolak'), cancelled: tr('Dibatalkan'), failed: tr('Gagal') }[m.file.state] ?? '';
}
const shot = (want, m, cls = '') => `<button class="shot ${cls}" data-act="view" data-id="${esc(JSON.stringify({ want, uid: m.uid, me: m.me, sender: m.sender, ts: m.ts }))}" aria-label="${tr('Lihat foto')}">${picHtml(want, tr('Foto'))}<span>${tr('Memuat foto')}</span></button>`;
// Yang di bawah file: kemajuannya, atau tombol untuk menyimpannya ke HP.
function saveHtml(m) {
  if (saving.has(m.uid)) return `<progress max="1" value="${saving.get(m.uid)}" data-part="${esc(m.uid)}"></progress>`;
  return `<button class="btn mini ${m.file.state === 'taken' ? 'quiet' : ''}" data-act="save" data-id="${esc(m.uid)}">${m.file.state === 'taken' ? tr('Simpan lagi') : tr('Simpan ke HP')}</button>`;
}
// Di chat dengan orang lain: menerima, menolak, membatalkan, atau menyimpannya ke HP.
function fileButtons(m, picture) {
  if (saving.has(m.uid)) return saveHtml(m);
  if (picture) return '';
  const btn = (act, label, quiet = true) => `<button class="btn mini ${quiet ? 'quiet' : ''}" data-act="${act}" data-id="${esc(m.uid)}">${label}</button>`;
  const { state: s } = m.file;
  if (s === 'offer' && !m.me) return `<div class="two">${btn('accept', tr('Terima'), false)}${btn('cancel', tr('Tolak'))}</div>`;
  if (['offer', 'active', 'paused'].includes(s)) return btn('cancel', tr('Batalkan'));
  return s === 'done' && !m.me && !isVoice(m.text) ? btn('save', tr('Simpan ke HP')) : '';
}
function ownStatus(m) {
  if (!m.file) return tr('✓ Terkirim');
  return { active: tr('Mengirim'), done: tr('✓ Tersimpan di PC'), cancelled: tr('Dibatalkan'), failed: tr('Gagal') }[m.file.state] ?? '';
}
function messageHtml(p, m, prev) {
  if (m.status === 'note') return `<p class="day">${esc(trPc(m.text))}</p>`;
  const from = m.sender || p.id;
  const own = isOwn(p.id);
  const mine = own ? !m.me : m.me;
  const gif = !m.gone && !m.file && m.text.match(GIF)?.[1];
  const foto = !m.gone && !m.file && m.text.match(FOTO)?.[1];
  const picture = !m.gone && m.file && isImage(m.text) && (m.me || m.file.state === 'done') && m.file.size <= 25 * 1024 * 1024;
  let body;
  if (m.gone) body = `<p class="gone">${tr('Pesan ini dihapus')}</p>`;
  else if (gif) body = `<div class="shot gif">${picHtml({ do: 'media', hash: gif, from }, 'GIF')}<span>GIF</span></div>`;
  else if (foto) body = shot({ do: 'media', hash: foto, from }, m);
  else if (picture) body = shot({ do: 'picture', chat: p.id, uid: m.uid, me: m.me }, m);
  else if (m.file) body = `<div class="file"><span>${icon('file')}</span><div><strong>${esc(isVoice(m.text) ? tr('Pesan suara') : m.text)}</strong><small>${size(m.file.size)}${!own && fileText(m) ? ` · ${fileText(m)}` : ''}</small></div></div>`;
  else if (m.text === PING) body = '<p class="ping">PING!!!</p>';
  else body = `${m.card ? siteHtml(m.card, m.me || own ? state.me.id : from) : ''}<p>${linked(trHead(m.text))}</p>`;
  if (own && m.me && m.file && !m.gone) body += saveHtml(m);
  else if (m.file && !m.gone && (!own || saving.has(m.uid))) body += fileButtons(m, picture);
  const named = p.members && !m.me && (prev?.sender !== m.sender || prev?.status === 'note');
  const by = new Map();
  for (const [, e] of m.reacts ?? []) by.set(e, (by.get(e) ?? 0) + 1);
  return `<div class="msg ${mine ? 'me' : ''} ${gif || foto || picture ? 'pic' : ''} ${m.card && !m.gone ? 'has-site' : ''} ${by.size ? 'reacted' : ''}" data-act="menu" data-id="${esc(m.uid)}">
    <button class="more" data-act="menu" data-id="${esc(m.uid)}" aria-label="${tr('Menu pesan')}">${icon('more')}</button>
    ${named ? `<strong class="from from${tone(m.sender)}">${esc(nameIn(p.id, m.sender))}</strong>` : ''}${m.urgent && !m.gone ? `<b class="tag">${tr('Penting')}</b>` : ''}
    ${m.re && !m.gone ? `<button class="quote" data-act="${m.re.uid === 'lagu' ? 'menu' : 'toQuoted'}" data-id="${esc(m.re.uid === 'lagu' ? m.uid : m.re.uid)}"><b>${m.re.uid === 'lagu' ? tr('Lagu yang didengar {}', esc(nameIn(p.id, m.re.from))) : esc(nameIn(p.id, m.re.from))}</b><span>${esc(m.re.uid === 'lagu' ? m.re.text : trShort(m.re.text))}</span></button>` : ''}${body}
    <span class="meta">${own && m.me ? `${tr('Dari PC')} · ` : ''}${hour(m.ts)}${m.edited ? ` · ${tr('diedit')}` : ''}${mine && !m.gone ? ` · ${own ? ownStatus(m) : statusOf(p, m)}` : ''}</span>
    ${by.size ? `<span class="reacts">${[...by].map(([e, n]) => `<span>${esc(e)}${n > 1 ? ` ${n}` : ''}</span>`).join('')}</span>` : ''}</div>`;
}
function messagesHtml(p) {
  let last = 0;
  const jobs = sending.filter((s) => s.chat === p.id);
  // Yang sedang dikirim HP ini sudah tampil di bawah, lengkap dengan kemajuannya.
  const all = isOwn(p.id) && jobs.length ? state.messages.filter((m) => m.me || m.file?.state !== 'active') : state.messages;
  const list = all.map((m, i) => {
    const label = sameDay(m.ts, last) ? '' : `<p class="day">${day(m.ts)}</p>`;
    last = m.ts;
    return label + messageHtml(p, m, label ? null : all[i - 1]);
  });
  const mine = jobs.map((s) => (s.url ? `<div class="msg me pic"><div class="shot"><img src="${s.url}" alt="${tr('Foto')}"></div><progress max="1" value="${s.part}" data-part="${s.no}"></progress><span class="meta">${tr('Mengirim')}</span></div>`
    : `<div class="msg me"><div class="file"><span>${icon('file')}</span><div><strong>${esc(s.name)}</strong><small>${size(s.size)} · ${tr('Biarkan halaman ini terbuka')}</small></div></div><progress max="1" value="${s.part}" data-part="${s.no}"></progress>
      <span class="meta">${tr('Mengirim')} · <button class="stop" data-act="stopFile" data-id="${s.no}">${tr('Batalkan')}</button></span></div>`));
  if (typingIn(p.id).length) mine.push(`<div class="msg" role="status" aria-label="${tr('Sedang mengetik')}"><div class="dots"><i></i><i></i><i></i></div></div>`);
  return [...list, ...mine].join('') || `<p class="day">${isOwn(p.id) ? tr('Belum ada apa-apa di sini. Kirim catatan, foto, atau file ke PC.') : tr('Belum ada pesan. Kirim pesan pertama.')}</p>`;
}

const center = (ic, title, text, more = '') => `<main class="center">${icon(ic)}<h1>${title}</h1><p>${text}</p>${more}</main>`;
// Ikon Layar Utama tidak bisa dibuka lewat kode QR: kamera iPhone selalu membuka Safari.
const paste = (title, text) => center('phone', title, tr('{}. Buka LAN Messenger di Safari, buka <b>Pengaturan</b>, tekan <b>Pasang di Layar Utama</b>, lalu <b>Salin kode</b>. Kembali ke sini dan tempel kodenya.', text),
  `<form id="code"><label for="code-text">${tr('Kode dari Safari')}</label><input id="code-text" required autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="${tr('Tekan lama, lalu Tempel')}"><button class="btn">${tr('Hubungkan')}</button></form>`);
const GATES = {
  load: () => center('phone', 'LAN Messenger', tr('Menghubungi PC Anda')),
  meet: () => center('phone', tr('Hubungkan ke {}', esc(invite.pc)), tr('HP ini bisa membaca chat dan mengirim atas nama {}.', esc(invite.me)),
    `<form id="join"><label for="phone-name">${tr('Nama HP ini')}</label><input id="phone-name" maxlength="40" required autocomplete="off" value="${/iPhone/.test(navigator.userAgent) ? 'iPhone' : /iPad/.test(navigator.userAgent) ? 'iPad' : tr('HP Android')} ${esc(invite.me)}"><button class="btn">${tr('Hubungkan')}</button></form>
     <p><small>${tr('Cocokkan kode ini dengan yang tampil di PC')}</small></p><p class="code">${esc(invite.code)}</p>`),
  old: () => (navigator.standalone ? paste(tr('Kode itu sudah tidak berlaku'), tr('Salin kode yang baru')) : center('phone', tr('Kode QR sudah tidak berlaku'), tr('Buka lagi menu HP di LAN Messenger PC, lalu pindai kode QR yang baru.'))),
  none: () => (navigator.standalone ? paste(tr('Satu langkah lagi'), tr('Ikon ini perlu kode dari Safari')) : center('phone', tr('HP ini belum terhubung'), tr('Di LAN Messenger PC, buka menu HP. Pindai kode QR yang muncul dengan kamera HP.'))),
  cut: () => (navigator.standalone ? paste(tr('HP ini sudah diputuskan'), tr('Pindai dulu kode QR dari menu HP di PC')) : center('phone', tr('HP ini sudah diputuskan'), tr('Untuk menghubungkan lagi, buka menu HP di LAN Messenger PC, lalu pindai kode QR yang muncul dengan kamera HP.'))),
  lost: () => center('nowifi', tr('PC tidak terjangkau'), tr('Pastikan PC menyala, LAN Messenger terbuka, dan HP ini memakai WiFi yang sama.'), `<button class="btn" data-act="retry">${tr('Coba lagi')}</button><p><small>${tr('Mencoba lagi sendiri tiap beberapa detik')}</small></p>`),
};

const shown = new WeakMap();
function put(el, html) {
  if (!el || shown.get(el) === html) return false;
  shown.set(el, html);
  el.innerHTML = html;
  watchPics(el);
  return true;
}
const net = () => `<div class="link ${state.online ? '' : 'off'}" id="net"><i class="dot"></i>${state.online ? tr('Terhubung ke {}', esc(me?.pc)) : tr('PC tidak terjangkau. Mencoba lagi')}</div>`;
let screen = '';
const drafts = {};
const over = {}; // percakapan -> pesan yang sedang dibalas atau diedit: { uid, edit }
const msg = (uid) => state.messages.find((m) => m.uid === uid);
function draw() {
  const now = state.gate || (state.chat ? `${state.info ? 'info' : 'chat'}:${state.chat}` : state.page);
  const p = state.chat && chatWith(state.chat);
  if (state.gate) {
    if (screen !== now) put($('#app'), GATES[state.gate]());
  } else if (state.chat && !p) {
    Object.assign(state, { chat: null, info: false });
    return draw();
  } else if (p && state.info) {
    if (screen !== now) {
      $('#app').innerHTML = `<header class="top">${iconBtn('back', 'back', tr('Kembali'))}<div class="grow"><h1>${tr('Info grup')}</h1></div></header><div class="body last" id="info"></div>`;
      shown.delete($('#app'));
    }
    put($('#info'), infoHtml(p));
  } else if (p) {
    if (screen !== now) {
      $('#app').innerHTML = `<header class="top" id="head"></header><div class="body msgs" id="msgs"></div><div id="foot"></div>`;
      shown.delete($('#app'));
    }
    const about = isOwn(p.id) ? tr('Terhubung ke {}', me.pc) : typingIn(p.id).length ? tr('sedang mengetik') : p.members ? tr('{} anggota', p.members.length) : p.song ? `♪ ${p.song}` : p.online ? tr('Online di {}', p.pc) : 'Offline';
    put($('#head'), `${iconBtn('back', 'back', tr('Kembali'))}${avatar(p)}<div class="grow"><strong>${esc(p.name)}</strong><small>${esc(state.online ? about : tr('PC tidak terjangkau'))}</small></div>${p.members ? iconBtn('info', 'info', tr('Info grup')) : ''}${iconBtn('chatMenu', 'more', tr('Menu chat'))}`);
    const box = $('#msgs');
    const end = screen !== now || box.scrollHeight - box.scrollTop - box.clientHeight < 90;
    if (put(box, messagesHtml(p)) && end) toEnd();
    // Kolom ketik tidak digambar ulang, supaya tulisan dan keyboard tidak hilang.
    if (put($('#foot'), !inside(p) ? `<p class="no-write">${tr('Anda bukan anggota lagi')}</p>`
      : `<div class="over" id="over" hidden></div><div class="ahead" id="ahead" hidden></div><form class="write" id="write">${iconBtn('attach', 'plus', tr('Kirim foto atau file'))}<textarea id="text" rows="1" maxlength="4000" placeholder="${isOwn(p.id) ? tr('Tulis pesan untuk diri sendiri') : tr('Tulis pesan')}" aria-label="${tr('Tulis pesan')}" enterkeyhint="enter"></textarea>${iconBtn('', 'send', tr('Kirim'), 'send', 'submit')}</form>`) && $('#text')) {
      $('#text').value = drafts[p.id] ?? '';
      grow($('#text'));
      checkLink(0);
    }
    drawOver(p);
  } else {
    if (screen !== now) {
      const top = (title, more = '') => `<header class="top"><div class="grow"><h1>${title}</h1></div>${more}</header>`;
      const pages = {
        chat: () => `${top('Chat', iconBtn('announce', 'horn', tr('Kirim pengumuman')) + iconBtn('newGroup', 'newGroup', tr('Buat grup')))}<div class="body"><input class="find" type="search" id="find" placeholder="${tr('Cari nama')}" aria-label="${tr('Cari nama')}" autocomplete="off" value="${esc(state.q)}"><div id="list"></div></div><div id="link"></div>`,
        people: () => `${top(tr('Kontak'))}<div class="body" id="people"></div>`,
        settings: () => `${top(tr('Pengaturan'))}<div class="body" id="settings"></div>`,
      };
      $('#app').innerHTML = `${pages[state.page]()}<nav class="tabs" id="tabs" aria-label="Menu"></nav>`;
      shown.delete($('#app'));
    }
    put($('#list'), listHtml());
    put($('#link'), net());
    if (state.page === 'people') put($('#people'), peopleHtml());
    if (state.page === 'settings') put($('#settings'), settingsHtml());
    put($('#tabs'), tabsHtml());
  }
  screen = now;
  const unread = unreadAll();
  document.title = unread && !state.gate ? `(${unread}) LAN Messenger` : 'LAN Messenger';
}
// Yang sedang dibalas atau diedit, di atas kolom ketik.
function drawOver(p) {
  const bar = $('#over');
  const o = over[p.id];
  if (!bar) return;
  const m = o && msg(o.uid);
  // Pesannya baru saja dihapus.
  if (o && state.messages.length && (!m || m.gone)) return stopOver(p.id);
  const box = $('#msgs');
  const end = box.scrollHeight - box.scrollTop - box.clientHeight < 90;
  const mine = m && (isOwn(p.id) || m.me);
  bar.hidden = !m;
  put(bar, m ? `<div class="quote"><b>${o.edit ? tr('Mengedit pesan') : tr('Membalas {}', esc(mine ? tr('pesan Anda') : nameIn(p.id, m.sender || p.id)))}</b><span>${esc(brief(m))}</span></div>${iconBtn('unover', 'cross', o.edit ? tr('Batal mengedit') : tr('Batal membalas'))}` : '');
  if (end) toEnd();
}
function stopOver(chat) {
  const edit = over[chat]?.edit;
  delete over[chat];
  if (state.chat !== chat || !$('#text')) return;
  if (edit) { $('#text').value = drafts[chat] ?? ''; grow($('#text')); checkLink(0); }
  drawOver(chatWith(chat));
}
// Pratinjau link yang sedang ditulis, di atas kolom ketik. Diambil oleh PC, bukan HP.
let ahead = { url: '', card: null };
const cuts = {}; // percakapan -> link yang dikirim tanpa kartu
let aheadTimer;
const linkNow = () => ($('#text') && !over[state.chat]?.edit ? firstLink($('#text').value) : '');
function drawAhead() {
  const bar = $('#ahead');
  if (!bar) return;
  const { card } = ahead;
  const show = !!card && ahead.url === linkNow() && cuts[state.chat] !== ahead.url;
  const box = $('#msgs');
  const end = box.scrollHeight - box.scrollTop - box.clientHeight < 90;
  bar.hidden = !show;
  if (put(bar, show ? `${card.image ? `<span class="no-pic">${picHtml({ do: 'media', hash: card.image, from: state.me.id }, '')}</span>` : `<span class="no-pic">${icon('link')}</span>`}
    <div class="grow"><strong>${esc(card.title)}</strong><small>${esc(siteName(card.url))}</small></div>${iconBtn('cutCard', 'cross', tr('Kirim tanpa pratinjau'))}` : '')) watchPics(bar);
  if (end) toEnd();
}
function checkLink(wait = 500) {
  const url = linkNow();
  if (!url) delete cuts[state.chat];
  if (url !== ahead.url) {
    ahead = { url, card: null };
    clearTimeout(aheadTimer);
    if (url) {
      aheadTimer = setTimeout(async () => {
        const card = await ask({ do: 'card', text: url }, undefined, { wait: 40000 }).catch(() => null);
        if (ahead.url !== url) return;
        ahead.card = card;
        drawAhead();
      }, wait);
    }
  }
  drawAhead();
}
function toEnd() { const b = $('#msgs'); if (b) b.scrollTop = b.scrollHeight; }
function grow(t) { t.style.height = 'auto'; t.style.height = `${Math.min(132, t.scrollHeight + 2)}px`; }

let toastTimer;
function toast(text) {
  $('#toast').textContent = trPc(text?.message ?? text);
  $('#toast').classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('#toast').classList.remove('show'), 4000);
}
const oops = (e) => { if (e instanceof Cut) return gate('cut'); console.warn(e); toast(e); };
function gate(name) { closeAll(); state.gate = name; screen = ''; draw(); }

/* ---------- Foto di chat ---------- */
// Diminta hanya saat terlihat, dua sekaligus, dan yang lama dilepas supaya memori HP tidak penuh.
const pics = new Map(); // permintaan (JSON) -> alamat blob, atau true selama diminta
const MAX_PICS = 60;
let loading = 0;
const queue = [];
const seen = new IntersectionObserver((list) => {
  for (const { isIntersecting, target } of list) if (isIntersecting) { seen.unobserve(target); wantPic(target.dataset.pic); }
}, { rootMargin: '300px' });
// Tingginya baru diketahui setelah dimuat. Yang sedang melihat pesan terakhir tetap di bawah.
function showPic(img, url, end) {
  if (end) img.addEventListener('load', toEnd, { once: true });
  img.src = url;
}
// Gambar yang belum ada isinya disembunyikan, jadi yang diamati adalah tempatnya.
function watchPics(el) {
  const box = $('#msgs');
  const end = box && box.scrollHeight - box.scrollTop - box.clientHeight < 90;
  for (const img of el.querySelectorAll('img[data-pic]:not([src])')) {
    const url = pics.get(img.dataset.pic);
    if (typeof url === 'string') showPic(img, url, end);
    else {
      img.parentElement.dataset.pic = img.dataset.pic;
      seen.observe(img.parentElement);
    }
  }
}
function wantPic(key) {
  if (pics.has(key)) return;
  pics.set(key, true);
  queue.push(key);
  nextPic();
}
async function nextPic() {
  if (loading >= 2 || !queue.length) return;
  loading++;
  const key = queue.shift();
  try {
    const { kind, data } = await ask(JSON.parse(key), undefined, { wait: 90000 });
    const url = URL.createObjectURL(new Blob([data], { type: kind }));
    pics.set(key, url);
    const box = $('#msgs');
    const end = box && box.scrollHeight - box.scrollTop - box.clientHeight < 90;
    for (const img of document.querySelectorAll('img[data-pic]')) if (img.dataset.pic === key) showPic(img, url, end);
    freePics();
  } catch (e) {
    // Belum ada di PC, atau jaringan putus: dicoba lagi saat ada kabar baru.
    pics.delete(key);
    if (e instanceof Cut) gate('cut');
  } finally {
    loading--;
    nextPic();
  }
}
function freePics() {
  const used = new Set([...document.querySelectorAll('img[data-pic]')].map((i) => i.dataset.pic));
  for (const [key, url] of pics) {
    if (pics.size <= MAX_PICS) return;
    if (typeof url === 'string' && !used.has(key)) { URL.revokeObjectURL(url); pics.delete(key); }
  }
}

/* ---------- Kabar dari PC ---------- */
let seq = -1;
let data = -1;
let running = false;
async function refresh() {
  const chat = state.chat;
  const [all, messages] = await Promise.all([ask({ do: 'all' }), chat ? ask({ do: 'messages', chat }) : []]);
  const before = chats().reduce((n, p) => n + p.order, 0);
  // Yang baru di chat diri sendiri adalah kiriman dari PC. Hanya HP ini yang tahu sudah melihatnya atau belum.
  localStorage.own ??= all.own.order;
  all.own.unread = all.own.last?.me && all.own.order > Number(localStorage.own) ? 1 : 0;
  all.own.name = all.own.name.replace(/ \((?:Anda|You)\)$/, ` ${tr('(Anda)')}`);
  Object.assign(state, { own: all.own, people: all.people, groups: all.groups, me: all.me });
  if (me.pc !== all.pc) { me.pc = all.pc; localStorage.hp = JSON.stringify(me); }
  if (chat === state.chat) state.messages = messages;
  if (['load', 'lost'].includes(state.gate)) state.gate = '';
  draw();
  watchPics($('#app'));
  if (before && chats().reduce((n, p) => n + p.order, 0) > before && chats().some((p) => p.unread && !p.muted && p.id !== state.chat)) beep();
  markRead();
}
function markRead() {
  if (!state.chat || state.info || document.hidden || !chatWith(state.chat)?.unread) return;
  if (isOwn(state.chat)) {
    localStorage.own = state.own.order;
    state.own.unread = 0;
    draw();
  } else ask({ do: 'read', chat: state.chat }).catch(() => {});
}
// Berjalan selama halaman terbuka. PC menjawab begitu ada yang berubah, atau setelah 25 detik.
async function run() {
  if (running || !me) return;
  running = true;
  let fails = 0;
  while (me && state.gate !== 'cut') {
    try {
      const news = await ask({ do: 'wait', seq }, undefined, { wait: 32000 });
      const back = !state.online || state.gate;
      Object.assign(state, { online: true, typing: news.typing });
      if (news.data !== data || back) await refresh(); else draw();
      ({ seq, data } = news);
      fails = 0;
      if (news.typing.length) setTimeout(() => { state.typing = []; if (!state.gate) draw(); }, 7500);
    } catch (e) {
      if (e instanceof Cut) { gate('cut'); break; }
      // Satu kegagalan biasa terjadi saat HP baru bangun.
      if (++fails > 1) {
        state.online = false;
        if (state.gate === 'load') gate('lost'); else if (!state.gate) draw();
      }
      await new Promise((r) => { retry = r; setTimeout(r, Math.min(1000 * fails, 5000)); });
    }
  }
  running = false;
}
let retry = () => {};
document.addEventListener('visibilitychange', () => { if (!document.hidden) { retry(); markRead(); } });

// Bunyi pendek. Browser baru mengizinkannya setelah layar pernah diketuk.
let sound;
document.addEventListener('pointerup', () => { sound ??= new (window.AudioContext ?? window.webkitAudioContext)(); sound.resume?.(); }, { once: true });
function beep() {
  if (!sound || sound.state !== 'running' || localStorage.sound === 'off') return;
  const [o, g, t] = [sound.createOscillator(), sound.createGain(), sound.currentTime];
  o.frequency.setValueAtTime(880, t);
  o.frequency.setValueAtTime(1175, t + 0.09);
  g.gain.setValueAtTime(0.12, t);
  g.gain.exponentialRampToValueAtTime(0.001, t + 0.35);
  o.connect(g).connect(sound.destination);
  o.start(t);
  o.stop(t + 0.36);
}

/* ---------- Mengirim foto ---------- */
let picked = []; // { file, url, kind: 'foto' | 'video' | 'file', camera }
let current = 0;
const MAX_PHOTO = 25 * 1024 * 1024;
function pick(files, from) {
  picked.push(...files.map((file) => {
    const kind = from === 'files' ? 'file' : file.type.startsWith('video/') || isVideo(file.name) ? 'video' : 'foto';
    return { file, kind, camera: from === 'camera', url: kind === 'file' ? '' : URL.createObjectURL(file) };
  }));
  closeSheet();
  if (picked.length) drawPicked();
}
function drawPicked() {
  const text = $('#caption')?.value ?? '';
  current = Math.min(current, picked.length - 1);
  const now = picked[current];
  const kinds = ['foto', 'video', 'file'].filter((k) => picked.some((p) => p.kind === k)).map((k) => tr(k, picked.filter((p) => p.kind === k).length));
  const kind = kinds.length > 1 ? tr('{} dan {}', kinds.slice(0, -1).join(', '), kinds.at(-1)) : kinds[0];
  // #t: tanpa itu iPhone tidak menampilkan gambar pertamanya.
  const video = (p, more) => `<video src="${p.url}#t=0.001" preload="metadata" playsinline ${more}></video>`;
  // Hasil kamera halaman web tidak masuk ke galeri, dan halaman tidak boleh menyimpannya sendiri.
  // Safari selalu mengubah video dari galeri menjadi lebih kecil, dan halaman tidak bisa mencegahnya.
  const small = now.kind === 'video' && IPHONE ? `<p class="keep">${tr('{}. iPhone mengecilkan video dari Galeri. Untuk ukuran asli, simpan dulu ke aplikasi File, lalu kirim lewat tombol File.', size(now.file.size))}</p>` : '';
  const keep = !now.camera ? small : `<p class="keep">${now.kind === 'video' ? `${tr('Belum tersimpan di HP.')} <a href="${now.url}" download="${esc(videoName(now.file))}">${tr('Simpan ke File')}</a>` : tr('Belum tersimpan di galeri. Tekan lama fotonya untuk menyimpan.')}</p>`;
  openFull(`<div class="bar">${iconBtn('dropAll', 'cross', tr('Batal'))}<div class="grow"><strong>${tr('{} ke {}', picked.length > 1 ? `${picked.length} ${kind}` : tr('Kirim {}', kind), esc(chatWith(state.chat)?.name))}</strong></div>${iconBtn('dropOne', 'trash', tr('Buang {} ini', tr(now.kind, 1)))}</div>
    <div class="see">${now.kind === 'file' ? `<div class="paper">${icon('file')}<strong>${esc(now.file.name)}</strong><small>${size(now.file.size)}</small></div>` : now.kind === 'video' ? video(now, `controls aria-label="Video ${current + 1}"`) : `<img src="${now.url}" alt="${tr('Foto {}', current + 1)}">`}</div>
    ${keep}<div class="thumbs">${picked.map((p, i) => `<button type="button" data-act="show" data-id="${i}" aria-pressed="${i === current}" aria-label="${tr(p.kind, 1)} ${i + 1}">${p.kind === 'file' ? icon('file') : p.kind === 'video' ? `${video(p, 'muted')}<svg class="play" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4v16l13-8z"/></svg>` : `<img src="${p.url}" alt="">`}</button>`).join('')}<button type="button" data-act="${now.kind === 'file' ? 'files' : 'gallery'}" aria-label="${tr('Tambah')}">${icon('plus')}</button></div>
    <form id="photos"><textarea id="caption" rows="1" maxlength="4000" placeholder="${tr('Tambah keterangan')}" aria-label="${tr('Keterangan')}"></textarea>${iconBtn('', 'send', tr('Kirim'), 'send', 'submit')}</form>`);
  $('#caption').value = text;
}
// JPEG, PNG, GIF, dan WebP dikirim apa adanya. Format lain (HEIC) diubah dulu ke JPEG.
async function ready({ file, url }) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const known = (bytes[0] === 0xff && bytes[1] === 0xd8) || (bytes[0] === 0x89 && bytes[1] === 0x50) || (bytes[0] === 0x47 && bytes[1] === 0x49) || (bytes[0] === 0x52 && bytes[8] === 0x57);
  // GIF yang dikecilkan berhenti bergerak.
  const small = localStorage.photo === 'small' && bytes[0] !== 0x47;
  if (known && bytes.length <= MAX_PHOTO && !small) return bytes;
  const img = await opened(url, file.name);
  const scale = Math.min(1, (small ? 1600 : 4096) / Math.max(img.naturalWidth, img.naturalHeight));
  const c = Object.assign(document.createElement('canvas'), { width: Math.round(img.naturalWidth * scale), height: Math.round(img.naturalHeight * scale) });
  const jpeg = await toJpeg(c, (g) => g.drawImage(img, 0, 0, c.width, c.height), small ? 0.82 : 0.92);
  return known && bytes.length <= Math.min(jpeg.length, MAX_PHOTO) ? bytes : jpeg;
}
async function opened(url, name) {
  const img = new Image();
  img.src = url;
  try { await img.decode(); } catch { throw new Error(tr('{} tidak bisa dibuka sebagai foto.', name)); }
  return img;
}
async function toJpeg(canvas, paint, quality) {
  const g = canvas.getContext('2d');
  g.fillStyle = '#fff';
  g.fillRect(0, 0, canvas.width, canvas.height);
  g.imageSmoothingQuality = 'high';
  paint(g);
  const blob = await new Promise((r) => { canvas.toBlob(r, 'image/jpeg', quality); });
  if (!blob) throw new Error(tr('Foto ini tidak bisa diubah menjadi JPEG.'));
  return new Uint8Array(await blob.arrayBuffer());
}
// Foto grup: kotak di tengah, 320 x 320, seperti di PC.
async function setFace(chat, file) {
  const url = URL.createObjectURL(file);
  try {
    const img = await opened(url, file.name);
    const side = Math.min(img.naturalWidth, img.naturalHeight);
    const c = Object.assign(document.createElement('canvas'), { width: 320, height: 320 });
    const data = await toJpeg(c, (g) => g.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, 320, 320), 0.88);
    await ask({ do: 'groupPhoto', chat }, data);
  } finally { URL.revokeObjectURL(url); }
}
const stamp = () => new Date().toLocaleString('sv-SE').replaceAll(':', '.');
// Kamera iPhone memberi nama umum, misalnya image.mov atau trim.<kode>.MOV.
const videoName = ({ name }) => (/^(image|video|trim\..*)\.\w+$/i.test(name) ? `Video ${stamp()}${name.slice(name.lastIndexOf('.'))}` : name);
const fileJob = (chat, file) => ({ chat, file, name: videoName(file), size: file.size, part: 0, no: hex(random(12)) });
// `re`: pesan yang dibalas. Hanya kiriman pertama di grup yang membawanya; selain itu keterangannya.
async function sendPicked(chat, list, text, re) {
  const group = !!chatWith(chat)?.members;
  list.filter((p) => p.kind === 'video').forEach((p) => URL.revokeObjectURL(p.url));
  const jobs = list.map((p) => (p.kind === 'foto' ? { ...p, chat, part: 0, no: hex(random(6)) } : { ...fileJob(chat, p.file), whole: true }));
  if (group) jobs[0].re = re;
  sending.push(...jobs);
  draw();
  toEnd();
  let sent = 0;
  let failed = 0;
  for (const j of jobs) {
    try {
      if (j.stop) continue;
      if (j.whole) { await sendParts(j, j.file, j.name); sent += j.stop ? 0 : 1; continue; }
      const bytes = await ready(j);
      // Kamera iPhone selalu memberi nama image.jpg.
      const name = !j.file.name || /^image\.\w+$/i.test(j.file.name) ? `Foto ${stamp()}.jpg` : j.file.name;
      if (isOwn(chat)) await sendParts(j, new Blob([bytes]), name.replace(/\.hei[cf]$/i, '.jpg'));
      else await sendOnce({ do: 'photo', chat, name, re: j.re }, bytes, { wait: 300000, onSent: (part) => { j.part = part; moved(j.no, part); } });
      sent++;
    } catch (e) {
      if (!j.stop) { failed++; oops(e); }
    } finally {
      if (sending.includes(j)) sending.splice(sending.indexOf(j), 1);
      if (me && !state.gate) await refresh().catch(() => draw());
      if (j.url) URL.revokeObjectURL(j.url);
    }
  }
  // Keterangan menyusul kirimannya, seperti di PC. Jika semuanya gagal, tulisannya kembali ke kolom ketik.
  if (text && sent) await sendOnce({ do: 'send', chat, text, re: group ? null : re });
  else if (text && failed) giveBack(chat, text);
  if (failed && jobs.length > 1) toast(tr('{} dari {} gagal dikirim', failed, jobs.length));
}

function giveBack(chat, text) {
  drafts[chat] = [text, drafts[chat]].filter(Boolean).join('\n');
  if (state.chat === chat && $('#text') && !over[chat]?.edit) { $('#text').value = drafts[chat]; grow($('#text')); checkLink(0); }
}

/* ---------- File ---------- */
const PART = 2 * 1024 * 1024;
function moved(no, part) {
  const bar = $(`[data-part="${CSS.escape(no)}"]`);
  if (bar) bar.value = part;
}
const pause = (ms) => new Promise((r) => { setTimeout(r, ms); });
// Jaringan yang putus sebentar tidak menggagalkan file besar: potongan yang sama diulang selama semenit.
async function patient(work, stopped = () => false) {
  for (let i = 0; ; i++) {
    try { return await work(); } catch (e) {
      if (!(e instanceof Offline) || i >= 20 || stopped()) throw e;
      await pause(3000);
    }
  }
}
// Sepotong demi sepotong, jadi isi file besar tidak pernah berada di memori sekaligus.
async function sendParts(job, blob, name) {
  let done = 0;
  do {
    const bytes = new Uint8Array(await blob.slice(done, done + PART).arrayBuffer());
    const want = { do: 'file', chat: job.chat, re: job.re, no: job.no, name, size: blob.size, offset: done };
    done = await patient(() => ask(want, bytes, { wait: 60000, onSent: (part) => {
      job.part = (want.offset + bytes.length * part) / (blob.size || 1);
      moved(job.no, job.part);
    } }), () => job.stop);
    if (job.stop) return;
  } while (done < blob.size);
}
// Safari hanya boleh mulai mengunduh karena ketukan. Jika filenya lama datangnya, ketukannya diminta sekali lagi.
let savedUrl = '';
async function save(uid) {
  const m = state.messages.find((x) => x.uid === uid);
  if (!m || saving.has(uid)) return;
  const { chat } = state;
  saving.set(uid, 0);
  draw();
  const parts = [];
  try {
    for (let done = 0; done < m.file.size;) {
      const { data } = await patient(() => ask({ do: 'part', chat, uid, me: m.me, offset: done }, undefined, { wait: 60000 }));
      if (!data?.length) throw new Error(tr('File ini tidak terkirim utuh. Coba lagi.'));
      parts.push(new Blob([data]));
      done += data.length;
      saving.set(uid, done / m.file.size);
      moved(uid, done / m.file.size);
    }
  } finally {
    saving.delete(uid);
    if (!state.gate) draw();
  }
  if (savedUrl) URL.revokeObjectURL(savedUrl);
  savedUrl = URL.createObjectURL(new Blob(parts, { type: 'application/octet-stream' }));
  const link = Object.assign(document.createElement('a'), { href: savedUrl, download: m.text });
  if (navigator.userActivation?.isActive) {
    link.click();
    await taken(uid);
  } else {
    openSheet(`<h2>${tr('File siap disimpan')}</h2><p>${esc(m.text)}, ${size(m.file.size)}</p><a class="btn" data-act="taken" data-id="${esc(uid)}" href="${savedUrl}" download="${esc(m.text)}">${tr('Simpan ke HP')}</a><button class="btn quiet" data-act="closeSheet">${tr('Batal')}</button>`);
  }
}
async function taken(uid) {
  // Tautannya jangan hilang sebelum Safari sempat memakainya.
  await pause(300);
  closeSheet();
  await ask({ do: 'taken', uid });
}

/* ---------- Lembar dan layar penuh ---------- */
function openSheet(html) { $('#sheet').innerHTML = `<div role="dialog">${html}</div>`; $('#sheet').hidden = false; }
let homeLink = false; // alamat halaman sedang membawa kunci untuk ikon Layar Utama
function closeSheet() {
  $('#sheet').hidden = true; $('#sheet').innerHTML = '';
  if (homeLink) { homeLink = false; history.replaceState(history.state, '', location.pathname); }
}
function openFull(html) { $('#full').innerHTML = html; $('#full').hidden = false; }
function closeFull() { $('#full').hidden = true; $('#full').innerHTML = ''; }
function dropPicked() { picked.forEach((p) => URL.revokeObjectURL(p.url)); picked = []; current = 0; }
function closeAll() { closeSheet(); closeFull(); dropPicked(); }

/* ---------- Mengetuk ---------- */
let toldTyping = 0;
function tellTyping(on) {
  if (on ? Date.now() - toldTyping < 4000 : !toldTyping) return;
  toldTyping = on ? Date.now() : 0;
  if (!isOwn(state.chat) && !over[state.chat]?.edit) ask({ do: 'typing', chat: state.chat, on }).catch(() => {});
}
// Kamera Android hanya bisa foto atau video, jadi di sana tetap foto.
function choose(id, video) {
  $(id).accept = video ? 'image/*,video/*' : 'image/*';
  $(id).click();
}
const REACTIONS = ['👍', '❤️', '😂', '😮', '😢', '🙏'];
// navigator.clipboard tidak ada di alamat http.
function copy(text) {
  const t = Object.assign(document.createElement('textarea'), { value: text, readOnly: true, className: 'copy' });
  document.body.append(t);
  t.focus({ preventScroll: true });
  t.setSelectionRange(0, text.length);
  const done = document.execCommand('copy');
  t.remove();
  if (!done) throw new Error(tr('Tidak bisa disalin. Tekan lama teksnya, lalu pilih Salin.'));
}
const mute = (chat, on) => ask({ do: 'muteGroup', chat, on });
// Kembali ke daftar setelah chatnya dihapus. Riwayat halaman ikut mundur, dari info grup dua langkah.
function closeChat(chat) {
  if (state.chat === chat) { Object.assign(state, { chat: null, info: false, messages: [] }); draw(); }
  if (history.state?.chat === chat) history.go(history.state.info ? -2 : -1);
  refresh().catch(() => {});
}
const sure = (title, text, act, label, id = '') => `<h2>${title}</h2><p>${text}</p><button class="btn danger" data-act="${act}" data-id="${esc(id)}">${label}</button><button class="btn quiet" data-act="closeSheet">${tr('Batal')}</button>`;
async function removeMessage(uid, all) {
  closeSheet();
  await sendOnce({ do: 'delete', chat: state.chat, uid, all });
}
const ACTIONS = {
  '': () => {},
  open: async (id) => {
    Object.assign(state, { chat: id, info: false, messages: [] });
    // Tombol kembali di HP menutup percakapan, bukan halamannya.
    history.pushState({ chat: id }, '');
    draw();
    const messages = await ask({ do: 'messages', chat: id });
    if (state.chat !== id) return;
    state.messages = messages;
    draw();
    toEnd();
    markRead();
  },
  back: () => history.back(),
  page: (id) => { state.page = id; draw(); },
  /* Grup, pengumuman, dan hapus chat */
  info: () => {
    closeSheet();
    state.info = true;
    history.pushState({ chat: state.chat, info: true }, '');
    draw();
  },
  chatMenu: () => {
    const p = chatWith(state.chat);
    const item = (act, ic, label, cls = '') => `<button class="item ${cls}" data-act="${act}">${icon(ic)}${label}</button>`;
    openSheet(`${p.members ? item('info', 'info', tr('Info grup')) : ''}${p.members && inside(p) ? item('mute', 'mute', p.muted ? tr('Bunyikan lagi') : tr('Bisukan')) : ''}${item('askDeleteChat', 'trash', tr('Hapus chat'), 'bad')}`);
  },
  mute: async () => {
    const g = chatWith(state.chat);
    closeSheet();
    await mute(g.id, !g.muted);
    toast(g.muted ? tr('Grup berbunyi lagi') : tr('Grup dibisukan'));
  },
  askDeleteChat: () => {
    const p = chatWith(state.chat);
    const note = isOwn(p.id) ? tr('Catatan dan pesannya hilang di HP dan PC Anda, dan tidak bisa dikembalikan. File yang sudah tersimpan tidak ikut terhapus.')
      : tr('Semua pesannya hilang di HP dan PC Anda, dan tidak bisa dikembalikan. {} Chat di PC lain dan file yang sudah tersimpan tidak ikut terhapus.', !p.members ? tr('Kontaknya tetap ada.') : inside(p) ? tr('Anda tetap menjadi anggota grup.') : tr('Grupnya juga hilang dari daftar.'));
    openSheet(sure(isOwn(p.id) ? tr('Hapus semua isi chat ini?') : tr('Hapus chat dengan {}?', esc(p.name)), note, 'deleteChat', tr('Hapus chat')));
  },
  deleteChat: async () => {
    const { chat } = state;
    closeSheet();
    await sendOnce({ do: 'deleteChat', chat });
    delete drafts[chat];
    delete over[chat];
    closeChat(chat);
    toast(tr('Chat dihapus'));
  },
  newGroup: () => {
    if (!state.people.length) return toast(tr('Belum ada orang lain di jaringan ini.'));
    openSheet(`<form id="group"><h2>${tr('Buat grup')}</h2><input id="group-name" maxlength="40" required autocomplete="off" aria-label="${tr('Nama grup')}" placeholder="${tr('Nama grup, contoh: Tim Gudang')}"><h3>${tr('Pilih anggota')}</h3>${pickHtml(state.people)}<div class="low"><button class="btn">${tr('Buat grup')}</button></div></form>`);
  },
  askAdd: () => openSheet(`<form id="members"><h2>${tr('Tambah anggota')}</h2>${pickHtml(outsiders(chatWith(state.chat)))}<div class="low"><button class="btn">${tr('Tambahkan')}</button></div></form>`),
  askRename: () => openSheet(`<form id="rename"><h2>${tr('Ganti nama grup')}</h2><input id="group-name" maxlength="40" required autocomplete="off" aria-label="${tr('Nama grup')}" value="${esc(chatWith(state.chat).name)}"><button class="btn">${tr('Simpan')}</button><button type="button" class="btn quiet" data-act="closeSheet">${tr('Batal')}</button></form>`),
  pickFace: () => $('#face').click(),
  dropFace: () => ask({ do: 'groupPhoto', chat: state.chat }),
  askRemove: (id) => openSheet(sure(tr('Keluarkan {}?', esc(nameIn(state.chat, id))), tr('Orang ini tidak menerima pesan baru dari grup lagi. Riwayat yang sudah diterimanya tetap ada.'), 'removeMember', tr('Keluarkan'), id)),
  removeMember: async (member) => {
    closeSheet();
    await sendOnce({ do: 'removeMember', chat: state.chat, member });
  },
  askLeave: () => {
    const g = chatWith(state.chat);
    const on = inside(g);
    openSheet(sure(`${on ? tr('Keluar dari') : tr('Hapus')} ${esc(g.name)}?`, `${on ? tr('Anda tidak akan menerima pesan baru, dan grup ini hilang dari daftar chat di HP dan PC Anda.') : tr('Grup ini hilang dari daftar chat di HP dan PC Anda.')}${isBoss(g) && g.members.length > 1 ? ` ${tr('Pengelolaan grup diteruskan ke anggota lain.')}` : ''}`, 'leaveGroup', on ? tr('Keluar') : tr('Hapus')));
  },
  leaveGroup: async () => {
    const { chat } = state;
    closeSheet();
    await sendOnce({ do: 'leaveGroup', chat });
    closeChat(chat);
  },
  announce: async () => {
    if (!state.people.length) return toast(tr('Belum ada orang lain di jaringan ini.'));
    const old = await ask({ do: 'announces' });
    openSheet(`<form id="announce"><h2>${tr('Kirim pengumuman')}</h2><p>${tr('Masuk ke chat setiap orang, dan terlihat siapa yang sudah membaca.')}</p>
      <textarea id="announce-text" rows="3" maxlength="3900" required aria-label="${tr('Isi pengumuman')}" placeholder="${tr('Contoh: Besok kantor libur')}">${esc(drafts.announce)}</textarea>
      ${setRow(tr('Tandai penting'), tr('Tampil besar di PC sampai ditutup'), switchHtml('urgent', false))}
      <details><summary><strong>${tr('Penerima')}</strong><small id="whom">${tr('Semua orang')}</small></summary>${pickHtml(state.people, true)}</details>
      <div class="low"><button class="btn">${tr('Kirim ke {} orang', state.people.length)}</button></div></form>
      ${old.length ? `<h3>${tr('Sebelumnya')}</h3>${old.map(sentHtml).join('')}` : ''}`);
  },
  attach: () => openSheet(`<div class="tiles"><button data-act="camera">${icon('camera')}${tr('Kamera')}</button><button data-act="gallery">${icon('image')}${tr('Galeri')}</button><button data-act="files">${icon('file')}${tr('File')}</button></div>${IPHONE ? `<p class="note">${tr('Video besar: setelah centang ditekan, tunggu sampai iPhone selesai menyiapkannya. Bisa agak lama.')}</p>` : ''}`),
  /* Menu pesan */
  menu: (uid) => {
    const m = msg(uid);
    if (!m) return;
    closeFull();
    const p = chatWith(state.chat);
    const can = inside(p);
    const mine = isOwn(p.id) ? !m.me : m.me;
    const item = (act, ic, label, cls = '') => `<button class="item ${cls}" data-act="${act}" data-id="${esc(uid)}">${icon(ic)}${label}</button>`;
    const face = m.reacts?.find(([who]) => who === state.me.id)?.[1];
    const link = special(m) ? '' : firstLink(m.text);
    openSheet(m.gone ? item('askDelete', 'trash', tr('Hapus'), 'bad') : `
      ${can ? `<div class="faces">${REACTIONS.map((e) => `<button data-act="react" data-id="${esc(`${uid}/${e}`)}" aria-pressed="${e === face}" aria-label="${tr('Reaksi {}', e)}">${e}</button>`).join('')}</div>` : ''}
      ${link ? `<a class="item" data-act="goLink" ${toSite(link)}>${icon('browse')}${tr('Buka link')}</a><button class="item" data-act="copyLink" data-id="${esc(link)}">${icon('link')}${tr('Salin link')}</button>` : ''}
      ${can ? `${item('reply', 'reply', tr('Balas'))}` : ''}
      ${special(m) ? '' : item('copyText', 'copy', tr('Salin'))}${item('askForward', 'forward', tr('Teruskan'))}
      ${mine && can && !special(m) ? item('edit', 'pencil', 'Edit') : ''}
      ${m.file && (m.me || m.file.state === 'done') ? item('save', 'down', tr('Simpan ke HP')) : ''}
      ${item('askDelete', 'trash', tr('Hapus'), 'bad')}`);
  },
  react: async (id) => {
    const [uid, emoji] = id.split('/');
    closeSheet();
    const now = msg(uid)?.reacts?.find(([who]) => who === state.me.id)?.[1];
    await sendOnce({ do: 'react', chat: state.chat, uid, emoji: now === emoji ? '' : emoji });
  },
  reply: (uid) => {
    closeAll();
    stopOver(state.chat);
    over[state.chat] = { uid };
    drawOver(chatWith(state.chat));
    focusOn($('#text'));
  },
  edit: (uid) => {
    closeSheet();
    over[state.chat] = { uid, edit: true };
    drawOver(chatWith(state.chat));
    const t = $('#text');
    t.value = msg(uid)?.text ?? '';
    grow(t);
    focusOn(t);
  },
  unover: () => stopOver(state.chat),
  goLink: () => closeSheet(),
  copyLink: (url) => {
    closeSheet();
    copy(url);
    toast(tr('Link disalin'));
  },
  cutCard: () => {
    cuts[state.chat] = ahead.url;
    drawAhead();
    $('#text').focus();
  },
  copyText: (uid) => {
    const { text } = msg(uid);
    closeSheet();
    copy(text);
    toast(tr('Pesan disalin'));
  },
  askForward: (uid) => {
    closeAll();
    const list = [state.own, ...state.groups.filter(inside), ...state.people].filter((p) => p && p.id !== state.chat);
    openSheet(`<form id="forward" data-id="${esc(uid)}"><h2>${tr('Teruskan ke')}</h2>${pickHtml(list) || `<p>${tr('Belum ada percakapan lain.')}</p>`}<div class="low"><button class="btn">${tr('Teruskan')}</button></div></form>`);
  },
  askDelete: (uid) => {
    const m = msg(uid);
    if (!m) return closeSheet();
    const own = isOwn(state.chat);
    const all = m.me && !m.gone && !own && inside(chatWith(state.chat));
    openSheet(`<h2>${tr('Hapus pesan ini?')}</h2><p>${all ? tr('Hapus untuk semua orang juga menghilangkannya dari chat mereka, kecuali yang aplikasinya belum diperbarui.') : own ? tr('Pesan ini hilang dari HP dan PC Anda.') : tr('Pesan ini hilang dari HP dan PC Anda saja.')}${m.file && !m.gone ? ` ${tr('File yang sudah tersimpan tidak ikut terhapus.')}` : ''}</p>
      ${all ? `<button class="btn danger" data-act="deleteAll" data-id="${esc(uid)}">${tr('Hapus untuk semua')}</button>` : ''}<button class="btn ${all ? 'quiet bad' : 'danger'}" data-act="deleteMine" data-id="${esc(uid)}">${own ? tr('Hapus') : tr('Hapus untuk saya')}</button><button class="btn quiet" data-act="closeSheet">${tr('Batal')}</button>`);
  },
  deleteMine: (uid) => removeMessage(uid, false),
  deleteAll: (uid) => removeMessage(uid, true),
  toQuoted: (uid) => {
    const box = $('#msgs');
    const el = box.querySelector(`.msg[data-id="${CSS.escape(uid)}"]`);
    if (!el) return toast(tr('Pesan aslinya sudah terlalu lama. Buka di PC.'));
    box.scrollTop += el.getBoundingClientRect().top - box.getBoundingClientRect().top - (box.clientHeight - el.offsetHeight) / 2;
    el.classList.add('flash');
    setTimeout(() => el.classList.remove('flash'), 1200);
  },
  accept: (uid) => ask({ do: 'accept', chat: state.chat, uid }),
  cancel: (uid) => ask({ do: 'cancel', chat: state.chat, uid, me: !!msg(uid)?.me }),
  camera: () => choose('#camera', /iPhone|iPad/.test(navigator.userAgent)),
  gallery: () => choose('#gallery', true),
  files: () => $('#files').click(),
  save: (uid) => { closeSheet(); return save(uid); },
  taken,
  stopFile: async (no) => {
    const job = sending.find((s) => s.no === no);
    if (!job) return;
    job.stop = true;
    sending.splice(sending.indexOf(job), 1);
    draw();
    await ask({ do: 'stopFile', no });
  },
  show: (i) => { current = Number(i); drawPicked(); },
  dropOne: () => { URL.revokeObjectURL(picked.splice(current, 1)[0].url); if (picked.length) drawPicked(); else closeFull(); },
  dropAll: () => { dropPicked(); closeFull(); },
  view: (text) => {
    const v = JSON.parse(text);
    const url = pics.get(JSON.stringify(v.want));
    if (typeof url !== 'string') return wantPic(JSON.stringify(v.want));
    openFull(`<div class="bar">${iconBtn('closeFull', 'back', tr('Kembali'))}<div class="grow"><strong>${esc(v.me ? tr('Anda') : nameIn(state.chat, v.sender || state.chat))}</strong><small>${day(v.ts)}, ${hour(v.ts)}</small></div></div>
      <div class="see"><img src="${url}" alt="${tr('Foto')}"></div><div class="save"><small>${tr('Tekan lama fotonya untuk menyimpan ke HP')}</small></div>
      <div class="tools">${[inside(chatWith(state.chat)) && ['reply', 'reply', tr('Balas')], ['askForward', 'forward', tr('Teruskan')], ['menu', 'more', tr('Lainnya')]].filter(Boolean).map(([act, ic, label]) => `<button data-act="${act}" data-id="${esc(v.uid)}">${icon(ic)}${label}</button>`).join('')}</div>`);
  },
  closeFull,
  // Ikon di Layar Utama iPhone punya penyimpanan sendiri, jadi alamatnya membawa kunci sekali pakai.
  toHome: async () => {
    if (!IPHONE) return openSheet(`<h2>${tr('Pasang di Layar Utama')}</h2><p>` + tr('Di Chrome, tekan tombol titik tiga, lalu <b>Tambahkan ke layar utama</b>.') + `</p><button class="btn quiet" data-act="closeSheet">${tr('Tutup')}</button>`);
    const key = await ask({ do: 'icon' });
    openSheet(`<h2>${tr('Pasang di Layar Utama')}</h2><p>${tr('LAN Messenger lalu terbuka satu layar penuh, tanpa alamat IP.')}</p>
      <ol><li>${tr('Tekan <b>Salin kode</b> di bawah.')}</li><li>${tr('Belum ada ikonnya? Tekan <b>Bagikan</b> di Safari (di iPhone baru ada di dalam tombol titik tiga), <b>Tambah ke Layar Utama</b>, lalu <b>Tambah</b>.')}</li><li>${tr('Buka LAN Messenger dari ikonnya. Jika diminta, tempel kodenya di sana.')}</li></ol><p><small>${tr('Kode berlaku 10 menit untuk sekali pakai.')}</small></p>
      <input id="copy-text" readonly aria-label="${tr('Kode')}" value="${key}"><button class="btn" data-act="copyCode">${tr('Salin kode')}</button><button class="btn quiet" data-act="closeSheet">${tr('Selesai')}</button>`);
    history.replaceState(history.state, '', `#${key}`);
    homeLink = true;
  },
  copyCode: () => {
    const el = $('#copy-text');
    el.focus({ preventScroll: true });
    el.setSelectionRange(0, el.value.length);
    // navigator.clipboard tidak ada di alamat http.
    const done = document.execCommand('copy');
    if (!done) throw new Error(tr('Tekan lama kodenya, lalu pilih Salin.'));
    el.blur();
    toast(tr('Kode disalin'));
  },
  askBye: () => openSheet(`<h2>${tr('Putuskan HP ini?')}</h2><p>${tr('Chat tidak bisa dibuka lagi dari HP ini sampai kode QR dipindai ulang. Chat di PC tidak berubah.')}</p><button class="btn danger" data-act="bye">${tr('Putuskan')}</button><button class="btn quiet" data-act="closeSheet">${tr('Batal')}</button>`),
  bye: async () => {
    try { await ask({ do: 'bye' }); } catch (e) { if (!(e instanceof Cut)) throw e; }
    localStorage.removeItem('hp');
    gate('cut');
  },
  closeSheet,
  retry: () => retry(),
};
document.addEventListener('click', (e) => {
  if (e.target.id === 'sheet') return closeSheet();
  const b = e.target.closest('a, [data-act]');
  // Langsung dijalankan: Safari hanya membuka keyboard dan menyalin selama ketukannya masih berlangsung.
  if (b?.dataset.act != null) new Promise((r) => { r(ACTIONS[b.dataset.act](b.dataset.id)); }).catch(oops);
});
// Tekan tahan membuka menu yang sama. Pilihan teks bawaan HP dimatikan di hp.css, supaya tidak berebut.
let holding = 0;
let held = false;
const letGo = () => clearTimeout(holding);
document.addEventListener('touchstart', (e) => {
  letGo();
  held = false;
  const el = e.target.closest?.('.msg[data-act]');
  if (!el || e.touches.length > 1 || e.target.closest('a')) return;
  const { clientX: x, clientY: y } = e.touches[0];
  const moved = (v) => { if (Math.hypot(v.touches[0].clientX - x, v.touches[0].clientY - y) > 10) letGo(); };
  el.addEventListener('touchmove', moved, { passive: true });
  holding = setTimeout(() => { held = true; ACTIONS.menu(el.dataset.id); }, 420);
}, { passive: true });
document.addEventListener('scroll', letGo, { capture: true, passive: true });
document.addEventListener('touchcancel', letGo);
// Jari yang diangkat setelah menunya terbuka bukan ketukan.
document.addEventListener('touchend', (e) => { letGo(); if (held) e.preventDefault(); held = false; }, { passive: false });
document.addEventListener('contextmenu', (e) => { if (e.target.closest?.('.msg[data-act]') && !e.target.closest('a')) e.preventDefault(); });
window.addEventListener('popstate', () => {
  if (!$('#sheet').hidden || !$('#full').hidden) {
    closeAll();
    if (state.chat) history.pushState({ chat: state.chat, info: state.info }, '');
    return;
  }
  // Mundur satu langkah dari info grup berarti kembali ke chatnya; dua langkah berarti ke daftar.
  if (state.info && history.state?.chat) { state.info = false; if (!state.gate) draw(); markRead(); return; }
  if (!state.chat) return;
  tellTyping(false);
  if (over[state.chat]?.edit) delete over[state.chat];
  Object.assign(state, { chat: null, info: false, messages: [] });
  if (!state.gate) draw();
});

// Tombolnya dikunci selama diproses, supaya ketukan ganda tidak mengirim dua kali.
async function locked(form, work) {
  const button = form.querySelector('.btn');
  button.disabled = true;
  try { return await work(); } finally { button.disabled = false; }
}
const FORMS = {
  group: async (form) => {
    const members = ticked(form);
    const name = $('#group-name').value.trim();
    if (!name) throw new Error(tr('Isi dulu nama grupnya.'));
    if (!members.length) throw new Error(tr('Pilih minimal satu anggota.'));
    const id = await locked(form, () => sendOnce({ do: 'newGroup', name, members }));
    closeSheet();
    await refresh();
    if (id && chatWith(id)) await ACTIONS.open(id);
  },
  members: async (form) => {
    const members = ticked(form);
    if (!members.length) throw new Error(tr('Pilih minimal satu anggota.'));
    await locked(form, () => sendOnce({ do: 'addMembers', chat: state.chat, members }));
    closeSheet();
  },
  rename: async (form) => {
    await locked(form, () => ask({ do: 'renameGroup', chat: state.chat, name: $('#group-name').value }));
    closeSheet();
  },
  announce: async (form) => {
    const to = ticked(form);
    const text = $('#announce-text').value.trim();
    if (!text) throw new Error(tr('Isi dulu pengumumannya.'));
    if (!to.length) throw new Error(tr('Pilih dulu penerimanya.'));
    await locked(form, () => sendOnce({ do: 'announce', to, text, urgent: $('#urgent').checked }));
    delete drafts.announce;
    closeSheet();
    toast(tr('Pengumuman dikirim ke {} orang', to.length));
  },
  code: async () => {
    const key = $('#code-text').value.match(/[0-9a-f]{64}/i)?.[0].toLowerCase();
    if (!key) throw new Error(tr('Kode itu tidak lengkap. Salin lagi dari Safari.'));
    document.activeElement.blur();
    history.replaceState(null, '', `#${key}`);
    await begin();
  },
  join: async (form) => {
    const button = form.querySelector('button');
    button.disabled = true;
    try {
      const got = await meet({ name: $('#phone-name').value.trim() });
      if (got.err) throw new Error(got.err);
      me = { id: got.id, key: got.key, pc: got.pc };
      localStorage.hp = JSON.stringify(me);
      session = '';
      history.replaceState(null, '', location.pathname);
      gate('load');
      run();
    } catch (e) {
      button.disabled = false;
      throw e;
    }
  },
  write: async () => {
    const t = $('#text');
    const text = t.value.trim();
    const { chat } = state;
    const o = over[chat];
    if (o?.edit) {
      if (!text) throw new Error(tr('Pesannya masih kosong. Tekan silang untuk batal mengedit.'));
      t.focus();
      await sendOnce({ do: 'edit', chat, uid: o.uid, text });
      if (over[chat] === o) stopOver(chat);
      return;
    }
    if (!text) return;
    const card = !cuts[chat] || cuts[chat] !== firstLink(text);
    t.value = '';
    drafts[chat] = '';
    grow(t);
    tellTyping(false);
    stopOver(chat);
    checkLink(0);
    // Tetap di kolom ketik, supaya keyboard tidak turun naik.
    t.focus();
    try { await sendOnce({ do: 'send', chat, text, re: o?.uid, card }); } catch (e) {
      giveBack(chat, text);
      if (o && !over[chat]) { over[chat] = o; if (state.chat === chat) draw(); }
      throw e;
    }
    toEnd();
  },
  photos: async () => {
    const [list, text, { chat }] = [picked, $('#caption').value.trim(), state];
    picked = [];
    current = 0;
    closeFull();
    // Balasan butuh keterangan, kecuali di grup.
    const o = over[chat];
    const re = o && !o.edit && (text || chatWith(chat)?.members) ? o.uid : null;
    if (re) stopOver(chat);
    await sendPicked(chat, list, text, re);
  },
  forward: async (form) => {
    const to = ticked(form);
    if (!to.length) throw new Error(tr('Pilih dulu penerimanya.'));
    await locked(form, () => sendOnce({ do: 'forward', chat: state.chat, uid: form.dataset.id, to }));
    closeSheet();
    toast(to.length > 1 ? tr('Diteruskan ke {} percakapan', to.length) : tr('Diteruskan ke {}', chatWith(to[0])?.name));
  },
};
document.addEventListener('submit', (e) => { e.preventDefault(); FORMS[e.target.id](e.target).catch(oops); });
document.addEventListener('input', (e) => {
  const { id, value } = e.target;
  if (id === 'find') { state.q = value; put($('#list'), listHtml()); }
  if (id === 'text' || id === 'caption') grow(e.target);
  if (id === 'text') checkLink();
  if (id === 'announce-text') drafts.announce = value;
  if (id === 'text' && !over[state.chat]?.edit) { drafts[state.chat] = value; tellTyping(!!value.trim()); }
});
document.addEventListener('change', (e) => {
  const { id, checked, value } = e.target;
  if (id === 'language') { localStorage.language = value; useLang(); shown.delete($('#app')); screen = ''; refresh().catch(oops); }
  if (id === 'theme') { localStorage.theme = value; useTheme(); }
  if (id === 'sound') { localStorage.sound = checked ? 'on' : 'off'; beep(); }
  if (id === 'fullPhoto') localStorage.photo = checked ? 'full' : 'small';
  // Jika gagal, sakelarnya digambar ulang sesuai keadaan sebenarnya.
  if (id === 'mute') mute(state.chat, checked).catch((x) => { shown.delete($('#info')); if (!state.gate) draw(); oops(x); });
  if (e.target.matches('#announce .row input')) {
    const n = ticked($('#announce')).length;
    $('#whom').textContent = n === state.people.length ? tr('Semua orang') : tr('{} dari {} orang', n, state.people.length);
    $('#announce .low .btn').textContent = tr('Kirim ke {} orang', n);
  }
  if (!['camera', 'gallery', 'files', 'face'].includes(id)) return;
  const files = [...e.target.files];
  e.target.value = '';
  if (id === 'face') { if (files[0]) setFace(state.chat, files[0]).catch(oops); return; }
  pick(files, e.target.id);
});
// Enter mengirim hanya jika ada keyboard sungguhan. Di HP, Enter berarti baris baru.
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' || e.shiftKey || e.isComposing || !e.target.matches('textarea') || !matchMedia('(hover: hover) and (pointer: fine)').matches) return;
  e.preventDefault();
  e.target.form.requestSubmit();
});

// Safari tidak mengecilkan halaman saat keyboard muncul, jadi tingginya diikuti sendiri.
const view = window.visualViewport;
// Safari baru ikut mengecilkan innerHeight, jadi di iPhone yang dilihat adalah kolom yang sedang diketik.
const IPHONE = 'standalone' in navigator;
// Kotak centang juga input, tetapi tidak membuka keyboard.
const TYPED = 'textarea, input:not([type=file]):not([type=checkbox])';
const writing = () => !!document.activeElement?.matches(TYPED);
function fit() {
  const app = $('#app');
  const box = $('#msgs');
  const end = box && box.scrollHeight - box.scrollTop - box.clientHeight < 90;
  // Safari menggeser halaman saat keyboard muncul, lalu di bawahnya tersisa ruang kosong sebesar geserannya.
  if (IPHONE && scrollY) scrollTo(0, 0);
  for (const el of [app, $('#full'), $('#sheet')]) { el.style.height = `${view.height}px`; el.style.top = `${view.offsetTop}px`; }
  document.body.classList.toggle('typing-now', (IPHONE && writing()) || innerHeight - view.height > 120);
  if (end) toEnd();
}
view?.addEventListener('resize', fit);
view?.addEventListener('scroll', fit);
if (navigator.standalone) {
  document.documentElement.classList.add('icon');
  addEventListener('scroll', fit);
}
// Ukuran terakhir kadang baru benar setelah keyboard selesai bergerak.
for (const e of ['focusin', 'focusout']) document.addEventListener(e, () => { for (const t of [0, 150, 400, 800]) setTimeout(fit, t); });
fit();
// Kolom yang sesaat berada di atas layar dianggap sudah terlihat, jadi Safari tidak menggeser halamannya.
function focusOn(el) {
  if (IPHONE) el.style.transform = 'translateY(-2000px)';
  el.focus({ preventScroll: true });
  requestAnimationFrame(() => { el.style.transform = ''; });
}
let touched = { y: 0, at: 0 };
document.addEventListener('touchstart', (e) => { touched = { y: e.touches[0].clientY, at: e.timeStamp }; }, { passive: true });
if (IPHONE) document.addEventListener('touchend', (e) => {
  const el = e.target;
  if (!el.matches?.(TYPED) || el === document.activeElement || Math.abs(e.changedTouches[0].clientY - touched.y) > 10) return;
  if (e.timeStamp - touched.at > 350) return; // tekan lama: menu Tempel
  e.preventDefault();
  focusOn(el);
}, { passive: false });

/* ---------- Mulai ---------- */
let invite = null; // dari kode QR
async function meet(want) {
  const key = unhex(location.hash.slice(1));
  const r = await post('kenal', seal(key, 'kenal', want).out);
  if (r.status !== 200) throw new Cut(tr('Kode QR sudah tidak berlaku.'));
  return unseal(key, 'kenal-jawab', r.bytes).head;
}
async function begin() {
  if (/^#[0-9a-f]{64}$/.test(location.hash)) {
    gate('load');
    try {
      invite = await meet({});
      if (invite.id) { // dibuka dari ikon Layar Utama
        me = { id: invite.id, key: invite.key, pc: invite.pc };
        localStorage.hp = JSON.stringify(me);
        history.replaceState(null, '', location.pathname);
        gate('load');
        return run();
      }
      return gate('meet');
    } catch (e) {
      if (!(e instanceof Cut)) { gate('lost'); await new Promise((r) => { retry = r; setTimeout(r, 4000); }); return begin(); }
      // Kode lama, misalnya halaman yang sama dibuka lagi: pakai sambungan yang sudah ada.
      if (!me) return gate('old');
      history.replaceState(null, '', location.pathname);
    }
  }
  if (!me) return gate('none');
  gate('load');
  run();
}
window.addEventListener('hashchange', () => { if (location.hash.length > 1) location.reload(); });
begin().catch(oops);
