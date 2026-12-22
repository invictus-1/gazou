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
