// Connects the controls and opens the first design.
//
// picture.js -> compose.js -> engine (Rust, ../engine) -> canvas.js, checks.js, colors.js
// build.js runs those steps whenever something changes.

import { $ } from './dom.js';
import { build, buildSoon, requestBorderFit } from './build.js';
import { setUpCanvas } from './canvas.js';
import { setUpLegend } from './checks.js';
import { setUpBrushColors, setUpMerging } from './colors.js';
import { setUpExport } from './export.js';
import { emptyHoop, openFile, setUpFiles } from './files.js';
import { rememberChange, setUpHistory } from './history.js';
import { setTool, setUpPointer } from './pointer.js';
import { openProject, savedProject } from './project.js';
import { setUpDeleteKey } from './select.js';
import { applyFabric, applyHoopLayout, showFabricAdvice } from './settings.js';
import { app, background, border } from './state.js';

/** Run `action` whenever one of the controls changes. */
function onChange(ids, action) {
  for (const id of ids) {
    const control = $(id);
    const isTyped = control.type === 'range' || control.type === 'text';
    control[isTyped ? 'oninput' : 'onchange'] = action;
  }
}

function setUpSettings() {
  // these need the colors picked again
  onChange(['pictureWidth', 'removeBackground', 'rotate', 'autoColors'], () => buildSoon(true));
  onChange(['colorCount'], () => {
    $('autoColors').checked = false;
    buildSoon(true);
  });
  onChange(['hoopsAcross', 'hoopsDown'], () => {
    applyHoopLayout();
    setTool('select');
    buildSoon(true);
  });

  onChange(
    [
      'moveX', 'moveY',
      'text', 'font', 'textHeight', 'textX', 'textY', 'textCurve', 'textOnly',
      'borderWidth', 'borderGap', 'borderRadius', 'fabricLines',
      'angle', 'underlay', 'fillEdge',
    ],
    () => buildSoon(),
  );
  onChange(['rowSpacing', 'pull'], () => {
    $('fabric').value = '';
    showFabricAdvice();
    buildSoon();
  });
  onChange(['fabric'], () => {
    applyFabric();
    buildSoon();
  });

  onChange(['borderShape'], () => {
    buildSoon();
    if (!$('borderShape').value) return;
    border.on = true;
    requestBorderFit();
  });
  onChange(['fillPatch'], () => {
    buildSoon();
    if ($('fillPatch').checked) background.on = true;
  });
  $('fitBorder').onclick = () => {
    if (app.busy || !app.design) return;
    rememberChange();
    requestBorderFit();
    build();
  };
}

/** A picture sent over from the photo editor, if there is one. */
function pictureFromEditor() {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open('poppy', 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore('send');
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const database = opening.result;
      const store = database.transaction('send', 'readwrite').objectStore('send');
      const reading = store.get('picture');
      reading.onerror = () => reject(reading.error);
      reading.onsuccess = () => {
        store.delete('picture');
        database.close();
        resolve(reading.result);
      };
    };
  });
}

async function openFirstDesign() {
  if (location.hash === '#from-editor') {
    history.replaceState(null, '', location.pathname);
    const picture = await pictureFromEditor().catch(() => null);
    if (picture) return openFile(new File([picture], 'From photo editor.png', { type: 'image/png' }));
  }
  const saved = savedProject();
  if (saved) {
    try {
      return await openProject(saved);
    } catch (error) {
      console.error(error);
      app.design = null;
    }
  }
  emptyHoop();
}

setUpSettings();
setUpCanvas();
setUpPointer();
setUpHistory();
setUpFiles();
setUpExport();
setUpBrushColors();
setUpMerging();
setUpDeleteKey();
setUpLegend();
applyHoopLayout();
openFirstDesign();
