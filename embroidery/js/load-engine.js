import load from '../engine-wasm/stitch_engine.js';

/** Load the Rust engine. Browsers keep files for a while, so ask if there is a newer one. */
export function loadEngine() {
  const url = new URL('../engine-wasm/stitch_engine_bg.wasm', import.meta.url);
  return load({ module_or_path: fetch(url, { cache: 'no-cache' }) });
}
