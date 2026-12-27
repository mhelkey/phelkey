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

export const app = {
  name: 'sample',
  picture: null, // the opened image, see picture.js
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

export const lettering = {
  ...defaultSettings,
  rgb: [22, 33, 58],
  thread: 21,
  name: 'Ultramarine',
  stitch: 2,
};
export const border = { ...defaultSettings, rgb: [0, 0, 0], thread: 20, name: 'Black' };
const crosses = { ...defaultSettings, rgb: [255, 120, 0], thread: 13, name: 'Alignment crosses' };

export function colorOf(id) {
  if (id === LETTERING) return lettering;
  if (id === BORDER) return border;
  if (id === CROSSES) return crosses;
  return app.design.colors[id];
}

export const hexOf = (color) =>
  '#' + color.rgb.map((v) => v.toString(16).padStart(2, '0')).join('');

export const copyColor = (color) => ({ ...color, rgb: [...color.rgb] });

export const hoopCount = () => app.hoopsAcross * app.hoopsDown;
