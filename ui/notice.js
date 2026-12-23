const { invoke } = window.__TAURI__.core;
// Nama dan isi pesan datang dari PC lain: selalu lewat esc().
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const list = document.querySelector('#list');
let lastSound = 0;

async function show(sound) {
  const all = await invoke('notices');
  list.innerHTML = all.map((n) => `<li><div class="card ${n.ping ? 'ping' : ''}">
    <header><strong>${esc(n.name)}</strong>${n.count > 1 ? `<b>${n.count} pesan</b>` : ''}</header>
    <p>${esc(n.text)}</p>
    <footer><button class="open" data-act="notice_open" data-peer="${esc(n.peer)}">Buka chat</button>
      <button data-act="notice_close" data-peer="${esc(n.peer)}">Tutup</button></footer></div></li>`).join('');
  // Pesan beruntun cukup berbunyi sekali.
  if (sound && all.length && Date.now() - lastSound > 2500) {
    lastSound = Date.now();
    playSound().catch(() => {});
  }
}
document.addEventListener('click', (e) => {
  const b = e.target.closest('[data-act]');
  if (b) invoke(b.dataset.act, { peer: b.dataset.peer });
});
window.__TAURI__.event.listen('notice', (e) => show(e.payload)).then(() => show(true));
