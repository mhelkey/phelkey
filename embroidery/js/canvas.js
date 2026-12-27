// Draws the hoop: stitches, density, selection, zooming and playback.

import { $, make, makeCanvas, numberOf, setPressed } from './dom.js';
import { listHoops } from './build.js';
import { DENSITY_CELL, densityColor } from './checks.js';
import { pictureOffset } from './compose.js';
import { currentDrag } from './pointer.js';
import { showSelection } from './select.js';
import {
  app, colorOf, CROSSES, HOOP, hoopCount, LETTERING, PIXELS_PER_MM, UNITS_PER_PIXEL,
} from './state.js';

const canvas = $('canvas');
const context = canvas.getContext('2d');
const FRAME = 9; // width of the hoop drawn around the canvas, in CSS pixels
const MOST_ZOOM = 16;

/** Stitches are drawn here once, then copied to the screen with everything else on top. */
let [stitchLayer, stitchContext] = makeCanvas(1, 1);
let drawnLines = 0;
/** The view that `stitchLayer` was drawn for. */
let drawnView = null;

/** `scale` is canvas pixels per stitch unit. `x` and `y` are canvas pixels scrolled past. */
export const view = { zoom: 1, scale: 1, x: 0, y: 0 };
let unzoomedScale = 1;

let shownLines = 0;
let playback = null;

const isWide = matchMedia('(min-width:700px)');
const pixelRatio = () => Math.min(2.5, devicePixelRatio || 1);
const isOutOfDate = () =>
  !drawnView || ['scale', 'x', 'y'].some((key) => drawnView[key] !== view[key]);

// ---- size and zoom ----

export function fitCanvas({ showAll = false } = {}) {
  if (!app.design) return;
  if (showAll) shownLines = app.lines.length;
  $('seek').max = app.lines.length;
  $('seek').value = shownLines;

  const [widthMm, heightMm] = [app.width / PIXELS_PER_MM, app.height / PIXELS_PER_MM];
  const room = canvas.parentElement.clientWidth - 2 * FRAME;
  const tallest = isWide.matches
    ? Math.max(240, Math.min(innerHeight - 420, 760))
    : Math.min(innerHeight * 0.62, 760);
  const size = Math.min(room / widthMm, tallest / heightMm);
  canvas.style.width = `${widthMm * size + 2 * FRAME}px`;
  canvas.style.height = `${heightMm * size + 2 * FRAME}px`;
  canvas.width = Math.round(widthMm * size * pixelRatio());
  canvas.height = Math.round(heightMm * size * pixelRatio());

  const before = view.scale;
  unzoomedScale = canvas.width / (app.width * UNITS_PER_PIXEL);
  view.scale = unzoomedScale * view.zoom;
  view.x *= view.scale / before;
  view.y *= view.scale / before;
  keepInView();
  [stitchLayer, stitchContext] = makeCanvas(canvas.width, canvas.height);
  redraw();
}

function keepInView() {
  const clamp = (value, size) => Math.round(Math.max(0, Math.min(size * (view.zoom - 1), value)));
  view.x = clamp(view.x, canvas.width);
  view.y = clamp(view.y, canvas.height);
}

function updateZoomButtons() {
  $('zoomReset').textContent = `${Math.round(view.zoom * 100)}%`;
  $('zoomOut').disabled = view.zoom <= 1;
  $('zoomIn').disabled = view.zoom >= MOST_ZOOM;
  canvas.classList.toggle('zoomed', view.zoom > 1);
}

export function resetZoom() {
  Object.assign(view, { zoom: 1, x: 0, y: 0, scale: unzoomedScale });
  updateZoomButtons();
}

let redrawTimer;
/** Move or scale right away with what is already drawn, and sharpen it a moment later. */
export function applyZoom() {
  keepInView();
  view.scale = unzoomedScale * view.zoom;
  updateZoomButtons();
  paint();
  clearTimeout(redrawTimer);
  redrawTimer = setTimeout(() => {
    if (isOutOfDate() && currentDrag()?.kind !== 'stroke') redraw();
  }, 120);
}

/** Zoom while keeping one canvas point in place. */
export function zoomTo(zoom, x = canvas.width / 2, y = canvas.height / 2) {
  if (['stroke', 'move'].includes(currentDrag()?.kind)) return;
  const target = Math.max(1, Math.min(MOST_ZOOM, zoom));
  const change = target / view.zoom;
  const wasZoomed = view.zoom > 1;
  view.x = (view.x + x) * change - x;
  view.y = (view.y + y) * change - y;
  view.zoom = target;
  applyZoom();
  if (wasZoomed !== target > 1) showSelection();
}

/** Canvas pixels per CSS pixel. */
export const canvasRatio = () => canvas.width / (canvas.getBoundingClientRect().width - 2 * FRAME);

/** Where a mouse or touch event is on the canvas. */
export function canvasPoint({ clientX, clientY }) {
  const box = canvas.getBoundingClientRect();
  return [
    (clientX - box.left - FRAME) * canvasRatio(),
    (clientY - box.top - FRAME) * canvasRatio(),
  ];
}

/** Where a mouse or touch event is on the work area, in picture pixels. */
export function workPoint(event) {
  const [x, y] = canvasPoint(event);
  const pixel = UNITS_PER_PIXEL * view.scale;
  return [(x + view.x) / pixel, (y + view.y) / pixel];
}

// ---- drawing ----

/** Draw the stitches again from the start. */
export function redraw() {
  drawnLines = 0;
  drawnView = { scale: view.scale, x: view.x, y: view.y };
  stitchContext.resetTransform();
  drawFabric(stitchContext);
  paint();
}

function drawFabric(target) {
  const { width, height } = canvas;
  target.fillStyle = '#f4f5f7';
  target.fillRect(0, 0, width, height);
  target.fillStyle = '#e6e9ef';
  const weave = Math.max(3, Math.round(8 * view.scale));
  for (let y = -view.y % weave; y < height; y += weave) target.fillRect(0, y, width, 1);
  for (let x = -view.x % weave; x < width; x += weave) target.fillRect(x, 0, 1, height);
}

/** Make a context draw in canvas pixels of the whole, scrolled work area. */
const scroll = (target) => target.setTransform(1, 0, 0, 1, -view.x, -view.y);

/** One stitch: a dark line with a lighter one on top, shaded by direction like real thread. */
function drawThread(target, { x0, y0, x1, y1, color }) {
  const { scale } = view;
  const shine = 0.93 + 0.1 * Math.abs(Math.sin(Math.atan2(y1 - y0, x1 - x0) - 0.6));
  const shade = (strength, lift) =>
    `rgb(${colorOf(color).rgb.map((v) => Math.min(255, v * strength + lift) | 0)})`;
  target.beginPath();
  target.moveTo(x0 * scale, y0 * scale);
  target.lineTo(x1 * scale, y1 * scale);
  target.strokeStyle = shade(shine * 0.72, 0);
  target.lineWidth = Math.max(1, 4.6 * scale);
  target.stroke();
  target.strokeStyle = shade(shine, 12);
  target.lineWidth = Math.max(0.6, 2.7 * scale);
  target.stroke();
}

function drawJump({ x0, y0, x1, y1 }) {
  const { scale } = view;
  stitchContext.strokeStyle = '#ff00c8';
  stitchContext.lineWidth = 1.2;
  stitchContext.setLineDash([4, 4]);
  stitchContext.beginPath();
  stitchContext.moveTo(x0 * scale, y0 * scale);
  stitchContext.lineTo(x1 * scale, y1 * scale);
  stitchContext.stroke();
  stitchContext.setLineDash([]);
}

function drawNewStitches() {
  const { scale } = view;
  const margin = 6 * scale;
  const [left, top] = [view.x - margin, view.y - margin];
  const [right, bottom] = [view.x + canvas.width + margin, view.y + canvas.height + margin];
  stitchContext.lineCap = 'round';
  scroll(stitchContext);
  for (; drawnLines < shownLines; drawnLines++) {
    const line = app.lines[drawnLines];
    const isOutside =
      Math.max(line.x0, line.x1) * scale < left ||
      Math.min(line.x0, line.x1) * scale > right ||
      Math.max(line.y0, line.y1) * scale < top ||
      Math.min(line.y0, line.y1) * scale > bottom;
    if (isOutside) continue;
    if (!line.jump) drawThread(stitchContext, line);
    else if (app.show.jumps) drawJump(line);
  }
}

/** Bring the screen up to date. */
export function paint() {
  if (shownLines < drawnLines) return redraw();
  const { width, height } = canvas;
  const outOfDate = isOutOfDate();
  if (!outOfDate) drawNewStitches();

  context.resetTransform();
  const drag = currentDrag();
  if (drag?.layers) {
    const { still, moving } = drag.layers;
    const unitsPerMm = 10;
    context.drawImage(still, 0, 0);
    context.drawImage(moving, drag.dx * unitsPerMm * view.scale, drag.dy * unitsPerMm * view.scale);
  } else if (outOfDate && drawnView) {
    // mid-zoom: stretch the old drawing for now
    const stretch = view.scale / drawnView.scale;
    context.fillStyle = '#f4f5f7';
    context.fillRect(0, 0, width, height);
    context.drawImage(
      stitchLayer,
      drawnView.x * stretch - view.x, drawnView.y * stretch - view.y,
      width * stretch, height * stretch,
    );
  } else {
    context.drawImage(stitchLayer, 0, 0);
  }

  if (app.show.density && app.density) drawDensity();
  scroll(context);
  if (app.show.original && !app.viewing) drawOriginal();
  else if (app.selection) drawSelection();
  if (hoopCount() > 1 && app.show.hoops && !app.viewing) drawHoops();
  if (shownLines > 0 && shownLines < app.lines.length && !app.show.original) drawNeedle();
}

function drawDensity() {
  context.fillStyle = 'rgba(255,255,255,.72)';
  context.fillRect(0, 0, canvas.width, canvas.height);
  scroll(context);
  const { layers, thin, width } = app.density;
  const cell = DENSITY_CELL * view.scale;
  layers.forEach((value, i) => {
    if (value <= 0.1 && !thin[i]) return;
    context.fillStyle = thin[i] ? '#8b3fc4' : densityColor(value);
    context.fillRect((i % width) * cell, Math.floor(i / width) * cell, cell + 0.5, cell + 0.5);
  });
}

const original = make('img');
original.onload = () => paint();

function drawOriginal() {
  const { preview } = app.design;
  if (!preview) return;
  if (original.src !== preview) {
    original.src = preview;
    return;
  }
  if (!original.width) return;
  const pixel = UNITS_PER_PIXEL * view.scale;
  const left = ((app.width - original.width) >> 1) + numberOf('moveX') * PIXELS_PER_MM;
  const top = ((app.height - original.height) >> 1) + numberOf('moveY') * PIXELS_PER_MM;
  context.drawImage(
    original,
    left * pixel, top * pixel,
    original.width * pixel, original.height * pixel,
  );
}

function drawSelection() {
  const { pixels, mask } = app.selection;
  const pixel = UNITS_PER_PIXEL * view.scale;
  const [offsetX, offsetY] = pictureOffset();
  const dot = Math.max(2, pixel * 1.6);
  context.fillStyle = '#ffb000';
  for (const i of pixels) {
    const isEdge = !mask[i - 1] || !mask[i + 1] || !mask[i - app.width] || !mask[i + app.width];
    if (!isEdge) continue;
    const x = ((i % app.width) + offsetX) * pixel;
    const y = (Math.floor(i / app.width) + offsetY) * pixel;
    context.fillRect(x - dot / 4, y - dot / 4, dot, dot);
  }
}

function drawHoops() {
  const HOOP_COLORS = ['#0b63c4', '#b0186e', '#0a7a4b'];
  const ratio = pixelRatio();
  const size = (pixels) => pixels * UNITS_PER_PIXEL * view.scale;
  context.lineWidth = 1.5 * ratio;
  context.font = `600 ${14 * ratio}px Rubik,sans-serif`;
  context.textAlign = 'center';
  context.textBaseline = 'middle';
  for (const { hoop, number } of listHoops()) {
    const column = hoop % app.hoopsAcross;
    const row = Math.floor(hoop / app.hoopsAcross);
    const [left, top] = [size(column * HOOP.stepX), size(row * HOOP.stepY)];
    const inset = (2 + (hoop % 2) * 2) * ratio;
    context.strokeStyle = HOOP_COLORS[(column + row) % 3];
    context.setLineDash([7 * ratio, 5 * ratio]);
    context.strokeRect(
      left + inset, top + inset,
      size(HOOP.width) - 2 * inset, size(HOOP.height) - 2 * inset,
    );
    context.setLineDash([]);

    const x = left + size(HOOP.width) / 2;
    const overlap = row > 0 ? size(HOOP.height - HOOP.stepY) : 0;
    const y = top + 18 * ratio + overlap;
    context.fillStyle = context.strokeStyle;
    context.beginPath();
    context.arc(x, y, 12 * ratio, 0, 7);
    context.fill();
    context.fillStyle = '#fff';
    context.fillText(number, x, y);
  }
}

function drawNeedle() {
  const { x1, y1 } = app.lines[shownLines - 1];
  context.fillStyle = '#d8232f';
  context.strokeStyle = '#fff';
  context.lineWidth = 2;
  context.beginPath();
  context.arc(x1 * view.scale, y1 * view.scale, 6, 0, 7);
  context.fill();
  context.stroke();
}

/** Show a brush stroke right away, before it is turned into stitches. */
export function drawBrush([fromX, fromY], [toX, toY], radius, color) {
  const pixel = UNITS_PER_PIXEL * view.scale;
  scroll(context);
  context.strokeStyle = color;
  context.lineCap = 'round';
  context.lineWidth = 2 * radius * pixel;
  context.beginPath();
  context.moveTo(fromX * pixel, fromY * pixel);
  context.lineTo(toX * pixel, toY * pixel + 0.01); // so a single dot shows too
  context.stroke();
}

/** The picture and the lettering on separate layers, so one can be dragged over the other. */
export function splitLayers(movesLettering) {
  const [still, stillContext] = makeCanvas(canvas.width, canvas.height);
  const [moving, movingContext] = makeCanvas(canvas.width, canvas.height);
  stillContext.lineCap = movingContext.lineCap = 'round';
  drawFabric(stillContext);
  for (const line of app.lines) {
    if (line.jump || line.color === CROSSES) continue;
    const moves = (line.color === LETTERING) === movesLettering;
    drawThread(moves ? movingContext : stillContext, line);
  }
  return { still, moving };
}

// ---- playback ----

export function stopPlaying() {
  playback = null;
  $('play').textContent = 'Play';
}

function showUpTo(count) {
  shownLines = count;
  $('seek').value = count;
  paint();
}

export function showAllStitches() {
  stopPlaying();
  showUpTo(app.lines.length);
}

function play() {
  const FULL_LENGTH = 20000; // ms for the whole design at 1×
  const LONGEST_FRAME = 100;
  if (!app.lines.length) return;
  if (shownLines >= app.lines.length) shownLines = 0;
  toggleLayer('original', false);
  toggleLayer('density', false);
  app.selection = null;
  showSelection();
  $('play').textContent = 'Pause';

  const thisPlayback = (playback = {});
  let previous = performance.now();
  const step = (now) => {
    if (playback !== thisPlayback) return;
    const elapsed = Math.min(LONGEST_FRAME, now - previous);
    previous = now;
    const share = (elapsed * numberOf('speed')) / FULL_LENGTH;
    const count = Math.max(1, Math.round(app.lines.length * share));
    showUpTo(Math.min(app.lines.length, shownLines + count));
    if (shownLines < app.lines.length) requestAnimationFrame(step);
    else stopPlaying();
  };
  requestAnimationFrame(step);
}

/** Turn one of the view buttons on or off. */
export function toggleLayer(layer, visible = !app.show[layer]) {
  app.show[layer] = visible;
  setPressed(layer, visible);
  if (layer === 'density') $('legend').hidden = !visible;
}

export function setUpCanvas() {
  $('play').onclick = () => (playback ? stopPlaying() : play());
  $('seek').oninput = () => {
    stopPlaying();
    showUpTo(numberOf('seek'));
  };
  $('zoomIn').onclick = () => zoomTo(view.zoom * 1.5);
  $('zoomOut').onclick = () => zoomTo(view.zoom / 1.5 < 1.05 ? 1 : view.zoom / 1.5);
  $('zoomReset').onclick = () => zoomTo(1);

  // the original and the density map cover each other, so only one can be on
  $('original').onclick = () => {
    toggleLayer('original');
    if (app.show.original) toggleLayer('density', false);
    paint();
  };
  $('density').onclick = () => {
    toggleLayer('density');
    if (app.show.density) toggleLayer('original', false);
    paint();
  };
  $('jumps').onclick = () => {
    toggleLayer('jumps');
    redraw();
  };
  $('hoops').onclick = () => {
    toggleLayer('hoops');
    paint();
  };

  let lastWidth = 0;
  new ResizeObserver(() => {
    const width = canvas.parentElement.clientWidth;
    if (width === lastWidth) return;
    lastWidth = width;
    fitCanvas();
  }).observe(canvas.parentElement);
  addEventListener('resize', () => {
    if (isWide.matches) fitCanvas();
  });
}
