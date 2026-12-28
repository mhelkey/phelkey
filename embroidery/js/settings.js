// The controls in the settings panel: reading, writing and labelling them.

import { $, numberOf } from './dom.js';
import { app, background, border, HOOP, hoopCount, PIXELS_PER_MM } from './state.js';

/** Every control that is saved with a project and covered by undo. */
const CONTROLS = [
  'hoopsAcross', 'hoopsDown',
  'autoColors', 'colorCount', 'pictureWidth', 'removeBackground', 'rotate', 'moveY', 'moveX',
  'text', 'font', 'textHeight', 'textX', 'textY', 'textCurve', 'textOnly',
  'borderShape', 'borderWidth', 'borderGap', 'borderRadius', 'fabricLines', 'fillPatch',
  'fabric', 'rowSpacing', 'pull', 'angle', 'underlay', 'fillEdge',
];

/** Row spacing (0.01 mm), pull compensation (0.1 mm) and advice for each fabric. */
const FABRICS = {
  cotton: { spacing: 40, pull: 2, advice: 'Medium tear-away stabilizer behind.' },
  denim: { spacing: 40, pull: 2, advice: 'Medium tear-away stabilizer behind.' },
  knit: {
    spacing: 45,
    pull: 4,
    advice: 'Cut-away stabilizer behind. Don’t stretch the shirt in the hoop.',
  },
  towel: {
    spacing: 35,
    pull: 4,
    advice: 'Tear-away behind, water-soluble topper on top so loops don’t poke through.',
  },
  light: { spacing: 50, pull: 2, advice: 'Light stabilizer behind. Avoid big solid areas.' },
};

export function readSettings() {
  const values = {};
  for (const id of CONTROLS) {
    const control = $(id);
    values[id] = control.type === 'checkbox' ? control.checked : control.value;
  }
  return { values, widestPicture: $('pictureWidth').max };
}

export function writeSettings({ values, widestPicture }) {
  const write = (id) => {
    if (!(id in values)) return;
    const control = $(id);
    if (control.type === 'checkbox') control.checked = values[id];
    else control.value = values[id];
  };
  // the size of the work area sets the limits of the other sliders, so it goes first
  write('hoopsAcross');
  write('hoopsDown');
  applyHoopLayout();
  $('pictureWidth').max = widestPicture;
  CONTROLS.forEach(write);
  showFabricAdvice();
  updateLabels();
}

/** Put every control back to how it is in the HTML. */
export function resetSettings() {
  for (const id of CONTROLS) {
    const control = $(id);
    if (control.type === 'checkbox') {
      control.checked = control.defaultChecked;
    } else if (control.type === 'select-one') {
      const options = [...control.options];
      control.value = (options.find((option) => option.defaultSelected) ?? options[0]).value;
    }
  }
  applyHoopLayout(); // sets slider limits, so sliders go last
  for (const id of CONTROLS) {
    if ($(id).type === 'range' || $(id).type === 'text') $(id).value = $(id).defaultValue;
  }
  usePictureWidthLimit();
  showFabricAdvice();
  updateLabels();
}

export function applyHoopLayout(across = numberOf('hoopsAcross'), down = numberOf('hoopsDown')) {
  app.hoopsAcross = across;
  app.hoopsDown = down;
  app.width = HOOP.width + (across - 1) * HOOP.stepX;
  app.height = HOOP.height + (down - 1) * HOOP.stepY;

  const setRange = (id, reach) => {
    $(id).min = -reach;
    $(id).max = reach;
  };
  setRange('moveX', app.width / 10 - 20);
  setRange('moveY', app.height / 10 - 30);
  setRange('textX', app.width / 10 - 5);
  setRange('textY', app.height / 10 - 5);
  $('textHeight').max = 60 * Math.max(across, down);

  const isSingle = hoopCount() === 1;
  const inches = (pixels) => ((pixels / PIXELS_PER_MM - 4) / 25.4).toFixed(1);
  $('hoops').hidden = isSingle;
  $('hoopSummary').textContent = isSingle
    ? 'One hoop, up to 5.0 × 6.9 in.'
    : `${hoopCount()} hoops, up to ${inches(app.width)} × ${inches(app.height)} in. Hoops overlap by 20 mm.`;
}

export const hasBorder = () => $('borderShape').value !== '' && border.on && hoopCount() === 1;

export const hasBackground = () => hasBorder() && $('fillPatch').checked && background.on;

/** Shape of the picture and the largest width that fits the hoop, in mm. */
export function pictureLimits() {
  const square = { width: 1, height: 1 };
  const { crop, full } = app.picture ?? { crop: square, full: square };
  const { width, height } = $('removeBackground').checked ? crop : full;
  const ratio = $('rotate').checked ? width / height : height / width;
  const borderSpace = hasBorder() ? 2 * (numberOf('borderGap') + numberOf('borderWidth')) : 0;
  const space = 4 + borderSpace;
  const widest = Math.min(
    app.width / PIXELS_PER_MM - space,
    (app.height / PIXELS_PER_MM - space) / ratio,
  );
  return { ratio, widest: Math.max(20, Math.floor(widest)) };
}

/** Make the picture as large as it can be. */
export function usePictureWidthLimit() {
  const slider = $('pictureWidth');
  slider.max = pictureLimits().widest; // first, or the old limit would cap the value
  slider.value = slider.max;
}

export function applyFabric() {
  const fabric = FABRICS[$('fabric').value];
  if (fabric) {
    $('rowSpacing').value = fabric.spacing;
    $('pull').value = fabric.pull;
    $('underlay').checked = true;
  }
  showFabricAdvice();
}

export function showFabricAdvice() {
  $('fabricAdvice').textContent = FABRICS[$('fabric').value]?.advice ?? 'Your own settings.';
}

/** Show the current value next to each slider, and only the controls that apply. */
export function updateLabels() {
  const show = (id, text) => ($(`${id}Value`).textContent = text);
  for (const id of ['moveX', 'moveY', 'textHeight', 'textX', 'textY', 'borderWidth', 'borderGap', 'borderRadius']) {
    show(id, `${$(id).value} mm`);
  }
  show('colorCount', $('colorCount').value + ($('autoColors').checked ? ' (auto)' : ''));
  show('brushSize', `${(numberOf('brushSize') / 10).toFixed(1)} mm`);
  show('rowSpacing', `${(numberOf('rowSpacing') / 100).toFixed(2)} mm`);
  show('pull', `${(numberOf('pull') / 10).toFixed(1)} mm`);
  show('textCurve', numberOf('textCurve') === 0 ? 'straight' : `${$('textCurve').value}°`);

  const width = numberOf('pictureWidth');
  const height = width * pictureLimits().ratio;
  const inches = (mm) => (mm / 25.4).toFixed(1);
  show('pictureWidth', `${inches(width)} × ${inches(height)} in (${width} mm)`);

  const shape = $('borderShape').value;
  const isSingle = hoopCount() === 1;
  $('borderShape').disabled = !isSingle;
  $('borderNeedsOneHoop').hidden = isSingle;
  $('borderOptions').hidden = !shape || !isSingle;
  $('borderRadiusRow').hidden = shape !== 'rect';
  $('fillPatchHelp').hidden = !$('fillPatch').checked;
  $('borderStepsWithLines').hidden = !$('fabricLines').checked;
  $('borderStepsPlain').hidden = $('fabricLines').checked;
}
