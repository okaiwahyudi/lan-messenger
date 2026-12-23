// Telepon dan video call grup. Tiap peserta menyambung langsung ke peserta lain; tidak ada PC yang menjadi pusat.
// Memakai call, begin, connected, finish, setMic, setVideo, renderCall dari call.js dan group, memberName dari groups.js.

const MAX_ROOM = 8;
const HERE_EVERY = 4000;
const GONE_AFTER = 15000;
const ROOM_JOIN_LIMIT = 20000;
// grup -> Map(orang -> { sid, mic, video, wantVideo, at }). Berisi semua yang sedang ikut, selain PC ini.
const rooms = new Map();
const roomOf = (id) => rooms.get(id) ?? new Map();

// Panggilan grup memakai objek `call` yang sama dengan panggilan biasa, ditambah:
//   room   : ID grup (juga di `peer`)
//   sid    : berganti setiap kali ikut, supaya sisa sinyal dari sambungan sebelumnya tidak terpakai
//   peers  : Map(orang -> { sid, pc, player, view, on })
const newRoom = (id, more) => {
  const sid = crypto.randomUUID();
  return { id: sid, sid, room: id, peer: id, peers: new Map(), declined: new Set(), ...more };
};
const roomSignal = (c, kind, data = '', to = null) => invoke('room_signal', { group: c.room, to, kind, data });
const tellHere = (c, kind = 'here', to = null) =>
  roomSignal(c, kind, JSON.stringify({ sid: c.sid, mic: c.mic, video: c.video, wantVideo: !!c.wantVideo }), to);
// Padanan sinyal panggilan biasa.
function roomTell(c, kind) {
  if (kind === 'reject') return roomSignal(c, 'decline');
  if (kind === 'end') return roomSignal(c, 'leave');
  return tellHere(c);
}

/* ---------- Ikut dan keluar ---------- */
async function startRoom(id, wantVideo = false) {
  if (call) return;
  const there = roomOf(id);
  if (there.size >= MAX_ROOM) return toast(`Telepon grup sudah penuh, paling banyak ${MAX_ROOM} orang`);
  const join = there.size > 0;
  const c = newRoom(id, { out: !join, sent: true, phase: join ? 'connecting' : 'ringing',
    wantVideo: wantVideo || [...there.values()].some((i) => i.wantVideo) });
  begin(c);
  await enterRoom(c, wantVideo);
}

async function enterRoom(c, withCamera) {
  try {
    // Tanpa mikrofon pun tetap bisa ikut mendengarkan.
    if (wants('micStart')) await setMic(c, true).catch(toast);
    if (withCamera && wants('camStart') && call === c) await setVideo(c, 'camera').catch(toast);
    if (call !== c) return;
    c.joined = true;
    c.rung = await tellHere(c, c.phase === 'ringing' ? 'ring' : 'here');
    if (call !== c) return;
    if (!c.rung) return finish(c, 'missed', 'Belum ada anggota grup yang online');
    c.beat = setInterval(() => tellHere(c).catch(() => {}), HERE_EVERY);
    if (c.phase === 'ringing') {
      c.stopSound = repeat([[425, 0, 1]], 4000);
      c.limit = setTimeout(() => finish(c, 'missed', 'Tidak dijawab', true), RING_LIMIT);
    } else if (c.phase === 'connecting') {
      c.limit = setTimeout(() => finish(c, 'missed', 'Tidak bisa tersambung ke telepon grup', true), ROOM_JOIN_LIMIT);
    }
    for (const who of roomOf(c.room).keys()) meet(c, who);
    renderCall();
  } catch (e) {
    finish(c, 'cancelled', e.message || e, true);
  }
}

/* ---------- Sinyal ---------- */
async function onRoom({ group: id, from, kind, data, muted }) {
  if (kind === 'leave') return goneFrom(id, from);
  const c = call?.room === id ? call : null;
  if (kind === 'decline') {
    if (c?.phase !== 'ringing') return;
    c.declined.add(from);
    toast(`${memberName(group(id), from)} menolak`);
    if (c.declined.size >= c.rung) finish(c, 'rejected', 'Semua anggota menolak', true);
    return;
  }
  const info = JSON.parse(data);
  if (kind === 'offer' || kind === 'answer') {
    if (!c?.joined || info.to !== c.sid) return;
    if (kind === 'offer') return answerTo(c, from, info);
    const p = c.peers.get(from);
    if (p?.sid === info.sid && p.pc?.signalingState === 'have-local-offer') await p.pc.setRemoteDescription({ type: 'answer', sdp: info.sdp });
    return;
  }
  if (!rooms.has(id)) rooms.set(id, new Map());
  const was = rooms.get(id).get(from);
  const next = { sid: String(info.sid), mic: !!info.mic, wantVideo: !!info.wantVideo, at: Date.now(),
    video: ['camera', 'screen'].includes(info.video) ? info.video : 'off' };
  rooms.get(id).set(from, next);
  if (c?.joined) {
    meet(c, from);
    // Kabar berkala yang isinya sama tidak menggambar ulang, supaya tombol tidak berganti di bawah jari.
    if (was?.sid !== next.sid || was.mic !== next.mic || was.video !== next.video) renderCall();
  } else if (kind === 'ring' && !muted && !c) {
    if (!group(id)) Object.assign(state, await invoke('snapshot'));
    if (group(id)) ringRoom(id, from, !!info.wantVideo);
  }
  showRooms();
}

function ringRoom(id, from, wantVideo) {
  if (call) return toast(`${memberName(group(id), from)} memulai telepon grup di ${group(id).name}`);
  // Auto answer sengaja tidak berlaku: telepon grup selalu berdering biasa.
  const c = newRoom(id, { out: false, wantVideo, phase: 'incoming', caller: from });
  begin(c);
  c.stopSound = repeat([[660, 0, 0.4], [880, 0.4, 0.5]], 2500);
  c.limit = setTimeout(() => finish(c, 'missed'), RING_LIMIT + 5000);
}

// Seseorang keluar, atau kabarnya berhenti datang.
function goneFrom(id, who) {
  const there = rooms.get(id);
  if (there?.delete(who) && !there.size) rooms.delete(id);
  const c = call;
  if (c?.room === id) {
    dropPeer(c, who);
    if (!rooms.has(id)) {
      if (c.phase === 'incoming') finish(c, 'missed');
      else if (c.phase === 'active') finish(c, 'done', 'Telepon grup berakhir', true);
      else if (c.phase === 'connecting') finish(c, 'missed', 'Telepon grup berakhir', true);
    }
    renderCall();
  }
  showRooms();
}
setInterval(() => {
  for (const [id, there] of rooms) for (const [who, i] of there) if (Date.now() - i.at > GONE_AFTER) goneFrom(id, who);
}, 3000);

// Dipanggil saat daftar kontak dan grup berubah.
function checkRoom(c) {
  const g = group(c.room);
  if (g?.state !== 'in') return finish(c, c.phase === 'active' ? 'done' : 'missed', 'Anda bukan anggota grup ini lagi', true);
  for (const who of c.peers.keys()) if (!g.members.some((m) => m.id === who)) goneFrom(c.room, who);
}

/* ---------- Sambungan ke tiap peserta ---------- */
// Yang ID-nya lebih kecil selalu yang menawarkan, supaya keduanya tidak menawarkan bersamaan.
function meet(c, who) {
  const info = roomOf(c.room).get(who);
  if (!info || c.peers.get(who)?.sid === info.sid) return;
  dropPeer(c, who);
  if (c.peers.size >= MAX_ROOM - 1) return;
  const p = { sid: info.sid };
  c.peers.set(who, p);
  tellHere(c, 'here', who).catch(() => {});
  if (c.phase === 'ringing') {
    clearTimeout(c.limit);
    c.stopSound?.();
    c.phase = 'connecting';
    c.limit = setTimeout(() => finish(c, 'missed', 'Tidak bisa tersambung ke telepon grup', true), ROOM_JOIN_LIMIT);
  }
  if (state.me.id < who) offerTo(c, who, p).catch(toast);
}
function dropPeer(c, who) {
  const p = c.peers.get(who);
  if (!p) return;
  c.peers.delete(who);
  p.pc?.close();
  if (p.player) p.player.srcObject = null;
  if (c.focus === who) c.focus = null;
}

function roomPeer(c, who, p) {
  p.pc?.close();
  p.on = false;
  p.view = null;
  const pc = new RTCPeerConnection({ iceServers: [] });
  p.pc = pc;
  p.player ??= new Audio();
  if (localStorage.speaker) p.player.setSinkId(localStorage.speaker).catch(() => {});
  pc.ontrack = (e) => {
    if (e.track.kind === 'video') {
      p.view = new MediaStream([e.track]);
      return renderCall();
    }
    p.player.srcObject = new MediaStream([e.track]);
    p.player.play().catch((err) => call === c && toast(`Suara tidak bisa diputar: ${err.message}`));
  };
  pc.onconnectionstatechange = () => {
    if (call !== c || c.peers.get(who) !== p || p.pc !== pc) return;
    if (pc.connectionState === 'connected') {
      p.on = true;
      connected(c);
      renderCall();
    }
    if (pc.connectionState === 'failed') {
      pc.close();
      Object.assign(p, { pc: null, on: false, view: null });
      renderCall();
      // Selama orangnya masih ikut, dicoba lagi.
      if (state.me.id < who) setTimeout(() => call === c && c.peers.get(who) === p && !p.pc && offerTo(c, who, p).catch(toast), 2000);
    }
  };
  return pc;
}
const fillLines = (c, pc) => Promise.all(pc.getTransceivers().map((t, line) => t.sender.replaceTrack((line === AUDIO ? c.track : c.vtrack) ?? null)));

async function offerTo(c, who, p) {
  const pc = roomPeer(c, who, p);
  const streams = [new MediaStream()];
  pc.addTransceiver('audio', { direction: 'sendrecv', streams });
  pc.addTransceiver('video', { direction: 'sendrecv', streams });
  await fillLines(c, pc);
  await sendSdp(c, who, p, pc, 'offer');
}
async function answerTo(c, who, { sid, sdp }) {
  let p = c.peers.get(who);
  if (p?.sid !== sid) return;
  const pc = roomPeer(c, who, p);
  await pc.setRemoteDescription({ type: 'offer', sdp });
  const stream = new MediaStream();
  for (const t of pc.getTransceivers()) {
    t.direction = 'sendrecv';
    t.sender.setStreams(stream);
  }
  await fillLines(c, pc);
  await sendSdp(c, who, p, pc, 'answer');
}
async function sendSdp(c, who, p, pc, kind) {
  const current = () => call === c && c.peers.get(who) === p && p.pc === pc;
  if (!current()) return;
  await pc.setLocalDescription();
  await gathered(pc);
  if (current()) await roomSignal(c, kind, JSON.stringify({ sid: c.sid, to: p.sid, sdp: pc.localDescription.sdp }), who);
}

/* ---------- Tampilan ---------- */
const tiles = new Map(); // orang -> elemennya, dipertahankan supaya videonya tidak berkedip
function drawTiles(c) {
  const box = $('#tiles');
  const show = !!c?.room && c.phase === 'active';
  box.hidden = !show;
  if (!show) {
    tiles.forEach((t) => { t.querySelector('video').srcObject = null; });
    tiles.clear();
    return box.replaceChildren();
  }
  const g = group(c.room);
  const list = [...c.peers].map(([id, p]) => {
    const i = roomOf(c.room).get(id) ?? { mic: true, video: 'off' };
    return { id, name: g ? memberName(g, id) : 'Tidak dikenal', photo: person(id)?.photo, on: p.on, mic: i.mic, video: i.video, view: p.view };
  });
  const big = list.find((t) => t.id === c.focus) ?? list.find((t) => t.video === 'screen');
  list.push({ id: state.me.id, me: true, name: 'Anda', photo: state.me.photo, on: true, mic: c.mic, video: c.video, view: $('#self-video').srcObject });
  for (const [id, el] of tiles) if (!list.some((t) => t.id === id)) { el.remove(); tiles.delete(id); }
  for (const t of list) {
    let el = tiles.get(t.id);
    if (!el) {
      el = document.createElement('div');
      el.innerHTML = '<video autoplay playsinline muted></video><div class="tile-face"></div><span class="tile-name"></span>';
      Object.assign(el.dataset, { id: t.id, act: 'bigTile' });
      tiles.set(t.id, el);
    }
    const seen = t.on && t.video !== 'off' && !!t.view;
    el.className = `tile ${t.me ? 'me' : ''} ${t === big ? 'big' : ''} ${t.video === 'screen' ? 'screen' : ''} ${t.me && t.video === 'camera' ? 'mirror' : ''}`;
    const video = el.querySelector('video');
    video.hidden = !seen;
    // srcObject yang sama tidak dipasang ulang: videonya akan mulai dari hitam.
    if (video.srcObject !== (seen ? t.view : null)) video.srcObject = seen ? t.view : null;
    put(el.querySelector('.tile-face'), seen ? '' : avatar({ id: t.id, name: t.me ? state.me.name : t.name, photo: t.photo }));
    put(el.querySelector('.tile-name'), `${t.mic ? '' : icon('micOff')}${esc(t.video === 'screen' ? `Layar ${t.name}` : t.name)}${t.on ? '' : ' · menyambungkan'}`);
    if (!el.parentNode) box.append(el);
  }
  box.append(tiles.get(state.me.id));
  const count = mini ? list.length - 1 : list.length;
  box.classList.toggle('has-big', !!big);
  box.style.setProperty('--cols', big ? Math.max(1, list.length - 1) : Math.ceil(Math.sqrt(count)));
}

const roomStatus = (c) => (mini ? clock(c.seconds) : `${clock(c.seconds)} · ${c.peers.size + 1} orang`);

// Tombol di kepala chat grup dan di riwayat panggilan.
const roomElsewhere = (g) => (call?.room === g.id ? 0 : roomOf(g.id).size);
function roomBtns(g) {
  if (g.state !== 'in') return '';
  if (roomElsewhere(g)) return `<button class="btn join" data-act="joinRoom" data-id="${esc(g.id)}">Gabung</button>`;
  const off = !g.members.some((m) => m.id !== state.me.id && isOnline(m.id));
  return iconBtn('groupCall', g.id, 'phone', 'Telepon grup', off) + iconBtn('groupVideo', g.id, 'video', 'Video call grup', off);
}
const roomHtml = (g) => (g.members && roomElsewhere(g) ? `<small class="on-air">Telepon grup berlangsung, ${roomElsewhere(g)} orang</small>` : '');
function showRooms() {
  if (state.page === 'chat') updateChat();
}

const ROOM_ACTIONS = {
  groupCall: (id) => startRoom(id),
  groupVideo: (id) => startRoom(id, true),
  // Kamera tidak ikut menyala: yang ditekan hanya Gabung.
  joinRoom: (id) => startRoom(id),
  bigTile: (id) => {
    if (!call?.room || mini || id === state.me.id) return;
    call.focus = call.focus === id ? null : id;
    drawTiles(call);
  },
};
