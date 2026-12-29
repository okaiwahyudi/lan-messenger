const { invoke } = window.__TAURI__.core;
// Nama dan isi pesan datang dari PC lain: selalu lewat esc().
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const list = document.querySelector('#list');
const LASTS = 3000;
let lastSound = 0;
let lastLoud = false;
const cards = new Map(); // orang dan ukurannya -> { no, el, left, since, timer }

const initials = (n) => n.split(/[\s._-]+/).filter(Boolean).map((w) => [...w][0]).slice(0, 2).join('').toUpperCase();
const smallHtml = (n) => `<button class="small" data-act="notice_open" data-peer="${esc(n.peer)}">
  <span class="face tone${(parseInt(n.peer.slice(0, 4), 16) || 0) % 6}">${esc(initials(n.name))}</span>
  <span class="text"><strong>${esc(n.name)}</strong><span>${esc(n.text)}</span></span>
  ${n.count > 1 ? `<i>${n.count}</i>` : ''}</button>`;
const bigHtml = (n) => `<div class="card ${n.ping ? 'ping' : ''}">
  <header><strong>${esc(n.name)}</strong>${n.count > 1 ? `<b>${tr('{} pesan', n.count)}</b>` : ''}</header>
  <p>${esc(n.text)}</p>
  <footer><button class="open" data-act="notice_open" data-peer="${esc(n.peer)}">${tr('Buka chat')}</button>
    <button data-act="notice_close" data-peer="${esc(n.peer)}">${tr('Tutup')}</button></footer></div>`;

async function face(el, [hash, from]) {
  try {
    const img = new Image();
    img.alt = '';
    img.src = URL.createObjectURL(new Blob([await invoke('media', { from, hash })]));
    el.querySelector('.face')?.append(img);
  } catch { /* Fotonya belum sampai: hurufnya saja. */ }
}

function run(c) {
  c.since = Date.now();
  c.timer = setTimeout(() => invoke('notice_expire', { no: c.no }), c.left);
}
function newCard(n) {
  const c = { no: n.no, el: document.createElement('li'), left: LASTS };
  c.el.className = n.big ? '' : 'calm';
  if (n.big) return c;
  // Selama mouse di atasnya, kotaknya tidak menutup.
  c.el.onmouseenter = () => { clearTimeout(c.timer); c.left = Math.max(1000, c.left - (Date.now() - c.since)); };
  c.el.onmouseleave = () => { clearTimeout(c.timer); run(c); };
  run(c);
  return c;
}

async function show(sound) {
  setLang(await invoke('language'));
  const all = await invoke('notices');
  const keep = new Set();
  for (const n of all) {
    const key = `${n.peer} ${n.big}`;
    keep.add(key);
    let c = cards.get(key);
    if (!c) cards.set(key, c = newCard(n));
    // Pesan berikutnya dari orang yang sama: hitungannya mulai lagi.
    if (c.no !== n.no) {
      c.no = n.no;
      c.left = LASTS;
      if (!n.big) { clearTimeout(c.timer); if (!c.el.matches(':hover')) run(c); else c.since = Date.now(); }
    }
    const html = n.big ? bigHtml(n) : smallHtml(n);
    if (c.html !== html) {
      c.html = html;
      c.el.innerHTML = html;
      if (n.photo && !n.big) face(c.el, n.photo);
    }
  }
  for (const [key, c] of cards) {
    if (keep.has(key)) continue;
    clearTimeout(c.timer);
    cards.delete(key);
  }
  list.replaceChildren(...all.map((n) => cards.get(`${n.peer} ${n.big}`).el));
  // Pesan beruntun cukup berbunyi sekali, tetapi pesan penting tetap terdengar walau baru ada pesan biasa.
  const last = all.filter((n) => n.peer).sort((a, b) => b.no - a.no)[0];
  if (sound && last && (Date.now() - lastSound > 2500 || (last.big && !lastLoud))) {
    lastSound = Date.now();
    lastLoud = last.big;
    playSound(last.big).catch(() => {});
  }
}
document.addEventListener('click', (e) => {
  const b = e.target.closest('[data-act]');
  if (b) invoke(b.dataset.act, { peer: b.dataset.peer });
});
window.__TAURI__.event.listen('notice', (e) => show(e.payload)).then(() => show(true));
