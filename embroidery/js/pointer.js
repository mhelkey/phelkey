// Mouse and touch on the hoop: painting, erasing, moving, scrolling, zooming and selecting.

import { $, numberOf } from './dom.js';
import { build, isBuildScheduled, showEmptyHoop } from './build.js';
import {
  applyZoom, canvasPoint, canvasRatio, drawBrush, paint, showAllStitches, splitLayers,
  toggleLayer, view, workPoint, zoomTo,
} from './canvas.js';
import { readDensity } from './checks.js';
import { addBrushColor, brushColor, pictureColors } from './colors.js';
import { pictureOffset } from './compose.js';
import { rememberChange } from './history.js';
import { selectAt, showSelection } from './select.js';
import { updateLabels } from './settings.js';
import { app, BARE, colorOf, hexOf, LETTERING, PIXELS_PER_MM } from './state.js';

const canvas = $('canvas');
const DRAG_DISTANCE = 5; // CSS pixels before a press counts as a drag

/**
 * What the pointer is doing, or null:
 * - { kind: 'stroke', points }: painting or erasing
 * - { kind: 'scroll' }: looking around while zoomed in
 * - { kind: 'move', controls }: moving the picture or the lettering. After dropping it,
 *   `isDropped` keeps it drawn in its new place until the new stitches are ready.
 */
let drag = null;
let pinch = null;
let isSpaceDown = false;
/** The click event that follows a drag should not select anything. */
let ignoreClick = false;

export const currentDrag = () => drag;
export const isDragging = () => drag !== null;

export function clearDrop() {
  if (drag?.isDropped) drag = null;
}

const distanceFromStart = ({ clientX, clientY }) =>
  Math.hypot(clientX - drag.startX, clientY - drag.startY);

function capture(event) {
  ignoreClick = true;
  canvas.style.cursor = 'grabbing';
  canvas.setPointerCapture(event.pointerId);
}

// ---- tools ----

export function setTool(tool) {
  app.tool = tool;
  for (const button of $('tools').children) {
    button.setAttribute('aria-pressed', button.dataset.tool === tool);
  }
  $('brush').hidden = tool === 'select';
  $('brushColor').parentElement.hidden = tool !== 'paint';
  canvas.classList.toggle('drawing', tool !== 'select');
  canvas.style.cursor = '';
  app.selection = null;
  showSelection();
  if (tool !== 'select') {
    toggleLayer('original', false);
    toggleLayer('density', false);
    showAllStitches();
  }
  if (tool === 'paint' && !pictureColors().length) addBrushColor();
  showEmptyHoop();
  paint();
}

/** In picture pixels. The slider is in tenths of a mm across. */
const brushRadius = () => numberOf('brushSize') / 4;

function brushTo(event) {
  const to = workPoint(event);
  const from = drag.points.at(-1) ?? to;
  drag.points.push(to);
  const color = app.tool === 'erase' ? '#f4f5f7' : hexOf(colorOf(brushColor()));
  drawBrush(from, to, brushRadius(), color);
}

function finishStroke() {
  const { points } = drag;
  const color = app.tool === 'erase' ? BARE : brushColor();
  drag = null;
  rememberChange();
  points.forEach((to, i) => paintLine(points[Math.max(0, i - 1)], to, color));
  build();
}

/** Color every picture pixel within reach of a line. */
function paintLine([fromX, fromY], [toX, toY], color) {
  const { labels, stitchTypes, angles, densities } = app.design;
  const [offsetX, offsetY] = pictureOffset();
  const radius = brushRadius();
  const [dx, dy] = [toX - fromX, toY - fromY];
  const lengthSquared = dx * dx + dy * dy;
  const limit = (value, size) => Math.max(0, Math.min(size, Math.floor(value)));
  const left = limit(Math.min(fromX, toX) - radius - offsetX, app.width);
  const right = limit(Math.max(fromX, toX) + radius - offsetX + 1, app.width);
  const top = limit(Math.min(fromY, toY) - radius - offsetY, app.height);
  const bottom = limit(Math.max(fromY, toY) + radius - offsetY + 1, app.height);
  for (let y = top; y < bottom; y++) {
    for (let x = left; x < right; x++) {
      const [fromStartX, fromStartY] = [x + offsetX - fromX, y + offsetY - fromY];
      const along = lengthSquared ? (fromStartX * dx + fromStartY * dy) / lengthSquared : 0;
      const t = Math.max(0, Math.min(1, along));
      if (Math.hypot(fromStartX - t * dx, fromStartY - t * dy) > radius) continue;
      const i = y * app.width + x;
      labels[i] = color;
      stitchTypes[i] = angles[i] = densities[i] = 0;
    }
  }
}

// ---- moving the picture or the lettering ----

/** What is under the pointer: 'lettering', 'picture' or null. */
function thingAt(event) {
  const REACH = 8;
  const canMove =
    app.tool === 'select' && !app.viewing && app.design && !app.show.original && !app.show.density;
  if (!canMove || app.composed?.labels.length !== app.width * app.height) return null;
  const [x, y] = workPoint(event).map(Math.floor);
  let found = null;
  for (let row = y - REACH; row <= y + REACH; row += 2) {
    for (let column = x - REACH; column <= x + REACH; column += 2) {
      if (column < 0 || row < 0 || column >= app.width || row >= app.height) continue;
      const color = app.composed.labels[row * app.width + column];
      if (color === LETTERING) return 'lettering';
      if (color !== BARE) found = 'picture';
    }
  }
  return found;
}

function moveThing(event) {
  if (!drag.layers) {
    if (distanceFromStart(event) < DRAG_DISTANCE) return;
    app.selection = null;
    showSelection();
    showAllStitches();
    drag.layers = splitLayers(drag.thing === 'lettering');
    capture(event);
  }
  const cssPixelsPerMm = canvas.width / canvasRatio() / (app.width / PIXELS_PER_MM);
  // half mm steps, within the range of the slider
  const allowed = (control, distance) => {
    const target = Math.round((control.from + distance / cssPixelsPerMm) * 2) / 2;
    const { min, max } = $(control.id);
    return Math.max(Number(min), Math.min(Number(max), target)) - control.from;
  };
  drag.dx = allowed(drag.controls[0], event.clientX - drag.startX);
  drag.dy = allowed(drag.controls[1], event.clientY - drag.startY);
  paint();
}

function dropThing(isCancelled) {
  const { controls, dx, dy, layers } = drag;
  canvas.style.cursor = '';
  if (isCancelled || !layers || (!dx && !dy)) {
    drag = null;
    paint();
    return;
  }
  drag.isDropped = true;
  rememberChange();
  $(controls[0].id).value = controls[0].from + dx;
  $(controls[1].id).value = controls[1].from + dy;
  updateLabels();
  build();
}

// ---- pointer events ----

function onPointerDown(event) {
  ignoreClick = false;
  readDensity(workPoint(event));
  if (drag || pinch) return;
  const start = { id: event.pointerId, startX: event.clientX, startY: event.clientY };
  const isMiddle = event.button === 1;
  const isMain = event.button === 0;

  const wantsScroll = isMiddle || (isMain && (isSpaceDown || app.tool === 'select'));
  if (view.zoom > 1 && wantsScroll) {
    if (isMiddle) event.preventDefault();
    drag = { ...start, kind: 'scroll', fromX: view.x, fromY: view.y, isMoving: false };
    return;
  }
  if (!isMain || app.viewing || !app.design) return;

  if (app.tool !== 'select') {
    if (app.tool === 'paint' && brushColor() === null) return;
    event.preventDefault();
    canvas.setPointerCapture(event.pointerId);
    drag = { ...start, kind: 'stroke', points: [] };
    brushTo(event);
    return;
  }
  if (app.busy || isBuildScheduled() || !event.isPrimary) return;
  const thing = thingAt(event);
  if (!thing) return;
  const ids = thing === 'lettering' ? ['textX', 'textY'] : ['moveX', 'moveY'];
  const controls = ids.map((id) => ({ id, from: numberOf(id) }));
  drag = { ...start, kind: 'move', thing, controls, dx: 0, dy: 0, layers: null };
}

function onPointerMove(event) {
  readDensity(workPoint(event));
  if (!drag) {
    if (app.tool === 'select') {
      canvas.style.cursor = view.zoom <= 1 && thingAt(event) ? 'grab' : '';
    }
    return;
  }
  if (drag.id !== event.pointerId || drag.isDropped) return;
  if (drag.kind === 'stroke') {
    const steps = event.getCoalescedEvents?.() ?? [];
    (steps.length ? steps : [event]).forEach(brushTo);
  } else if (drag.kind === 'move') {
    moveThing(event);
  } else {
    if (!drag.isMoving) {
      if (distanceFromStart(event) < DRAG_DISTANCE) return;
      drag.isMoving = true;
      capture(event);
    }
    view.x = drag.fromX - (event.clientX - drag.startX) * canvasRatio();
    view.y = drag.fromY - (event.clientY - drag.startY) * canvasRatio();
    applyZoom();
  }
}

function onPointerEnd(event) {
  if (drag?.id !== event.pointerId || drag.isDropped) return;
  const isCancelled = event.type === 'pointercancel';
  if (drag.kind === 'move') return dropThing(isCancelled);
  if (drag.kind === 'stroke' && !isCancelled) return finishStroke();
  drag = null;
  canvas.style.cursor = '';
  paint();
}

// ---- wheel and two fingers ----

function onWheel(event) {
  if (view.zoom <= 1 && event.deltaY > 0 && !event.ctrlKey) return; // let the page scroll
  event.preventDefault();
  const LINE_HEIGHT = 33;
  const distance = event.deltaY * (event.deltaMode === 1 ? LINE_HEIGHT : 1);
  const limited = Math.max(-150, Math.min(150, distance));
  const speed = event.ctrlKey ? 0.01 : 0.002; // trackpads report pinches as small ctrl+wheel steps
  zoomTo(view.zoom * Math.exp(-limited * speed), ...canvasPoint(event));
}

function measurePinch({ touches: [a, b] }) {
  const [x, y] = canvasPoint({
    clientX: (a.clientX + b.clientX) / 2,
    clientY: (a.clientY + b.clientY) / 2,
  });
  const spread = Math.max(1, Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY));
  return { x, y, spread };
}

function onTouchStart(event) {
  if (event.touches.length !== 2) return;
  event.preventDefault();
  if (drag?.isDropped) return;
  drag = null;
  ignoreClick = true;
  pinch = measurePinch(event);
  paint();
}

function onTouchMove(event) {
  if (pinch && event.touches.length === 2) {
    event.preventDefault();
    const now = measurePinch(event);
    view.x -= now.x - pinch.x;
    view.y -= now.y - pinch.y;
    zoomTo((view.zoom * now.spread) / pinch.spread, now.x, now.y);
    pinch = now;
  } else if (drag && event.cancelable) {
    event.preventDefault(); // don't scroll the page while dragging
  }
}

function onTouchEnd(event) {
  if (event.touches.length < 2) pinch = null;
}

export function setUpPointer() {
  $('tools').onclick = ({ target }) => target.dataset.tool && setTool(target.dataset.tool);
  $('brushSize').oninput = updateLabels;

  canvas.addEventListener('pointerdown', onPointerDown);
  canvas.addEventListener('pointermove', onPointerMove);
  addEventListener('pointerup', onPointerEnd);
  addEventListener('pointercancel', onPointerEnd);
  canvas.addEventListener('click', (event) => {
    if (!ignoreClick) selectAt(event);
    ignoreClick = false;
  });
  canvas.addEventListener('wheel', onWheel, { passive: false });
  canvas.addEventListener('touchstart', onTouchStart, { passive: false });
  canvas.addEventListener('touchmove', onTouchMove, { passive: false });
  canvas.addEventListener('touchend', onTouchEnd);
  canvas.addEventListener('touchcancel', onTouchEnd);

  addEventListener('keydown', (event) => {
    const isOnHoop = event.target === document.body || event.target === canvas;
    if (event.key !== ' ' || view.zoom <= 1 || !isOnHoop) return;
    isSpaceDown = true;
    event.preventDefault();
  });
  addEventListener('keyup', (event) => {
    if (event.key === ' ') isSpaceDown = false;
  });
  addEventListener('blur', () => (isSpaceDown = false));
}
