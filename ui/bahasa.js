// Bahasa tampilan, dipakai jendela PC, kotak notifikasi, dan halaman HP. Kuncinya kalimat Indonesia di kode;
// padanannya di en.js. Yang disimpan dan dikirim ke PC lain selalu Indonesia, baru diterjemahkan saat ditampilkan.
let lang = 'id';
const LANGUAGES = [['system', 'Ikuti Windows'], ['id', 'Indonesia'], ['en', 'English']];
const LOCALE = () => (lang === 'en' ? 'en-GB' : 'id-ID');

// "satu||banyak" dipilih dari angka pertama. {} diisi berurutan.
function fillIn(text, args) {
  const [one, many = one] = text.split('||');
  let i = 0;
  return (Number(args[0]) === 1 ? one : many).replace(/\{\}/g, () => args[i++] ?? '');
}
const tr = (key, ...args) => fillIn((lang === 'en' && Object.hasOwn(EN.ui, key) && EN.ui[key]) || key, args);

// Kalimat jadi dari Rust: pesan kesalahan dan catatan grup. Yang paling panjang dicoba dulu.
let patterns;
function trPc(text) {
  const s = String(text);
  if (lang !== 'en') return s;
  if (Object.hasOwn(EN.pc, s)) return EN.pc[s];
  patterns ??= Object.entries(EN.pc).filter(([k]) => k.includes('{}')).sort(([a], [b]) => b.length - a.length)
    .map(([k, v]) => [new RegExp(`^${k.split('{}').map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('(.*?)')}$`, 's'), v]);
  for (const [re, v] of patterns) {
    const m = re.exec(s);
    if (m) return fillIn(v, m.slice(1));
  }
  return s;
}
// Isi kutipan yang dibuat aplikasi, bukan yang ditulis orang.
const trShort = (text) => (['Pesan dihapus', 'Foto', 'Pesan suara'].includes(text) ? tr(text) : text);
// Judul yang ditulis changes.rs di depan pengumuman.
const trHead = (text) => (lang === 'en' ? text.replace(/^📢 Pengumuman\n/, `📢 ${tr('Pengumuman')}\n`) : text);

function setLang(to) {
  lang = to === 'en' ? 'en' : 'id';
  document.documentElement.lang = lang;
  for (const el of document.querySelectorAll('[data-tr]')) el.setAttribute('aria-label', tr(el.dataset.tr));
}
