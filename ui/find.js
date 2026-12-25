// Cari isi chat dan pengumuman. Memakai $, esc, icon, avatar, state, invoke, chatWith, when dari app.js.

let found = { q: '', list: [] };
let findLater;
function searchChats(q) {
  clearTimeout(findLater);
  if (q.length < 2) {
    found = { q: '', list: [] };
    return;
  }
  findLater = setTimeout(async () => {
    const list = await invoke('search_messages', { q });
    // Ketikan sudah berubah selama mencari.
    if ($('#search')?.value.trim() !== q) return;
    found = { q, list };
    put($('#chat-list'), chatListHtml());
  }, 200);
}
document.addEventListener('input', (e) => {
  if (e.target.id !== 'search') return;
  searchChats(e.target.value.trim());
  put($('#chat-list'), chatListHtml());
});

// Potongan di sekitar kata yang dicari, dengan katanya ditandai.
function markHtml(text, q) {
  const at = text.toLowerCase().indexOf(q.toLowerCase());
  if (at < 0) return esc(text);
  const from = at > 24 ? at - 18 : 0;
  return `${from ? '…' : ''}${esc(text.slice(from, at))}<mark>${esc(text.slice(at, at + q.length))}</mark>${esc(text.slice(at + q.length, at + 80))}`;
}
function foundHtml(q) {
  if (found.q !== q || !found.list.length) return '';
  const rows = found.list.map(({ peer, message: m }) => {
    const p = chatWith(peer);
    return p && `<button class="chat-item" data-act="openFound" data-id="${esc(`${peer}/${m.uid}`)}">${avatar(p)}
      <span class="chat-text"><strong>${esc(p.name)}</strong><small>${m.me ? `${tr('Anda:')} ` : ''}${markHtml(m.text, q)}</small></span>
      <span class="chat-side"><time>${when(m.ts)}</time></span></button>`;
  }).filter(Boolean);
  return rows.length ? `<h3 class="found-head">${tr('Isi chat')}</h3>${rows.join('')}` : '';
}

// Membuka percakapan sampai pesan itu termuat, walau sudah lama.
async function openAt(peer, uid) {
  const messages = await invoke('messages', { peer, upto: uid });
  Object.assign(state, { page: 'chat', chat: peer, upto: uid, messages });
  render();
  markRead();
  flash(uid, 'auto');
}
function flash(uid, behavior = 'smooth') {
  const el = $(`#messages [data-uid="${CSS.escape(uid)}"]`);
  if (!el) return false;
  el.scrollIntoView({ block: 'center', behavior });
  el.classList.remove('found');
  el.getBoundingClientRect();
  el.classList.add('found');
  return true;
}

/* ---------- Pengumuman ---------- */
const sentHtml = (a) => {
  const read = a.to.filter(([, s]) => s === 'read').length;
  const label = { wait: tr('Menunggu online'), sent: tr('Terkirim'), read: tr('Dibaca') };
  return `<details><summary><strong>${esc(a.text)}</strong><small>${day(a.ts)}, ${hour(a.ts)} · ${tr('Dibaca {} dari {}', read, a.to.length)}</small></summary>
    <ul>${a.to.map(([id, s]) => `<li><span class="grow">${esc(person(id)?.name ?? tr('Tidak dikenal'))}</span><small class="${s === 'read' ? 'read' : ''}">${label[s]}</small></li>`).join('')}</ul></details>`;
};
const FIND_ACTIONS = {
  openFound: (id) => { const [peer, uid] = id.split('/'); return openAt(peer, uid); },
  announce: async () => {
    if (!state.people.length) return toast(tr('Belum ada orang lain. Buka aplikasi ini di PC lain dulu.'));
    const old = await invoke('announces');
    openDialog(`<form id="announce-form"><h2>${tr('Kirim pengumuman')}</h2>
      <div class="field"><label for="announce-text">${tr('Masuk ke chat setiap orang, dan terlihat siapa yang sudah membaca')}</label>
        <textarea id="announce-text" rows="3" maxlength="3900" required autofocus placeholder="${tr('Contoh: Besok kantor libur')}"></textarea></div>
      <label class="check"><input type="checkbox" id="announce-urgent"> ${tr('Tandai penting')}<small>${tr('Notifikasinya besar dan tetap tampil sampai ditutup')}</small></label>
      <strong>${tr('Dikirim ke')}</strong><div class="picks short">${pickHtml(state.people, true)}</div>
      <div class="ends"><button class="btn quiet" type="button" data-act="closeDialog">${tr('Batal')}</button><button class="btn">${tr('Kirim pengumuman')}</button></div></form>
      ${old.length ? `<h3>${tr('Pengumuman sebelumnya')}</h3><div class="sent-list">${old.map(sentHtml).join('')}</div>` : ''}`);
  },
};
const FIND_FORMS = {
  'announce-form': (form) => once(form, async () => {
    const to = picked();
    await invoke('announce', { to, text: $('#announce-text').value, urgent: $('#announce-urgent').checked });
    closeDialog();
    toast(tr('Pengumuman dikirim ke {} orang', to.length));
  }),
};
