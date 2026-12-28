// Tes perangkat: mikrofon, speaker, dan kamera dicoba sebelum menelepon. Tidak ada yang dikirim atau disimpan.
// Memakai $, icon, state, toast, openDialog, closeDialog, loadDevices, CAMERA_ERRORS dari file lain.

const TALK_MAX = 10; // detik
const CAMERA_MAX = 60;
const HEARD = 0.01; // sekitar -40 dB. Ruangan sepi ada di bawahnya.
let testing = null; // { mic, cam, ctx } selama kotaknya terbuka

const testRow = (id, label, act, button, extra = '') => `<section class="test"><label for="test-${id}">${label}</label>
    <select id="test-${id}"><option value="">${tr('Bawaan Windows')}</option></select>${extra}
    <div class="test-foot"><small role="status" id="say-${id}"></small><button class="btn quiet" type="button" data-act="${act}" id="go-${id}">${button}</button></div></section>`;

const say = (id, text, good) => {
  const el = $(`#say-${id}`);
  if (!el || el.textContent === text) return;
  el.textContent = text;
  el.className = good === undefined ? '' : good ? 'good' : 'bad';
};
const goText = (id, text) => { if ($(`#go-${id}`)) $(`#go-${id}`).textContent = text; };

function openTest() {
  if (call || rec) return toast(tr('Selesaikan panggilan atau rekaman dulu.'));
  openDialog(`<h2>${tr('Tes perangkat')}</h2>
    ${testRow('mic', tr('Mikrofon'), 'testMic', tr('Mulai tes'), '<div class="level"><i id="test-level"></i></div>')}
    ${testRow('speaker', 'Speaker', 'testSpeaker', tr('Bunyikan'))}
    ${testRow('cam', tr('Kamera'), 'testCam', tr('Nyalakan'), '<video id="test-video" autoplay playsinline muted hidden></video>')}
    <div class="ends"><button class="btn" data-act="closeDialog">${tr('Selesai')}</button></div>`);
  testing = {};
  say('mic', tr('Tekan Mulai tes, lalu bicara. Suara Anda diputar kembali sesudahnya.'));
  say('speaker', tr('Bunyi lonceng diputar di speaker ini.'));
  say('cam', tr('Gambarnya hanya terlihat di PC ini.'));
  loadDevices().catch(toast);
}

function dropMic() {
  const mic = testing?.mic;
  if (!mic) return;
  clearInterval(mic.tick);
  mic.stream?.getTracks().forEach((t) => t.stop());
  testing.mic = null;
  if ($('#test-level')) $('#test-level').style.width = '0';
  goText('mic', tr('Mulai tes'));
}
function dropCam() {
  const cam = testing?.cam;
  if (!cam) return;
  clearTimeout(cam.timer);
  cam.stream?.getTracks().forEach((t) => t.stop());
  testing.cam = null;
  if ($('#test-video')) Object.assign($('#test-video'), { srcObject: null, hidden: true });
  goText('cam', tr('Nyalakan'));
}
// Dipanggil saat kotaknya ditutup atau diganti. Mikrofon dan kamera tidak boleh tertinggal menyala.
function stopTest() {
  if (!testing) return;
  dropMic();
  dropCam();
  testing.ctx?.close().catch(() => {});
  testing = null;
}
// Ada panggilan, atau jendelanya disembunyikan.
function leaveTest() {
  if (!testing) return;
  stopTest();
  closeDialog();
}

async function openDevice(id, name, constraints) {
  const { state: answer } = await navigator.permissions.query({ name }).catch(() => ({}));
  if (answer === 'prompt') say(id, tr('Tekan Allow (Izinkan) di kotak kecil kiri atas.'));
  return navigator.mediaDevices.getUserMedia(constraints);
}

async function testMic() {
  if (testing.mic) return testing.mic.recorder && hearBack();
  const mine = testing;
  const mic = mine.mic = { parts: [], loud: 0, peak: 0, since: 0 };
  try {
    // Pengaturannya sama dengan saat menelepon.
    const stream = await openDevice('mic', 'microphone', { audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, ...(localStorage.mic && { deviceId: localStorage.mic }) } });
    if (testing !== mine || mine.mic !== mic) return stream.getTracks().forEach((t) => t.stop());
    mic.stream = stream;
  } catch (e) {
    if (testing !== mine || mine.mic !== mic) return;
    dropMic();
    return say('mic', e.name === 'NotAllowedError' ? tr('Izin mikrofon ditolak.') : tr('Mikrofon tidak ditemukan atau sedang dipakai.'), false);
  }
  loadDevices().catch(() => {});
  mine.ctx ??= new AudioContext();
  mine.ctx.resume();
  const meter = mine.ctx.createAnalyser();
  meter.fftSize = 2048;
  mine.ctx.createMediaStreamSource(mic.stream).connect(meter);
  mic.recorder = new MediaRecorder(mic.stream, { mimeType: 'audio/webm;codecs=opus' });
  mic.recorder.ondataavailable = (e) => mic.parts.push(e.data);
  mic.recorder.start();
  mic.stream.getAudioTracks()[0].onended = () => {
    if (testing?.mic !== mic) return;
    dropMic();
    say('mic', tr('Mikrofonnya terlepas.'), false);
  };
  mic.since = Date.now();
  goText('mic', tr('Berhenti dan dengarkan'));
  const wave = new Float32Array(meter.fftSize);
  mic.tick = setInterval(() => {
    meter.getFloatTimeDomainData(wave);
    const rms = Math.sqrt(wave.reduce((n, v) => n + v * v, 0) / wave.length);
    mic.peak = Math.max(mic.peak, rms);
    if (rms > HEARD) mic.loud += 1;
    $('#test-level').style.width = `${Math.max(0, Math.min(100, 100 + 20 * Math.log10(rms || 1e-6) * 5 / 3))}%`;
    const secs = (Date.now() - mic.since) / 1000;
    if (mic.loud > 2) say('mic', tr('Suara Anda masuk.'), true);
    else say('mic', secs < 3 ? tr('Silakan bicara') : quietText(mic), secs < 3 ? undefined : false);
    if (secs >= TALK_MAX) hearBack().catch(toast);
  }, 80);
}
const quietText = (mic) => mic.peak ? tr('Suara Anda belum terdengar. Bicara lebih dekat, atau pilih mikrofon lain.')
  : tr('Mikrofon ini tidak mengirim suara sama sekali. Periksa tombol bisu di headset atau laptop, atau pilih mikrofon lain.');

async function hearBack() {
  const mine = testing;
  const { mic } = mine;
  const { recorder, parts } = mic;
  if (recorder.state === 'inactive') return;
  clearInterval(mic.tick);
  const ended = new Promise((done) => { recorder.onstop = done; });
  recorder.stop();
  await ended;
  if (testing !== mine) return;
  dropMic();
  if (mic.loud <= 2) return say('mic', quietText(mic), false);
  say('mic', tr('Memutar suara Anda'));
  const sound = mine.ctx.createBufferSource();
  sound.buffer = await mine.ctx.decodeAudioData(await new Blob(parts).arrayBuffer());
  await mine.ctx.setSinkId(localStorage.speaker || '').catch(() => {});
  if (testing !== mine || mine.mic) return;
  sound.connect(mine.ctx.destination);
  sound.onended = () => { if (testing === mine && !mine.mic) say('mic', tr('Mikrofon berfungsi. Kalau suara tadi tidak terdengar, periksa speaker.'), true); };
  sound.start();
}

async function testSpeaker() {
  const bell = new Audio('sounds/lonceng.wav');
  try {
    if (localStorage.speaker) await bell.setSinkId(localStorage.speaker);
    await bell.play();
    say('speaker', tr('Terdengar? Kalau tidak, naikkan volume Windows atau pilih speaker lain.'));
  } catch {
    say('speaker', tr('Speaker ini tidak bisa dipakai. Pilih yang lain.'), false);
  }
}

async function testCam() {
  if (testing.cam) {
    dropCam();
    return say('cam', tr('Kamera dimatikan.'));
  }
  const mine = testing;
  const cam = mine.cam = {};
  const current = () => testing === mine && mine.cam === cam;
  try {
    const stream = await openDevice('cam', 'camera', { video: { width: { ideal: 1280 }, height: { ideal: 720 }, ...(localStorage.cam && { deviceId: localStorage.cam }) } });
    if (!current()) return stream.getTracks().forEach((t) => t.stop());
    cam.stream = stream;
  } catch (e) {
    if (!current()) return;
    dropCam();
    return say('cam', tr(CAMERA_ERRORS[e.name] ?? '') || tr('Kamera tidak bisa dipakai.'), false);
  }
  const video = $('#test-video');
  Object.assign(video, { srcObject: cam.stream, hidden: false });
  goText('cam', tr('Matikan'));
  say('cam', tr('Kamera menyala. Kalau gambarnya hitam, buka penutup kameranya.'), true);
  loadDevices().catch(() => {});
  cam.stream.getVideoTracks()[0].onended = () => {
    if (!current()) return;
    dropCam();
    say('cam', tr('Kameranya terlepas.'), false);
  };
  cam.timer = setTimeout(() => {
    dropCam();
    say('cam', tr('Kamera dimatikan sendiri setelah 1 menit.'));
  }, CAMERA_MAX * 1000);
}

document.getElementById('dialog').addEventListener('close', (e) => { if (!e.target.open) stopTest(); });
document.addEventListener('change', (e) => {
  const id = testing && e.target.id.match(/^test-(mic|speaker|cam)$/)?.[1];
  if (!id) return;
  localStorage[id] = e.target.value;
  if ($(`#${id}`)) $(`#${id}`).value = e.target.value;
  // Yang sedang dites langsung pindah ke pilihan baru.
  const busy = testing[id];
  if (id === 'mic') dropMic();
  if (id === 'cam') dropCam();
  if (busy) (id === 'mic' ? testMic() : testCam()).catch(toast);
});
navigator.mediaDevices.addEventListener('devicechange', () => loadDevices().catch(() => {}));

const TEST_ACTIONS = { openTest, testMic, testSpeaker, testCam };
