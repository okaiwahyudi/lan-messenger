// "Sedang mengetik" dan lagu yang sedang didengar. Memakai $, esc, icon, state, invoke, person dari app.js.

/* ---------- Mengetik ---------- */
const typers = new Map(); // percakapan -> Map(orang -> pengatur waktu)
const TYPING_LASTS = 7000;
function onTyping({ from, chat, on }) {
  const who = typers.get(chat) ?? new Map();
  clearTimeout(who.get(from));
  who.delete(from);
  // Kabar berhenti bisa saja tidak sampai, jadi hilang sendiri.
  if (on) who.set(from, setTimeout(() => onTyping({ from, chat, on: false }), TYPING_LASTS));
  typers.set(chat, who);
  if (state.page === 'chat') updateChat();
}
const typing = (p) => [...(typers.get(p.id)?.keys() ?? [])].filter((id) => person(id)?.online);
const DOTS = '<b class="dots" aria-hidden="true"><i></i><i></i><i></i></b>';
function typingHtml(p) {
  const who = typing(p);
  if (!who.length) return '';
  const text = !p.members ? tr('sedang mengetik') : who.length > 1 ? tr('{} orang sedang mengetik', who.length) : tr('{} sedang mengetik', memberName(p, who[0]));
  return `<small class="typing">${esc(text)}${DOTS}</small>`;
}

let told = null; // { chat, at, stop } selama lawan menganggap kita mengetik
function tellTyping(on) {
  if (told && (!on || told.chat !== state.chat)) {
    clearTimeout(told.stop);
    invoke('typing', { chat: told.chat, on: false }).catch(() => {});
    told = null;
  }
  if (!on || !state.chat) return;
  if (!told || Date.now() - told.at > 3000) {
    invoke('typing', { chat: state.chat, on: true }).catch(() => {});
    told = { ...told, chat: state.chat, at: Date.now() };
  }
  clearTimeout(told.stop);
  told.stop = setTimeout(() => tellTyping(false), 5000);
}
document.addEventListener('input', (e) => {
  if (e.target.id === 'text') tellTyping(!!e.target.value.trim());
});

/* ---------- PING ---------- */
// Harus sama dengan PING di live.rs.
const PING = 'PING!!!';
function onPing({ peer, sound }) {
  const el = state.page === 'chat' && state.chat === peer ? $('.room') : $('#page');
  el.classList.remove('shake');
  el.getBoundingClientRect(); // supaya getarannya mulai dari awal
  el.classList.add('shake');
  setTimeout(() => el.classList.remove('shake'), 900);
  if (sound) playSound(true).catch(() => {});
}

/* ---------- Lagu ---------- */
const songHtml = (song) => (song ? `<small class="song" title="${esc(song)}">${icon('note')}<span>${esc(song)}</span></small>` : '');
// Harus sama dengan SONG_UID di live.rs.
const SONG_UID = 'lagu';
// Lagu orang lain, dengan ajakan mengomentarinya.
const songTalkHtml = (p) => (p.song ? `<button class="song" type="button" data-act="commentSong" data-id="${esc(p.id)}" title="${tr('Komentari {}', esc(p.song))}">${icon('note')}<span>${esc(p.song)}</span><b>${tr('Komentari')}</b></button>` : '');
const LIVE_ACTIONS = {
  commentSong: async (id) => {
    const { song } = person(id);
    if (!song) return;
    if (state.chat !== id || state.page !== 'chat') await ACTIONS.open(id);
    stopEdit(id);
    setReply(id, { song });
    $('#text').focus();
  },
};
const mySong = () => {
  if (state.me.share_song === 'off') return '';
  return state.me.song ? tr('Terlihat orang lain sekarang: {}', state.me.song) : tr('Tidak ada lagu yang sedang diputar.');
};
