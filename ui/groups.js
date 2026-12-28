// Tampilan grup. Memakai $, esc, icon, iconBtn, avatar, person, state, invoke, toast, render, hour dari app.js.

const group = (id) => state.groups.find((g) => g.id === id);
const memberName = (g, id) =>
  id === state.me.id ? tr('Anda') : person(id)?.name ?? g.members.find((m) => m.id === id)?.name ?? tr('Tidak dikenal');
const isOnline = (id) => id === state.me.id || !!person(id)?.online;

function groupLast(g) {
  if (!g.last) return '';
  if (g.last.status === 'note') return trPc(g.last.text);
  return `${g.last.me ? tr('Anda') : memberName(g, g.last.sender)}: ${lastText(g.last)}`;
}

function groupStatus({ got, read, total }, uid) {
  if (!total) return tr('✓ Tersimpan');
  const text = read ? tr('✓✓ Dibaca {} dari {}', read, total) : got ? tr('✓ Terkirim ke {} dari {}', got, total) : tr('Menunggu online');
  return `<button type="button" class="reads" data-act="readers" data-id="${esc(uid)}" title="${tr('Lihat siapa saja')}">${text}</button>`;
}

// Isi satu pesan grup. `prev`: pesan sebelumnya, supaya nama tidak diulang untuk pesan beruntun.
function groupMessageHtml(g, m, prev) {
  if (m.status === 'note') return `<p class="day">${esc(trPc(m.text))}</p>`;
  const named = !m.me && prev?.sender !== m.sender;
  const name = named ? `<strong class="from from${parseInt(m.sender.slice(0, 4), 16) % 6}">${esc(memberName(g, m.sender))}</strong>` : '';
  if (m.file) return fileMessageHtml({ peer: g.id, uid: m.uid, me: m.me, name: m.text, from: m.sender, ...m.file }, m, name);
  return `<div class="msg ${m.me ? 'mine' : ''} ${photoOf(m.text) ? 'media' : ''}" data-uid="${esc(m.uid)}">${toolsHtml(m)}
    ${name}${urgentHtml(m)}${quoteHtml(m)}${m.gone ? goneHtml() : textHtml(m, m.sender)}
    <small class="meta">${hour(m.ts)}${m.edited ? ` · ${tr('diedit')}` : ''}${m.me && !m.gone ? ` · ${groupStatus(m.tally, m.uid)}` : ''}${keepHtml(m)}</small>${reactsHtml(m)}</div>`;
}

function groupHeadHtml(g) {
  const about = g.state === 'in' ? `${tr('{} anggota', g.members.length)} · ${tr('{} online', g.members.filter((m) => isOnline(m.id)).length)}` : tr('Anda bukan anggota lagi');
  return `${avatar(g)}<div class="grow"><h2>${esc(g.name)}</h2>${typingHtml(g) || roomHtml(g) || `<small>${about}${g.muted ? ` · ${tr('dibisukan')}` : ''}</small>`}</div>${roomBtns(g)}${iconBtn('groupInfo', g.id, 'info', tr('Info grup'))}${iconBtn('askDeleteChat', g.id, 'trash', tr('Hapus chat'))}`;
}

/* ---------- Kotak dialog ---------- */
let infoOpen = null; // ID grup yang infonya sedang terbuka
let readersOpen = null; // { group, uid } pesan yang daftar pembacanya sedang terbuka
function openDialog(html) {
  stopTest();
  infoOpen = readersOpen = null;
  $('#dialog').innerHTML = html;
  if (!$('#dialog').open) $('#dialog').showModal();
}
const closeDialog = () => $('#dialog').close();

const pickHtml = (people, on = false) => people.map((p) => `<label class="pick">${avatar(p)}
    <span class="grow"><strong>${esc(p.name)}</strong><small>${isOwn(p.id) ? tr('Catatan untuk diri sendiri') : p.members ? tr('Grup, {} anggota', p.members.length) : esc(p.pc)}</small></span>
    <input type="checkbox" value="${esc(p.id)}" ${on ? 'checked' : ''}></label>`).join('');
const picked = () => [...document.querySelectorAll('#dialog .pick input:checked')].map((i) => i.value);

function groupInfoHtml(g) {
  const inside = g.state === 'in';
  const boss = inside && g.owner === state.me.id;
  const list = g.members.map(({ id }) => `<li class="pick">${avatar({ id, name: id === state.me.id ? state.me.name : memberName(g, id), online: isOnline(id), photo: id === state.me.id ? state.me.photo : person(id)?.photo })}
      <span class="grow"><strong>${esc(memberName(g, id))}</strong></span>
      ${id === g.owner ? `<span class="tag">${tr('Pengelola')}</span>` : boss ? `<button class="btn quiet" data-act="removeMember" data-id="${esc(id)}">${tr('Keluarkan')}</button>` : ''}</li>`).join('');
  return `<div class="group-top">${avatar(g)}<div class="grow"><h2>${esc(g.name)}</h2><small>${inside ? tr('{} anggota', g.members.length) : tr('Anda bukan anggota lagi. Riwayat chat masih bisa dibaca.')}</small></div></div>
    ${boss ? `<div class="group-edit"><input type="file" id="group-photo" accept="image/*" hidden>
      <button class="btn quiet" data-act="renameGroup" data-id="${g.id}">${tr('Ganti nama')}</button>
      <button class="btn quiet" data-act="pickGroupPhoto">${g.photo ? tr('Ganti foto') : tr('Pilih foto')}</button>
      ${g.photo ? `<button class="btn quiet" data-act="dropGroupPhoto" data-id="${g.id}">${tr('Hapus foto')}</button>` : ''}</div>` : ''}
    ${inside ? `<div class="set"><label for="group-mute">${tr('Bisukan grup')}<small class="hint">${tr('Pesan tetap masuk, tanpa bunyi dan notifikasi. Hanya di PC ini.')}</small></label>
      <input type="checkbox" class="switch" id="group-mute" ${g.muted ? 'checked' : ''}></div>` : ''}
    <ul class="picks">${inside ? list : ''}</ul>
    <div class="ends">${boss && state.people.some((p) => !g.members.some((m) => m.id === p.id)) ? `<button class="btn quiet" data-act="addMembers" data-id="${g.id}">${tr('Tambah anggota')}</button>` : ''}
      <button class="btn quiet bad" data-act="askLeave" data-id="${g.id}">${inside ? tr('Keluar dari grup') : tr('Hapus dari daftar')}</button>
      <button class="btn" data-act="closeDialog">${tr('Tutup')}</button></div>`;
}

// Daftar anggota ikut berubah selama kotaknya terbuka.
function updateGroupInfo() {
  const g = infoOpen && $('#dialog').open && group(infoOpen);
  if (!g) return;
  const html = groupInfoHtml(g);
  if ($('#dialog').dataset.shown === html) return;
  $('#dialog').innerHTML = html;
  $('#dialog').dataset.shown = html;
}

// Siapa yang sudah membaca satu pesan. Ikut berubah selama kotaknya terbuka.
async function updateReaders() {
  const open = $('#dialog').open && readersOpen;
  const g = open && group(open.group);
  if (!g) return;
  const list = await invoke('group_readers', open);
  if (readersOpen !== open) return;
  const part = (title, want) => {
    const some = list.filter(([, s]) => s === want);
    return some.length ? `<h3>${title} (${some.length})</h3><ul>${some.map(([id]) =>
      `<li class="pick">${avatar({ id, name: memberName(g, id), online: isOnline(id), photo: person(id)?.photo })}<span class="grow"><strong>${esc(memberName(g, id))}</strong></span></li>`).join('')}</ul>` : '';
  };
  const html = `<h2>${tr('Info pesan')}</h2><div class="picks">${part(tr('Sudah dibaca'), 'read')}${part(tr('Sudah sampai, belum dibaca'), 'sent')}${part(tr('Belum sampai'), 'wait')}</div>
    <div class="ends"><button class="btn" data-act="closeDialog">${tr('Tutup')}</button></div>`;
  if ($('#dialog').dataset.shown === html) return;
  $('#dialog').innerHTML = html;
  $('#dialog').dataset.shown = html;
  fillImages();
}

document.addEventListener('change', (e) => {
  const id = infoOpen;
  if (e.target.id === 'group-mute') invoke('mute_group', { group: id, on: e.target.checked }).catch(toast);
  if (e.target.id === 'group-photo' && e.target.files[0]) {
    cropPhoto(e.target.files[0]).then((data) => invoke('set_group_photo', { group: id, data })).catch(toast);
    e.target.value = '';
  }
});

const GROUP_ACTIONS = {
  closeDialog,
  newGroup: () => {
    if (!state.people.length) return toast(tr('Belum ada orang lain. Buka aplikasi ini di PC lain dulu.'));
    openDialog(`<form id="group-form"><h2>${tr('Buat grup')}</h2>
      <div class="field"><label for="group-name">${tr('Nama grup')}</label><input id="group-name" maxlength="40" required autofocus autocomplete="off" placeholder="${tr('Contoh: Tim Gudang')}"></div>
      <strong>${tr('Pilih anggota')}</strong><div class="picks">${pickHtml(state.people)}</div>
      <div class="ends"><button class="btn quiet" type="button" data-act="closeDialog">${tr('Batal')}</button><button class="btn">${tr('Buat grup')}</button></div></form>`);
  },
  groupInfo: (id) => {
    openDialog('');
    infoOpen = id;
    delete $('#dialog').dataset.shown;
    updateGroupInfo();
  },
  readers: async (uid) => {
    openDialog('');
    readersOpen = { group: state.chat, uid };
    delete $('#dialog').dataset.shown;
    await updateReaders();
  },
  addMembers: (id) => openDialog(`<form id="member-form" data-id="${esc(id)}"><h2>${tr('Tambah anggota')}</h2>
      <div class="picks">${pickHtml(state.people.filter((p) => !group(id).members.some((m) => m.id === p.id)))}</div>
      <div class="ends"><button class="btn quiet" type="button" data-act="groupInfo" data-id="${esc(id)}">${tr('Kembali')}</button><button class="btn">${tr('Tambahkan')}</button></div></form>`),
  pickGroupPhoto: () => $('#group-photo').click(),
  dropGroupPhoto: (id) => invoke('set_group_photo', { group: id, data: [] }),
  renameGroup: (id) => {
    openDialog(`<form id="rename-form" data-id="${esc(id)}"><h2>${tr('Ganti nama grup')}</h2>
      <div class="field"><label for="group-name">${tr('Nama baru')}</label><input id="group-name" maxlength="40" required autocomplete="off" value="${esc(group(id).name)}"></div>
      <div class="ends"><button class="btn quiet" type="button" data-act="groupInfo" data-id="${esc(id)}">${tr('Kembali')}</button><button class="btn">${tr('Simpan')}</button></div></form>`);
    $('#group-name').select();
  },
  removeMember: (member) => invoke('remove_member', { group: infoOpen, member }),
  askLeave: (id) => {
    const g = group(id);
    const inside = g.state === 'in';
    const handOver = inside && g.owner === state.me.id && g.members.length > 1;
    openDialog(`<h2>${inside ? tr('Keluar dari') : tr('Hapus')} ${esc(g.name)}?</h2>
      <p class="field">${inside ? tr('Anda tidak akan menerima pesan baru, dan grup ini hilang dari daftar chat.') : tr('Grup ini hilang dari daftar chat.')}${handOver ? ` ${tr('Pengelolaan grup diteruskan ke anggota lain.')}` : ''}</p>
      <div class="ends"><button class="btn quiet" data-act="groupInfo" data-id="${g.id}">${tr('Batal')}</button>
        <button class="btn danger" data-act="leaveGroup" data-id="${g.id}">${inside ? tr('Keluar') : tr('Hapus')}</button></div>`);
  },
  leaveGroup: async (id) => {
    await invoke('leave_group', { group: id });
    closeDialog();
    if (state.chat === id) state.chat = null;
    Object.assign(state, await invoke('snapshot'));
    render();
  },
};

// Tombol dikunci selama diproses supaya klik ganda tidak membuat dua grup.
async function once(form, work) {
  if (!picked().length) return toast(tr('Pilih minimal satu'));
  const button = form.querySelector('.btn:not([type])');
  button.disabled = true;
  try {
    await work();
  } finally {
    button.disabled = false;
  }
}
const GROUP_FORMS = {
  'rename-form': async (form) => {
    const { id } = form.dataset;
    await invoke('rename_group', { group: id, name: $('#group-name').value });
    Object.assign(state, await invoke('snapshot'));
    GROUP_ACTIONS.groupInfo(id);
  },
  'group-form': (form) => once(form, async () => {
    const id = await invoke('create_group', { name: $('#group-name').value, members: picked() });
    closeDialog();
    Object.assign(state, await invoke('snapshot'));
    await ACTIONS.open(id);
  }),
  'member-form': (form) => once(form, async () => {
    const { id } = form.dataset;
    await invoke('add_members', { group: id, members: picked() });
    Object.assign(state, await invoke('snapshot'));
    GROUP_ACTIONS.groupInfo(id);
  }),
};
