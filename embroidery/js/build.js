// Makes stitches from the current picture and settings, then refreshes the page.

import { $, numberOf, say } from './dom.js';
import { fitCanvas, paint, stopPlaying } from './canvas.js';
import { showChecks } from './checks.js';
import { showColors } from './colors.js';
import { compose, hasLettering, loadFont } from './compose.js';
import { cancelWork, digitize } from './engine.js';
import { rememberChange, settleSettings } from './history.js';
import { borderFits, borderJob, findBorder, fitBorder } from './patch.js';
import { blankDesign, flattenPicture } from './picture.js';
import { autosave } from './project.js';
import { clearDrop } from './pointer.js';
import { showSelection } from './select.js';
import { hasBackground, pictureLimits, updateLabels } from './settings.js';
import { app, BACKGROUND, colorOf, isEmpty, LETTERING } from './state.js';

/** Goes up with every build, so a slow one can tell that it is out of date. */
let latestBuild = 0;
let shrinkToFitBorder = false;

/** On the next build, make room if the patch border doesn't fit. */
export const requestBorderFit = (wanted = true) => (shrinkToFitBorder = wanted);

export const cancelBuild = () => latestBuild++;

/** `repick` also picks the thread colors again, which drops edits to single shapes. */
export async function build(repick = false) {
  const thisBuild = ++latestBuild;
  const isOutdated = () => thisBuild !== latestBuild;
  stopPlaying();
  say('Making stitches…');
  $('save').disabled = true;
  if (app.busy) cancelWork();
  app.busy = true;

  try {
    const isRepick = repick && app.picture; // painting has no picture to start over from
    if (isRepick || !app.design || app.design.hoops.join() !== `${app.hoopsAcross},${app.hoopsDown}`) {
      app.selection = null;
      app.openColor = null;
      const design = app.picture ? await flattenPicture() : blankDesign();
      if (isOutdated()) return;
      app.design = design;
      if (app.picture && $('autoColors').checked) $('colorCount').value = Math.max(2, design.colors.length);
    }
    updateLetteringInOrder();
    if (hasLettering()) {
      await loadFont();
      if (isOutdated()) return;
    }
    const slider = $('pictureWidth');
    slider.max = Math.max(slider.value, pictureLimits().widest);
    updateLabels();

    const colors = app.design.order.filter((id) => colorOf(id).on);
    let composed = compose();
    let borderPath = findBorder(composed, colors);
    if (borderPath && !borderFits(borderPath) && shrinkToFitBorder) {
      await fitBorder(borderPath);
      if (isOutdated()) return;
      composed = compose();
      borderPath = findBorder(composed, colors);
    }
    shrinkToFitBorder = false;

    const { warning, ...maps } = composed;
    const result = await digitize(
      maps,
      app.width,
      app.hoopsAcross,
      app.hoopsDown,
      engineSettings(colors, borderPath),
    );
    if (isOutdated()) return;

    app.busy = false;
    app.composed = composed;
    app.borderTooBig = Boolean(borderPath) && !borderFits(borderPath);
    app.joins = { cuts: result.cuts, coveredCrosses: result.coveredCrosses };
    showStitches(
      result.blocks,
      app.borderTooBig
        ? 'The border runs past the hoop. Use “Shrink and center to fit” under Patch border.'
        : warning,
    );
  } catch (error) {
    if (isOutdated()) return;
    app.busy = false;
    clearDrop();
    paint();
    say('Could not make stitches from this. Try fewer colors or a simpler picture.');
    console.error(error);
  }
}

function updateLetteringInOrder() {
  const others = app.design.order.filter((id) => id !== LETTERING);
  if (!hasLettering()) app.design.order = others;
  else if (!app.design.order.includes(LETTERING)) app.design.order = [...others, LETTERING];
}

function engineSettings(colors, borderPath) {
  const degrees = (value) => (value === '' || value === 'auto' ? undefined : Number(value));
  const settingsOf = (id) => {
    const { stitch, texture, density, angle } = colorOf(id);
    return { id, stitch, texture, density, angle: degrees(angle) };
  };
  return {
    colors: colors.map(settingsOf),
    spacing: numberOf('rowSpacing') / 10,
    pull: numberOf('pull'),
    angle: degrees($('angle').value),
    underlay: $('underlay').checked,
    outline: $('fillEdge').checked,
    lettering: LETTERING,
    border: borderPath ? borderJob(borderPath) : undefined,
    background: borderPath && hasBackground() ? settingsOf(BACKGROUND) : undefined,
  };
}

/** Blocks grouped by hoop. `number` counts only hoops that have stitches. */
export function listHoops() {
  const hoops = [...new Set(app.blocks.map((block) => block.hoop))];
  return hoops.map((hoop, i) => ({
    hoop,
    number: i + 1,
    blocks: app.blocks.filter((block) => block.hoop === hoop),
  }));
}

/** The area some blocks cover, in stitch units. */
export function boundsOf(blocks) {
  const area = { left: Infinity, top: Infinity, right: -Infinity, bottom: -Infinity };
  for (const { stitches } of blocks) {
    for (const { x, y } of stitches) {
      area.left = Math.min(area.left, x);
      area.right = Math.max(area.right, x);
      area.top = Math.min(area.top, y);
      area.bottom = Math.max(area.bottom, y);
    }
  }
  return { ...area, width: area.right - area.left, height: area.bottom - area.top };
}

/** Show a finished set of stitches everywhere on the page. */
export function showStitches(blocks, warning = '') {
  app.blocks = blocks;
  app.lines = linesOf(blocks);
  clearDrop();
  if (!app.viewing) settleSettings();
  $('borderTooBig').hidden = !app.borderTooBig;
  showNumbers();

  const hoops = listHoops();
  const fits = hoops.every(({ blocks }) => {
    const { width, height } = boundsOf(blocks);
    return width <= 1300 && height <= 1800;
  });
  $('save').disabled = !blocks.length || !fits || app.viewing;
  showEmptyHoop();
  $('clear').disabled = $('project').disabled = $('projectAs').disabled = isEmpty();
  if (isEmpty()) say('');
  else if (!blocks.length) say('Nothing to stitch. Tick a color, or turn off Remove background.');
  else if (fits || (app.borderTooBig && !app.viewing)) say(warning);
  else say('Too big for the 5×7 hoop.');

  showColors();
  showChecks();
  showSelection();
  fitCanvas({ showAll: true });
  if (!app.viewing) autosave();
}

/** Invite the user to open something, as long as there is nothing in the hoop. */
export function showEmptyHoop() {
  $('emptyHoop').hidden = !isEmpty() || app.viewing || app.tool !== 'select';
}

function linesOf(blocks) {
  const lines = [];
  for (const { stitches, color } of blocks) {
    for (let i = 1; i < stitches.length; i++) {
      const [from, to] = [stitches[i - 1], stitches[i]];
      lines.push({ x0: from.x, y0: from.y, x1: to.x, y1: to.y, jump: to.jump, color });
    }
  }
  return lines;
}

function showNumbers() {
  const STITCHES_PER_MINUTE = 500;
  const MINUTES_PER_THREAD = 1.5;
  const MINUTES_PER_HOOP = 10;
  const { blocks } = app;
  const hoops = listHoops().length;
  const design = blocks.filter((block) => !block.alignment);
  const count = design.flatMap((block) => block.stitches).filter((s) => !s.jump).length;

  $('stitchCount').textContent = count > 9999 ? `${(count / 1000).toFixed(1)}k` : count;
  $('colorTotal').textContent =
    hoops > 1 ? new Set(design.map((block) => block.color)).size : blocks.length;
  if (count) {
    const { width, height } = boundsOf(design);
    const inches = (units) => (units / 254).toFixed(1);
    $('designSize').textContent = `${inches(width)}×${inches(height)}`;
    const minutes = Math.round(
      count / STITCHES_PER_MINUTE +
        blocks.length * MINUTES_PER_THREAD +
        (hoops - 1) * MINUTES_PER_HOOP,
    );
    $('sewingTime').textContent =
      minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
  } else {
    $('designSize').textContent = $('sewingTime').textContent = '–';
  }

  $('save').textContent = hoops > 1 ? `Save ${hoops} PES files (zip)` : 'Save PES';
  $('template').textContent =
    hoops > 1 ? `Print ${hoops} actual-size templates` : 'Print actual-size template';
  if (!app.viewing) {
    $('saveStatus').textContent =
      hoops > 1
        ? 'Unzip it, then copy the .pes files to a USB stick. Sew them in number order.'
        : 'Copy the .pes file to a USB stick for the machine.';
  }
}

// ---- building after a slider moves ----

let timer;
let isScheduled = false;
let repickScheduled = false;

export const isBuildScheduled = () => isScheduled;

/** Build once the controls have been still for a moment. One undo step covers it all. */
export function buildSoon(repick = false) {
  const DELAY = 350;
  if (!isScheduled) rememberChange();
  isScheduled = true;
  repickScheduled ||= repick;
  updateLabels();
  clearTimeout(timer);
  timer = setTimeout(() => {
    const repick = repickScheduled;
    cancelScheduledBuild();
    build(repick);
  }, DELAY);
}

export function cancelScheduledBuild() {
  clearTimeout(timer);
  isScheduled = repickScheduled = false;
}

