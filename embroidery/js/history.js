// Undo and redo. Each step is a copy of the design and all settings.

import { $ } from './dom.js';
import { build, cancelScheduledBuild, requestBorderFit } from './build.js';
import { isDragging } from './pointer.js';
import { readSettings, writeSettings } from './settings.js';
import { app, background, border, copyColor, hoopCount, lettering } from './state.js';

let undoSteps = [];
let redoSteps = [];
/** Settings of the last finished build. Sliders may have moved since. */
let settled = null;

export const settleSettings = () => (settled = readSettings());

const snapshot = () => ({
  name: app.name,
  note: $('note').textContent,
  picture: app.picture,
  settings: settled,
  lettering: copyColor(lettering),
  border: copyColor(border),
  background: copyColor(background),
  design: {
    ...app.design,
    labels: app.design.labels.slice(),
    stitchTypes: app.design.stitchTypes.slice(),
    angles: app.design.angles.slice(),
    densities: app.design.densities.slice(),
    colors: app.design.colors.map(copyColor),
    order: [...app.design.order],
  },
});

/** Call this before changing the design. */
export function rememberChange() {
  if (!app.design || app.viewing) return;
  const most = hoopCount() > 1 ? 6 : 15; // big designs take a lot of memory
  undoSteps.push(snapshot());
  if (undoSteps.length > most) undoSteps.shift();
  redoSteps = [];
  updateButtons();
}

export function forgetHistory() {
  undoSteps = [];
  redoSteps = [];
  updateButtons();
}

function updateButtons() {
  $('undo').disabled = !undoSteps.length;
  $('redo').disabled = !redoSteps.length;
}

function step(from, to) {
  if (app.viewing || isDragging() || !app.design || !from.length) return;
  cancelScheduledBuild();
  requestBorderFit(false);
  to.push(snapshot());
  const previous = from.pop();
  app.name = previous.name;
  $('note').textContent = previous.note;
  app.picture = previous.picture;
  app.design = previous.design;
  Object.assign(lettering, previous.lettering);
  Object.assign(border, previous.border);
  Object.assign(background, previous.background);
  if (previous.settings) writeSettings(previous.settings);
  app.selection = null;
  updateButtons();
  build();
}

const undo = () => step(undoSteps, redoSteps);
const redo = () => step(redoSteps, undoSteps);

export function setUpHistory() {
  $('undo').onclick = undo;
  $('redo').onclick = redo;
  addEventListener('keydown', (event) => {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.target.type === 'text') return;
    const key = event.key.toLowerCase();
    if (key !== 'z' && key !== 'y') return;
    event.preventDefault();
    if (key === 'y' || event.shiftKey) redo();
    else undo();
  });
}
