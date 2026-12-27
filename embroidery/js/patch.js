// Patch borders: where the border goes, and making room for it in the hoop.

import { $, make, makeCanvas, numberOf } from './dom.js';
import { pictureOffset, hasLettering } from './compose.js';
import { planBorder } from './engine.js';
import { hasBorder, updateLabels } from './settings.js';
import { app, BARE, border, PIXELS_PER_MM, UNITS_PER_PIXEL } from './state.js';

/** Keep the border this far from the edge of the hoop, in stitch units. */
const ROOM_WHEN_FITTING = 20;
const LEAST_ROOM = 10;

const hoopCenter = () => ({
  x: (app.width * UNITS_PER_PIXEL) / 2,
  y: (app.height * UNITS_PER_PIXEL) / 2,
});

/** A border around everything that gets sewn, or null. */
export function findBorder(composed, sewnColors) {
  if (!hasBorder()) return null;
  const isSewn = new Set(sewnColors);
  const design = Uint8Array.from(composed.labels, (color) => Number(isSewn.has(color)));
  return planBorder(design, app.width, {
    shape: $('borderShape').value,
    gap: numberOf('borderGap'),
    width: numberOf('borderWidth'),
    cornerRadius: numberOf('borderRadius'),
  });
}

export function borderFits({ center, halfSize, margin }) {
  const hoop = hoopCenter();
  return ['x', 'y'].every(
    (axis) =>
      Math.abs(center[axis] - hoop[axis]) + halfSize[axis] + margin <= hoop[axis] - LEAST_ROOM,
  );
}

/** Settings for the engine. */
export const borderJob = (path) => ({
  path,
  spacing: Math.max(2.5, ((numberOf('rowSpacing') / 10) * 20) / (border.density || 20)),
  fabricLines: $('fabricLines').checked,
});

/**
 * Center everything in the hoop and shrink it until the border fits. This scales the
 * flat shapes rather than starting over from the picture, so edits are kept.
 */
export async function fitBorder({ center, halfSize, margin }) {
  const hoop = hoopCenter();
  const scale = Math.min(
    1,
    (hoop.x - ROOM_WHEN_FITTING - margin) / halfSize.x,
    (hoop.y - ROOM_WHEN_FITTING - margin) / halfSize.y,
  );
  if (scale <= 0) return;

  const { design } = app;
  const preview = scale < 1 && design.preview ? await scaleImage(design.preview, scale) : design.preview;
  if (app.design !== design) return; // something else was opened in the meantime

  const [offsetX, offsetY] = pictureOffset();
  const shift = {
    x: (hoop.x - center.x) / UNITS_PER_PIXEL,
    y: (hoop.y - center.y) / UNITS_PER_PIXEL,
  };
  const setMm = (id, pixels) => {
    $(id).value = Math.round((pixels / PIXELS_PER_MM) * 2) / 2;
  };
  setMm('moveX', (offsetX + shift.x) * scale);
  setMm('moveY', (offsetY + shift.y) * scale);
  setMm('textX', (numberOf('textX') * PIXELS_PER_MM + shift.x) * scale);
  setMm('textY', (numberOf('textY') * PIXELS_PER_MM + shift.y) * scale);

  if (scale < 1) {
    app.design = {
      ...design,
      labels: scaleMap(design.labels, scale, BARE),
      stitchTypes: scaleMap(design.stitchTypes, scale, 0),
      angles: scaleMap(design.angles, scale, 0),
      densities: scaleMap(design.densities, scale, 0),
      preview,
    };
    app.selection = null;
    $('pictureWidth').value = Math.floor(numberOf('pictureWidth') * scale);
    if (hasLettering()) $('textHeight').value = Math.floor(numberOf('textHeight') * scale);
  }
  updateLabels();
}

/** Scale a map around the middle of the work area. */
function scaleMap(map, scale, empty) {
  const { width, height } = app;
  const scaled = new map.constructor(map.length).fill(empty);
  const source = (i, size) => Math.floor((i + 0.5 - size / 2) / scale + size / 2);
  for (let y = 0; y < height; y++) {
    const fromY = source(y, height);
    if (fromY < 0 || fromY >= height) continue;
    for (let x = 0; x < width; x++) {
      const fromX = source(x, width);
      if (fromX >= 0 && fromX < width) scaled[y * width + x] = map[fromY * width + fromX];
    }
  }
  return scaled;
}

async function scaleImage(url, scale) {
  const image = make('img', { src: url });
  await image.decode();
  const [canvas, context] = makeCanvas(image.width * scale, image.height * scale);
  context.imageSmoothingQuality = 'high';
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL();
}
