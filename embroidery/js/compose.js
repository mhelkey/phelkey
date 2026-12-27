// Puts the picture and the lettering in place on the work area.

import { $, makeCanvas, numberOf } from './dom.js';
import { app, BARE, colorOf, LETTERING, PIXELS_PER_MM } from './state.js';

/** Pixels at the edge of the work area that are never sewn. */
const EDGE = 3;

/** How far the picture has been moved, in pixels. */
export const pictureOffset = () => [
  Math.round(numberOf('moveX') * PIXELS_PER_MM),
  Math.round(numberOf('moveY') * PIXELS_PER_MM),
];

export const hasLettering = () => $('text').value.trim() !== '';

const fontParts = () => $('font').value.split('|'); // weight, family

export async function loadFont() {
  const LONGEST_WAIT = 4000;
  const [weight, family] = fontParts();
  const loading = document.fonts.load(`${weight} 40px "${family}"`, $('text').value);
  // carry on with a plain font if this one doesn't arrive
  await Promise.race([loading, new Promise((done) => setTimeout(done, LONGEST_WAIT))]).catch(() => {});
}

/** The design as it will be sewn, plus a warning if part of it doesn't fit. */
export function compose() {
  const { width, height, design } = app;
  const [moveX, moveY] = pictureOffset();
  const textOnly = $('textOnly').checked;

  const move = (map, empty) => {
    const moved = new map.constructor(width * height).fill(empty);
    if (textOnly) return moved;
    const from = Math.max(0, -moveX);
    const to = Math.min(width, width - moveX);
    for (let y = Math.max(0, -moveY); y < Math.min(height, height - moveY); y++) {
      moved.set(map.subarray(y * width + from, y * width + to), (y + moveY) * width + from + moveX);
    }
    return moved;
  };
  const composed = {
    labels: move(design.labels, BARE),
    stitchTypes: move(design.stitchTypes, 0),
    angles: move(design.angles, 0),
    densities: move(design.densities, 0),
    warning: '',
  };
  if (!textOnly && isPictureCutOff(moveX, moveY)) {
    composed.warning = 'Part of the picture is past the hoop edge and won’t be sewn.';
  }

  const isText = hasLettering() && letteringMask();
  if (isText) {
    let isCutOff = false;
    for (let i = 0; i < isText.length; i++) {
      if (!isText[i]) continue;
      composed.labels[i] = LETTERING;
      composed.stitchTypes[i] = composed.angles[i] = composed.densities[i] = 0;
      isCutOff ||= isNearEdge(i % width, Math.floor(i / width), 8);
    }
    if (isCutOff) composed.warning = 'Lettering runs past the hoop. Make it smaller or move it.';
  }

  for (let i = 0; i < composed.labels.length; i++) {
    if (isNearEdge(i % width, Math.floor(i / width), EDGE)) composed.labels[i] = BARE;
  }
  return composed;
}

const isNearEdge = (x, y, margin) =>
  x < margin || y < margin || x >= app.width - margin || y >= app.height - margin;

function isPictureCutOff(moveX, moveY) {
  const { labels } = app.design;
  return labels.some(
    (color, i) =>
      color >= 0 &&
      colorOf(color).on &&
      isNearEdge((i % app.width) + moveX, Math.floor(i / app.width) + moveY, EDGE),
  );
}

/** Draw the text and mark the pixels it covers. */
function letteringMask() {
  const { width, height } = app;
  const [canvas, context] = makeCanvas(width, height);
  const [weight, family] = fontParts();
  const text = $('text').value.trim();
  const setSize = (size) => (context.font = `${weight} ${size}px "${family}", sans-serif`);

  const capitalHeight = numberOf('textHeight') * PIXELS_PER_MM;
  setSize(100);
  setSize((100 * capitalHeight) / (context.measureText('H').actualBoundingBoxAscent || 70));
  context.textAlign = 'center';

  const x = width / 2 + numberOf('textX') * PIXELS_PER_MM;
  const baseline = height / 2 + numberOf('textY') * PIXELS_PER_MM + capitalHeight / 2;
  const curve = (numberOf('textCurve') * Math.PI) / 180;
  if (curve === 0) {
    context.fillText(text, x, baseline);
  } else {
    drawOnArc(context, text, x, baseline, curve);
  }

  const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
  return Uint8Array.from({ length: width * height }, (_, i) => Number(data[i * 4 + 3] > 127));
}

function drawOnArc(context, text, x, baseline, curve) {
  const widthOf = (part) => context.measureText(part).width;
  const fullWidth = widthOf(text);
  const radius = fullWidth / curve;
  let before = '';
  for (const letter of text) {
    const middle = (widthOf(before) + widthOf(before + letter)) / 2;
    const angle = (middle - fullWidth / 2) / radius;
    context.save();
    context.translate(x + Math.sin(angle) * radius, baseline + radius - Math.cos(angle) * radius);
    context.rotate(angle);
    context.fillText(letter, 0, 0);
    context.restore();
    before += letter;
  }
}
