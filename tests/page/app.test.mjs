// Gazou's page without a window: node --test tests/page
import test, { after, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import { at, held, kept, load, start, stop, wait } from './gazou.mjs';

let g;
const open = async (how) => (g = await start(how));
afterEach(() => g?.end());
after(stop);

test('it opens, turns a picture and turns it back', async () => {
  await open();
  assert.equal(g.shown, '1.jpg');
  assert.equal(g.strip, '1.jpg,2.jpg,3.jpg');
  await g.key('r'); await wait(500);
  assert.equal(g.toast, 'Rotated and saved');
  assert.equal(g.files.get(at('1.jpg')).holds, '1.jpg turned1');
  await g.key('z', { ctrl: true });
  assert.equal(g.files.get(at('1.jpg')).holds, '1.jpg turned1 turned3');
});

test('moving the rejects to the bin leaves the edits of another picture alone', async () => {
  await open({ prefs: { culling: true }, on: { ratings: () => ({ marks: { '3.jpg': { flag: 2, stars: 0 } }, damaged: [] }) } });
  await g.slide('Brightness', 20);
  assert.match(g.title, /^1\.jpg •/);
  await g.menu('Sort and filter', 'Move rejects to Recycle Bin');
  await g.click('Move to Recycle Bin'); await wait(20);
  assert.equal(g.strip, '1.jpg,2.jpg');
  assert.match(g.title, /^1\.jpg •/);
  assert.equal(g.edits.adj.b, 20);
});

test('it asks before a reject with unsaved edits goes to the bin', async () => {
  await open({ prefs: { culling: true }, on: { ratings: () => ({ marks: { '1.jpg': { flag: 2, stars: 0 } }, damaged: [] }) } });
  await g.slide('Brightness', 20);
  await g.menu('Sort and filter', 'Move rejects to Recycle Bin');
  assert.match(g.dialog, /^Save changes to 1\.jpg/);
  await g.click('Discard');
  assert.match(g.dialog, /^Move 1 rejected image/);
});
