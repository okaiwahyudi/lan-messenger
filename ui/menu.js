// Menu tiap pesan: reaksi, salin, teruskan, edit, dan hapus. Memakai $, esc, icon, state, invoke, group dari app.js.

const REACTIONS = ['👍', '❤️', '😂', '😮', '😢', '🙏'];
const GONE = '<p class="gone">Pesan ini dihapus</p>';
const special = (m) => !!(m.file || gifOf(m.text) || photoOf(m.text) || m.text === PING);

const toolsHtml = (m) => `<span class="tools">${m.gone ? '' : replyBtn(m)}
  <button type="button" data-act="msgMenu" data-id="${esc(m.uid)}" aria-label="Menu pesan" title="Reaksi, teruskan, hapus">${icon('more')}</button></span>`;

function reactsHtml(m) {
  if (!m.reacts?.length) return '';
  const by = new Map();
  for (const [who, emoji] of m.reacts) by.set(emoji, [...(by.get(emoji) ?? []), who]);
  return `<span class="reacts">${[...by].map(([emoji, who]) => `<button type="button" data-act="react" data-id="${esc(`${m.uid}/${emoji}`)}" aria-pressed="${who.includes(state.me.id)}"
    title="${esc(who.map((id) => nameIn(state.chat, id)).join(', '))}">${esc(emoji)}${who.length > 1 ? ` ${who.length}` : ''}</button>`).join('')}</span>`;
}

const msgMenu = document.getElementById('msg-menu');
const closeMenu = () => { msgMenu.hidden = true; };
function openMenu(uid, x, y) {
  const m = state.messages.find((v) => v.uid === uid);
  if (!m || m.status === 'note') return;
  const can = !$('#composer').hidden;
  const item = (act, ic, label, cls = '') => `<button type="button" class="${cls}" data-act="${act}" data-id="${esc(uid)}">${icon(ic)}${label}</button>`;
  // File yang sudah ada di PC ini: yang diterima, atau yang dikirim dari sini.
  const key = m.file && (m.me || m.file.state === 'done') ? esc(fileKey(state.chat, uid, m.me)) : '';
  const file = (act, ic, label) => `<button type="button" data-act="${act}" data-id="${key}">${icon(ic)}${label}</button>`;
  const photo = photoOf(m.text);
  const mine = m.reacts?.find(([who]) => who === state.me.id)?.[1];
  msgMenu.innerHTML = m.gone ? item('askDelete', 'trash', 'Hapus', 'bad') : `
    ${can ? `<div class="react-row">${REACTIONS.map((e) => `<button type="button" data-act="react" data-id="${esc(`${uid}/${e}`)}" aria-pressed="${e === mine}" aria-label="Reaksi ${e}">${e}</button>`).join('')}</div>` : ''}
    ${can ? item('reply', 'reply', 'Balas') : ''}
    ${special(m) ? '' : item('copyText', 'copy', 'Salin')}
    ${photo || (key && mediaKind(m.text) === 'image') ? item('copyImage', 'copy', 'Salin gambar') : ''}
    ${key ? file('fileOpen', 'arrow', 'Buka') + file('fileFolder', 'folder', 'Buka folder') : ''}
    ${photo ? `<button type="button" data-act="savePhoto" data-id="${photo}">${icon('folder')}Simpan ke folder</button>` : ''}
    ${item('askForward', 'forward', 'Teruskan')}
    ${m.me && can && !special(m) ? item('editMsg', 'pencil', 'Edit') : ''}
    ${item('askDelete', 'trash', 'Hapus', 'bad')}`;
  msgMenu.hidden = false;
  const { offsetWidth: w, offsetHeight: h } = msgMenu;
  msgMenu.style.left = `${Math.max(8, Math.min(x, innerWidth - w - 8))}px`;
  msgMenu.style.top = `${Math.max(8, Math.min(y, innerHeight - h - 8))}px`;
}
document.addEventListener('contextmenu', (e) => {
  const el = e.target.closest('#messages [data-uid]');
  // Teks yang sedang dipilih memakai menu bawaan, supaya bisa disalin sebagian.
  if (!el || String(getSelection())) return;
  e.preventDefault();
  openMenu(el.dataset.uid, e.clientX, e.clientY);
});
document.addEventListener('pointerdown', (e) => { if (!e.target.closest('#msg-menu')) closeMenu(); });
document.addEventListener('scroll', closeMenu, true);
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closeMenu(); });
msgMenu.addEventListener('click', closeMenu);

const edits = new Map(); // percakapan -> uid pesan yang sedang diedit
function stopEdit(chat) {
  if (edits.delete(chat) && chat === state.chat) $('#text').value = '';
}

const MENU_ACTIONS = {
  msgMenu: (uid) => {
    const r = $(`#messages [data-uid="${CSS.escape(uid)}"] [data-act=msgMenu]`).getBoundingClientRect();
    openMenu(uid, r.left, r.bottom + 4);
  },
  react: (id) => {
    const [uid, emoji] = id.split('/');
    const mine = state.messages.find((m) => m.uid === uid)?.reacts.find(([who]) => who === state.me.id)?.[1];
    return invoke('react', { chat: state.chat, uid, emoji: mine === emoji ? '' : emoji });
  },
  copyText: async (uid) => {
    await navigator.clipboard.writeText(state.messages.find((m) => m.uid === uid).text);
    toast('Pesan disalin');
  },
  copyImage: async (uid) => {
    const m = state.messages.find((v) => v.uid === uid);
    const hash = photoOf(m.text);
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.src = `${lookAt(hash ? `m/${hash}` : `f/${fileKey(state.chat, uid, m.me)}`)}?salin`;
    try { await img.decode(); } catch { throw new Error('Gambar ini tidak bisa disalin.'); }
    const c = Object.assign(document.createElement('canvas'), { width: img.naturalWidth, height: img.naturalHeight });
    c.getContext('2d').drawImage(img, 0, 0);
    const png = await new Promise((r) => { c.toBlob(r, 'image/png'); });
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })]);
    toast('Gambar disalin');
  },
  editMsg: (uid) => {
    replies.delete(state.chat);
    edits.set(state.chat, uid);
    const input = $('#text');
    input.value = state.messages.find((m) => m.uid === uid).text;
    input.focus();
    drawReply();
  },
  askDelete: (uid) => {
    const m = state.messages.find((v) => v.uid === uid);
    const own = isOwn(state.chat);
    const all = m.me && !m.gone && !own && !$('#composer').hidden;
    const done = m.file && !m.me && m.file.state === 'done';
    openDialog(`<h2>Hapus pesan ini?</h2>
      <p class="field">${all ? 'Hapus untuk semua orang juga menghilangkannya dari chat mereka, kecuali yang aplikasinya belum diperbarui.' : own ? 'Pesan ini juga hilang dari chat di HP.' : 'Pesan ini hanya hilang di PC Anda.'}${done || (all && m.file) ? ' File yang sudah tersimpan di folder tidak ikut terhapus.' : ''}</p>
      <div class="ends"><button class="btn quiet" data-act="closeDialog">Batal</button>
        <button class="btn ${all ? 'quiet bad' : 'danger'}" data-act="deleteMine" data-id="${esc(uid)}">${own ? 'Hapus' : 'Hapus untuk saya'}</button>
        ${all ? `<button class="btn danger" data-act="deleteAll" data-id="${esc(uid)}">Hapus untuk semua</button>` : ''}</div>`);
  },
  deleteMine: (uid) => removeMessage(uid, false),
  deleteAll: (uid) => removeMessage(uid, true),
  askDeleteChat: (id) => {
    const g = group(id);
    if (isOwn(id)) return openDialog(`<h2>Hapus semua isi chat ini?</h2>
      <p class="field">Catatan dan pesannya hilang di PC ini dan di HP, dan tidak bisa dikembalikan. File yang sudah tersimpan tidak ikut terhapus.</p>
      <div class="ends"><button class="btn quiet" data-act="closeDialog">Batal</button><button class="btn danger" data-act="deleteChat" data-id="${esc(id)}">Hapus chat</button></div>`);
    openDialog(`<h2>Hapus chat dengan ${esc(chatWith(id).name)}?</h2>
      <p class="field">Semua pesannya hilang di PC ini dan tidak bisa dikembalikan. ${!g ? 'Kontaknya tetap ada.' : g.state === 'in' ? 'Anda tetap menjadi anggota grup.' : 'Grupnya juga hilang dari daftar.'} Chat di PC lain dan file yang sudah tersimpan tidak ikut terhapus.</p>
      <div class="ends"><button class="btn quiet" data-act="closeDialog">Batal</button><button class="btn danger" data-act="deleteChat" data-id="${esc(id)}">Hapus chat</button></div>`);
  },
  deleteChat: async (id) => {
    closeDialog();
    await invoke('delete_chat', { chat: id });
    replies.delete(id);
    edits.delete(id);
    delete drafts[id];
    if (state.chat === id) {
      $('#text').value = '';
      state.chat = null;
      state.messages = [];
    }
    Object.assign(state, await invoke('snapshot'));
    render();
    toast('Chat dihapus');
  },
  askForward: (uid) => {
    const groups = state.groups.filter((g) => g.state === 'in');
    openDialog(`<form id="forward-form" data-id="${esc(uid)}"><h2>Teruskan ke</h2>
      <div class="picks">${pickHtml([state.own, ...groups, ...state.people].filter((p) => !isOwn(p.id) || !isOwn(state.chat)))}</div>
      <div class="ends"><button class="btn quiet" type="button" data-act="closeDialog">Batal</button><button class="btn">Teruskan</button></div></form>`);
  },
};
async function removeMessage(uid, all) {
  closeDialog();
  await invoke('delete_message', { chat: state.chat, uid, all });
  if (replies.get(state.chat) === uid) replies.delete(state.chat);
  if (edits.get(state.chat) === uid) stopEdit(state.chat);
  drawReply();
}
const MENU_FORMS = {
  'forward-form': (form) => once(form, async () => {
    const to = picked();
    await invoke('forward', { chat: state.chat, uid: form.dataset.id, to });
    closeDialog();
    toast(to.length > 1 ? `Diteruskan ke ${to.length} percakapan` : `Diteruskan ke ${chatWith(to[0]).name}`);
  }),
};
