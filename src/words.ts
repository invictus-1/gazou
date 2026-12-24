import de from './lang/de.json';
import es from './lang/es.json';
import ru from './lang/ru.json';
import zh from './lang/zh.json';
import ja from './lang/ja.json';
import ko from './lang/ko.json';

/**
 * What the window says, in the language of whoever reads it. The English text is the key; a missing translation
 * stays English. `{name}` is a place to fill, `**…**` is bold, and what follows `||` is a hint for translators that
 * nobody sees. A test (tests/page/words.mjs) finds every text and fails if a language misses one.
 * Gazou's Rust half and its setup have texts of their own (src-tauri/src/words.rs).
 */
type Table = Record<string, string | string[]>;
type Values = Record<string, string | number>;
export const TABLES: Record<string, Table> = { en: {}, de, es, ru, zh, ja, ko };
/** Each by its own name, which is never translated. */
export const LANGUAGES: Array<[string, string]> = [
  ['en', 'English'], ['de', 'Deutsch'], ['es', 'Español'], ['ru', 'Русский'], ['zh', '简体中文'], ['ja', '日本語'], ['ko', '한국어'],
];

let lang = 'en';
export const language = () => lang;
export function setLanguage(l: string) {
  lang = l in TABLES ? l : 'en';
  document.documentElement.lang = lang === 'zh' ? 'zh-Hans' : lang;
  // Gazou says the language only once, when the window is made. A page that loads again asks here.
  try { sessionStorage.setItem('gazou.lang', lang); } catch { /* then the first one counts */ }
}
const first = () => {
  try { return sessionStorage.getItem('gazou.lang'); } catch { return null; }
};
setLanguage(first() ?? (window as { __gazouLang?: string }).__gazouLang ?? 'en');

const plain = (key: string) => key.split('||')[0];
// What is put in is never looked at again: a file may be called {n}.
const put = (text: string, values: Values) => text.replace(/\{(\w+)\}/g, (all, k) => (k in values ? String(values[k]) : all));

/** Marks a text that is translated later, where it's shown. */
export const key = (text: string) => text;
export function t(key: string, values: Values = {}) {
  const said = TABLES[lang][key];
  return put(typeof said === 'string' ? said : plain(key), values);
}

/** How many forms a counted thing has: src-tauri/src/words.rs has the same. */
export const FORMS: Record<string, number> = { en: 2, de: 2, es: 2, ru: 3, zh: 1, ja: 1, ko: 1 };
export function form(l: string, n: number) {
  if (FORMS[l] === 1) return 0;
  if (l !== 'ru') return n === 1 ? 0 : 1;
  const ten = n % 10, hundred = n % 100;
  return ten === 1 && hundred !== 11 ? 0 : ten >= 2 && ten <= 4 && (hundred < 12 || hundred > 14) ? 1 : 2;
}
/** A text with a number `{n}`. `many` is the key. */
export function tn(n: number, one: string, many: string, values: Values = {}) {
  const said = TABLES[lang][many];
  return put(Array.isArray(said) ? said[form(lang, n)] : plain(n === 1 ? one : many), { ...values, n: num(n) });
}

export const num = (n: number, digits = 0) => new Intl.NumberFormat(lang === 'en' ? 'en-US' : lang, { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(n);
/** "a, b and c" */
export const listed = (parts: string[]) => new Intl.ListFormat(lang === 'en' ? 'en-GB' : lang).format(parts);
const wide = () => lang === 'zh' || lang === 'ja';
/** What went wrong, as a whole sentence: some errors come without their full stop. */
export const sentence = (text: string) => (/[.!?。！？]$/.test(text) ? text : text + (wide() ? '。' : '.'));
/** Whole sentences, one after the other. */
export const sentences = (...all: string[]) => all.join(wide() ? '' : ' ');
