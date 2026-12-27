// Opening pictures and turning them into flat colors.

import { $, makeCanvas, numberOf } from './dom.js';
import { quantize } from './engine.js';
import { pictureLimits, updateLabels } from './settings.js';
import { app, BARE, newColor, PIXELS_PER_MM } from './state.js';

/** The mushroom shown before a picture is opened. */
export function drawSample() {
  const [canvas, context] = makeCanvas(900, 900);
  const ellipse = (color, x, y, radiusX, radiusY, turn = 0) => {
    context.fillStyle = color;
    context.beginPath();
    context.ellipse(x, y, radiusX, radiusY, turn, 0, 7);
    context.fill();
  };
  const shape = (color, path) => {
    context.fillStyle = color;
    context.fill(new Path2D(path));
  };
  ellipse('#4f9a3a', 450, 800, 330, 60);
  shape('#f6e3c0', 'M370 440C385 620 350 720 330 800Q450 850 570 800C550 720 515 620 530 440');
  shape('#d8232f', 'M90 470C110 40 790 40 810 470Q450 590 90 470');
  ellipse('#fff', 450, 240, 72, 58);
  ellipse('#fff', 255, 350, 58, 50, -0.3);
  ellipse('#fff', 645, 350, 58, 50, 0.3);
  ellipse('#fff', 440, 430, 46, 36);
  for (const [x, lean] of [[190, -30], [240, 10], [660, -10], [715, 30]]) {
    shape(
      '#2f6b2a',
      `M${x - 24} 820Q${x - 10} 740 ${x + lean} 670Q${x + 22} 740 ${x + 26} 820`,
    );
  }
  return canvas;
}

/** Find the artwork inside its plain margins, so the width setting measures the artwork itself. */
export function measurePicture(image) {
  const LARGEST = 1400;
  const SAME_COLOR = 48;
  const [imageWidth, imageHeight] = [image.naturalWidth || image.width, image.naturalHeight || image.height];
  const scale = Math.min(1, LARGEST / Math.max(imageWidth, imageHeight));
  const [canvas, context] = makeCanvas(imageWidth * scale, imageHeight * scale);
  const { width, height } = canvas;
  context.imageSmoothingQuality = 'high';
  context.drawImage(image, 0, 0, width, height);

  const { data } = context.getImageData(0, 0, width, height);
  const corner = data.slice(0, 4);
  const cornerIsSolid = corner[3] > 127;
  const isMargin = (i) => {
    if (data[i + 3] < 128) return true;
    if (!cornerIsSolid) return false;
    const difference = [0, 1, 2].reduce((sum, c) => sum + Math.abs(data[i + c] - corner[c]), 0);
    return difference < SAME_COLOR;
  };
  let [left, top, right, bottom] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (isMargin((y * width + x) * 4)) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
  }
  const full = { x: 0, y: 0, width, height };
  const isBlank = right < 0;
  return {
    canvas,
    backdrop: cornerIsSolid ? `rgb(${corner.slice(0, 3)})` : null,
    full,
    crop: isBlank ? full : { x: left, y: top, width: right - left + 1, height: bottom - top + 1 },
  };
}

/** Pick thread colors and make a new design from the picture. */
export async function flattenPicture() {
  const PADDING = 6;
  const { ratio, widest } = pictureLimits();
  const slider = $('pictureWidth');
  const wasLargest = numberOf('pictureWidth') >= Number(slider.max);
  slider.max = widest;
  if (wasLargest || numberOf('pictureWidth') > widest) slider.value = widest;
  updateLabels();

  const width = Math.round(numberOf('pictureWidth') * PIXELS_PER_MM);
  const height = Math.max(1, Math.round(numberOf('pictureWidth') * ratio * PIXELS_PER_MM));
  const { canvas: source, backdrop, crop, full } = app.picture;
  const removeBackground = $('removeBackground').checked;
  const from = removeBackground ? crop : full;

  const [canvas, context] = makeCanvas(width + 2 * PADDING, height + 2 * PADDING);
  if (removeBackground && backdrop) {
    context.fillStyle = backdrop;
    context.fillRect(0, 0, canvas.width, canvas.height);
  }
  context.imageSmoothingQuality = 'high';
  context.translate(canvas.width / 2, canvas.height / 2);
  const isTurned = $('rotate').checked;
  if (isTurned) context.rotate(Math.PI / 2);
  const [drawWidth, drawHeight] = isTurned ? [height, width] : [width, height];
  context.drawImage(
    source,
    from.x, from.y, from.width, from.height,
    -drawWidth / 2, -drawHeight / 2, drawWidth, drawHeight,
  );

  const image = context.getImageData(0, 0, canvas.width, canvas.height);
  const colorCount = $('autoColors').checked ? 0 : numberOf('colorCount');
  const flat = await quantize(image, colorCount, removeBackground);
  return {
    ...blankMaps(),
    labels: placeInMiddle(flat.labels, canvas.width, canvas.height),
    colors: flat.colors.map(({ rgb, thread }) => newColor(rgb, thread)),
    order: flat.colors.map((_, i) => i),
    preview: canvas.toDataURL(),
    hoops: [app.hoopsAcross, app.hoopsDown],
  };
}

/** A design without a picture, for lettering and painting. */
export const blankDesign = () => ({
  ...blankMaps(),
  colors: [],
  order: [],
  preview: null,
  hoops: [app.hoopsAcross, app.hoopsDown],
});

/** One entry per pixel. Zero means "same as the color". */
export function blankMaps() {
  const size = app.width * app.height;
  return {
    labels: new Int8Array(size).fill(BARE),
    stitchTypes: new Uint8Array(size),
    angles: new Uint8Array(size),
    densities: new Uint8Array(size),
  };
}

function placeInMiddle(labels, width, height) {
  const placed = new Int8Array(app.width * app.height).fill(BARE);
  const left = (app.width - width) >> 1;
  const top = (app.height - height) >> 1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [toX, toY] = [left + x, top + y];
      if (toX < 0 || toY < 0 || toX >= app.width || toY >= app.height) continue;
      placed[toY * app.width + toX] = labels[y * width + x];
    }
  }
  return placed;
}
