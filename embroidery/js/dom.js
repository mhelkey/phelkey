// Small helpers for reading and changing the page.

export const $ = (id) => document.getElementById(id);

export const numberOf = (id) => Number($(id).value);

/** Create an element. Unknown properties are set as attributes. */
export function make(tag, properties = {}, ...children) {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(properties)) {
    if (key in element) element[key] = value;
    else element.setAttribute(key, value);
  }
  element.append(...children);
  return element;
}

/** A labelled dropdown. `options` is a list of [value, text]. */
export function dropdown(label, options, value, onPick) {
  const select = make('select');
  for (const [value, text] of options) select.append(make('option', { value, textContent: text }));
  select.value = value;
  select.onchange = () => onPick(select.value);
  return make('label', { textContent: label }, select);
}

export function makeCanvas(width, height) {
  const canvas = make('canvas', {
    width: Math.max(1, Math.round(width)),
    height: Math.max(1, Math.round(height)),
  });
  return [canvas, canvas.getContext('2d', { willReadFrequently: true })];
}

/** Show a message over the hoop. An empty text hides it. */
export function say(text) {
  $('message').textContent = '';
  if (text) $('message').append(make('span', { textContent: text }));
}

export const setPressed = (id, pressed) => $(id).setAttribute('aria-pressed', pressed);
