// Rust draws the whole map. This only puts its finished pictures on the screen, as many a second as the screen shows.
const c = document.getElementById('map'), g = c.getContext('2d', { alpha: false });
const still = matchMedia('(prefers-reduced-motion: reduce)').matches ? 1 : 0;
// A picture takes longer to arrive than a fast screen shows one, so a few are on their way at once.
const AHEAD = 5;
const got = new Map();
let hand = '-', let_go = 0;
let flying = 0, want, image, pixels, rest = false;
// The pointer travels with the asking, which is quicker than a message for every move.
c.addEventListener('pointermove', e => { hand = `${e.offsetX},${e.offsetY},${e.buttons ? 1 : 0}`; });
c.addEventListener('pointerleave', () => { hand = 'out'; });
c.addEventListener('pointerup', () => { let_go = performance.now(); });
function place() {
  // Letting go goes by message and must be heard first, or it would not count as a click.
  if (performance.now() - let_go < 60) return '-';
  const now = hand;
  hand = '-';
  return now;
}
async function ask() {
  flying++;
  try {
    const k = devicePixelRatio || 1, px = n => Math.max(1, Math.round(n * k));
    const b = await fetch(`/map/${px(c.clientWidth)}/${px(c.clientHeight)}/${k}/${still}/${want === undefined ? 1 : 0}/${place()}`).then(r => r.arrayBuffer());
    if (b.byteLength < 32) rest = true;
    else {
      const n = new Uint32Array(b);
      want ??= n[0];
      got.set(n[0], n);
    }
  } catch { rest = true; }
  flying--;
}
// Each picture holds only what changed since the one before, so none is skipped and they go in order.
function show() {
  let x0 = Infinity, y0 = Infinity, x1 = 0, y1 = 0;
  // One to a frame, even when two arrive together, unless they pile up.
  for (let n, first = true; (first || got.size > 2) && (n = got.get(want)); want = (want + 1) >>> 0, first = false) {
    got.delete(want);
    const [, w, h, x, y, pw, ph, runs] = n;
    if (image?.width !== w || image.height !== h) {
      [c.width, c.height] = [w, h];
      image = new ImageData(w, h);
      pixels = new Uint32Array(image.data.buffer);
    }
    for (let i = 8, r = 0; r < runs; r++) {
      const long = n[i + 1];
      pixels.set(n.subarray(i + 2, i + 2 + long), n[i]);
      i += 2 + long;
    }
    rest = !runs;
    if (runs) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x + pw), Math.max(y1, y + ph)];
  }
  if (x1) g.putImageData(image, 0, 0, x0, y0, x1 - x0, y1 - y0);
  // One went missing: start over with a whole picture.
  if (!flying && got.size && !got.has(want)) { got.clear(); want = undefined; }
}
// Once the map has come to rest, wait for someone to touch it, looking up now and then.
let wake = () => {};
for (const e of ['pointermove', 'pointerdown', 'pointerleave', 'wheel', 'input', 'click']) c.parentElement.addEventListener(e, () => wake(), { passive: true });
// Keep hold when the hand leaves the picture.
c.addEventListener('pointerdown', e => c.setPointerCapture(e.pointerId));
const nap = () => new Promise(r => { wake = r; setTimeout(r, 300); });
async function run() {
  while (c.isConnected) {
    show();
    if (rest && !flying && !got.size) { await nap(); rest = false; }
    if (!rest && flying < (want === undefined ? 1 : AHEAD)) ask();
    await new Promise(requestAnimationFrame);
  }
}
run();
