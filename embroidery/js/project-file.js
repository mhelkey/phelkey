// The project's file on the user's computer: Save writes to it, Save as picks a new one.
//
// Only Chrome, Edge and Opera let pages write to files. Elsewhere, saving downloads a copy.

import { $, say } from './dom.js';
import { download, isInClaude } from './export.js';
import { packProject } from './project.js';
import { app, isEmpty } from './state.js';

const PROJECT_TYPE = { description: 'Embroidery project', accept: { 'application/json': ['.json'] } };
const OPEN_TYPE = {
  description: 'Pictures and projects',
  accept: {
    'image/*': ['.png', '.jpg', '.jpeg', '.webp', '.avif', '.gif', '.svg', '.bmp'],
    'application/json': ['.json'],
  },
};

/** The open project's file, or null if it hasn't been saved to one. */
let file = null; // { handle, lastModified }
let isSaving = false;

const canUseFiles = () => typeof window.showSaveFilePicker === 'function' && !isInClaude;

/** A file name without its ending and without characters that the machine can't show. */
export const plainName = (name) =>
  name.replace(/\.[^.]*$/, '').replace(/[^\w -]/g, '').trim() || 'design';

export async function useProjectFile(handle) {
  file = handle ? { handle, lastModified: (await handle.getFile()).lastModified } : null;
  // without a file yet, saving asks for a name anyway, so one button is enough
  $('project').textContent = file ? `Save to ${handle.name}` : 'Save project as…';
  $('projectAs').hidden = !file;
}

const nameProject = (fileName) => (app.name = plainName(fileName).replace(/-project$/, '') || 'design');

const report = (text) => ($('saveStatus').textContent = text);

/** Run one save at a time, and explain what went wrong. */
async function trySaving(save) {
  if (isSaving || isEmpty() || app.viewing) return;
  isSaving = true;
  try {
    await save();
  } catch (error) {
    if (error.name === 'AbortError') return; // closed the save window
    console.error(error);
    report('The project could not be saved. Try saving it as a new file.');
  } finally {
    isSaving = false;
  }
}

async function writeTo(handle) {
  const writable = await handle.createWritable(); // the old content stays until close()
  try {
    await writable.write(packProject());
    await writable.close();
  } catch (error) {
    await writable.abort().catch(() => {});
    throw error;
  }
  await useProjectFile(handle);
  report(`Saved to ${handle.name}.`);
}

async function overwrite({ handle, lastModified }) {
  const access = { mode: 'readwrite' };
  if ((await handle.requestPermission?.(access) ?? 'granted') !== 'granted') {
    return report('Not saved: the browser wasn’t allowed to change the file.');
  }
  let current;
  try {
    current = await handle.getFile();
  } catch (error) {
    if (error.name !== 'NotFoundError') throw error;
    await useProjectFile(null);
    return report(`${handle.name} was moved or deleted. Save again to pick a new file.`);
  }
  const question = `${handle.name} was changed somewhere else since you opened it. Replace it?`;
  if (current.lastModified !== lastModified && !confirm(question)) return report('Not saved.');
  await writeTo(handle);
}

async function saveAs() {
  const suggestedName = `${app.name}-project.json`;
  if (canUseFiles()) {
    const handle = await window.showSaveFilePicker({ suggestedName, types: [PROJECT_TYPE] });
    nameProject(handle.name);
    return writeTo(handle);
  }
  const name = isInClaude ? suggestedName : prompt('Name this project:', app.name);
  if (name === null) return;
  // a typed name may have dots in it, so only drop the ending that this page adds
  nameProject(`${name.replace(/\.json$/i, '')}.json`);
  await download(
    `${app.name}-project.json`,
    new Blob([packProject()]),
    'Project saved. Use Open image to load it again.',
  );
}

const save = () => (file ? overwrite(file) : saveAs());

/** Pick a file in a way that lets Save write to it later. */
async function pickFile(open) {
  try {
    const [handle] = await window.showOpenFilePicker({ types: [OPEN_TYPE] });
    await open(await handle.getFile(), handle);
  } catch (error) {
    if (error.name === 'AbortError') return;
    console.error(error);
    say('That file could not be opened.');
  }
}

export function setUpProjectFile(open) {
  $('project').onclick = () => trySaving(save);
  $('projectAs').onclick = () => trySaving(saveAs);
  $('openFile').onclick = (event) => {
    if (!canUseFiles()) return; // the ordinary file input opens instead
    event.preventDefault();
    pickFile(open);
  };
  addEventListener('keydown', (event) => {
    const isSave = (event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 's';
    if (!isSave) return;
    event.preventDefault();
    trySaving(event.shiftKey ? saveAs : save);
  });
}
