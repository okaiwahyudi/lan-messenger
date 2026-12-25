// Tangkap layar, potong, dan coret sebelum dikirim. Gambarnya baru keluar dari PC ini setelah tombol Kirim.

const TOOLS = [['crop', 'Potong', 'crop'], ['arrow', 'Panah', 'arrow'], ['box', 'Kotak', 'box'], ['pen', 'Coret', 'pencil'], ['hide', 'Samarkan', 'hide']];
const INKS = ['#ff3b30', '#ffcc00', '#2f8cff'];
let shot = null; // { peer, image, ops, tool, ink, draft }
viewer.addEventListener('close', () => { shot?.image.close(); shot = null; });

async function takeShot(id = '') {
  const peer = shot?.peer ?? state.chat;
  const data = await invoke('screenshot', { id });
  const image = await createImageBitmap(new Blob([data], { type: 'image/bmp' }));
  const screens = await invoke('screens');
  shot?.image.close();
  shot = { peer, image, screens, ops: [], tool: 'crop', ink: INKS[0], draft: null };
  showViewer(`<header class="shot-head"><div class="grow"><strong>Screenshot</strong><small>${tr('Seret untuk memotong atau menandai')}</small></div>
      ${screens.length > 1 ? screens.map((s) => `<button class="btn quiet" data-act="shotScreen" data-id="${esc(s.id)}">${esc(trPc(s.name))}</button>`).join('') : ''}${closeBtn()}</header>
    <main><canvas id="shot"></canvas></main>
    <div class="shot-tools">${TOOLS.map(([id2, label, ic]) => `<button type="button" data-act="shotTool" data-id="${id2}">${icon(ic)}${tr(label)}</button>`).join('')}
      <span class="inks">${INKS.map((c, i) => `<button type="button" class="ink${i}" data-act="shotInk" data-id="${c}" aria-label="${tr('Warna {}', [tr('merah'), tr('kuning'), tr('biru')][i])}"></button>`).join('')}</span>
      <button type="button" data-act="shotUndo">${icon('undo')}${tr('Urungkan')}</button>
      <button class="btn" type="button" data-act="shotDone">${tr('Lanjut')}</button></div>`);
  drawShot();
}

const area = () => shot.ops.findLast((o) => o.tool === 'crop') ?? { x: 0, y: 0, w: shot.image.width, h: shot.image.height };
const boxOf = ({ from: a, to: b }) => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) });

function paintShot(canvas) {
  const a = area();
  Object.assign(canvas, { width: a.w, height: a.h });
  const g = canvas.getContext('2d');
  g.translate(-a.x, -a.y);
  g.drawImage(shot.image, 0, 0);
  const line = Math.max(3, shot.image.width / 480);
  Object.assign(g, { lineWidth: line, lineCap: 'round', lineJoin: 'round' });
  for (const o of shot.draft ? [...shot.ops, shot.draft] : shot.ops) {
    g.strokeStyle = g.fillStyle = o.ink;
    const b = boxOf(o);
    if (o.tool === 'box') g.strokeRect(b.x, b.y, b.w, b.h);
    if (o.tool === 'pen') {
      g.beginPath();
      o.points.forEach((p) => g.lineTo(p.x, p.y));
      g.stroke();
    }
    if (o.tool === 'arrow') {
      const turn = Math.atan2(o.to.y - o.from.y, o.to.x - o.from.x);
      const head = line * 5;
      g.beginPath();
      g.moveTo(o.from.x, o.from.y);
      g.lineTo(o.to.x - Math.cos(turn) * head * 0.7, o.to.y - Math.sin(turn) * head * 0.7);
      g.stroke();
      g.beginPath();
      g.moveTo(o.to.x, o.to.y);
      for (const side of [2.6, -2.6]) g.lineTo(o.to.x + Math.cos(turn + side) * head, o.to.y + Math.sin(turn + side) * head);
      g.fill();
    }
    // Isi yang disamarkan dibuang, bukan ditumpuk: dirata-ratakan jadi kotak besar dari gambar aslinya.
    if (o.tool === 'hide' && b.w >= 1 && b.h >= 1) {
      const small = new OffscreenCanvas(Math.max(1, Math.round(b.w / 24)), Math.max(1, Math.round(b.h / 24)));
      const s = small.getContext('2d');
      s.imageSmoothingQuality = 'high';
      s.drawImage(shot.image, b.x, b.y, b.w, b.h, 0, 0, small.width, small.height);
      g.imageSmoothingEnabled = false;
      g.drawImage(small, b.x, b.y, b.w, b.h);
      g.imageSmoothingEnabled = true;
    }
    if (o === shot.draft && o.tool === 'crop') {
      g.fillStyle = 'rgb(0 0 0 / .55)';
      g.beginPath();
      g.rect(a.x, a.y, a.w, a.h);
      g.rect(b.x, b.y, b.w, b.h);
      g.fill('evenodd');
    }
  }
}
function drawShot() {
  paintShot($('#shot'));
  document.querySelectorAll('[data-act=shotTool]').forEach((b) => b.setAttribute('aria-pressed', b.dataset.id === shot.tool));
  document.querySelectorAll('[data-act=shotInk]').forEach((b) => b.setAttribute('aria-pressed', b.dataset.id === shot.ink));
  $('[data-act=shotUndo]').disabled = !shot.ops.length;
}

function shotPoint(e) {
  const r = $('#shot').getBoundingClientRect();
  const a = area();
  const at = (v, start, size, from, full) => Math.round(from + Math.max(0, Math.min(1, (v - start) / size)) * full);
  return { x: at(e.clientX, r.left, r.width, a.x, a.w), y: at(e.clientY, r.top, r.height, a.y, a.h) };
}
document.addEventListener('pointerdown', (e) => {
  if (e.target.id !== 'shot' || e.button) return;
  e.target.setPointerCapture(e.pointerId);
  const p = shotPoint(e);
  shot.draft = { tool: shot.tool, ink: shot.ink, from: p, to: p, points: [p] };
});
document.addEventListener('pointermove', (e) => {
  if (!shot?.draft) return;
  const p = shotPoint(e);
  shot.draft.to = p;
  shot.draft.points.push(p);
  paintShot($('#shot'));
});
document.addEventListener('pointerup', () => {
  if (!shot?.draft) return;
  const o = shot.draft;
  shot.draft = null;
  const b = boxOf(o);
  // Klik tanpa menyeret tidak berarti apa-apa.
  const big = o.tool === 'pen' ? o.points.length > 2 : o.tool === 'arrow' ? b.w + b.h > 8 : b.w > 8 && b.h > 8;
  if (big) shot.ops.push({ ...o, ...b });
  drawShot();
});

const SHOT_ACTIONS = {
  shot: () => takeShot(),
  shotScreen: (id) => takeShot(id),
  shotTool: (id) => { shot.tool = id; drawShot(); },
  shotInk: (c) => { shot.ink = c; if (['crop', 'hide'].includes(shot.tool)) shot.tool = 'arrow'; drawShot(); },
  shotUndo: () => { shot.ops.pop(); drawShot(); },
  shotDone: async () => {
    const { peer } = shot;
    const canvas = document.createElement('canvas');
    paintShot(canvas);
    const blob = await new Promise((done) => { canvas.toBlob(done, 'image/png'); });
    viewer.close();
    await pasteFiles(peer, [new File([blob], `Screenshot ${stamp()}.png`)]);
  },
};
