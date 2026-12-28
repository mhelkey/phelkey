// What the page is working on, shared by all modules.
//
// Two units are used. A picture pixel is 0.2 mm. A stitch unit, as in PES files, is 0.1 mm.

export const PIXELS_PER_MM = 5;
export const UNITS_PER_PIXEL = 2;
export const HOOP = { width: 650, height: 900, stepX: 550, stepY: 800 }; // pixels, 130 × 180 mm
export const BARE = -1;

// Color numbers for things that aren't in the picture
export const LETTERING = 100;
export const CROSSES = 101;
export const BORDER = 102;
export const BACKGROUND = 103;

export const app = {
  name: 'design',
  picture: null, // the opened image, see picture.js. Lettering and painting work without one
  design: null, // flat colors and shape settings, see build.js
  composed: null, // the design as sewn: moved into place, with lettering
  blocks: [], // stitches, one block per thread change
  lines: [], // the same stitches as separate lines, for drawing
  joins: { cuts: [], coveredCrosses: 0 },
  density: null, // see checks.js
  borderTooBig: false,

  hoopsAcross: 1,
  hoopsDown: 1,
  width: HOOP.width, // of the whole work area, in pixels
  height: HOOP.height,

  busy: false, // stitches are being made
  viewing: false, // looking at someone else's PES file
  openColor: null, // color with its options showing
  selection: null, // { pixels, mask, color }
  tool: 'select', // or 'paint' or 'erase'
  show: { original: false, jumps: false, density: false, hoops: true },
};

const defaultSettings = { on: true, stitch: 0, angle: '', texture: 0, density: 0 };
export const newColor = (rgb, thread) => ({
  ...defaultSettings,
  rgb: [...rgb],
  thread: thread.number,
  name: thread.name,
});

const defaultLettering = {
  ...defaultSettings,
  rgb: [22, 33, 58],
  thread: 21,
  name: 'Ultramarine',
  stitch: 2,
};
const defaultBorder = { ...defaultSettings, rgb: [0, 0, 0], thread: 20, name: 'Black' };
const defaultBackground = { ...defaultSettings, rgb: [240, 240, 240], thread: 29, name: 'White' };
export const lettering = { ...defaultLettering };
export const border = { ...defaultBorder };
export const background = { ...defaultBackground };
const crosses = { ...defaultSettings, rgb: [255, 120, 0], thread: 13, name: 'Alignment crosses' };

export function colorOf(id) {
  if (id === LETTERING) return lettering;
  if (id === BORDER) return border;
  if (id === BACKGROUND) return background;
  if (id === CROSSES) return crosses;
  return app.design.colors[id];
}

export const hexOf = (color) =>
  '#' + color.rgb.map((v) => v.toString(16).padStart(2, '0')).join('');

export function resetSpecialColors() {
  Object.assign(lettering, defaultLettering);
  Object.assign(border, defaultBorder);
  Object.assign(background, defaultBackground);
}

export const copyColor = (color) => ({ ...color, rgb: [...color.rgb] });

/** Nothing opened, typed or painted yet. */
export const isEmpty = () => !app.picture && !app.design?.order.length;

export const hoopCount = () => app.hoopsAcross * app.hoopsDown;
