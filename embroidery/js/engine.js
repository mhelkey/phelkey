// The stitch engine: Rust compiled to WebAssembly. The slow parts run in a worker.

import {
  nearestThread as nearest,
  planBorder,
  readPes,
  threadList,
  writePes,
} from '../engine-wasm/stitch_engine.js';
import { loadEngine } from './load-engine.js';

await loadEngine();

export { planBorder, readPes, writePes };

export const threads = threadList();

/** The thread closest to a color, skipping thread numbers in `used`. */
export const nearestThread = (rgb, used = []) => nearest(...rgb, Uint8Array.from(used));

let worker = startWorker();
let waiting = new Map();
let lastId = 0;

function startWorker() {
  const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
  worker.onmessage = ({ data: { id, result, error } }) => {
    const { resolve, reject } = waiting.get(id);
    waiting.delete(id);
    if (error) reject(new Error(error));
    else resolve(result);
  };
  return worker;
}

function ask(task, ...values) {
  return new Promise((resolve, reject) => {
    waiting.set(++lastId, { resolve, reject });
    worker.postMessage({ id: lastId, task, values });
  });
}

/** Give up on work that is no longer needed. */
export function cancelWork() {
  worker.terminate();
  waiting = new Map();
  worker = startWorker();
}

/** Reduce an ImageData to flat colors. A `colorCount` of 0 picks the number automatically. */
export const quantize = (image, colorCount, removeBackground) =>
  ask('quantize', image, colorCount, removeBackground);

/** Make stitches. `maps` has labels, stitchTypes, angles and densities, one entry per pixel. */
export const digitize = (maps, width, hoopsAcross, hoopsDown, settings) =>
  ask('digitize', maps, width, hoopsAcross, hoopsDown, settings);
