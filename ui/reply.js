// Membalas satu pesan tertentu. Memakai $, esc, icon, iconBtn, state, invoke, person, group dari app.js.

// Kolom ketik dan kutipan bisa meninggi. Pesan terakhir tetap terlihat jika tadinya terlihat.
function keepEnd() {
  const list = $('#messages');
  const atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 60;
  return () => { if (atEnd) list.scrollTop = list.scrollHeight; };
}
let stayAtEnd = () => {};
document.addEventListener('beforeinput', (e) => { if (e.target.id === 'text') stayAtEnd = keepEnd(); });
document.addEventListener('input', (e) => { if (e.target.id === 'text') stayAtEnd(); });
// Enter mengirim, Shift+Enter baris baru. Enter saat memilih saran kata tidak mengirim.
document.addEventListener('keydown', (e) => {
  if (e.target.id !== 'text' || e.key !== 'Enter' || e.shiftKey || e.isComposing) return;
  e.preventDefault();
  $('#composer').requestSubmit();
});

const replies = new Map(); // percakapan -> uid pesan yang sedang dibalas, atau { song } saat mengomentari lagu
const urgents = new Set(); // percakapan yang pesan berikutnya ditandai penting

const nameIn = (chat, id) => {
  if (id === state.me.id || isOwn(chat)) return tr('Anda');
  const g = group(chat);
  return g ? memberName(g, id) : person(id)?.name ?? tr('Tidak dikenal');
};
const quoteText = (m) => (m.file && !mediaKind(m.text) ? tr('File: {}', m.text) : lastText(m));

const replyBtn = (m) => `<button class="reply-btn" type="button" data-act="reply" data-id="${esc(m.uid)}" aria-label="${tr('Balas')}" title="${tr('Balas')}">${icon('reply')}</button>`;
const urgentHtml = (m) => (m.urgent && !m.gone ? `<b class="urgent">${tr('Penting')}</b>` : '');
const songQuoteHtml = (re) => `<div class="quote"><strong>${tr('Lagu yang didengar {}', esc(nameIn(state.chat, re.from)))}</strong><span>${esc(re.text)}</span></div>`;
const quoteHtml = (m) => (m.re?.uid === SONG_UID ? songQuoteHtml(m.re) : m.re ? `<button class="quote" type="button" data-act="toQuoted" data-id="${esc(m.re.uid)}" title="${tr('Lihat pesan aslinya')}">
  <strong>${esc(nameIn(state.chat, m.re.from))}</strong><span>${esc(trShort(m.re.text))}</span></button>` : '');

function setReply(chat, uid) {
  if (uid) replies.set(chat, uid); else replies.delete(chat);
  drawReply();
}
function drawReply() {
  const bar = $('#reply-bar');
  if (!bar) return;
  const editing = edits.get(state.chat);
  const urgent = urgents.has(state.chat);
  $('#composer [data-act="urgent"]')?.setAttribute('aria-pressed', urgent);
  $('#text').placeholder = isOwn(state.chat) ? tr('Tulis pesan untuk diri sendiri') : urgent ? tr('Tulis pesan penting') : tr('Tulis pesan');
  const { song } = (!editing && replies.get(state.chat)) || {};
  const m = state.messages.find((x) => x.uid === (editing ?? replies.get(state.chat)) && !x.gone);
  const stay = keepEnd();
  bar.hidden = !m && !song;
  if (song) bar.innerHTML = `<div class="grow"><strong>${tr('Mengomentari lagu {}', esc(nameIn(state.chat, state.chat)))}</strong><small>♪ ${esc(song)}</small></div>${iconBtn('noReply', '', 'cross', tr('Batal'))}`;
  else bar.innerHTML = m ? `<div class="grow"><strong>${editing ? tr('Mengedit pesan') : tr('Membalas {}', esc(m.me ? tr('pesan Anda') : nameIn(state.chat, m.sender || state.chat)))}</strong><small>${esc(quoteText(m))}</small></div>${iconBtn('noReply', '', 'cross', tr('Batal'))}` : '';
  stay();
}

// Semua teks dari kotak ketik, GIF, dan keterangan foto lewat sini supaya kutipannya ikut.
async function sendText(peer, text) {
  const re = replies.get(peer) ?? null;
  const urgent = urgents.has(peer);
  const card = !cuts.has(peer) || cuts.get(peer) !== firstLink(text);
  await invoke('send', { peer, text, re: re?.song ? null : re, song: re?.song ?? null, urgent, card });
  if (urgent) { urgents.delete(peer); drawReply(); }
  if (re && replies.get(peer) === re) setReply(peer, null);
}

const REPLY_ACTIONS = {
  reply: (uid) => {
    if ($('#composer').hidden) return;
    stopEdit(state.chat);
    setReply(state.chat, uid);
    $('#text').focus();
  },
  noReply: () => { stopEdit(state.chat); setReply(state.chat, null); $('#text').focus(); },
  toQuoted: async (uid) => {
    if (flash(uid)) return;
    // Mungkin hanya terlalu lama untuk ikut termuat.
    const messages = await invoke('messages', { peer: state.chat, upto: uid });
    if (!messages.some((m) => m.uid === uid)) return toast(tr('Pesan aslinya tidak ada di sini lagi'));
    await openAt(state.chat, uid);
  },
  // Berlaku untuk satu pesan berikutnya saja.
  urgent: () => {
    if (!urgents.delete(state.chat)) urgents.add(state.chat);
    drawReply();
    $('#text').focus();
  },
  ping: async () => {
    await invoke('send', { peer: state.chat, text: PING });
    $('#messages').scrollTop = $('#messages').scrollHeight;
  },
};
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !picker && !viewer.open && !$('#dialog').open && msgMenu.hidden && (replies.has(state.chat) || edits.has(state.chat))) REPLY_ACTIONS.noReply();
});
