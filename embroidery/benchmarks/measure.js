// Runs inside the embroidery page (see run.py): opens a picture at several sizes and
// compares the stitches with it.

const modules = await Promise.all(
  ['dom', 'state', 'build', 'files'].map((name) => import(`/embroidery/js/${name}.js`)),
);
const { $, app, build, isBuildScheduled, openFile } = Object.assign({}, ...modules);

const PIXELS_PER_MM = 5;
const THREAD_MM = 0.4;
const problems = [];
addEventListener('error', (event) => {
  if (!event.message.includes('ResizeObserver')) problems.push(event.message);
});
addEventListener('unhandledrejection', (event) => problems.push(String(event.reason)));

const sleep = (time) => new Promise((resolve) => setTimeout(resolve, time));

async function settle() {
  await sleep(400);
  while (app.busy || isBuildScheduled() || !app.blocks.length) await sleep(50);
  await sleep(50);
}

function blankCanvas() {
  const canvas = document.createElement('canvas');
  canvas.width = app.width;
  canvas.height = app.height;
  return [canvas, canvas.getContext('2d', { willReadFrequently: true })];
}

const pixelsOf = (context) => context.getImageData(0, 0, app.width, app.height).data;

/** The picture as the engine saw it, and which pixels are not background. */
async function drawSource() {
  const [canvas, context] = blankCanvas();
  const image = new Image();
  image.src = app.design.preview;
  await image.decode();
  context.drawImage(image, (app.width - image.width) >> 1, (app.height - image.height) >> 1);
  const data = pixelsOf(context);
  const paper = app.picture.backdrop?.match(/\d+/g).map(Number);
  const ink = Uint8Array.from({ length: app.width * app.height }, (_, i) => {
    if (data[i * 4 + 3] < 128) return 0;
    if (!paper) return 1;
    return paper.reduce((sum, value, c) => sum + Math.abs(value - data[i * 4 + c]), 0) > 120;
  });
  return { canvas, ink };
}

/** The thread at its real width. */
function drawThread() {
  const [canvas, context] = blankCanvas();
  context.lineWidth = THREAD_MM * PIXELS_PER_MM;
  context.lineCap = 'round';
  for (const { x0, y0, x1, y1, jump, color } of app.lines) {
    if (jump) continue;
    const { rgb } = app.design.colors[color];
    context.strokeStyle = `rgb(${rgb})`;
    context.beginPath();
    context.moveTo(x0 / 2, y0 / 2);
    context.lineTo(x1 / 2, y1 / 2);
    context.stroke();
  }
  const data = pixelsOf(context);
  const thread = Uint8Array.from({ length: app.width * app.height }, (_, i) => data[i * 4 + 3] > 127);
  return { canvas, thread };
}

/** Everything within `reach` pixels of the shape. */
function grow(shape, reach) {
  let grown = shape;
  for (let step = 0; step < reach; step++) {
    const before = grown;
    grown = before.map((on, i) =>
      on || before[i - 1] || before[i + 1] || before[i - app.width] || before[i + app.width] ? 1 : 0);
  }
  return grown;
}

const count = (shape) => shape.reduce((sum, on) => sum + on, 0);
const percent = (part, whole) => Math.round((1000 * part) / Math.max(1, whole)) / 10;

/** How much the ratio of thread to ink changes from place to place (5 mm squares). */
function unevenness(ink, thread) {
  const SIDE = 25;
  const ratios = [];
  for (let top = 0; top < app.height; top += SIDE) {
    for (let left = 0; left < app.width; left += SIDE) {
      let [inked, sewn] = [0, 0];
      for (let y = top; y < Math.min(top + SIDE, app.height); y++) {
        for (let x = left; x < Math.min(left + SIDE, app.width); x++) {
          inked += ink[y * app.width + x];
          sewn += thread[y * app.width + x];
        }
      }
      if (inked >= 30) ratios.push(sewn / inked);
    }
  }
  const mean = ratios.reduce((a, b) => a + b, 0) / ratios.length;
  return Math.sqrt(ratios.reduce((sum, ratio) => sum + (ratio - mean) ** 2, 0) / ratios.length);
}

async function measure() {
  const NEAR = 2; // 0.4 mm
  const { canvas: sourceCanvas, ink } = await drawSource();
  const { canvas: threadCanvas, thread } = drawThread();
  const nearThread = grow(thread, NEAR);
  const nearInk = grow(ink, NEAR);
  const checks = $('checks').textContent;
  const [, spots = 0, layers = 0] = checks.match(/(\d+) spots? .*?up to (\d+(?:\.\d+)?)/) ?? [];
  const sewn = app.lines.filter((line) => !line.jump).length;
  return {
    numbers: {
      missing: percent(count(ink.map((on, i) => on && !nearThread[i])), count(ink)),
      extra: percent(count(thread.map((on, i) => on && !nearInk[i])), count(thread)),
      weight: Math.round((100 * count(thread)) / count(ink)) / 100,
      uneven: Math.round(100 * unevenness(ink, thread)) / 100,
      denseSpots: Number(spots),
      mostLayers: Number(layers),
      stitches: sewn,
      jumps: app.lines.filter((line) => line.jump).length,
      colors: app.design.colors.length,
    },
    source: sourceCanvas.toDataURL(),
    thread: threadCanvas.toDataURL(),
  };
}

const { picture, widths } = await (await fetch('/benchmark/job')).json();
const report = { problems, results: {} };
try {
  const blob = await (await fetch(`/benchmark/picture`)).blob();
  await openFile(new File([blob], picture, { type: blob.type }));
  await settle();
  for (const width of widths) {
    $('pictureWidth').value = width;
    $('pictureWidth').dispatchEvent(new Event('input'));
    $('pictureWidth').dispatchEvent(new Event('change'));
    build(true);
    await settle();
    report.results[width] = await measure();
  }
} catch (error) {
  problems.push(String(error.stack ?? error));
}
await fetch('/benchmark/done', { method: 'POST', body: JSON.stringify(report) });
