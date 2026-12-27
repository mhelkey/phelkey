// Saving PES files and projects, and printing templates.

import { $, make, makeCanvas } from './dom.js';
import { boundsOf, listHoops } from './build.js';
import { threads, writePes } from './engine.js';
import { packProject } from './project.js';
import { app, colorOf, HOOP, UNITS_PER_PIXEL } from './state.js';
import { zip } from './zip.js';

/** The machine may sew straight on if two stops in a row use the same thread. */
function threadNumbers(blocks) {
  const inDesign = new Set(blocks.map((block) => colorOf(block.color).thread));
  const numbers = [];
  for (const { color, alignment, stage } of blocks) {
    const isGuideLine = alignment || stage === 1 || stage === 2;
    if (isGuideLine) {
      const isFree = ({ number }) => !inDesign.has(number) && !numbers.includes(number);
      numbers.push(threads.find(isFree).number);
    } else {
      numbers.push(colorOf(color).thread);
    }
  }
  return Uint8Array.from(numbers);
}

export const makePes = (blocks, name) => writePes(blocks, threadNumbers(blocks), name);

function savePes() {
  const hoops = listHoops();
  if (hoops.length === 1) {
    const file = { name: `${app.name}.pes`, data: makePes(app.blocks, app.name) };
    if (isInClaude) {
      // Claude can't save .pes files directly
      save(`${app.name}.zip`, zip([file]), 'Saved. Unzip it, then copy the .pes file to a USB stick for the machine.');
    } else {
      save(file.name, new Blob([file.data]), 'Saved. Copy the .pes file to a USB stick for the machine.');
    }
    return;
  }
  const files = hoops.map(({ number, blocks }) => ({
    name: `${number}-${app.name}.pes`,
    data: makePes(blocks, number + app.name),
  }));
  save(`${app.name}-hoops.zip`, zip(files), 'Saved. Unzip it and sew the files in number order.');
}

function saveProject() {
  save(
    `${app.name}-project.json`,
    new Blob([packProject()]),
    'Project saved. Use Open image to load it again.',
  );
}

/** Inside claude.ai, pages can only save files through Claude. */
const isInClaude = Boolean(window.claude?.use);
let claudeDownloads = null;

async function save(name, blob, message) {
  const status = $('saveStatus');
  if (!isInClaude) {
    const url = URL.createObjectURL(blob);
    make('a', { href: url, download: name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    status.textContent = message;
    return;
  }
  if (!claudeDownloads) {
    status.textContent = 'Saving isn’t ready in this view. Try again in a moment, or open the page in claude.ai while signed in.';
    return;
  }
  try {
    await claudeDownloads.save({ filename: name, data: blob });
    status.textContent = message;
  } catch (error) {
    const reasons = {
      declined: 'Not saved.',
      host_unavailable: 'This app can’t save files. Open the page in a browser or on a computer.',
    };
    status.textContent =
      reasons[error.code] ??
      `Saving failed (${error.code || 'unknown'}). Try opening the page in a browser.`;
  }
}

/** One page per hoop. The dashed lines cross where the machine puts the hoop's center. */
async function printTemplates() {
  if (!app.blocks.length || app.busy) return;
  const hoops = listHoops();
  $('print').textContent = '';
  for (const { hoop, number, blocks } of hoops) {
    const file = hoops.length > 1
      ? `Hoop ${number} of ${hoops.length}: ${number}-${app.name}.pes.`
      : `${app.name}.pes.`;
    const drawing = make('img', { src: drawTemplate(hoop, blocks), alt: '' });
    await drawing.decode();
    $('print').append(
      make(
        'div',
        { className: 'page' },
        make('p', { textContent: `${file} Dashed lines cross at the hoop center.` }),
        drawing,
        make('i'),
        make('p', { textContent: 'Print at 100%. This line should measure 50 mm.' }),
      ),
    );
  }
  print();
}

function drawTemplate(hoop, blocks) {
  const SCALE = 0.8; // canvas pixels per stitch unit
  const LIGHTEST = 225; // so white thread shows on paper
  const width = HOOP.width * UNITS_PER_PIXEL * SCALE;
  const height = HOOP.height * UNITS_PER_PIXEL * SCALE;
  const left = (hoop % app.hoopsAcross) * HOOP.stepX * UNITS_PER_PIXEL;
  const top = Math.floor(hoop / app.hoopsAcross) * HOOP.stepY * UNITS_PER_PIXEL;
  const place = (x, y) => [(x - left) * SCALE, (y - top) * SCALE];

  const [canvas, context] = makeCanvas(width, height);
  context.fillStyle = '#fff';
  context.fillRect(0, 0, width, height);
  context.lineCap = 'round';
  for (const { color, alignment, stitches } of blocks) {
    const rgb = colorOf(color).rgb.map((v) => Math.min(LIGHTEST, v));
    context.strokeStyle = alignment ? '#000' : `rgb(${rgb})`;
    context.lineWidth = alignment ? 4 : 2.4;
    context.beginPath();
    for (const { x, y, jump } of stitches) {
      if (jump) context.moveTo(...place(x, y));
      else context.lineTo(...place(x, y));
    }
    context.stroke();
  }

  const area = boundsOf(blocks);
  const [centerX, centerY] = place((area.left + area.right) / 2, (area.top + area.bottom) / 2);
  context.strokeStyle = '#000';
  context.lineWidth = 2;
  context.setLineDash([16, 8]);
  context.beginPath();
  context.moveTo(centerX, 0);
  context.lineTo(centerX, height);
  context.moveTo(0, centerY);
  context.lineTo(width, centerY);
  context.stroke();
  return canvas.toDataURL();
}

export async function setUpExport() {
  $('save').onclick = savePes;
  $('project').onclick = saveProject;
  $('template').onclick = printTemplates;
  if (isInClaude) claudeDownloads = await window.claude.use('downloads');
}
