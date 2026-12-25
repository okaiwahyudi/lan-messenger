// Menu HP dan chat ke diri sendiri. Memakai $, esc, icon, iconBtn, avatar, state, invoke, toast, put, day, hour dari app.js.

/* ---------- Menu HP ---------- */
// Kode QR langsung tampil jika belum ada HP. PC hanya bisa dihubungi HP selama kodenya tampil atau ada HP yang
// terhubung (phone.rs), jadi Rust harus tahu kapan halaman ini dibuka dan ditutup.
let phoneMore = false; // kode QR untuk HP tambahan
let phoneOpen = false;
let phoneTimer;

const phonePage = () => `<div class="single"><header class="head"><h1>${tr('HP')}</h1></header><div id="phones"></div></div>`;
const qrHtml = (s) => `<div class="phone-qr"><svg viewBox="-3 -3 ${s.size + 6} ${s.size + 6}" role="img" aria-label="${tr('Kode QR untuk menghubungkan HP')}"><path d="${s.path}"/></svg>
  <div><ol><li>${tr('Sambungkan HP ke WiFi yang sama.')}</li><li>${tr('Arahkan kamera HP ke kode ini, lalu buka tautan yang muncul.')}</li><li>${tr('Pastikan angka di HP sama dengan ini:')} <strong>${s.code}</strong></li></ol>
    <small class="hint">${tr('Kode ini untuk satu HP dan berganti sendiri. Jangan dibagikan: yang memindainya bisa membaca dan mengirim chat atas nama Anda.')}</small></div></div>`;
function phonesHtml(s) {
  const seen = (p) => (p.live ? tr('Sedang dipakai') : tr('Terakhir dipakai {}, {}', day(p.seen).toLowerCase(), hour(p.seen)));
  const problem = trPc(s.error) || (s.path && state.me.ip === '-' ? tr('PC ini belum tersambung ke jaringan. Sambungkan dulu ke WiFi atau kabel LAN.') : '');
  const qr = problem ? '' : s.path && qrHtml(s);
  const bad = problem ? `<p class="lead bad">${esc(problem)}</p>` : '';
  if (!s.phones.length) return `<p class="lead">${tr('Pindai kode ini untuk membuka LAN Messenger di HP, lewat Safari atau Chrome.')}</p>${bad}${qr}`;
  return `${bad}${s.phones.map((p) => `<div class="set"><span>${esc(p.name)}<small class="hint">${seen(p)}</small></span><button class="btn quiet bad" data-act="phoneDrop" data-id="${esc(p.id)}">${tr('Putuskan')}</button></div>`).join('')}
    <div class="set"><span>${tr('Kirim file antara PC dan HP')}<small class="hint">${tr('Lewat chat ke diri sendiri. File dari HP masuk ke folder "Dari HP".')}</small></span>
      <div><button class="btn quiet" data-act="phoneFolder">${tr('Buka folder')}</button><button class="btn" data-act="open" data-id="${esc(state.own.id)}">${tr('Buka chat')}</button></div></div>
    ${qr || `<div class="set"><span>${tr('Hubungkan HP lain')}</span><button class="btn quiet" data-act="phoneMore">${tr('Tampilkan kode QR')}</button></div>`}`;
}
// Dipanggil setiap kali halaman digambar, jadi juga saat menu HP ditinggalkan.
async function loadPhones() {
  clearTimeout(phoneTimer);
  const open = state.page === 'hp';
  if (!open && !phoneOpen) return;
  if (!open) phoneMore = false;
  phoneOpen = open;
  const s = await invoke('phone_status', { open, more: phoneMore });
  if (!open || !$('#phones')) return;
  put($('#phones'), phonesHtml(s));
  // Kode QR diperbarui sebelum habis masa berlakunya.
  clearTimeout(phoneTimer);
  phoneTimer = setTimeout(() => loadPhones().catch(toast), 20000);
}
const PHONE_ACTIONS = {
  phoneMore: () => { phoneMore = true; return loadPhones(); },
  phoneFolder: () => invoke('phone_folder'),
  phoneDrop: async (id) => {
    await invoke('phone_drop', { id });
    toast(tr('HP diputuskan'));
  },
};
// `name` terisi jika ada HP baru.
function onPhones(name) {
  if (name) {
    phoneMore = false;
    toast(tr('{} terhubung', name));
  }
  loadPhones().catch(toast);
  refresh();
}

/* ---------- Chat ke diri sendiri ---------- */
const isOwn = (id) => !!id && id === state.own?.id;
const ownFrom = (m) => (m.me ? '' : `${tr('Dari {}', esc(m.sender || tr('HP')))} · `);
const ownLast = (m) => (m ? (m.me ? '' : `${tr('Dari HP:')} `) + lastText(m) : tr('Catatan, foto, dan file untuk diri sendiri'));
const ownFileText = (f) => ({
  active: tr('Menerima'), done: f.me ? (state.own.phones.length ? tr('Bisa diambil di HP') : '') : tr('Tersimpan di PC'), taken: tr('Sudah disimpan di HP'),
  cancelled: tr('Dibatalkan'), failed: tr('Gagal. Kirim ulang dari HP'),
}[f.state] ?? '');

const ownHeadHtml = (p) => `${avatar(p)}<div class="grow"><h2>${esc(p.name)}</h2>
    <small>${p.phones.length ? tr('Terhubung dengan {}', esc(p.phones.join(', '))) : tr('Catatan dan file untuk diri sendiri')}</small></div>
  ${p.phones.length ? '' : `<button class="btn quiet" data-act="page" data-id="hp">${tr('Hubungkan HP')}</button>`}${p.last ? iconBtn('askDeleteChat', p.id, 'trash', tr('Hapus chat')) : ''}`;
function ownMessageHtml(p, m) {
  if (m.file) return fileMessageHtml({ peer: p.id, uid: m.uid, me: m.me, name: m.text, ...m.file }, m);
  return `<div class="msg ${m.me ? 'mine' : ''} ${photoOf(m.text) ? 'media' : ''}" data-uid="${esc(m.uid)}">${toolsHtml(m)}${quoteHtml(m)}${m.gone ? goneHtml() : textHtml(m, p.id)}
    <small class="meta">${ownFrom(m)}${hour(m.ts)}${m.edited ? ` · ${tr('diedit')}` : ''}${keepHtml(m)}</small>${reactsHtml(m)}</div>`;
}
