// Telepon dan video call lewat WebRTC. Suara dan gambar mengalir langsung antar-PC; sinyalnya lewat saluran terenkripsi di Rust.
// Memakai $, esc, icon, avatar, person, state, invoke, toast, render dari app.js.

const RING_LIMIT = 40000;
let call = null;
// { id, peer, out, auto, wantVideo, phase, pc, seconds, ...
//   mic, track, peerMic          : mikrofon sendiri dan lawan
//   video, vtrack, peerVideo }   : 'off', 'camera', atau 'screen'

// Setiap panggilan selalu punya jalur suara (0) dan gambar (1). Menyalakan kamera di tengah
// telepon cukup mengisi jalur itu, tanpa menyambung ulang.
const AUDIO = 0;
const VIDEO = 1;
const sender = (c, line) => c.pc.getTransceivers()[line].sender;

const signal = (c, kind, data = '') => invoke('signal', { peer: c.peer, call: c.id, kind, data });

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
function newPeer(c) {
  // Tanpa server STUN: hanya alamat jaringan lokal yang dipakai.
  const pc = new RTCPeerConnection({ iceServers: [] });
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
    c.player.play().catch((err) => toast(`Suara tidak bisa diputar: ${err.message}`));
  };
  pc.onconnectionstatechange = () => {
    if (call !== c) return;
    if (pc.connectionState === 'connected') connected(c);
    if (pc.connectionState === 'failed') finish(c, c.phase === 'active' ? 'done' : 'missed', 'Koneksi panggilan terputus', true);
  };
}

const gathered = (pc) => new Promise((done) => {
  if (pc.iceGatheringState === 'complete') return done();
  pc.addEventListener('icegatheringstatechange', () => pc.iceGatheringState === 'complete' && done());
  setTimeout(done, 2000);
});

// Mati berarti mikrofon benar-benar dilepas, bukan sekadar dibisukan.
async function setMic(c, on) {
  if (on) {
    const audioOpts = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
    if (localStorage.mic) audioOpts.deviceId = localStorage.mic;
    let stream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: audioOpts });
    } catch (e) {
      throw new Error(e.name === 'NotAllowedError' ? 'Izin mikrofon ditolak.' : 'Mikrofon tidak ditemukan atau sedang dipakai.');
    }
    const track = stream.getAudioTracks()[0];
    if (call !== c || c.track) return track.stop();
    c.track = track;
    await sender(c, AUDIO).replaceTrack(track);
  } else {
    c.track?.stop();
    c.track = null;
    await sender(c, AUDIO).replaceTrack(null);
  }
  c.mic = on;
}

const CAMERA_ERRORS = { NotAllowedError: 'Izin kamera ditolak.', NotFoundError: 'Kamera tidak ditemukan.', NotReadableError: 'Kamera sedang dipakai aplikasi lain.' };

// Hanya dipanggil dari tombol yang ditekan pengguna. Auto answer tidak pernah menyalakan kamera.
async function setVideo(c, mode) {
  let track = null;
  if (mode !== 'off') {
    let stream;
    try {
      stream = mode === 'screen'
        ? await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: 15 }, audio: false })
        : await navigator.mediaDevices.getUserMedia({ video: {
          width: { ideal: 1280 }, height: { ideal: 720 }, ...(localStorage.cam && { deviceId: localStorage.cam }) } });
    } catch (e) {
      if (mode === 'screen') throw new Error('Berbagi layar dibatalkan.');
      throw new Error(CAMERA_ERRORS[e.name] ?? 'Kamera tidak bisa dipakai.');
    }
    [track] = stream.getVideoTracks();
    if (call !== c) return track.stop();
    if (mode === 'screen') track.contentHint = 'detail';
    // Dihentikan dari luar aplikasi, misalnya lewat bilah "Berhenti berbagi" atau kamera dicabut.
    track.onended = () => call === c && c.vtrack === track && switchVideo('off').catch(toast);
  }
  c.vtrack?.stop();
  c.vtrack = track;
  c.video = mode;
  await sender(c, VIDEO).replaceTrack(track);
  $('#self-video').srcObject = track && new MediaStream([track]);
}

/* ---------- Alur panggilan ---------- */
function begin(c) {
  call = Object.assign(c, { mic: false, peerMic: true, video: 'off', peerVideo: 'off', seconds: 0 });
  invoke('set_in_call', { on: true });
  renderCall();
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
    await setMic(c, true);
    if (wantVideo && call === c) await setVideo(c, 'camera').catch((e) => toast(`${e.message} Dilanjutkan dengan suara saja.`));
    if (call !== c) return;
    renderCall();
    await c.pc.setLocalDescription();
    await gathered(c.pc);
    if (call !== c) return;
    await signal(c, 'offer', JSON.stringify({ sdp: c.pc.localDescription.sdp, video: c.video }));
    c.sent = true;
    c.stopSound = repeat([[425, 0, 1]], 4000);
    c.limit = setTimeout(() => { signal(c, 'end').catch(() => {}); finish(c, 'missed', 'Tidak dijawab'); }, RING_LIMIT);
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
  try {
    newPeer(c);
    await c.pc.setRemoteDescription({ type: 'offer', sdp: c.sdp });
    const stream = new MediaStream();
    for (const t of c.pc.getTransceivers()) {
      t.direction = 'sendrecv';
      t.sender.setStreams(stream);
    }
    // Auto answer: mikrofon dan kamera tetap mati sampai pengguna menekannya sendiri.
    if (!c.auto) {
      await setMic(c, true).catch(toast);
      if (withCamera && call === c) await setVideo(c, 'camera').catch(toast);
    }
    if (call !== c) return;
    await c.pc.setLocalDescription();
    await gathered(c.pc);
    if (call !== c) return;
    await signal(c, 'answer', c.pc.localDescription.sdp);
    await signal(c, 'mic', c.mic ? 'on' : 'off');
    await signal(c, 'video', c.video);
  } catch (e) {
    signal(c, 'end').catch(() => {});
    finish(c, 'missed', e.message || e);
  }
}

function connected(c) {
  if (c.phase === 'active') return;
  clearTimeout(c.limit);
  c.stopSound?.();
  c.phase = 'active';
  c.clock = setInterval(() => {
    c.seconds++;
    const el = $('#call-status');
    if (el) el.textContent = clock(c.seconds);
  }, 1000);
  renderCall();
}

function finish(c, result, message, tell = false) {
  if (call !== c) return;
  call = null;
  clearTimeout(c.limit);
  clearInterval(c.clock);
  c.stopSound?.();
  c.track?.stop();
  c.vtrack?.stop();
  c.pc?.close();
  for (const id of ['#remote-video', '#self-video']) $(id).srcObject = null;
  if (c.player) c.player.srcObject = null;
  if (tell) signal(c, 'end').catch(() => {});
  $('#call').hidden = true;
  document.body.classList.remove('call-chat');
  invoke('set_in_call', { on: false });
  if (message) toast(message);
  invoke('log_call', { peer: c.peer, out: c.out, result, secs: c.seconds, video: !!c.wantVideo })
    .then(() => state.page === 'calls' && render()).catch(toast);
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
    const wantVideo = offer.video === 'camera';
    if (call) {
      invoke('signal', { peer: from, call: id, kind: 'busy', data: '' }).catch(() => {});
      invoke('log_call', { peer: from, out: false, result: 'missed', secs: 0, video: wantVideo }).catch(toast);
      toast(`${person(from)?.name ?? 'Seseorang'} mencoba menelepon`);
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
  const name = person(from)?.name ?? 'PC tujuan';
  if (kind === 'answer' && c.out && c.phase === 'ringing') {
    c.phase = 'connecting';
    c.stopSound?.();
    renderCall();
    await c.pc.setRemoteDescription({ type: 'answer', sdp: data })
      .catch(() => finish(c, 'missed', 'Panggilan gagal tersambung', true));
  } else if (kind === 'mic') {
    c.peerMic = data === 'on';
    renderCall();
  } else if (kind === 'video' && ['off', 'camera', 'screen'].includes(data)) {
    c.peerVideo = data;
    renderCall();
  } else if (kind === 'busy') {
    finish(c, 'busy', `${name} sedang dalam panggilan lain`);
  } else if (kind === 'reject') {
    finish(c, 'rejected', `${name} menolak panggilan`);
  } else if (kind === 'end') {
    finish(c, c.phase === 'active' ? 'done' : 'missed', c.phase === 'active' ? 'Panggilan berakhir' : '');
  }
}

// Dipanggil saat daftar kontak berubah: lawan bicara hilang sebelum tersambung.
function checkCallPeer() {
  if (call && call.phase !== 'active' && !person(call.peer)?.online) finish(call, 'missed', 'PC tujuan offline');
}

/* ---------- Layar panggilan ---------- */
const clock = (s) => `${String(Math.floor(s / 60)).padStart(2, '0')}.${String(s % 60).padStart(2, '0')}`;

function renderCall() {
  const c = call;
  if (!c) return;
  const p = person(c.peer) ?? { id: c.peer, name: 'Tidak dikenal' };
  const active = c.phase === 'active';
  const showing = active && c.peerVideo !== 'off';
  const status = { ringing: 'Memanggil', incoming: c.wantVideo ? 'Video call masuk' : 'Telepon masuk', connecting: 'Menyambungkan', active: clock(c.seconds) }[c.phase];
  const notes = [];
  if (c.auto && !c.mic && c.video === 'off') notes.push('Tersambung otomatis dari PC utama. Mikrofon dan kamera Anda mati.');
  if (active && !c.peerMic) notes.push(`Mikrofon ${p.name} mati. Suara Anda tetap terdengar.`);
  if (showing && c.peerVideo === 'screen') notes.push(`${p.name} sedang berbagi layar.`);

  $('#call').classList.toggle('showing', showing);
  $('#remote-video').hidden = !showing;
  $('#self-video').hidden = c.video === 'off';
  $('#self-video').classList.toggle('mirror', c.video === 'camera');
  $('#call-body').innerHTML = `${showing ? '' : avatar({ id: p.id, name: p.name }).replace('avatar ', 'avatar big ')}
    <h2>${esc(p.name)}</h2><p id="call-status">${status}</p><p class="call-note">${esc(notes.join(' '))}</p>`;

  const round = (act, ic, label, cls = '') => `<button class="ctl ${cls}" data-act="${act}"><span>${icon(ic)}</span>${label}</button>`;
  const toggle = (act, ic, label, on, ready = active, badge = 0) =>
    `<button class="ctl" data-act="${act}" aria-pressed="${on}" title="${label}" ${ready ? '' : 'disabled'}><span>${icon(ic)}${badge ? `<b class="badge">${badge}</b>` : ''}</span>${label}</button>`;
  const chatting = document.body.classList.contains('call-chat');
  $('#controls').innerHTML = c.phase === 'incoming' && !c.auto
    ? round('hangup', 'phone', 'Tolak', 'end')
      + (c.wantVideo ? round('accept', 'phone', 'Suara saja', 'accept') + round('acceptVideo', 'video', 'Terima video', 'accept') : round('accept', 'phone', 'Terima', 'accept'))
    : toggle('mic', 'mic', c.auto ? (c.mic ? 'Berhenti bicara' : 'Bicara') : c.mic ? 'Mikrofon aktif' : 'Mikrofon mati', c.mic)
      + toggle('camera', 'video', c.video === 'camera' ? 'Kamera aktif' : 'Kamera mati', c.video === 'camera')
      + toggle('screen', 'screen', c.video === 'screen' ? 'Berhenti berbagi' : 'Bagikan layar', c.video === 'screen')
      + toggle('callChat', 'chat', 'Chat', chatting, true, chatting ? 0 : p.unread)
      + toggle('mini', 'pip', mini ? 'Perbesar' : 'Jendela kecil', mini, true)
      + round('hangup', 'phone', 'Akhiri', 'end');
  $('#call').hidden = false;
}

/* ---------- Jendela kecil dan chat selama panggilan ---------- */
let mini = false;
function onMini(on) {
  mini = on;
  document.body.classList.toggle('mini', on);
  renderCall();
}
// Tanpa bingkai, jendela kecil digeser dengan menyeret bagian mana pun selain tombol.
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
const toggleMic = () => change(async (c) => {
  await setMic(c, !c.mic);
  if (call === c) await signal(c, 'mic', c.mic ? 'on' : 'off');
});
const switchVideo = (mode) => change(async (c) => {
  await setVideo(c, c.video === mode ? 'off' : mode);
  if (call === c) await signal(c, 'video', c.video);
});
