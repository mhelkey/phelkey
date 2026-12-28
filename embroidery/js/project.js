// Saving a design to edit later, as a file and in the browser.

import { $, make } from './dom.js';
import { build, requestBorderFit } from './build.js';
import { resetZoom } from './canvas.js';
import { showMode } from './files.js';
import { forgetHistory } from './history.js';
import { blankMaps, measurePicture } from './picture.js';
import { readSettings, writeSettings } from './settings.js';
import { app, background, border, isEmpty, lettering, resetSpecialColors } from './state.js';

const STORAGE_KEY = 'png2pes';
const APP_ID = 'png-to-pes';
const MAPS = ['labels', 'stitchTypes', 'angles', 'densities'];

export function packProject() {
  const design = { ...app.design };
  for (const map of MAPS) design[map] = shorten(design[map]);
  return JSON.stringify({
    app: APP_ID,
    version: 2,
    name: app.name,
    note: $('note').textContent,
    settings: readSettings(),
    lettering,
    border,
    background,
    picture: app.picture?.canvas.toDataURL() ?? null,
    design,
  });
}

export async function openProject(text) {
  let project = JSON.parse(text);
  if (project.app !== APP_ID) throw new Error('not a project');
  if (!project.version) project = updateVersion1(project);

  if (project.picture) {
    const image = make('img', { src: project.picture });
    await image.decode();
    app.picture = measurePicture(image);
  } else {
    app.picture = null;
  }
  app.name = String(project.name);
  $('note').textContent = String(project.note);
  resetZoom();
  // older projects don't mention patches
  $('borderShape').value = '';
  $('fillPatch').checked = false;
  resetSpecialColors();
  writeSettings(project.settings);
  Object.assign(lettering, project.lettering);
  Object.assign(border, project.border);
  Object.assign(background, project.background);

  const maps = blankMaps();
  for (const map of MAPS) restore(project.design[map], maps[map]);
  app.design = { ...project.design, ...maps, hoops: [app.hoopsAcross, app.hoopsDown] };
  app.selection = null;
  app.openColor = null;
  app.viewing = false;
  requestBorderFit(false);
  forgetHistory();
  showMode();
  await build();
}

/** Forget the saved design right away, so a quick reload doesn't bring it back. */
export function forgetSavedProject() {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // storage is turned off, so there is nothing to forget
  }
}

let saveTimer;
/** Keep the current design in the browser, for the next visit. */
export function autosave() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    if (app.viewing || !app.design || app.busy) return;
    try {
      if (isEmpty()) localStorage.removeItem(STORAGE_KEY);
      else localStorage.setItem(STORAGE_KEY, packProject());
    } catch {
      // storage is full or turned off: the design just isn't kept
    }
  }, 1200);
}

export function savedProject() {
  try {
    return localStorage.getItem(STORAGE_KEY);
  } catch {
    return null;
  }
}

/** Store runs of equal values as [value, count, value, count, ...]. */
function shorten(map) {
  const runs = [];
  for (let start = 0; start < map.length; ) {
    let end = start;
    while (end < map.length && map[end] === map[start]) end++;
    runs.push(map[start], end - start);
    start = end;
  }
  return runs;
}

function restore(runs, map) {
  let at = 0;
  for (let i = 0; i + 1 < runs.length; i += 2) {
    map.fill(runs[i], at, at + runs[i + 1]);
    at += runs[i + 1];
  }
}

/** Projects saved before the page was rewritten used short names. */
function updateVersion1(old) {
  const CONTROL_NAMES = {
    gc: 'hoopsAcross', gr: 'hoopsDown',
    auto: 'autoColors', k: 'colorCount', size: 'pictureWidth', bg: 'removeBackground',
    rot: 'rotate', ay: 'moveY', ax: 'moveX',
    txt: 'text', font: 'font', ts: 'textHeight', tx: 'textX', ty: 'textY', ta: 'textCurve',
    solo: 'textOnly',
    fab: 'fabric', den: 'rowSpacing', pull: 'pull', ang: 'angle', und: 'underlay', out: 'fillEdge',
  };
  const values = { hoopsAcross: 1, hoopsDown: 1 };
  for (const [before, now] of Object.entries(CONTROL_NAMES)) {
    if (before in old.set) values[now] = old.set[before];
  }
  const updateColor = ({ rgb, thread, name, on, type, ang, look, dens }) => ({
    rgb, thread, name, on,
    stitch: type ?? 0,
    angle: ang ?? '',
    texture: look ?? 0,
    density: dens ?? 0,
  });
  return {
    name: old.name,
    note: old.note,
    settings: { values, widestPicture: old.max },
    lettering: updateColor(old.txt),
    picture: old.img,
    design: {
      labels: old.Q.labels,
      stitchTypes: old.Q.ov,
      angles: old.Q.an,
      densities: old.Q.dn ?? [],
      colors: old.Q.colors.map(updateColor),
      order: old.Q.order,
      preview: old.Q.pic,
    },
  };
}
