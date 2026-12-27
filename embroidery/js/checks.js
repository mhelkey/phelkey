// Looks for problems before sewing: thread density, long and tiny stitches, jumps, joins.

import { $, make } from './dom.js';
import { app, colorOf, CROSSES, hoopCount } from './state.js';

/** Density is measured in squares of 2 mm. In stitch units: */
export const DENSITY_CELL = 20;
const PIXELS_PER_CELL = 10;
const THREAD_WIDTH = 4;
const TOO_DENSE = 4;
const TOO_THIN = 0.6;

/** [more layers than this, color] */
const DENSITY_COLORS = [
  [0, '#c3dcf3'],
  [1, '#7fb2e5'],
  [2, '#f5cf3a'],
  [3, '#f08a00'],
  [4, '#e0262b'],
  [6, '#a30028'],
  [10, '#5e0a2e'],
  [20, '#2b0a1c'],
  [50, '#000000'],
];

export const densityColor = (layers) =>
  (DENSITY_COLORS.findLast(([above]) => layers > above) ?? DENSITY_COLORS[0])[1];

export function setUpLegend() {
  for (const [above, color] of DENSITY_COLORS) {
    const swatch = make('i');
    swatch.style.background = color;
    $('legendScale').append(make('span', {}, swatch, above === 50 ? '50+' : String(above)));
  }
}

/** How many layers of thread lie on each square, and which squares are nearly bare. */
function measureDensity() {
  const width = app.width / PIXELS_PER_CELL;
  const height = app.height / PIXELS_PER_CELL;
  const layers = new Float32Array(width * height);
  for (const { x0, y0, x1, y1, jump, color } of app.lines) {
    if (jump || color === CROSSES) continue;
    const length = Math.hypot(x1 - x0, y1 - y0);
    const parts = Math.max(1, Math.ceil(length / 8));
    const share = ((length / parts) * THREAD_WIDTH) / DENSITY_CELL ** 2;
    for (let i = 0; i < parts; i++) {
      const t = (i + 0.5) / parts;
      const x = Math.floor((x0 + (x1 - x0) * t) / DENSITY_CELL);
      const y = Math.floor((y0 + (y1 - y0) * t) / DENSITY_CELL);
      if (x >= 0 && y >= 0 && x < width && y < height) layers[y * width + x] += share;
    }
  }
  return { layers, thin: findThinSquares(layers, width), width, height };
}

/** Squares that lie completely inside a filled shape but got little thread. */
function findThinSquares(layers, width) {
  const thin = new Uint8Array(layers.length);
  if (app.viewing || app.composed?.labels.length !== app.width * app.height) return thin;
  const OUTLINE = 3; // this and appliqué leave the middle bare on purpose
  const { labels, stitchTypes } = app.composed;
  const isFilled = (i) => {
    const color = labels[i] >= 0 && colorOf(labels[i]);
    return color && color.on && (stitchTypes[i] || color.stitch) < OUTLINE;
  };
  const isFullSquare = (square) => {
    const left = (square % width) * PIXELS_PER_CELL;
    const top = Math.floor(square / width) * PIXELS_PER_CELL;
    for (let y = top; y < top + PIXELS_PER_CELL; y++) {
      for (let x = left; x < left + PIXELS_PER_CELL; x++) {
        if (!isFilled(y * app.width + x)) return false;
      }
    }
    return true;
  };
  layers.forEach((value, i) => {
    if (value < TOO_THIN && isFullSquare(i)) thin[i] = 1;
  });
  return thin;
}

/** Tell how dense the spot under the pointer is. `x` and `y` are picture pixels. */
export function readDensity([x, y]) {
  if (!app.show.density || !app.density) return;
  const { layers, thin, width, height } = app.density;
  const [column, row] = [Math.floor(x / PIXELS_PER_CELL), Math.floor(y / PIXELS_PER_CELL)];
  const isInside = column >= 0 && row >= 0 && column < width && row < height;
  const square = row * width + column;
  const value = isInside ? layers[square] : 0;
  let text = 'No thread at this spot.';
  if (value > 0.05) {
    text = `This spot: ${value.toFixed(1)} layers`;
    if (value > TOO_DENSE) text += ', too dense';
    else if (thin[square]) text += ', thin';
  }
  $('legendReading').textContent = text;
}

const plural = (count, one, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

export function showChecks() {
  const LONG_STITCH = 80;
  const TINY_STITCH = 3;
  const MANY_TINY = 20;
  const MANY_JUMPS = 60;
  const results = [];
  const good = (text) => results.push([false, text]);
  const bad = (text) => results.push([true, text]);

  app.density = measureDensity();
  const { layers, thin } = app.density;
  const densest = layers.reduce((a, b) => Math.max(a, b), 0).toFixed(1);
  $('legendDensest').textContent = `Densest spot: ${densest}. Over ${TOO_DENSE} is too dense.`;
  $('legendThin').hidden = app.viewing;

  if (!app.lines.length) {
    $('checks').replaceChildren(make('li', { textContent: 'Nothing to check yet.' }));
    return;
  }

  const dense = layers.filter((value) => value > TOO_DENSE).length;
  if (dense) {
    bad(`${plural(dense, 'spot')} with more than ${TOO_DENSE} layers of thread, up to ${densest}. Risk of stiff fabric or broken needles. Turn on Density to find them.`);
  } else {
    good('Thread density looks safe everywhere.');
  }
  const bare = thin.reduce((a, b) => a + b, 0);
  if (bare) {
    bad(`${plural(bare, 'thin spot')} where fabric may show. Turn on Density to find them, then tap the shape and raise its density or set Stitch to Fill.`);
  }

  const lines = app.lines.filter((line) => line.color !== CROSSES);
  const lengths = lines
    .filter((line) => !line.jump)
    .map(({ x0, y0, x1, y1 }) => Math.hypot(x1 - x0, y1 - y0));
  const long = lengths.filter((length) => length > LONG_STITCH).length;
  if (long) bad(`${plural(long, 'stitch', 'stitches')} longer than 8 mm. They can snag.`);
  else good('No overlong stitches.');
  const tiny = lengths.filter((length) => length > 0 && length < TINY_STITCH).length;
  if (tiny > MANY_TINY) bad(`${tiny} stitches under 0.3 mm. They can cause thread nests.`);

  const jumps = lines.filter((line) => line.jump).length;
  if (jumps > MANY_JUMPS) {
    bad(`${jumps} jumps between shapes. Fewer colors or removing specks will cut this down.`);
  } else {
    good(`${plural(jumps, 'jump')} between shapes.`);
  }

  if (hoopCount() > 1) checkJoins(good, bad);

  $('checks').replaceChildren(
    ...results.map(([isBad, text]) =>
      make('li', {
        className: isBad ? 'bad' : '',
        textContent: (isBad ? 'Check: ' : 'OK: ') + text,
      }),
    ),
  );
}

function checkJoins(good, bad) {
  const { cuts, coveredCrosses } = app.joins;
  if (cuts.length) {
    const names = [...new Set(cuts.map((cut) => colorOf(cut.color).name))].join(', ');
    bad(`${plural(cuts.length, 'shape is', 'shapes are')} too big for one hoop and cut at a join (${names}). Line these up carefully.`);
  } else {
    good('Every shape fits inside one hoop. The joins run through gaps or color edges.');
  }
  if (cuts.some((cut) => cut.sewsAlongJoin)) {
    bad('A cut shape uses Outline only or Appliqué, which will sew a line along the join. Pick Fill or Satin for it.');
  }
  if (coveredCrosses) {
    bad(`${plural(coveredCrosses, 'alignment cross lands', 'alignment crosses land')} on stitching because there is no bare fabric there. Use the second set only to check the needle, then skip it.`);
  }
}
