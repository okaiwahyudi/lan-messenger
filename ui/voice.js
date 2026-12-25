// Pesan suara: direkam jadi file webm dan dikirim seperti video. Lamanya ditulis di nama file,
// karena rekaman langsung tidak menyimpan lamanya sendiri. Awalannya sama dengan is_voice di files.rs.

const VOICE = /^Pesan suara .*\((\d+)\.(\d\d)\)(?: \(\d+\))?\.webm$/;
const isVoice = (name) => VOICE.test(name);
const voiceSecs = (name) => { const [, m, s] = name.match(VOICE); return m * 60 + Number(s); };
const VOICE_MAX = 10 * 60;

/* ---------- Merekam ---------- */
let rec = null; // { peer, recorder, stream, parts, ms, since }
const recSecs = () => (rec.ms + (rec.since ? Date.now() - rec.since : 0)) / 1000;

async function startVoice() {
  if (rec) return;
  if (call) return toast(tr('Tidak bisa merekam selama panggilan'));
  const peer = state.chat;
  rec = { peer, parts: [], ms: 0, since: 0 };
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: { deviceId: localStorage.mic || undefined, echoCancellation: false } });
    if (!rec) return stream.getTracks().forEach((t) => t.stop());
    const recorder = new MediaRecorder(stream, { mimeType: 'audio/webm;codecs=opus', audioBitsPerSecond: 32000 });
    const { parts } = rec;
    recorder.ondataavailable = (e) => parts.push(e.data);
    recorder.start();
    Object.assign(rec, { stream, recorder, since: Date.now(), tick: setInterval(tickVoice, 200) });
    tickVoice();
  } catch {
    rec = null;
    throw new Error(tr('Mikrofon tidak bisa dipakai. Periksa pilihannya di Pengaturan.'));
  }
}
function tickVoice() {
  // Pindah percakapan atau ada panggilan: rekamannya dibuang.
  if (call || state.page !== 'chat' || state.chat !== rec.peer) {
    stopVoice();
    return toast(tr('Rekaman dibatalkan'));
  }
  if (recSecs() >= VOICE_MAX && rec.since) {
    rec.ms = VOICE_MAX * 1000;
    rec.since = 0;
    rec.recorder.pause();
    toast(tr('Paling lama 10 menit. Kirim atau batalkan rekamannya.'));
  }
  $('.room').classList.add('recording');
  $('#rec-time').textContent = seconds(recSecs());
}
function stopVoice() {
  if (!rec) return;
  clearInterval(rec.tick);
  rec.stream?.getTracks().forEach((t) => t.stop());
  rec = null;
  $('.room')?.classList.remove('recording');
}
async function sendVoice() {
  if (!rec?.recorder) return;
  const { peer, recorder, parts } = rec;
  const secs = recSecs();
  const ended = new Promise((done) => { recorder.onstop = done; });
  recorder.stop();
  clearInterval(rec.tick);
  await ended;
  stopVoice();
  if (secs < 1) return toast(tr('Rekamannya terlalu pendek'));
  const data = new Uint8Array(await new Blob(parts).arrayBuffer());
  const name = `Pesan suara ${stamp()} (${seconds(secs)}).webm`;
  const path = await invoke('save_paste', data, { headers: { name: encodeURIComponent(name) } });
  const re = (group(peer) && replies.get(peer)) || null;
  await invoke('send_files', { peer, paths: [path], re });
  if (re) setReply(peer, null);
}

/* ---------- Mendengarkan ---------- */
const player = new Audio();
let playing = ''; // kunci file yang sedang diputar
const voiceHtml = (f) => {
  const key = esc(fileKey(f.peer, f.uid, f.me));
  return `<div class="voice" data-voice="${key}" data-secs="${voiceSecs(f.name)}"><button class="icon-btn primary" type="button" data-act="playVoice" data-id="${key}" aria-label="${tr('Putar pesan suara')}">${icon('play')}</button>
    <progress max="1" value="0" aria-label="${tr('Kemajuan')}"></progress><small>${seconds(voiceSecs(f.name))}</small></div>`;
};
function paintVoice() {
  document.querySelectorAll('[data-voice]').forEach((el) => {
    const mine = el.dataset.voice === playing;
    const on = mine && !player.paused;
    const secs = Number(el.dataset.secs) || 1;
    if (el.classList.contains('on') !== on) {
      el.classList.toggle('on', on);
      el.firstElementChild.innerHTML = icon(on ? 'pause' : 'play');
      el.firstElementChild.setAttribute('aria-label', on ? tr('Jeda') : tr('Putar pesan suara'));
    }
    el.children[1].value = mine ? Math.min(1, player.currentTime / secs) : 0;
    // Hanya jika berubah: pengamat di media.js memanggil fungsi ini lagi setiap ada isi yang diganti.
    const text = seconds(mine && player.currentTime ? player.currentTime : secs);
    if (el.children[2].textContent !== text) el.children[2].textContent = text;
  });
}
for (const e of ['play', 'pause', 'timeupdate']) player.addEventListener(e, paintVoice);
player.addEventListener('ended', () => { playing = ''; paintVoice(); });

const VOICE_ACTIONS = {
  record: startVoice,
  voiceSend: sendVoice,
  voiceCancel: stopVoice,
  playVoice: async (key) => {
    if (playing === key) return player.paused ? player.play() : player.pause();
    playing = key;
    player.src = lookAt(`f/${key}`);
    if (localStorage.speaker) await player.setSinkId(localStorage.speaker).catch(() => {});
    try {
      await player.play();
    } catch (e) {
      if (e.name === 'AbortError') return; // pesan lain keburu diputar
      playing = '';
      paintVoice();
      throw new Error(tr('Pesan suara ini tidak bisa diputar lagi.'));
    }
  },
};
