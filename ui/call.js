// Telepon dan video call lewat WebRTC. Suara dan gambar mengalir langsung antar-PC; sinyalnya lewat saluran terenkripsi di Rust.
// Memakai $, esc, icon, avatar, person, state, invoke, toast, render dari app.js.

const RING_LIMIT = 40000;
let call = null;
// { id, peer, out, auto, wantVideo, phase, pc, seconds, ...
//   mic, track, peerMic          : mikrofon sendiri dan lawan
//   video, vtrack, peerVideo     : 'off', 'camera', atau 'screen'
//   small }                      : panggilan masuk ditampilkan sebagai bar kecil

// Setiap panggilan selalu punya jalur suara (0) dan gambar (1). Menyalakan kamera di tengah
// telepon cukup mengisi jalur itu, tanpa menyambung ulang.
const AUDIO = 0;
const VIDEO = 1;
// Telepon grup punya satu sambungan untuk tiap peserta.
const senders = (c, line) => (c.room ? [...c.peers.values()].map((p) => p.pc) : [c.pc])
  .map((pc) => pc?.getTransceivers()[line]?.sender).filter(Boolean);
const setLine = (c, line, track) => Promise.all(senders(c, line).map((s) => s.replaceTrack(track)));

// Pilihan di Pengaturan. Yang belum pernah diubah berarti menyala.
const wants = (key) => localStorage[key] !== 'off';

const signal = (c, kind, data = '') => c.room ? roomTell(c, kind) : invoke('signal', { peer: c.peer, call: c.id, kind, data });

/* ---------- Bunyi ---------- */
let audio;
function beep(notes) {
  audio ??= new AudioContext();
  audio.resume();
  notes.forEach(([freq, at, length]) => {
    const o = audio.createOscillator();
    const g = audio.createGain();
    const t = audio.currentTime + at;
    o.frequency.value = freq;
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(0.2, t + 0.02);
    g.gain.exponentialRampToValueAtTime(0.001, t + length);
    o.connect(g).connect(audio.destination);
    o.start(t);
    o.stop(t + length);
  });
}
function repeat(notes, every) {
  beep(notes);
  const t = setInterval(() => beep(notes), every);
  return () => clearInterval(t);
}
const chime = () => beep([[880, 0, 0.35], [1175, 0.18, 0.6]]);

/* ---------- Koneksi ---------- */
// Tanpa server di internet. Yang ditanyai "alamatku terlihat sebagai apa?" hanya PC lawan bicara (stun.rs),
// supaya PC di balik router lain tahu alamat baliknya.
function newConnection(peer) {
  const ip = person(peer)?.ip ?? '';
  return new RTCPeerConnection({ iceServers: /^[\d.]+$/.test(ip) ? [{ urls: `stun:${ip}:${state.me.udp}` }] : [] });
}
function newPeer(c) {
  const pc = newConnection(c.peer);
  c.pc = pc;
  c.player = new Audio();
  const speaker = localStorage.speaker;
  if (speaker) c.player.setSinkId(speaker).catch(() => {});
  pc.ontrack = (e) => {
    if (e.track.kind === 'video') {
      $('#remote-video').srcObject = new MediaStream([e.track]);
      return;
    }
    c.player.srcObject = new MediaStream([e.track]);
    c.player.play().catch((err) => toast(tr('Suara tidak bisa diputar: {}', err.message)));
  };
  pc.onconnectionstatechange = () => {
    if (call !== c) return;
    if (pc.connectionState === 'connected') connected(c);
    if (pc.connectionState === 'failed') finish(c, c.phase === 'active' ? 'done' : 'missed', tr('Koneksi panggilan terputus'), true);
  };
}

const gathered = (pc) => new Promise((done) => {
  if (pc.iceGatheringState === 'complete') return done();
  pc.addEventListener('icegatheringstatechange', () => pc.iceGatheringState === 'complete' && done());
  // Alamat sendiri langsung ada. Jawaban lawan bicara menyusul, kecuali versinya masih lama.
  pc.addEventListener('icecandidate', (e) => e.candidate && setTimeout(done, 600), { once: true });
  setTimeout(done, 2000);
});

// Pemakaian pertama: WebView2 bertanya lewat kotak kecil di kiri atas jendela. Selama itu ada petunjuk di
// layar panggilan, dan jendelanya dibesarkan supaya kotaknya terlihat.
async function withPermission(c, name, work) {
  const { state: answer } = await navigator.permissions.query({ name }).catch(() => ({}));
  if (answer !== 'prompt' || call !== c) return work();
  c.asking = true;
  if (mini) await invoke('set_mini', { on: false }).catch(() => {});
  renderCall();
  try {
    return await work();
  } finally {
    c.asking = false;
    renderCall();
  }
}

// Mati berarti mikrofon benar-benar dilepas, bukan sekadar dibisukan.
async function setMic(c, on) {
  if (on) {
    const audioOpts = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
    if (localStorage.mic) audioOpts.deviceId = localStorage.mic;
    let stream;
    try {
      stream = await withPermission(c, 'microphone', () => navigator.mediaDevices.getUserMedia({ audio: audioOpts }));
    } catch (e) {
      throw new Error(e.name === 'NotAllowedError' ? tr('Izin mikrofon ditolak.') : tr('Mikrofon tidak ditemukan atau sedang dipakai.'));
    }
    const track = stream.getAudioTracks()[0];
    if (call !== c || c.track) return track.stop();
    c.track = track;
    await setLine(c, AUDIO, track);
  } else {
    c.track?.stop();
    c.track = null;
    await setLine(c, AUDIO, null);
  }
  c.mic = on;
}

const CAMERA_ERRORS = { NotAllowedError: 'Izin kamera ditolak.', NotFoundError: 'Kamera tidak ditemukan.', NotReadableError: 'Kamera sedang dipakai aplikasi lain.' };

/* Gambar layar dari Rust dijadikan jalur video biasa. `onEnd` dipanggil jika layarnya hilang. */
async function readFrame(cmd, id) {
  const data = await invoke(cmd, { id });
  const size = new DataView(data);
  return new VideoFrame(new Uint8Array(data, 8), {
    format: 'I420', codedWidth: size.getUint32(0, true), codedHeight: size.getUint32(4, true), timestamp: performance.now() * 1000,
    colorSpace: { matrix: 'smpte170m', primaries: 'bt709', transfer: 'bt709', fullRange: false },
  });
}
async function screenTrack(id, onEnd) {
  const track = new MediaStreamTrackGenerator({ kind: 'video' });
  const out = track.writable.getWriter();
  const next = async () => out.write(await readFrame('screen_frame', id));
  await next();
  (async () => {
    while (track.readyState === 'live') await next();
  })().catch(() => track.readyState === 'live' && onEnd());
  return track;
}

// Hanya dipanggil dari tombol yang ditekan pengguna. Auto answer tidak pernah menyalakan kamera.
async function setVideo(c, mode, screen) {
  let track = null;
  if (mode !== 'off') {
    // Kamera dicabut atau layarnya dilepas.
    const lost = () => call === c && c.vtrack === track && switchVideo('off').catch(toast);
    if (mode === 'screen') {
      track = await screenTrack(screen, lost);
      track.contentHint = 'detail';
    } else {
      try {
        const stream = await withPermission(c, 'camera', () => navigator.mediaDevices.getUserMedia({ video: {
          // Di grup, gambar yang sama dikirim ke tiap peserta. Yang lebih kecil menjaga PC dan jaringan tetap ringan.
          width: { ideal: c.room ? 640 : 1280 }, height: { ideal: c.room ? 360 : 720 }, ...(localStorage.cam && { deviceId: localStorage.cam }) } }));
        [track] = stream.getVideoTracks();
      } catch (e) {
        throw new Error(tr(CAMERA_ERRORS[e.name] ?? '') || tr('Kamera tidak bisa dipakai.'));
      }
      track.onended = lost;
    }
    if (call !== c) return track.stop();
  }
  c.vtrack?.stop();
  c.vtrack = track;
  c.video = mode;
  await setLine(c, VIDEO, track);
  $('#self-video').srcObject = track && new MediaStream([track]);
}

/* ---------- Alur panggilan ---------- */
function begin(c) {
  call = Object.assign(c, { mic: false, peerMic: true, video: 'off', peerVideo: 'off', seconds: 0, small: localStorage.ringView === 'small' });
  renderCall();
  setBar().then(() => invoke('set_in_call', { on: true, keys: wants('hotkeys') }))
    .then((taken) => taken.length && toast(tr('{} sedang dipakai program lain', taken.join(', ')))).catch(toast);
}

async function startCall(peer, wantVideo = false) {
  if (call) return;
  const c = { id: crypto.randomUUID(), peer, out: true, wantVideo, phase: 'ringing' };
  begin(c);
  try {
    newPeer(c);
    // Satu stream untuk keduanya supaya gerak bibir dan suara tetap selaras.
    const streams = [new MediaStream()];
    c.pc.addTransceiver('audio', { direction: 'sendrecv', streams });
    c.pc.addTransceiver('video', { direction: 'sendrecv', streams });
    if (wants('micStart')) await setMic(c, true);
    let video = wantVideo;
    if (video && wants('camStart') && call === c) {
      await setVideo(c, 'camera').catch((e) => { video = false; toast(tr('{} Dilanjutkan dengan suara saja.', e.message)); });
    }
    if (call !== c) return;
    renderCall();
    await c.pc.setLocalDescription();
    await gathered(c.pc);
    if (call !== c) return;
    await signal(c, 'offer', JSON.stringify({ sdp: c.pc.localDescription.sdp, video: c.video, wantVideo: video }));
    c.sent = true;
    c.stopSound = repeat([[425, 0, 1]], 4000);
    c.limit = setTimeout(() => { signal(c, 'end').catch(() => {}); finish(c, 'missed', tr('Tidak dijawab')); }, RING_LIMIT);
    renderCall();
  } catch (e) {
    finish(c, 'cancelled', e.message || e);
  }
}

async function accept(c, withCamera = false) {
  if (c?.phase !== 'incoming') return;
  clearTimeout(c.limit);
  c.stopSound?.();
  c.phase = 'connecting';
  renderCall();
  if (c.room) return enterRoom(c, withCamera);
  try {
    newPeer(c);
    await c.pc.setRemoteDescription({ type: 'offer', sdp: c.sdp });
    const stream = new MediaStream();
    for (const t of c.pc.getTransceivers()) {
      t.direction = 'sendrecv';
      t.sender.setStreams(stream);
    }
    if (call !== c) return;
    await c.pc.setLocalDescription();
    await gathered(c.pc);
    if (call !== c) return;
    await signal(c, 'answer', c.pc.localDescription.sdp);
    await signal(c, 'mic', 'off');
  } catch (e) {
    signal(c, 'end').catch(() => {});
    return finish(c, 'missed', e.message || e);
  }
  // Auto answer: mikrofon dan kamera tetap mati sampai pengguna menekannya sendiri.
  if (!c.auto) await turnOn(c, withCamera);
}

// Setelah menjawab, bukan sebelumnya: izin yang belum ditekan tidak boleh menahan panggilannya.
const turnOn = (c, withCamera) => change(async (now) => {
  if (now !== c) return;
  if (wants('micStart')) {
    await setMic(c, true).catch(toast);
    if (call === c && c.mic) await signal(c, 'mic', 'on').catch(() => {});
  }
  if (withCamera && wants('camStart') && call === c) {
    await setVideo(c, 'camera').catch(toast);
    if (call === c && c.video !== 'off') await signal(c, 'video', c.video).catch(() => {});
  }
});

function connected(c) {
  if (c.phase === 'active') return;
  clearTimeout(c.limit);
  c.stopSound?.();
  c.phase = 'active';
  if (c.out && !c.mic) signal(c, 'mic', 'off').catch(() => {});
  c.clock = setInterval(() => {
    c.seconds++;
    if ($('#call-status')) $('#call-status').textContent = roomStatusOr(c);
    if ($('#bar-time')) $('#bar-time').textContent = clock(c.seconds);
  }, 1000);
  renderCall();
}

function finish(c, result, message, tell = false) {
  if (call !== c) return;
  call = null;
  clearTimeout(c.limit);
  clearInterval(c.clock);
  clearInterval(c.beat);
  c.stopSound?.();
  c.track?.stop();
  c.vtrack?.stop();
  c.pc?.close();
  if (c.room) for (const who of [...c.peers.keys()]) dropPeer(c, who);
  drawTiles(null);
  for (const id of ['#remote-video', '#self-video']) $(id).srcObject = null;
  if (c.player) c.player.srcObject = null;
  if (tell) signal(c, 'end').catch(() => {});
  $('#call').hidden = true;
  if ($('#screens')) closeDialog();
  document.body.classList.remove('call-chat');
  invoke('set_in_call', { on: false, keys: false }).catch(toast);
  if (message) toast(message);
  invoke('log_call', { peer: c.peer, out: c.out, result, secs: c.seconds, video: !!c.wantVideo })
    .then(() => state.page === 'calls' && render()).catch(toast);
  if (c.room) showRooms();
}

function hangup() {
  const c = call;
  if (!c) return;
  if (c.phase === 'incoming') {
    signal(c, 'reject').catch(() => {});
    finish(c, 'rejected');
  } else {
    finish(c, c.phase === 'active' ? 'done' : c.out ? 'cancelled' : 'missed', '', !c.out || c.sent);
  }
}

async function onSignal({ from, call: id, kind, data, auto }) {
  if (kind === 'offer') {
    const offer = JSON.parse(data);
    const wantVideo = offer.wantVideo ?? offer.video === 'camera';
    if (call) {
      invoke('signal', { peer: from, call: id, kind: 'busy', data: '' }).catch(() => {});
      invoke('log_call', { peer: from, out: false, result: 'missed', secs: 0, video: wantVideo }).catch(toast);
      toast(tr('{} mencoba menelepon', person(from)?.name ?? tr('Seseorang')));
      return;
    }
    const c = { id, peer: from, out: false, auto, wantVideo, phase: 'incoming', sdp: offer.sdp };
    if (!person(from)) Object.assign(state, await invoke('snapshot'));
    if (call) return;
    begin(c);
    c.peerVideo = offer.video;
    c.limit = setTimeout(() => finish(c, 'missed'), RING_LIMIT + 5000);
    if (auto) {
      chime();
      accept(c);
    } else {
      c.stopSound = repeat([[660, 0, 0.4], [880, 0.4, 0.5]], 2500);
    }
    return;
  }
  const c = call;
  if (!c || c.id !== id || c.peer !== from) return;
  const name = person(from)?.name ?? tr('PC tujuan');
  if (kind === 'answer' && c.out && c.phase === 'ringing') {
    c.phase = 'connecting';
    c.stopSound?.();
    renderCall();
    await c.pc.setRemoteDescription({ type: 'answer', sdp: data })
      .catch(() => finish(c, 'missed', tr('Panggilan gagal tersambung'), true));
  } else if (kind === 'mic') {
    c.peerMic = data === 'on';
    renderCall();
  } else if (kind === 'video' && ['off', 'camera', 'screen'].includes(data)) {
    c.peerVideo = data;
    renderCall();
  } else if (kind === 'busy') {
    finish(c, 'busy', tr('{} sedang dalam panggilan lain', name));
  } else if (kind === 'reject') {
    finish(c, 'rejected', tr('{} menolak panggilan', name));
  } else if (kind === 'end') {
    finish(c, c.phase === 'active' ? 'done' : 'missed', c.phase === 'active' ? tr('Panggilan berakhir') : '');
  }
}

// Dipanggil saat daftar kontak berubah: lawan bicara hilang sebelum tersambung.
function checkCallPeer() {
  if (call?.room) return checkRoom(call);
  if (call && call.phase !== 'active' && !person(call.peer)?.online) finish(call, 'missed', tr('PC tujuan offline'));
}

/* ---------- Layar panggilan ---------- */
const clock = (s) => `${String(Math.floor(s / 60)).padStart(2, '0')}${lang === 'en' ? ':' : '.'}${String(s % 60).padStart(2, '0')}`;

const roomStatusOr = (c) => (c.room ? roomStatus(c) : clock(c.seconds));
function renderCall() {
  const c = call;
  if (!c) return;
  leaveTest();
  if (c.room) {
    const videos = [...c.peers.keys()].map((id) => roomOf(c.room).get(id)?.video);
    c.peerVideo = videos.find((v) => v === 'screen') ?? videos.find((v) => v === 'camera') ?? 'off';
  }
  const p = chatWith(c.peer) ?? { id: c.peer, name: tr('Tidak dikenal') };
  const active = c.phase === 'active';
  const showing = active && (!!c.room || c.peerVideo !== 'off');
  const status = { ringing: tr('Memanggil'), incoming: c.room ? tr(`${c.wantVideo ? 'Video call' : 'Telepon'} grup dari {}`, esc(person(c.caller)?.name ?? tr('anggota')))
    : tr(`${c.wantVideo ? 'Video call' : 'Telepon'} masuk${p.pc ? ' dari {}' : ''}`, esc(p.pc)), connecting: tr('Menyambungkan'), active: roomStatusOr(c) }[c.phase];
  const notes = [];
  if (c.asking) notes.push(tr('Tekan Allow (Izinkan) di kotak kecil kiri atas, supaya mikrofon dan kamera bisa dipakai.'));
  if (c.auto && !c.mic && c.video === 'off') notes.push(tr('Tersambung otomatis dari PC utama. Mikrofon dan kamera Anda mati.'));
  if (!c.room && active && !c.peerMic) notes.push(tr('Mikrofon {} mati. Suara Anda tetap terdengar.', p.name));
  if (!c.room && showing && c.peerVideo === 'screen') notes.push(tr('{} sedang berbagi layar.', p.name));

  const ringing = c.phase === 'incoming' && !c.auto;
  $('#call').classList.toggle('showing', showing);
  $('#call').classList.toggle('screen', c.peerVideo === 'screen');
  $('#call').classList.toggle('ringing', ringing);
  $('#shrink').hidden = !ringing;
  $('#shrink').innerHTML = `${icon('small')}${tr('Kecilkan')}`;
  $('#remote-video').hidden = !showing || !!c.room;
  $('#self-video').hidden = c.video === 'off' || (!!c.room && active);
  $('#self-video').classList.toggle('mirror', c.video === 'camera');
  $('#call-body').innerHTML = `${showing ? '' : avatar({ id: p.id, name: p.name, photo: p.photo, owner: p.owner, members: p.members }).replace('avatar ', 'avatar big ')}
    <h2>${esc(p.name)}</h2><p id="call-status">${status}</p><p class="call-note">${esc(notes.join(' '))}</p>`;

  const round = (act, ic, label, cls = '') => `<button class="ctl ${cls}" data-act="${act}"><span>${icon(ic)}</span>${label}</button>`;
  const toggle = (act, ic, label, on, ready = active, badge = 0) =>
    `<button class="ctl" data-act="${act}" aria-pressed="${on}" title="${label}" ${ready ? '' : 'disabled'}><span>${icon(ic)}${badge ? `<b class="badge">${badge}</b>` : ''}</span>${label}</button>`;
  const chatting = document.body.classList.contains('call-chat');
  $('#controls').innerHTML = ringing
    ? round('hangup', 'phone', tr('Tolak'), 'end')
      + (c.wantVideo ? round('accept', 'phone', tr('Tanpa kamera'), 'accept') + round('acceptVideo', 'video', tr('Terima'), 'accept') : round('accept', 'phone', tr('Terima'), 'accept'))
    : toggle('mic', 'mic', c.auto ? (c.mic ? tr('Berhenti bicara') : tr('Bicara')) : c.mic ? tr('Mikrofon aktif') : tr('Mikrofon mati'), c.mic)
      + toggle('camera', 'video', c.video === 'camera' ? tr('Kamera aktif') : tr('Kamera mati'), c.video === 'camera')
      + toggle('screen', 'screen', c.video === 'screen' ? tr('Berhenti berbagi') : tr('Bagikan layar'), c.video === 'screen')
      + toggle('callChat', 'chat', 'Chat', chatting, true, chatting ? 0 : p.unread)
      + toggle('mini', mini ? 'big' : 'small', mini ? tr('Buka jendela besar') : tr('Kecilkan'), false, true)
      + round('hangup', 'phone', tr('Akhiri'), 'end');
  $('#call').hidden = false;
  drawTiles(c);
  renderBar(c, p);
}

/* ---------- Bentuk kecil dan chat selama panggilan ---------- */
let mini = false;
let barShown = '';
let barReady = Promise.resolve();
// Bentuk jendela saat pengguna di program lain: 'ring', 'pip', atau 'bar'. Lihat Look di call_window.rs.
function lookOf(c) {
  if (c.phase === 'incoming' && !c.auto) return c.small ? 'bar' : 'ring';
  return c.wantVideo || c.peerVideo !== 'off' ? 'pip' : 'bar';
}
// Bentuk dan lebar bar dikirim ke Rust hanya saat berubah.
function setBar() {
  const c = call;
  document.body.dataset.look = lookOf(c);
  const buttons = c.phase === 'incoming' && !c.auto ? 3 : c.wantVideo || c.video !== 'off' ? 4 : 3;
  // Selama layar dibagikan, bar selalu tampil supaya tidak ada yang lupa.
  const look = { look: lookOf(c), width: 160 + buttons * 34, hide: localStorage.callView === 'hide' && c.video !== 'screen' };
  const now = JSON.stringify(look);
  if (barShown !== now) {
    barShown = now;
    barReady = invoke('set_look', look);
  }
  return barReady;
}
function renderBar(c, p) {
  const button = (act, ic, label, cls = '') => `<button class="${cls}" data-act="${act}" title="${label}" aria-label="${label}">${icon(ic)}</button>`;
  const ringing = c.phase === 'incoming' && !c.auto;
  const sharing = c.video === 'screen';
  const video = sharing ? button('screen', 'screen', tr('Berhenti berbagi layar'), 'share')
    : c.wantVideo || c.video !== 'off' ? button('camera', 'video', c.video === 'camera' ? tr('Matikan kamera') : tr('Nyalakan kamera'), c.video === 'camera' ? 'on' : '') : '';
  $('#bar').classList.toggle('ringing', ringing);
  $('#bar').innerHTML = `<i></i><strong>${esc(p.name)}</strong><span id="bar-time">${ringing ? (c.wantVideo ? 'Video call' : tr('Telepon')) : c.phase === 'active' ? clock(c.seconds) : '...'}</span>${ringing
    ? button('answer', 'phone', tr('Terima'), 'yes') + button('hangup', 'phone', tr('Tolak'), 'no') + button('ringBig', 'big', tr('Besarkan'))
    : button('mic', 'mic', c.mic ? tr('Matikan mikrofon') : tr('Nyalakan mikrofon'), c.mic ? 'on' : '') + video
      + button('mini', 'big', tr('Buka jendela besar')) + button('hangup', 'phone', tr('Akhiri'), 'no')}`;
  setBar().catch(toast);
}
function onMini(on) {
  mini = on;
  if (on && $('#screens')) closeDialog();
  document.body.classList.toggle('mini', on);
  setZoom();
  renderCall();
}
// Tanpa bingkai, bar kecil digeser dengan menyeret bagian mana pun selain tombol.
document.addEventListener('mousedown', (e) => {
  if (mini && e.button === 0 && !e.target.closest('button')) window.__TAURI__.window.getCurrentWindow().startDragging();
});
async function showCallChat(peer) {
  if (state.chat !== peer || state.page !== 'chat') await ACTIONS.open(peer);
  document.body.classList.add('call-chat');
  renderCall();
  updateChat(true);
  $('#text').focus();
  markRead();
}
async function toggleCallChat() {
  const small = mini;
  if (small) await invoke('set_mini', { on: false });
  if (small || !document.body.classList.contains('call-chat')) return showCallChat(call.peer);
  document.body.classList.remove('call-chat');
  renderCall();
}

// Satu perubahan perangkat pada satu waktu, supaya klik ganda tidak menyalakan dua kali.
async function change(work) {
  const c = call;
  if (!c || c.changing) return;
  c.changing = true;
  try {
    await work(c);
  } finally {
    c.changing = false;
    renderCall();
  }
}
const micTone = (on) => beep(on ? [[660, 0, 0.09], [990, 0.09, 0.12]] : [[660, 0, 0.09], [440, 0.09, 0.12]]);
const toggleMic = () => change(async (c) => {
  if (c.phase !== 'active') return;
  await setMic(c, !c.mic);
  micTone(c.mic);
  if (call === c) await signal(c, 'mic', c.mic ? 'on' : 'off');
});
const switchVideo = (mode, screen) => change(async (c) => {
  if (c.phase !== 'active') return;
  await setVideo(c, c.video === mode ? 'off' : mode, screen);
  if (call === c) await signal(c, 'video', c.video);
});

/* ---------- Pilih layar ---------- */
async function chooseScreen() {
  if (call?.video === 'screen') return switchVideo('off');
  const list = await invoke('screens');
  if (call?.phase !== 'active') return;
  openDialog(`<h2>${tr('Bagikan layar')}</h2><small>${tr('Lawan bicara melihat semua yang tampil di layar yang dipilih.')}</small>
    <div class="screens" id="screens">${list.map((s) => `<button data-act="shareScreen" data-id="${esc(s.id)}"><canvas></canvas>${esc(s.name)}</button>`).join('')}</div>
    <div class="ends"><button class="btn quiet" data-act="closeDialog">${tr('Batal')}</button></div>`);
  const pictures = [...document.querySelectorAll('#screens canvas')];
  await Promise.all(list.map(async (s, i) => {
    const frame = await readFrame('screen_thumb', s.id);
    Object.assign(pictures[i], { width: frame.codedWidth, height: frame.codedHeight });
    pictures[i].getContext('2d').drawImage(frame, 0, 0);
    frame.close();
  }));
}
function shareScreen(id) {
  closeDialog();
  return switchVideo('screen', id);
}
// Panggilan masuk: kartu besar menjadi bar, dan sebaliknya.
async function ringSize(small) {
  if (call?.phase !== 'incoming') return;
  call.small = small;
  renderCall();
  await barReady;
  if (small && !mini) await invoke('set_mini', { on: true });
}
const answer = () => call?.phase === 'incoming' && accept(call, call.wantVideo);
