import { digitize, quantize } from '../engine-wasm/stitch_engine.js';
import { loadEngine } from './load-engine.js';

const loaded = loadEngine();

const tasks = {
  quantize(image, colorCount, removeBackground) {
    const result = quantize(image.data, image.width, image.height, colorCount, removeBackground);
    return { labels: result.labels, colors: result.colors };
  },
  digitize({ labels, stitchTypes, angles, densities }, width, across, down, settings) {
    return digitize(labels, stitchTypes, angles, densities, width, across, down, settings);
  },
};

onmessage = async ({ data: { id, task, values } }) => {
  try {
    await loaded;
    postMessage({ id, result: tasks[task](...values) });
  } catch (error) {
    postMessage({ id, error: String(error?.stack ?? error) });
  }
};
