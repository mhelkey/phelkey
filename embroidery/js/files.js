// Opening pictures, projects and PES files.

import { $, make, say } from './dom.js';
import { build, cancelBuild, requestBorderFit, showStitches, boundsOf } from './build.js';
import { resetZoom, stopPlaying, toggleLayer } from './canvas.js';
import { readPes } from './engine.js';
import { forgetHistory } from './history.js';
import { measurePicture } from './picture.js';
import { setTool } from './pointer.js';
import { openProject } from './project.js';
import { applyHoopLayout, pictureLimits } from './settings.js';
import { app, HOOP, newColor, UNITS_PER_PIXEL } from './state.js';

export async function openFile(file) {
  if (!file) return;
  if (/\.(pes|pec)$/i.test(file.name)) return openPes(file);
  if (/\.json$/i.test(file.name)) {
    try {
      await openProject(await file.text());
    } catch (error) {
      console.error(error);
      say('That isn’t a project saved from this page.');
    }
    return;
  }
  try {
    const url = URL.createObjectURL(file);
    const image = make('img', { src: url });
    await image.decode();
    app.picture = measurePicture(image);
    URL.revokeObjectURL(url);
  } catch {
    say('That file did not open as an image. Try a PNG or JPG.');
    return;
  }
  const plainName = file.name.replace(/\.[^.]*$/, '').replace(/[^\w -]/g, '').trim();
  app.name = plainName || 'design';
  $('note').textContent = file.name;
  app.design = null;
  app.viewing = false;
  forgetHistory();
  resetZoom();
  applyHoopLayout();
  showMode();

  $('autoColors').checked = true;
  $('moveX').value = $('moveY').value = 0;
  $('pictureWidth').max = $('pictureWidth').value = pictureLimits().widest;
  setTool('select');
  requestBorderFit();
  build(true);
}

/** The user's own design, kept while they look at a PES file. */
let setAside = null;

async function openPes(file) {
  if (!file) return;
  let pes;
  try {
    pes = readPes(new Uint8Array(await file.arrayBuffer()));
    if (!pes.blocks.some((block) => block.stitches.length)) throw new Error('empty');
  } catch {
    say('That isn’t a PES file this page can read.');
    return;
  }
  stopPlaying();
  cancelBuild();
  if (!app.viewing) setAside = { design: app.design, note: $('note').textContent };
  app.viewing = true;
  app.selection = null;
  app.joins = { cuts: [], coveredCrosses: 0 };
  app.borderTooBig = false;
  app.design = {
    colors: pes.threads.map((thread) => newColor(thread.rgb, thread)),
    order: pes.threads.map((_, i) => i),
  };
  resetZoom();
  applyHoopLayout(1, 1);
  toggleLayer('original', false);
  $('note').textContent = `Checking ${file.name}`;
  showMode();
  showStitches(centered(pes.blocks.filter((block) => block.stitches.length)));
}

function centered(blocks) {
  const { left, right, top, bottom } = boundsOf(blocks);
  const dx = Math.round((HOOP.width * UNITS_PER_PIXEL - left - right) / 2);
  const dy = Math.round((HOOP.height * UNITS_PER_PIXEL - top - bottom) / 2);
  return blocks.map((block) => ({
    ...block,
    stitches: block.stitches.map((s) => ({ ...s, x: s.x + dx, y: s.y + dy })),
  }));
}

function closePes() {
  app.viewing = false;
  app.design = setAside.design;
  $('note').textContent = setAside.note;
  applyHoopLayout();
  showMode();
  build();
}

/** Hide the editing controls while looking at a PES file. */
export function showMode() {
  const { viewing } = app;
  if (viewing) setTool('select');
  for (const id of ['tools', 'settings', 'export', 'selection', 'original', 'undo', 'redo']) {
    $(id).hidden = viewing;
  }
  $('back').hidden = !viewing;
}

/** Open a copied picture or file. Pasting text into the lettering box works as usual. */
function onPaste(event) {
  const file = event.clipboardData?.files[0];
  if (!file) return;
  event.preventDefault();
  // browsers call every copied picture image.png
  const isUnnamed = file.name === 'image.png';
  openFile(isUnnamed ? new File([file], 'Pasted image.png', { type: file.type }) : file);
}

export function setUpFiles() {
  addEventListener('paste', onPaste);
  $('back').onclick = closePes;
  for (const [id, open] of [['openFile', openFile], ['openPes', openPes]]) {
    $(id).onchange = ({ target }) => {
      open(target.files[0]);
      target.value = ''; // so the same file can be opened again
    };
  }
  addEventListener('dragover', (event) => event.preventDefault());
  addEventListener('drop', (event) => {
    event.preventDefault();
    openFile(event.dataTransfer.files[0]);
  });
}
