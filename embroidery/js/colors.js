// The sew order list: thread colors and the options for each one.

import { $, dropdown, make } from './dom.js';
import { build } from './build.js';
import { redraw } from './canvas.js';
import { nearestThread, threads } from './engine.js';
import { rememberChange } from './history.js';
import { showSelection } from './select.js';
import {
  app, BACKGROUND, BORDER, colorOf, hexOf, hoopCount, LETTERING, newColor,
} from './state.js';

// [value, text]. The numbers are what the engine expects.
export const STITCHES = [
  [0, 'Auto'], [1, 'Fill'], [2, 'Satin'], [3, 'Outline only'], [4, 'Appliqué'],
];
export const DIRECTIONS = [['0', 'Horizontal'], ['45', '45°'], ['90', 'Vertical'], ['135', '135°']];
/** In steps of 5%, so 20 is normal. */
export const DENSITIES = [
  [15, '25% lighter'], [20, 'Normal'], [23, '15% denser'], [26, '30% denser'], [30, '50% denser'],
];
const TEXTURES = [[0, 'Brick'], [1, 'Ridges'], [2, 'Twill'], [3, 'Scattered']];

const usedThreads = (except) =>
  app.design.order.filter((id) => id !== except).map((id) => colorOf(id).thread);

/** The background always sews first and the border last. */
const isPatchPart = (id) => id === BORDER || id === BACKGROUND;

/** Colors that come from the picture, in sewing order. */
export const pictureColors = () => app.design.order.filter((id) => id !== LETTERING);

/** Change a color's settings and sew it again. */
function change(id, changes) {
  rememberChange();
  Object.assign(colorOf(id), changes);
  build();
}

export function showColors() {
  const showsBorder = !app.viewing && $('borderShape').value && hoopCount() === 1;
  const showsBackground = showsBorder && $('fillPatch').checked;
  const ids = [
    ...(showsBackground ? [BACKGROUND] : []),
    ...app.design.order,
    ...(showsBorder ? [BORDER] : []),
  ];
  $('colors').replaceChildren(...ids.map(colorRow));
  showMergeChoices();
  showBrushColors();
}

function colorRow(id) {
  const color = colorOf(id);
  const blocks = app.blocks.filter((block) => block.color === id);
  const row = make('li', { className: color.on ? '' : 'off' });
  row.append(
    swatch(id),
    nameButton(id, blocks),
    moveButton(id, -1),
    moveButton(id, 1),
    onOffBox(id),
  );
  if (app.openColor === id && !app.viewing) row.append(colorOptions(id));
  if (blocks.some((block) => block.stage)) {
    row.append(make('p', { className: 'soft wide', textContent: stagesText(id, blocks) }));
  }
  return row;
}

function stagesText(id, blocks) {
  if (id !== BORDER) {
    return 'Appliqué: the machine stops twice. After the first line, lay your fabric over it. After the second, trim close to the stitching. Then it sews the satin border.';
  }
  return blocks.length > 1
    ? 'Sews two outline stops first, for placing and trimming the patch fabric. The border sews last.'
    : 'Sews last.';
}

function swatch(id) {
  const color = colorOf(id);
  const input = make('input', {
    type: 'color',
    value: hexOf(color),
    'aria-label': `Thread color for ${color.name}`,
  });
  input.onchange = () => {
    rememberChange();
    const rgb = [1, 3, 5].map((i) => parseInt(input.value.slice(i, i + 2), 16));
    // the patch may share a thread with the design
    const thread = nearestThread(rgb, isPatchPart(id) ? [] : usedThreads(id));
    Object.assign(colorOf(id), { rgb, thread: thread.number, name: thread.name });
    showColors();
    showSelection();
    redraw();
  };
  return input;
}

function nameButton(id, blocks) {
  const isOpen = app.openColor === id;
  const prefixes = {
    [LETTERING]: 'Lettering: ',
    [BORDER]: 'Patch border: ',
    [BACKGROUND]: 'Patch background: ',
  };
  const prefix = prefixes[id] ?? '';
  const count = blocks.reduce((sum, block) => sum + block.stitches.length, 0);
  let details = count ? `${count.toLocaleString()} stitches` : 'not stitched';
  if (!app.viewing) details += isOpen ? ' · close' : ' · options';
  const button = make(
    'button',
    { className: 'name', 'aria-expanded': isOpen },
    prefix + colorOf(id).name,
    make('small', { textContent: details }),
  );
  button.onclick = () => {
    if (app.viewing) return;
    app.openColor = isOpen ? null : id;
    showColors();
  };
  return button;
}

function moveButton(id, step) {
  const { order } = app.design;
  const position = order.indexOf(id);
  const target = position + step;
  const button = make('button', {
    textContent: step < 0 ? '↑' : '↓',
    'aria-label': `${step < 0 ? 'Sew earlier' : 'Sew later'}: ${colorOf(id).name}`,
    disabled: app.viewing || isPatchPart(id) || target < 0 || target >= order.length,
  });
  button.onclick = () => {
    rememberChange();
    [order[position], order[target]] = [order[target], order[position]];
    build();
  };
  return button;
}

function onOffBox(id) {
  const box = make('input', {
    type: 'checkbox',
    checked: colorOf(id).on,
    disabled: app.viewing,
    'aria-label': `Stitch ${colorOf(id).name}`,
  });
  box.onchange = () => change(id, { on: box.checked });
  return make('label', { className: 'check' }, box);
}

function colorOptions(id) {
  const color = colorOf(id);
  const options = make('div', { className: 'options' });
  const density = dropdown('Density', DENSITIES, color.density || 20, (value) =>
    change(id, { density: Number(value) }),
  );
  if (id === BORDER) {
    options.append(density);
    return options;
  }
  if (id !== BACKGROUND) {
    options.append(
      dropdown('Stitch', STITCHES, color.stitch, (value) => change(id, { stitch: Number(value) })),
    );
  }
  options.append(
    dropdown('Direction', [['', 'Default'], ...DIRECTIONS], color.angle, (angle) =>
      change(id, { angle }),
    ),
    density,
    dropdown('Fill texture', TEXTURES, color.texture, (value) =>
      change(id, { texture: Number(value) }),
    ),
  );
  return options;
}

// ---- merging two colors ----

const colorChoices = (ids) =>
  ids.map((id) => make('option', { value: id, textContent: colorOf(id).name }));

function showMergeChoices() {
  const ids = pictureColors();
  $('mergeColors').hidden = app.viewing || ids.length < 2;
  if ($('mergeColors').hidden) return;
  const before = Number($('mergeFrom').value);
  $('mergeFrom').replaceChildren(...colorChoices(ids));
  if (ids.includes(before)) $('mergeFrom').value = before;
  showMergeTargets();
}

/** Every color except the one that goes away. */
function showMergeTargets() {
  const before = Number($('mergeInto').value);
  const ids = pictureColors().filter((id) => id !== Number($('mergeFrom').value));
  $('mergeInto').replaceChildren(...colorChoices(ids));
  if (ids.includes(before)) $('mergeInto').value = before;
}

export function setUpMerging() {
  $('mergeFrom').onchange = showMergeTargets;
  $('merge').onclick = () => {
    if (!app.busy) merge(Number($('mergeFrom').value), Number($('mergeInto').value));
  };
}

function merge(from, into) {
  rememberChange();
  const { design } = app;
  design.labels.forEach((color, i) => {
    if (color === from) design.labels[i] = into;
  });
  design.order = design.order.filter((id) => id !== from);
  app.openColor = null;
  app.selection = null;
  build();
}

// ---- colors for the paint tool ----

const NEW_COLOR = 'new';

function showBrushColors() {
  const list = $('brushColor');
  const before = list.value;
  list.replaceChildren();
  if (app.viewing) return;
  for (const id of pictureColors()) {
    list.append(make('option', { value: id, textContent: colorOf(id).name }));
  }
  list.append(make('option', { value: NEW_COLOR, textContent: 'New color' }));
  const isStillThere = [...list.options].some((option) => option.value === before);
  if (isStillThere && before !== NEW_COLOR) list.value = before;
}

/** The chosen paint color, or null while "New color" is selected. */
export const brushColor = () =>
  $('brushColor').value === NEW_COLOR ? null : Number($('brushColor').value);

/** Add a color that isn't in the design yet, and pick it for painting. */
export function addBrushColor() {
  const RED = 5;
  rememberChange();
  const { colors, order } = app.design;
  const used = usedThreads();
  const unused = threads.filter((thread) => !used.includes(thread.number));
  const thread = unused.find((thread) => thread.number === RED) ?? unused[0];
  const id = colors.length;
  colors.push(newColor(thread.rgb, thread));
  order.push(id);
  showColors();
  $('brushColor').value = id;
  $('selection').textContent = `New color added: ${thread.name}. Change it in the sew order list.`;
}

export function setUpBrushColors() {
  $('brushColor').onchange = () => {
    if (brushColor() === null) addBrushColor();
  };
}
