// Errors in the page, noted in the problem log (src-tauri/src/problems.rs). Only where one happened is
// handed over, as a line and a column of Gazou's own code: never the error's text, which can hold a
// file's name.
import { api } from './api';

/** Plenty to see what's wrong; an error on every frame mustn't keep Gazou busy. */
let left = 40;

/** The line and column where an error started, from its stack. The text in front is cut off first, and
 *  only places in Gazou's own files count. */
export function placeOf(error: Error): [number, number] {
  if (typeof error.stack !== 'string' || !error.message) return [0, 0];
  const at = error.stack.indexOf(error.message);
  if (at < 0) return [0, 0]; // can't tell the text from the places
  const n = (x: string) => (Number(x) < 1e9 ? Number(x) : 0);
  for (const call of error.stack.slice(at + error.message.length).split('\n').slice(1)) {
    const m = /^\s+at (?:.* \()?(https?:\/\/[^\s()]+?):(\d+):(\d+)\)?$/.exec(call);
    if (m && m[1].startsWith(location.origin + '/')) return [n(m[2]), n(m[3])];
  }
  return [0, 0];
}

export function watchPage() {
  const note = (error: unknown) => {
    if (!(error instanceof Error) || left-- <= 0) return;
    api.pageProblem(...placeOf(error)).catch(() => {});
  };
  // Files that don't load, and the browser's remarks about measuring late, come without an error.
  window.addEventListener('error', (e) => note(e.error));
  // Anything else thrown is an answer from Gazou's other half, which notes what is worth it.
  window.addEventListener('unhandledrejection', (e) => note(e.reason));
}
