// Link di dalam pesan: bisa diklik, dan punya kartu berisi judul dan gambar situsnya.
// Kartunya diambil PC pengirim (site.rs). Memakai $, esc, icon, iconBtn, state, invoke, toast, put dari app.js.

// Aturannya harus sama dengan `first_link` di site.rs dan dengan hp.js.
const LINKS = /\b(?:https?:\/\/|www\.)[^\s<>"]+/gi;
function cutLink(url) {
  while (/['.,;:!?)\]}*]$/.test(url) && !(url.endsWith(')') && url.split('(').length >= url.split(')').length)) url = url.slice(0, -1);
  return /^(?:https?:\/\/|www\.)./i.test(url) ? url : '';
}
const firstLink = (text) => (text.match(LINKS) ?? []).map(cutLink).find(Boolean) ?? '';
function siteName(url) {
  try { return new URL(/^www\./i.test(url) ? `https://${url}` : url).hostname.replace(/^www\./, ''); } catch { return url; }
}

// Tanpa href: alamatnya dibuka di browser, bukan di jendela aplikasi ini.
function linked(text) {
  let out = '';
  let at = 0;
  for (const m of text.matchAll(LINKS)) {
    const url = cutLink(m[0]);
    if (!url) continue;
    out += `${esc(text.slice(at, m.index))}<a class="url" role="link" tabindex="0" data-act="openLink" data-id="${esc(url)}">${esc(url)}</a>`;
    at = m.index + url.length;
  }
  return out + esc(text.slice(at));
}
const siteHtml = (m, from) => (m.card ? `<button type="button" class="site" data-act="openLink" data-id="${esc(m.card.url)}">
  ${m.card.image ? `<span class="site-pic"><img alt="" data-media="${m.card.image}" data-from="${esc(m.me ? state.me.id : from)}"></span>` : ''}
  <span class="site-text"><strong>${esc(m.card.title)}</strong>${m.card.about ? `<span>${esc(m.card.about)}</span>` : ''}<small>${icon('link')}${esc(siteName(m.card.url))}</small></span></button>` : '');

/* ---------- Pratinjau di atas kolom ketik ---------- */
let ahead = { url: '', card: null };
const cuts = new Map(); // percakapan -> link yang dikirim tanpa kartu
let aheadTimer;
// Pesan yang diedit tidak memakai pratinjau: kartunya menyesuaikan sendiri.
const linkNow = () => ($('#text') && !edits.has(state.chat) ? firstLink($('#text').value) : '');
function drawAhead() {
  const bar = $('#ahead');
  if (!bar) return;
  const { card } = ahead;
  const show = !!card && ahead.url === linkNow() && cuts.get(state.chat) !== ahead.url;
  const stay = keepEnd();
  bar.hidden = !show;
  put(bar, show ? `${card.image ? `<img alt="" data-media="${card.image}" data-from="${state.me.id}">` : `<span class="no-pic">${icon('link')}</span>`}
    <div class="grow"><strong>${esc(card.title)}</strong><small>${esc(siteName(card.url))}</small></div>${iconBtn('cutCard', '', 'cross', tr('Kirim tanpa pratinjau'))}` : '');
  stay();
}
function checkLink(wait = 500) {
  const url = linkNow();
  if (!url) cuts.delete(state.chat);
  if (url !== ahead.url) {
    ahead = { url, card: null };
    clearTimeout(aheadTimer);
    if (url) {
      aheadTimer = setTimeout(async () => {
        const card = await invoke('link_card', { text: url }).catch(() => null);
        if (ahead.url !== url) return;
        ahead.card = card;
        drawAhead();
      }, wait);
    }
  }
  drawAhead();
}
document.addEventListener('input', (e) => { if (e.target.id === 'text') checkLink(); });
document.addEventListener('keydown', (e) => {
  if (e.key === 'Enter' && e.target.matches('a.url')) LINK_ACTIONS.openLink(e.target.dataset.id).catch(toast);
});

const LINK_ACTIONS = {
  openLink: (url) => invoke('open_link', { url }),
  copyLink: async (url) => {
    await navigator.clipboard.writeText(url);
    toast(tr('Link disalin'));
  },
  cutCard: () => {
    cuts.set(state.chat, ahead.url);
    drawAhead();
    $('#text').focus();
  },
};
