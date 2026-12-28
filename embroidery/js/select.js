// Picking one shape and changing just that one.

import { $, dropdown, make } from './dom.js';
import { build } from './build.js';
import { paint, view, workPoint } from './canvas.js';
import { DENSITIES, DIRECTIONS, pictureColors, STITCHES } from './colors.js';
import { pictureOffset } from './compose.js';
import { rememberChange } from './history.js';
import { isDragging } from './pointer.js';
import { app, BARE, colorOf, isEmpty } from './state.js';

/** Select the shape under the pointer, or nothing. */
export function selectAt(event) {
  if (app.tool !== 'select' || app.viewing || !app.design || app.show.original) return;
  const [offsetX, offsetY] = pictureOffset();
  const [workX, workY] = workPoint(event);
  const [x, y] = [Math.floor(workX) - offsetX, Math.floor(workY) - offsetY];
  const isInside = x >= 0 && y >= 0 && x < app.width && y < app.height;
  app.selection = isInside && !$('textOnly').checked ? shapeAt(y * app.width + x) : null;
  showSelection();
  paint();
}

/** All pixels of the same color connected to this one. */
function shapeAt(start) {
  const { labels } = app.design;
  const color = labels[start];
  if (color === BARE) return null;
  const mask = new Uint8Array(labels.length);
  const pixels = [start];
  mask[start] = 1;
  for (const i of pixels) { // grows while we go
    const x = i % app.width;
    const around = [i - app.width, i + app.width];
    if (x > 0) around.push(i - 1);
    if (x < app.width - 1) around.push(i + 1);
    for (const j of around) {
      if (mask[j] || labels[j] !== color) continue; // out of range reads as undefined
      mask[j] = 1;
      pixels.push(j);
    }
  }
  return { pixels, mask, color };
}

function deleteSelection() {
  const { pixels } = app.selection;
  rememberChange();
  app.selection = null;
  for (const i of pixels) app.design.labels[i] = BARE;
  build();
}

export function setUpDeleteKey() {
  addEventListener('keydown', (event) => {
    if (event.key !== 'Delete' && event.key !== 'Backspace') return;
    if (event.ctrlKey || event.metaKey || event.altKey || event.target.type === 'text') return;
    if (!app.selection || app.viewing || isDragging()) return;
    event.preventDefault();
    deleteSelection();
  });
}

export function showSelection() {
  const panel = $('selection');
  panel.textContent = '';
  if (app.viewing || isEmpty()) return;
  if (!app.selection) {
    panel.textContent =
      view.zoom > 1
        ? 'Drag to look around. Tap a shape to change just that one. Zoom out to 100% to move the design.'
        : 'Drag the picture or lettering to move it. Tap a shape to change just that one. Scroll or pinch to zoom.';
    return;
  }

  const { pixels, color } = app.selection;
  const { design } = app;
  const setAll = (map, value) => {
    rememberChange();
    for (const i of pixels) map[i] = value;
    build();
  };
  const likeColor = [0, 'Same as color'];
  const first = pixels[0];
  const options = make(
    'div',
    { className: 'options' },
    dropdown('Color', pictureColors().map((id) => [id, colorOf(id).name]), color, (id) => {
      app.selection = null;
      setAll(design.labels, Number(id));
    }),
    dropdown('Stitch', [likeColor, ...STITCHES.slice(1)], design.stitchTypes[first], (value) =>
      setAll(design.stitchTypes, Number(value)),
    ),
    dropdown(
      'Direction',
      [likeColor, ...DIRECTIONS.map(([, text], i) => [i + 1, text])],
      design.angles[first],
      (value) => setAll(design.angles, Number(value)),
    ),
    dropdown('Density', [likeColor, ...DENSITIES], design.densities[first], (value) =>
      setAll(design.densities, Number(value)),
    ),
  );
  const remove = make('button', { textContent: 'Delete shape', title: 'Delete key' });
  remove.onclick = deleteSelection;
  const area = ((pixels.length * 0.04) / 100).toFixed(1); // a pixel is 0.04 mm²
  const title = make('strong', { textContent: `${colorOf(color).name} shape, ${area} cm²` });
  panel.append(title, options, remove);
}
