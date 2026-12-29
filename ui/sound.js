// Bunyi pesan. Dipakai jendela utama (tombol Dengarkan) dan kotak notifikasi.
const SOUNDS = [['embun', 'Embun'], ['lonceng', 'Lonceng'], ['marimba', 'Marimba'], ['alarm', 'Alarm'], ['none', 'Tanpa suara']];
// Pesan penting dan PING selalu memakai Lonceng, kecuali bunyinya dimatikan.
function playSound(urgent) {
  const pick = localStorage.sound || SOUNDS[0][0];
  if (pick === 'none') return Promise.resolve();
  const name = urgent ? 'lonceng' : pick;
  const a = new Audio(`sounds/${name}.wav`);
  if (localStorage.speaker) a.setSinkId(localStorage.speaker).catch(() => {});
  return a.play();
}
