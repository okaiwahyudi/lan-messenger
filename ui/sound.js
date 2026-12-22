// Bunyi pesan. Dipakai jendela utama (tombol Dengarkan) dan kotak notifikasi.
const SOUNDS = [['lonceng', 'Lonceng'], ['marimba', 'Marimba'], ['alarm', 'Alarm'], ['none', 'Tanpa suara']];
function playSound() {
  const name = localStorage.sound || 'lonceng';
  if (name === 'none') return Promise.resolve();
  const a = new Audio(`sounds/${name}.wav`);
  if (localStorage.speaker) a.setSinkId(localStorage.speaker).catch(() => {});
  return a.play();
}
