// Tampilan grup. Memakai $, esc, icon, iconBtn, avatar, person, state, invoke, toast, render, hour dari app.js.

const group = (id) => state.groups.find((g) => g.id === id);
const memberName = (g, id) =>
  id === state.me.id ? 'Anda' : person(id)?.name ?? g.members.find((m) => m.id === id)?.name ?? 'Tidak dikenal';
const isOnline = (id) => id === state.me.id || !!person(id)?.online;

function groupLast(g) {
  if (!g.last) return '';
  if (g.last.status === 'note') return g.last.text;
  return `${g.last.me ? 'Anda' : memberName(g, g.last.sender)}: ${preview(g.last.text)}`;
}

function groupStatus({ got, read, total }) {
  if (!total) return '✓ Tersimpan';
  if (read) return `✓✓ Dibaca ${read} dari ${total}`;
  return got ? `✓ Terkirim ke ${got} dari ${total}` : 'Menunggu online';
}

// Isi satu pesan grup. `prev`: pesan sebelumnya, supaya nama tidak diulang untuk pesan beruntun.
function groupMessageHtml(g, m, prev) {
  if (m.status === 'note') return `<p class="day">${esc(m.text)}</p>`;
  const named = !m.me && prev?.sender !== m.sender;
  return `<div class="msg ${m.me ? 'mine' : ''}">
    ${named ? `<strong class="from from${parseInt(m.sender.slice(0, 4), 16) % 6}">${esc(memberName(g, m.sender))}</strong>` : ''}${textHtml(m, m.sender)}
    <small class="meta">${hour(m.ts)}${m.me ? ` · ${groupStatus(m.tally)}` : ''}${keepHtml(m)}</small></div>`;
}

function groupHeadHtml(g) {
  const about = g.state === 'in' ? `${g.members.length} anggota · ${g.members.filter((m) => isOnline(m.id)).length} online` : 'Anda bukan anggota lagi';
  return `${avatar(g)}<div class="grow"><h2>${esc(g.name)}</h2>${typingHtml(g) || `<small>${about}</small>`}</div>${iconBtn('groupInfo', g.id, 'info', 'Info grup')}`;
}

/* ---------- Kotak dialog ---------- */
let infoOpen = null; // ID grup yang infonya sedang terbuka
function openDialog(html) {
  infoOpen = null;
  $('#dialog').innerHTML = html;
  if (!$('#dialog').open) $('#dialog').showModal();
}
const closeDialog = () => $('#dialog').close();

const pickHtml = (people) => people.map((p) => `<label class="pick">${avatar(p)}
    <span class="grow"><strong>${esc(p.name)}</strong><small>${esc(p.pc)}</small></span>
    <input type="checkbox" value="${esc(p.id)}"></label>`).join('');
const picked = () => [...document.querySelectorAll('#dialog .pick input:checked')].map((i) => i.value);

function groupInfoHtml(g) {
  const inside = g.state === 'in';
  const boss = inside && g.owner === state.me.id;
  const list = g.members.map(({ id }) => `<li class="pick">${avatar({ id, name: id === state.me.id ? state.me.name : memberName(g, id), online: isOnline(id), photo: id === state.me.id ? state.me.photo : person(id)?.photo })}
      <span class="grow"><strong>${esc(memberName(g, id))}</strong></span>
      ${id === g.owner ? '<span class="tag">Pengelola</span>' : boss ? `<button class="btn quiet" data-act="removeMember" data-id="${esc(id)}">Keluarkan</button>` : ''}</li>`).join('');
  return `<h2>${esc(g.name)}</h2><small>${inside ? `${g.members.length} anggota` : 'Anda bukan anggota lagi. Riwayat chat masih bisa dibaca.'}</small>
    <ul class="picks">${inside ? list : ''}</ul>
    <div class="ends">${boss && state.people.some((p) => !g.members.some((m) => m.id === p.id)) ? `<button class="btn quiet" data-act="addMembers" data-id="${g.id}">Tambah anggota</button>` : ''}
      <button class="btn quiet bad" data-act="askLeave" data-id="${g.id}">${inside ? 'Keluar dari grup' : 'Hapus dari daftar'}</button>
      <button class="btn" data-act="closeDialog">Tutup</button></div>`;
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

const GROUP_ACTIONS = {
  closeDialog,
  newGroup: () => {
    if (!state.people.length) return toast('Belum ada orang lain. Buka aplikasi ini di PC lain dulu.');
    openDialog(`<form id="group-form"><h2>Buat grup</h2>
      <div class="field"><label for="group-name">Nama grup</label><input id="group-name" maxlength="40" required autofocus autocomplete="off" placeholder="Contoh: Tim Gudang"></div>
      <strong>Pilih anggota</strong><div class="picks">${pickHtml(state.people)}</div>
      <div class="ends"><button class="btn quiet" type="button" data-act="closeDialog">Batal</button><button class="btn">Buat grup</button></div></form>`);
  },
  groupInfo: (id) => {
    openDialog('');
    infoOpen = id;
    delete $('#dialog').dataset.shown;
    updateGroupInfo();
  },
  addMembers: (id) => openDialog(`<form id="member-form" data-id="${esc(id)}"><h2>Tambah anggota</h2>
      <div class="picks">${pickHtml(state.people.filter((p) => !group(id).members.some((m) => m.id === p.id)))}</div>
      <div class="ends"><button class="btn quiet" type="button" data-act="groupInfo" data-id="${esc(id)}">Kembali</button><button class="btn">Tambahkan</button></div></form>`),
  removeMember: (member) => invoke('remove_member', { group: infoOpen, member }),
  askLeave: (id) => {
    const g = group(id);
    const inside = g.state === 'in';
    const handOver = inside && g.owner === state.me.id && g.members.length > 1;
    openDialog(`<h2>${inside ? 'Keluar dari' : 'Hapus'} ${esc(g.name)}?</h2>
      <p class="field">${inside ? 'Anda tidak akan menerima pesan baru, dan grup ini hilang dari daftar chat.' : 'Grup ini hilang dari daftar chat.'}${handOver ? ' Pengelolaan grup diteruskan ke anggota lain.' : ''}</p>
      <div class="ends"><button class="btn quiet" data-act="groupInfo" data-id="${g.id}">Batal</button>
        <button class="btn danger" data-act="leaveGroup" data-id="${g.id}">${inside ? 'Keluar' : 'Hapus'}</button></div>`);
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
  if (!picked().length) return toast('Pilih minimal satu anggota');
  const button = form.querySelector('.btn:not([type])');
  button.disabled = true;
  try {
    await work();
  } finally {
    button.disabled = false;
  }
}
const GROUP_FORMS = {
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
