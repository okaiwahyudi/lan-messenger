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

const replies = new Map(); // percakapan -> uid pesan yang sedang dibalas

const nameIn = (chat, id) => {
  if (id === state.me.id) return 'Anda';
  const g = group(chat);
  return g ? memberName(g, id) : person(id)?.name ?? 'Tidak dikenal';
};
const quoteText = (m) => (m.file && !mediaKind(m.text) ? `File: ${m.text}` : lastText(m));

const replyBtn = (m) => `<button class="reply-btn" type="button" data-act="reply" data-id="${esc(m.uid)}" aria-label="Balas" title="Balas">${icon('reply')}</button>`;
const quoteHtml = (m) => (m.re ? `<button class="quote" type="button" data-act="toQuoted" data-id="${esc(m.re.uid)}" title="Lihat pesan aslinya">
  <strong>${esc(nameIn(state.chat, m.re.from))}</strong><span>${esc(m.re.text)}</span></button>` : '');

function setReply(chat, uid) {
  if (uid) replies.set(chat, uid); else replies.delete(chat);
  drawReply();
}
function drawReply() {
  const bar = $('#reply-bar');
  if (!bar) return;
  const editing = edits.get(state.chat);
  const m = state.messages.find((x) => x.uid === (editing ?? replies.get(state.chat)) && !x.gone);
  const stay = keepEnd();
  bar.hidden = !m;
  bar.innerHTML = m ? `<div class="grow"><strong>${editing ? 'Mengedit pesan' : `Membalas ${esc(m.me ? 'pesan Anda' : nameIn(state.chat, m.sender || state.chat))}`}</strong><small>${esc(quoteText(m))}</small></div>${iconBtn('noReply', '', 'cross', 'Batal')}` : '';
  stay();
}

// Semua teks dari kotak ketik, GIF, dan keterangan foto lewat sini supaya kutipannya ikut.
async function sendText(peer, text) {
  const re = replies.get(peer) ?? null;
  await invoke('send', { peer, text, re });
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
    if (!messages.some((m) => m.uid === uid)) return toast('Pesan aslinya tidak ada di sini lagi');
    await openAt(state.chat, uid);
  },
  ping: async () => {
    await invoke('send', { peer: state.chat, text: PING });
    $('#messages').scrollTop = $('#messages').scrollHeight;
  },
};
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !picker && !viewer.open && !$('#dialog').open && msgMenu.hidden && (replies.has(state.chat) || edits.has(state.chat))) REPLY_ACTIONS.noReply();
});
