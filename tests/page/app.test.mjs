// Gazou's page without a window: node --test tests/page
import test, { after, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { at, held, kept, load, start, stop, wait } from './gazou.mjs';
import './words.mjs';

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

test('without a Recycle Bin, "Delete permanently" is never where "Move to Recycle Bin" was', async () => {
  await open({ prefs: { confirmDelete: true }, on: { delete_to_trash: () => { throw 'no-bin'; } } });
  const buttons = () => g.find('Dialog').props.actions.props.children.map((b) => b.props.children ?? '');
  await g.key('Delete');
  assert.equal(buttons().at(-1), 'Move to Recycle Bin');
  await g.click('Move to Recycle Bin'); await wait(20);
  assert.match(g.dialog, /^Delete 1\.jpg permanently\?/);
  assert.deepEqual(buttons(), ['Delete permanently', '', 'Cancel']);
  assert.equal(g.find('Dialog').props.actions.props.children.at(-1).props.autoFocus, true);
  assert.equal(g.calls.filter(([c]) => c === 'delete_permanently').length, 0);
});

test('a double click or a held Enter that began before a question answers nothing in it', async () => {
  const { Dialog } = await load('/src/ui/index.tsx');
  const { mount } = await load(fileURLToPath(new URL('./react.mjs', import.meta.url)).replaceAll('\\', '/'));
  const fresh = () => {
    const { props } = mount(() => Dialog({ title: 'Sure?', actions: null, onCancel() {} })).tree;
    const goes = (on, e) => { let stopped = false; props[on]({ preventDefault() { stopped = true; }, stopPropagation() { stopped = true; }, ...e }); return !stopped; };
    return { click: (detail) => { goes('onMouseDownCapture', { detail }); return goes('onClickCapture', { detail }); }, enter: (repeat) => goes('onKeyDownCapture', { key: 'Enter', repeat }) };
  };
  let d = fresh();
  assert.equal(d.click(2), false);
  assert.equal(d.click(3), false);
  assert.equal(d.click(1), true);
  assert.equal(d.click(2), true);
  d = fresh();
  assert.equal(d.enter(true), false);
  assert.equal(d.click(2), false);
  assert.equal(d.enter(false), true);
  assert.equal(d.enter(true), true);
});

test('a mark drawn while a save runs stays, and the next save has both', async () => {
  const on = {};
  await open({ on });
  const save = held(g.plain.save_image);
  on.save_image = save.answer;
  await g.mark(); await g.key('s', { ctrl: true }); await wait(20);
  assert.equal(save.asked, 1);
  await g.mark();
  await save.go();
  assert.equal(g.toast, 'Saved 1.jpg');
  assert.equal(g.edits.marks.length, 2);
  assert.match(g.title, /^1\.jpg •/);
  // Still drawn on the picture as it was before the first save, so nothing is in the file twice.
  const stamp = g.stamp(at('1.jpg'));
  await g.key('s', { ctrl: true }); await wait(30);
  assert.equal(save.asked, 2);
  assert.equal(g.calls.filter(([c]) => c === 'save_image').at(-1)[2].headers.stamp, `${stamp} id ${at('1.jpg')}`);
  assert.equal(g.files.get(at('1.jpg')).holds.match(/image\/jpeg/g).length, 1);
  assert.equal(g.edits.marks.length, 0);
  assert.match(g.title, /^1\.jpg — /);
});

test('after such a save, taking the rest back shows what is in the file', async () => {
  const on = {};
  await open({ on });
  const save = held(g.plain.save_image);
  on.save_image = save.answer;
  await g.mark(); await g.key('s', { ctrl: true }); await wait(20);
  await g.mark();
  await save.go();
  const before = g.find('Stage').props.src;
  await g.key('e');
  await g.click('Revert'); await wait(20);
  assert.notEqual(g.find('Stage').props.src, before);
  assert.match(g.find('Stage').props.src, new RegExp(`v=${g.files.get(at('1.jpg')).modified}$`));
  await g.key('z', { ctrl: true });
  assert.match(g.title, /^1\.jpg — /);
});

test('a save that ends after moving on leaves the next picture its edits', async () => {
  const on = {};
  await open({ on });
  const save = held(g.plain.save_image);
  on.save_image = save.answer;
  await g.mark(); await g.key('s', { ctrl: true }); await wait(20);
  await g.key('ArrowRight'); await g.click('Discard');
  assert.equal(g.shown, '2.jpg');
  await g.mark();
  await save.go();
  assert.equal(g.shown, '2.jpg');
  assert.equal(g.edits.marks.length, 1);
});

test('holding Ctrl+S saves once', async () => {
  const on = {};
  await open({ on });
  const save = held(g.plain.save_image);
  on.save_image = save.answer;
  await g.mark();
  for (let i = 0; i < 4; i++) await g.key('s', { ctrl: true });
  await wait(20); await save.go();
  assert.equal(save.asked, 1);
  assert.equal(g.toast, 'Saved 1.jpg');
});

test('a pick that takes long to move leaves the picture on screen and its edits alone', async () => {
  const on = {};
  await open({ on, names: ['1.jpg', '2.jpg', '3.jpg', '4.jpg'], prefs: { culling: true, pickAction: 'move', pickFolder: 'E:\\Picks' } });
  const move = held(g.plain.move_to_folder);
  on.move_to_folder = move.answer;
  await g.key('p');
  await g.key('ArrowRight'); await g.key('ArrowRight');
  assert.equal(g.shown, '3.jpg');
  await g.key('c');
  g.frame.onChange({ x: 0.1, y: 0.1, w: 0.5, h: 0.5 }); await wait(5);
  await move.go();
  assert.equal(g.strip, '2.jpg,3.jpg,4.jpg');
  assert.equal(g.shown, '3.jpg');
  assert.deepEqual(g.frame?.rect, { x: 0.1, y: 0.1, w: 0.5, h: 0.5 });
});

test('a folder that comes late asks before it drops what was drawn meanwhile', async () => {
  const on = {};
  await open({ on });
  g.write('D:\\Slow\\9.jpg', '9.jpg');
  const list = held(g.plain.list_folder);
  on.list_folder = list.answer;
  g.open = 'D:\\Slow\\9.jpg';
  await g.key('o', { ctrl: true });
  await g.mark();
  await list.go();
  assert.equal(g.shown, '1.jpg');
  assert.match(g.dialog, /^Save changes to 1\.jpg/);
  await g.click('Discard');
  assert.equal(g.shown, '9.jpg');
});

// Two dots, red and blue, side by side, through the edits as they are now.
const dots = async (w = 2, h = 1) => {
  const { renderGeometry } = await load('/src/edit.ts');
  const c = renderGeometry({ width: w, height: h, dots: { '0,0': 'red', '1,0': 'blue' } }, w, h, g.edits);
  return Array.from({ length: c.height }, (_, y) => Array.from({ length: c.width }, (_, x) => c.dots[`${x},${y}`]).join(' ')).join(' / ');
};
test('Rotate right turns right, also in a mirrored picture', async () => {
  await open();
  await g.key('h');
  assert.equal(await dots(), 'blue red');
  await g.key('r');
  assert.equal(await dots(), 'blue / red');
  await g.key('R', { shift: true }); await g.key('R', { shift: true });
  assert.equal(await dots(), 'red / blue');
  // Both flips are half a turn: right is right again.
  await g.click('Revert').catch(async () => { await g.key('e'); await g.click('Revert'); });
  await g.key('h'); await g.key('v'); await g.key('r');
  assert.equal(await dots(), 'blue / red');
});

test('a crop keeps its part of the picture through a flip and a turn', async () => {
  await open();
  await g.key('c');
  g.frame.onChange({ x: 0, y: 0, w: 0.5, h: 1 }); await wait(5);
  await g.key('Enter');
  assert.equal(await dots(), 'red');
  await g.key('h'); assert.equal(await dots(), 'red');
  await g.key('r'); assert.equal(await dots(), 'red');
});

const near = (a, b) => { for (const k of ['x', 'y', 'w', 'h']) assert.ok(Math.abs(a[k] - b[k]) < 1e-9, `${k}: ${JSON.stringify(a)} ${JSON.stringify(b)}`); };
test('taking a turn or flip back takes the crop frame along', async () => {
  const frame = { x: 0.1, y: 0.2, w: 0.3, h: 0.4 };
  for (const k of ['r', 'h', 'v']) {
    await open();
    await g.key('h'); await g.key('c');
    g.frame.onChange(frame); await wait(5);
    await g.key(k);
    const turned = g.frame.rect;
    await g.key('z', { ctrl: true }); near(g.frame.rect, frame);
    await g.key('y', { ctrl: true }); near(g.frame.rect, turned);
    // Also a step from before the frame was drawn.
    await g.key('z', { ctrl: true }); await g.key('z', { ctrl: true });
    near(g.frame.rect, { ...frame, x: 0.6 });
    g.end();
  }
});

test('Ctrl+Z after a turn and a flip of a HEIC takes only the flip', async () => {
  await open({ names: ['1.heic', '2.heic'] });
  await g.key('r'); await g.key('h');
  assert.deepEqual([g.edits.turns, g.edits.flipH], [1, true]);
  await g.key('z', { ctrl: true });
  assert.deepEqual([g.edits.turns, g.edits.flipH], [1, false]);
  await g.key('z', { ctrl: true });
  assert.deepEqual([g.edits.turns, g.edits.flipH], [0, false]);
});

test('two quick flips are two steps, a moved slider is one', async () => {
  await open();
  await g.key('h'); await g.key('v'); await g.key('z', { ctrl: true });
  assert.deepEqual([g.edits.flipH, g.edits.flipV], [true, false]);
  await g.slide('Contrast', 5); await g.slide('Contrast', 9); await g.key('z', { ctrl: true });
  assert.deepEqual([g.edits.flipH, g.edits.adj.c], [true, 0]);
});

// The folder is read at once, and then waits for File Explorer.
const lateFolder = () => {
  let first = true, go;
  const gate = new Promise((r) => { go = r; });
  return { list_folder: async (a, _, plain) => { const f = plain.list_folder(a); if (first) { first = false; await gate; } return f; }, go: async () => { go(); await wait(30); } };
};
test('a picture deleted right after opening stays gone when the folder arrives', async () => {
  const { go, ...on } = lateFolder();
  await open({ on, names: ['1.jpg', '2.jpg', '3.jpg', '4.jpg'], launch: 2, early: true });
  assert.equal(g.strip, '3.jpg');
  await g.key('Delete'); await wait(10);
  await go();
  assert.equal(g.strip, '1.jpg,2.jpg,4.jpg');
  assert.equal(g.shown, '4.jpg');
});

test('a picture turned right after opening keeps its turn when the folder arrives', async () => {
  const { go, ...on } = lateFolder();
  await open({ on, early: true });
  await g.key('r'); await wait(500);
  await go();
  assert.equal(g.strip, '1.jpg,2.jpg,3.jpg');
  assert.equal(g.find('Filmstrip').props.files[0].stamp, g.stamp(at('1.jpg')));
  assert.equal(g.find('Stage').props.turns, 0);
});

test('of two pictures asked for, the last one stays', async () => {
  const on = {};
  await open({ on });
  g.write('N:\\Slow\\a.jpg', 'a'); g.write('D:\\Here\\b.jpg', 'b');
  const slow = held(g.plain.list_folder);
  on.list_folder = (a) => (a.path.startsWith('N:') ? slow.answer(a) : g.plain.list_folder(a));
  g.open = 'N:\\Slow\\a.jpg'; await g.key('o', { ctrl: true });
  g.open = 'D:\\Here\\b.jpg'; await g.key('o', { ctrl: true });
  assert.equal(g.shown, 'b.jpg');
  await slow.go();
  assert.equal(g.shown, 'b.jpg');
});

test('a picture opened while the first one still loads is shown', async () => {
  let fail;
  const gate = new Promise((_, no) => { fail = () => no('gone'); });
  await open({ on: { list_folder: (a, _, plain) => (a.path.startsWith('C:') ? gate : plain.list_folder(a)) } });
  g.write('D:\\Here\\b.jpg', 'b');
  g.open = 'D:\\Here\\b.jpg'; await g.key('o', { ctrl: true });
  assert.ok(g.find('Stage'), 'not "Opening…" any more');
  assert.equal(g.shown, 'b.jpg');
  fail(); await wait(20);
  assert.equal(g.shown, 'b.jpg');
  assert.equal(g.toast, '');
});

test('a pick from a drive itself moves back with Undo', async () => {
  const { dirName } = await load('/src/api.ts');
  assert.deepEqual(['E:\\a.jpg', 'E:/a.jpg', 'E:\\b\\a.jpg', '\\\\nas\\pics\\a.jpg'].map(dirName), ['E:\\', 'E:\\', 'E:\\b', '\\\\nas\\pics']);
  await open({ dir: 'E:', prefs: { culling: true, pickAction: 'move' } });
  const moves = () => g.calls.filter(([c]) => c === 'move_to_folder').map(([, a]) => a.folder);
  await g.key('p'); await wait(10);
  assert.deepEqual(moves(), ['E:\\Picks']);
  await g.undoToast();
  assert.deepEqual(moves(), ['E:\\Picks', 'E:\\']);
});

test('a second window changes only the setting it was asked to', async () => {
  await open();
  // Another window switches it off meanwhile.
  kept.set('gazou.prefs', JSON.stringify({ ...JSON.parse(kept.get('gazou.prefs') ?? '{}'), autoSaveRotation: false }));
  await g.key('m');
  g.find('MarkupBar').props.onColor('#0a84ff'); await wait(5);
  const now = JSON.parse(kept.get('gazou.prefs'));
  assert.deepEqual([now.markColor, now.autoSaveRotation], ['#0a84ff', false]);
  assert.equal(g.find('MarkupBar').props.color, '#0a84ff');
});

test('Ctrl+Z after a save leaves other pictures alone', async () => {
  await open();
  await g.key('r'); await wait(500);
  await g.key('ArrowRight'); await g.mark(); await g.key('s', { ctrl: true }); await wait(30);
  assert.equal(g.toast, 'Saved 2.jpg');
  await g.key('z', { ctrl: true }); await wait(20);
  assert.equal(g.files.get(at('1.jpg')).holds, '1.jpg turned1');
});

test('taking a turn back says which picture', async () => {
  await open();
  await g.key('r'); await wait(500);
  await g.key('ArrowRight'); await g.key('z', { ctrl: true }); await wait(20);
  assert.equal(g.files.get(at('1.jpg')).holds, '1.jpg turned1 turned3');
  assert.equal(g.toast, 'Turned 1.jpg back');
});

test('new pictures appear in a folder sorted by date taken', async () => {
  await open({ prefs: { sortBy: 'taken' } });
  const asked = () => g.calls.filter(([c, a]) => c === 'list_folder' && a.sort.by === 'taken').length;
  const before = asked();
  await g.event('tauri://focus'); await wait(20);
  assert.equal(asked(), before, 'nothing new: no dates are read again');
  g.write(at('4.jpg'), '4.jpg'); g.write(at('1.jpg'), 'changed elsewhere');
  await g.event('tauri://focus'); await wait(20);
  assert.equal(g.strip, '1.jpg,2.jpg,3.jpg,4.jpg');
  assert.match(g.find('Stage').props.src, new RegExp(`v=${g.files.get(at('1.jpg')).modified}$`));
});

test('a crop frame that was drawn is asked about, an untouched one is not', async () => {
  await open();
  await g.key('c'); await g.key('ArrowRight');
  assert.equal(g.shown, '2.jpg');
  await g.key('c');
  g.frame.onChange({ x: 0.1, y: 0.1, w: 0.5, h: 0.5 }); await wait(5);
  await g.key('ArrowRight');
  assert.equal(g.shown, '2.jpg');
  assert.match(g.dialog, /^Save changes to 2\.jpg/);
  await g.click('Save'); await wait(30);
  assert.equal(g.shown, '3.jpg');
  assert.ok(g.files.get(at('2.jpg')).holds.startsWith('image/jpeg'));
});

test('of two names that differ only in case, the one opened stays', async () => {
  await open({ names: ['A.jpg', 'a.jpg', 'b.jpg'], launch: 1, early: true });
  assert.equal(g.shown, 'a.jpg');
});

test('a held arrow waits for each picture, a pressed one does not', async () => {
  await open({ names: ['1.jpg', '2.jpg', '3.jpg', '4.jpg', '5.jpg'] });
  g.unpacking = 60;
  await g.key('ArrowRight');
  for (let i = 0; i < 4; i++) await g.key('ArrowRight', { repeat: true });
  assert.equal(g.shown, '2.jpg');
  await wait(80); await g.key('ArrowRight', { repeat: true });
  assert.equal(g.shown, '3.jpg');
  await g.key('ArrowRight');
  assert.equal(g.shown, '4.jpg');
});

test('saving over a picture asks once what would be lost', async () => {
  await open({ on: { would_lose: () => ({ lost: ['video', 'info'], lossless: false }) } });
  const saves = () => g.calls.filter(([c]) => c === 'save_image');
  await g.slide('Brightness', 20);
  await g.key('s', { ctrl: true }); await wait(20);
  assert.equal(g.dialog, "Save over 1.jpg? This would lose the short video in it and some of its written information. A copy leaves the original as it is.");
  assert.equal(saves().length, 0);
  await g.click('Cancel');
  assert.equal(g.edits.adj.b, 20);
  await g.key('s', { ctrl: true }); await wait(20);
  g.saveTo = at('copy.jpg');
  await g.click('Save a copy…'); await wait(20);
  assert.equal(decodeURIComponent(saves()[0][2].headers.path), at('copy.jpg'));
  assert.equal(saves()[0][2].headers.agreed, undefined);

  await g.key('ArrowLeft'); await wait(20);
  const name = g.shown;
  await g.slide('Brightness', 20);
  await g.key('ArrowRight');
  await g.click('Save'); await wait(20);
  assert.match(g.dialog, /^Save over/);
  await g.click('Save over it'); await wait(20);
  assert.equal(saves().length, 2);
  assert.equal(saves()[1][2].headers.agreed, 'yes');
  assert.notEqual(g.shown, name); // on to where → was going
  await g.key('ArrowLeft'); await wait(20);
  await g.slide('Brightness', 30);
  await g.key('s', { ctrl: true }); await wait(20);
  assert.equal(g.dialog, '');
  assert.equal(saves().length, 3);
});

test('Save says which file it means, also after a save of its own', async () => {
  let n = 0;
  await open({ on: { file_id: () => `n${++n}` } });
  const stamps = () => g.calls.filter(([c]) => c === 'save_image').map(([, , o]) => o.headers.stamp);
  const first = g.stamp(at('1.jpg'));
  await g.slide('Brightness', 20);
  await g.key('s', { ctrl: true }); await wait(20);
  assert.deepEqual(stamps(), [`${first} n1`]);
  const second = g.stamp(at('1.jpg'));
  await g.slide('Brightness', 30);
  await g.key('s', { ctrl: true }); await wait(20);
  assert.equal(stamps()[1], `${second} n2`);
});

test('the arrow keys go through a menu, past what is off, and round again', async () => {
  const { ContextMenu } = await load('/src/ui/index.tsx');
  const { mount } = await load(fileURLToPath(new URL('./react.mjs', import.meta.url)).replaceAll('\\', '/'));
  const { props } = mount(() => ContextMenu({ items: [{ header: 'Sort' }, { icon: 'sort', label: 'Name', run() {} }], onDone() {} })).tree;
  const was = Object.getOwnPropertyDescriptor(globalThis.document, 'activeElement');
  let at = null, asked = '';
  Object.defineProperty(globalThis.document, 'activeElement', { configurable: true, get: () => at });
  try {
    const all = ['Open', 'Copy', 'Delete'].map((name) => ({ name, focus() { at = this; } }));
    const press = (key, how = {}) => { let kept = true; props.onKeyDown({ key, ...how, currentTarget: { querySelectorAll: (s) => { asked = s; return all; } }, preventDefault() { kept = false; }, stopPropagation() {} }); return kept ? 'not used' : at.name; };
    at = all[0];
    assert.deepEqual(['ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowUp', 'Home', 'End'].map((k) => press(k)), ['Copy', 'Delete', 'Open', 'Delete', 'Open', 'Delete']);
    assert.equal(asked, 'button:not(:disabled)');
    at = null;
    assert.equal(press('ArrowUp'), 'Delete');
    assert.equal(press('ArrowDown', { shiftKey: true }), 'not used');
    assert.equal(press('Enter'), 'not used');
  } finally { if (was) Object.defineProperty(globalThis.document, 'activeElement', was); else delete globalThis.document.activeElement; }
});
