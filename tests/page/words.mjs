// Every text of the window (src/words.ts): each language has it, with the same places and as many forms as it needs.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { load } from './gazou.mjs';

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '../../src');
/** Names of formats, keys and the like, which are the same in every language. */
const NAMES = new Set(['Gazou', 'GitHub', 'WebP', 'Picks', 'Rejects']);

/** The texts in t('…'), key('…') and tn(n, 'one', 'many'), and what reads like a text but isn't in one of them. */
function look(code, name = 'x.tsx') {
  const file = ts.createSourceFile(name, code, ts.ScriptTarget.Latest, true, name.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const texts = new Map(), bare = [];
  const say = (n) => bare.push(`${name}:${file.getLineAndCharacterOfPosition(n.getStart()).line + 1} ${n.getText().trim().slice(0, 80)}`);
  const visit = (n) => {
    if (ts.isImportDeclaration(n) || ts.isLiteralTypeNode(n) || (n.parent && ts.isPropertyAssignment(n.parent) && n.parent.name === n)) return;
    if (ts.isCallExpression(n) && /^(t|key|tn)$/.test(n.expression.getText())) {
      const many = n.expression.getText() === 'tn', args = [...n.arguments], at = many ? 2 : 0;
      if (args[at] && ts.isStringLiteralLike(args[at])) texts.set(args[at].text, many); else if (many) say(n);
      (args[at] && ts.isStringLiteralLike(args[at]) ? args.slice(at + 1) : args).forEach(visit);
      return;
    }
    const attr = n.parent && ts.isJsxAttribute(n.parent) ? n.parent.name.getText() : '';
    if (ts.isJsxText(n)) { if (/\p{L}{2}/u.test(n.text) && !NAMES.has(n.text.trim())) say(n); }
    else if (ts.isStringLiteralLike(n) && !/^(className|clipPathUnits|filterUnits|shortcut|keys)$/.test(attr)) {
      // Two words, or one written like a label where labels go.
      const words = /[a-z]{2,} [a-z]{2,}/i.test(n.text) && !/(gz|app)-|"/.test(n.text);
      const label = /^(title|label|desc|placeholder|aria-label)$/.test(attr) || (ts.isPropertyAssignment(n.parent) && /^(label|text|header)$/.test(n.parent.name.getText()));
      if (words || (label && /[A-Z][a-z]{2}/.test(n.text) && !NAMES.has(n.text))) say(n);
    } else if (ts.isTemplateExpression(n)) {
      const text = [n.head, ...n.templateSpans.map((s) => s.literal)].map((x) => x.text).join(' ');
      if (/[a-z]{2,} [a-z]{2,}/i.test(text) && !/gz-|app-/.test(text)) say(n);
    }
    ts.forEachChild(n, visit);
  };
  visit(file);
  return { texts, bare };
}
const files = fs.readdirSync(root, { recursive: true }).map((f) => f.replaceAll('\\', '/')).filter((f) => /\.tsx?$/.test(f));
const all = new Map(), bare = [];
for (const f of files) {
  const got = look(fs.readFileSync(path.join(root, f), 'utf8'), f);
  got.texts.forEach((many, k) => all.set(k, many || all.get(k) || false));
  bare.push(...got.bare);
}

const places = (s) => [...s.split('||')[0].matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
const same = (a, b) => a.join() === b.join();
/** What is wrong with one language's table. */
function faults(lang, table, texts, forms) {
  const wrong = [];
  for (const [k, many] of texts) if (!(k in table)) wrong.push(`${lang}: missing ${JSON.stringify(k)}`);
  for (const [k, said] of Object.entries(table)) {
    const say = (what) => wrong.push(`${lang}: ${JSON.stringify(k)} ${what}`);
    if (!texts.has(k)) { say("isn't used"); continue; }
    const many = texts.get(k), list = many ? said : [said];
    if (!Array.isArray(list) || list.some((s) => typeof s !== 'string') || (many && list.length !== forms)) { say(many ? `needs ${forms} forms` : 'needs one text'); continue; }
    // "One star" may leave out the number.
    const need = (s) => places(s).filter((p) => !many || p !== 'n');
    for (const s of list) {
      if (!s.trim()) say('is empty');
      if (!same(need(k), need(s))) say(`has other places in ${JSON.stringify(s)}`);
      if (s.includes('||')) say('still has the hint');
      if (k.split('**').length !== s.split('**').length) say('has other bold parts');
    }
  }
  return wrong;
}

test('every text of the window is in every language', async () => {
  const { TABLES, FORMS, LANGUAGES } = await load('/src/words.ts');
  assert.ok(all.size > 250, `only ${all.size} texts found`);
  assert.deepEqual(LANGUAGES.map(([l]) => l), Object.keys(TABLES));
  const wrong = Object.entries(TABLES).filter(([l]) => l !== 'en').flatMap(([l, t]) => faults(l, t, all, FORMS[l]));
  assert.equal(wrong.length, 0, `${wrong.length} of ${all.size}\n${wrong.join('\n')}`);
});

test('no text of the window stands outside of the translations', () => {
  assert.equal(bare.length, 0, bare.join('\n'));
  // And it would be seen.
  const seen = look("const a = <p title=\"Close it\">Hello there {t('Yes')}{tn(n, 'one', 'many', {})}</p>, b = `Saved ${x} just now`, c = { label: 'Open' }, d = x ? 'go on' : t('No');");
  assert.deepEqual([...seen.texts], [['Yes', false], ['many', true], ['No', false]]);
  assert.equal(seen.bare.length, 5, seen.bare.join('\n'));
  const texts = new Map([['Save {file}', false], ['{n} pages', true]]), count = (table, forms = 2) => faults('x', table, texts, forms).length;
  assert.equal(count({ 'Save {file}': '{file} speichern', '{n} pages': ['Eine Seite', '{n} Seiten'] }), 0);
  assert.deepEqual([{}, { 'Save {file}': '{name}', '{n} pages': ['a', 'b'] }, { 'Save {file}': '{file}', '{n} pages': ['a'] }, { 'Save {file}': '{file}', '{n} pages': ['a', 'b'], Old: 'x' }].map((t) => count(t)), [2, 1, 1, 1]);
});

test('the numbers, the lists and the counted things of each language', async () => {
  const w = await load('/src/words.ts');
  assert.deepEqual([1, 21, 101, 2, 4, 22, 0, 5, 11, 12, 14, 111].map((n) => w.form('ru', n)), [0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 2, 2]);
  assert.deepEqual([w.form('de', 1), w.form('de', 0), w.form('ja', 1), w.form('ja', 5)], [0, 1, 0, 0]);
  assert.equal(w.t('Open {name}||a hint', { name: '{name} {x}' }), 'Open {name} {x}');
  assert.deepEqual([w.tn(1, '{n} star', '{n} stars'), w.tn(2, '{n} star', '{n} stars'), w.num(1234.5, 1), w.listed(['a', 'b', 'c'])], ['1 star', '2 stars', '1,234.5', 'a, b and c']);
  try {
    w.setLanguage('de');
    assert.deepEqual([w.num(1234.5, 1), w.listed(['a', 'b', 'c']), document.documentElement.lang], ['1.234,5', 'a, b und c', 'de']);
    w.setLanguage('ja');
    assert.deepEqual([w.sentences('一。', '二。'), w.sentence('三'), w.sentence('四。')], ['一。二。', '三。', '四。']);
    w.setLanguage('pt');
    assert.equal(w.language(), 'en');
  } finally { w.setLanguage('en'); }
});

// The page tells from Gazou's words which extension is missing (viewError in src/App.tsx).
test('a missing extension is recognized in every language', () => {
  for (const l of ['de', 'es', 'ru', 'zh', 'ja', 'ko']) {
    const table = JSON.parse(fs.readFileSync(path.join(root, `../src-tauri/lang/${l}.json`), 'utf8'));
    const codecs = Object.entries(table).filter(([k]) => /HEIC|Raw Image Extension/.test(k));
    assert.equal(codecs.length, 3, l);
    for (const [k, v] of codecs) assert.ok((/HEIC/.test(k) ? /HEIC/ : /Raw Image Extension/).test(v), `${l}: ${v}`);
  }
});
export { all };
