// Colors for code. Small on purpose, and the same rules as code.blood in the Blood app, so both look alike.

/// What is written after the three marks, the name shown, and other ways to write it.
export const LANGS = [
  ['javascript', 'JavaScript', 'js jsx mjs node'], ['python', 'Python', 'py'], ['html', 'HTML', 'htm xml svg vue'], ['css', 'CSS', 'scss less'], ['typescript', 'TypeScript', 'ts tsx'],
  ['java', 'Java', ''], ['c', 'C', 'h'], ['cpp', 'C++', 'c++ cc hpp'], ['csharp', 'C#', 'cs c#'], ['sql', 'SQL', 'mysql postgres sqlite'], ['bash', 'Shell', 'sh shell zsh console terminal'],
  ['powershell', 'PowerShell', 'ps1 ps pwsh'], ['json', 'JSON', 'jsonc'], ['yaml', 'YAML', 'yml'], ['toml', 'TOML', 'ini'], ['rust', 'Rust', 'rs'], ['go', 'Go', 'golang'],
  ['php', 'PHP', ''], ['ruby', 'Ruby', 'rb'], ['swift', 'Swift', ''], ['kotlin', 'Kotlin', 'kt'], ['blood', 'Blood', ''], ['text', 'Plain text', 'txt plain'],
];

const JS = 'const let var function return if else for while do switch case break continue new class extends super this import export from default async await try catch finally throw typeof instanceof in of delete void yield static null undefined true false';
const C = 'abstract as auto base bool boolean break byte case catch char class const constexpr continue default defer delete do double echo else enum explicit export extends extension extern false final finally float for foreach fun func function global goto guard if implements import in include inline instanceof int interface internal is let long mutable namespace new nil null nullptr operator override package private protected protocol public readonly record ref require return sealed self short signed sizeof static string struct super switch template this throw throws trait true try typedef typename union unsigned use using val var virtual void volatile when where while yield';
const WORDS = {
  javascript: JS, typescript: JS + ' interface type enum implements private public protected readonly as any string number boolean unknown never namespace declare keyof', html: '', css: '', text: '',
  python: 'def class return if elif else for while in not and or is import from as with try except finally raise lambda pass break continue global nonlocal yield async await None True False self match case del assert',
  java: C, c: C, cpp: C, csharp: C, php: C, swift: C, kotlin: C,
  rust: 'fn let mut pub struct enum impl trait use mod crate self Self super match if else for while loop in return break continue move ref where as const static type unsafe async await dyn true false extern',
  go: 'func package import var const type struct interface map chan go defer select switch case default return if else for range break continue fallthrough nil true false string int error bool',
  ruby: 'def end class module if elsif else unless while until do for in return yield begin rescue ensure require include nil true false self and or not then case when',
  sql: 'select from where insert into values update set delete create table drop alter add join left right inner outer full on as and or not null is in like between group by order having limit offset distinct union all primary key foreign references default index view case when then else end exists asc desc',
  bash: 'if then else elif fi for in do done while until case esac function return exit export local echo cd sudo set source true false', powershell: 'function param if else elseif foreach for while do switch return try catch finally throw begin process end in',
  json: 'true false null', yaml: 'true false null yes no', toml: 'true false',
  blood: 'fn let const pub priv struct enum match if else for while loop in return break continue needs provide move mut namespace import test assert true false catch',
  '': C + ' def fn elif None True False async await from with not and or pass lambda mut impl pub match typeof of except raise undefined',
};
const SETS = Object.fromEntries(Object.entries(WORDS).map(([k, v]) => [k, new Set(v.split(' '))]));

const named = new Map(LANGS.flatMap(([id, , more]) => [id, ...more.split(' ').filter(Boolean)].map(n => [n, id])));
/// The language something written after the marks means, or nothing where it isn't known.
export const langOf = info => named.get((info.trim().split(/[\s,{]/)[0] || '').toLowerCase()) || '';
export const nameOf = info => { const id = langOf(info); return id ? LANGS.find(l => l[0] === id)[1] : info.trim() || 'Code'; };

const SLASH = new Set(['javascript', 'typescript', 'java', 'c', 'cpp', 'csharp', 'php', 'rust', 'go', 'swift', 'kotlin', 'json', 'blood', '']);
const BLOCK = new Set([...SLASH, 'css', 'sql']);
const HASH = new Set(['python', 'ruby', 'bash', 'powershell', 'yaml', 'toml', 'php']);
const AT = new Set(['python', 'java', 'kotlin', 'swift', 'css', 'typescript', 'csharp', 'blood']);
const DOLLAR = new Set(['bash', 'powershell', 'php']);
const TRIPLE = new Set(['python', 'java', 'kotlin', 'swift']);
const TICKS = new Set(['javascript', 'typescript', 'go', '']);

const digit = c => c >= '0' && c <= '9';
const start = c => c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c === '_' || c >= '\x80';
const part = c => start(c) || digit(c);

/// Whether lines with no language named look like code at all, and not a poem or a recipe.
export const codey = lines => lines.some(l => { const t = l.trim(); return /[;{}]$|\):$|=>$/.test(t) || /^(?:import|def|const|let|var|function|fn|#include) ?/.test(t) && /^\S+ \S/.test(t) && /[=(<]|^import /.test(t); });

/// Cuts a line into [from, to, look]: k a word of the language, s words in quotes, n a number, f a name, c a comment.
/// `state` is what the line before left open. Gives back what this one does.
/// 1 a comment, 2 an HTML comment, 3 a tag, 4 """, 5 `, 6 ''', 7 a script, 8 a style, 9 and 10 the tags those start with. 16 times what is open inside a script goes on top.
export function colors(line, lang, state) {
  const out = [], put = (a, b, k) => { if (b > a) out.push([a, b, k]); };
  if (lang === 'text' || lang === null) return [out, 0];
  if (lang === 'html') return [out, markup(line, state, put)];
  return [out, plain(line, 0, line.length, lang, state, put)];
}

function plain(s, i, end, lang, state, put) {
  const words = SETS[lang], css = lang === 'css', first = i;
  const until = (mark, from) => { const at = s.indexOf(mark, from); return at < 0 || at + mark.length > end ? -1 : at + mark.length; };
  if (state) {
    const to = until({ 1: '*/', 4: '"""', 5: '`', 6: "'''" }[state], i), k = state === 1 ? 'c' : 's';
    if (to < 0) { put(i, end, k); return state; }
    put(i, to, k);
    i = to;
  }
  let lead = i;
  while (lead < end && (s[lead] === ' ' || s[lead] === '\t' || lang === 'yaml' && s[lead] === '-' && s[lead + 1] === ' ')) lead++;
  if (lang === 'toml' && s[lead] === '[') { put(lead, end, 'k'); return 0; }
  if (css || lang === 'yaml' || lang === 'toml') {
    let b = lead;
    while (b < end && (part(s[b]) || s[b] === '-' || s[b] === '.' && !css)) b++;
    let c = b;
    while (lang === 'toml' && s[c] === ' ') c++;
    if (b > lead && c < end && s[c] === (lang === 'toml' ? '=' : ':') && !(css && /[{,]\s*$/.test(s.slice(b, end))) && !(lang === 'yaml' && c + 1 < end && s[c + 1] !== ' ')) { put(lead, b, 'f'); i = b; }
  }
  while (i < end) {
    const c = s[i], next = i + 1 < end ? s[i + 1] : '', back = i > first ? s[i - 1] : ' ';
    if (c === '/' && next === '*' && BLOCK.has(lang)) {
      const to = until('*/', i + 2);
      if (to < 0) { put(i, end, 'c'); return 1; }
      put(i, to, 'c'); i = to; continue;
    }
    if (c === '/' && next === '/' && SLASH.has(lang) && back !== ':') { put(i, end, 'c'); return 0; }
    if (c === '#' && (back === ' ' || back === '\t') && (HASH.has(lang) || lang === '' && (next === ' ' || next === ''))) { put(i, end, 'c'); return 0; }
    if (c === '-' && next === '-' && lang === 'sql') { put(i, end, 'c'); return 0; }
    if (c === '"' || c === "'" || c === '`' && TICKS.has(lang)) {
      const three = c + c + c;
      if (c !== '`' && TRIPLE.has(lang) && s.slice(i, Math.min(end, i + 3)) === three) {
        const to = until(three, i + 3);
        if (to < 0) { put(i, end, 's'); return c === '"' ? 4 : 6; }
        put(i, to, 's'); i = to; continue;
      }
      let b = i + 1;
      while (b < end && s[b] !== c) b += s[b] === '\\' && lang !== 'powershell' && lang !== 'sql' ? 2 : 1;
      if (b >= end) { if (c === '`') { put(i, end, 's'); return 5; } i++; continue; }
      // In Rust one quote starts a lifetime as often as a letter, and in plain words it is in don't.
      if (c === "'" && (lang === 'rust' && b > i + 2 && next !== '\\' || part(back))) { i++; continue; }
      b++;
      let n = b;
      while (lang === 'json' && s[n] === ' ') n++;
      put(i, b, lang === 'json' && n < end && s[n] === ':' ? 'f' : 's');
      i = b; continue;
    }
    if (digit(c) || c === '#' && css && part(next) && s.slice(first, i).includes(':')) {
      let b = i + 1;
      while (b < end && (part(s[b]) || s[b] === '.' && b + 1 < end && digit(s[b + 1]) || s[b] === '%' && css)) b++;
      put(i, b, 'n'); i = b; continue;
    }
    if (c === '#' && i === lead && start(next) && (lang === 'c' || lang === 'cpp' || lang === 'csharp') || c === '@' && start(next) && AT.has(lang) || c === '$' && start(next) && DOLLAR.has(lang)) {
      let b = i + 1;
      while (b < end && (part(s[b]) || css && s[b] === '-')) b++;
      put(i, b, c === '$' ? 'n' : 'k'); i = b; continue;
    }
    if (start(c)) {
      let b = i + 1;
      while (b < end && (part(s[b]) || css && s[b] === '-')) b++;
      const w = s.slice(i, b);
      // f"..." and the like in Python.
      if (lang === 'python' && b < end && (s[b] === '"' || s[b] === "'") && /^[fFrRbBuU]{1,2}$/.test(w)) {
        put(i, b, 's'); i = b;
        const q = s[b], at = s.slice(b, Math.min(end, b + 3)) === q + q + q ? -1 : s.indexOf(q, b + 1);
        if (at >= 0 && at < end) { put(b, at + 1, 's'); i = at + 1; }
        continue;
      }
      if (words.has(lang === 'sql' ? w.toLowerCase() : w) && back !== '.' && !(css)) put(i, b, 'k');
      else if (b < end && s[b] === '(') put(i, b, 'f');
      i = b; continue;
    }
    i++;
  }
  return 0;
}

function markup(s, state, put) {
  const end = s.length;
  let i = 0, inner = state >> 4;
  state &= 15;
  while (i < end || state === 7 || state === 8) {
    if (state === 2) {
      const at = s.indexOf('-->', i);
      if (at < 0) { put(i, end, 'c'); return 2; }
      put(i, at + 3, 'c'); i = at + 3; state = 0;
    } else if (state === 7 || state === 8) {
      const at = s.indexOf(state === 7 ? '</script' : '</style', i), to = at < 0 ? end : at;
      inner = plain(s, i, to, state === 7 ? 'javascript' : 'css', inner, put);
      if (at < 0) return state + 16 * inner;
      i = to; state = 0; inner = 0;
    } else if (state) {
      // In a tag: names, and what they are set to.
      const c = s[i];
      if (c === '>') { state = state === 9 ? 7 : state === 10 ? 8 : 0; i++; if (i >= end) return state; }
      else if (c === '"' || c === "'") { const at = s.indexOf(c, i + 1), b = at < 0 ? end : at + 1; put(i, b, 's'); i = b; }
      else if (part(c)) { let b = i + 1; while (b < end && (part(s[b]) || s[b] === '-' || s[b] === ':')) b++; put(i, b, 'f'); i = b; }
      else i++;
    } else if (s.startsWith('<!--', i)) state = 2;
    else if (s[i] === '<') {
      let a = i + 1;
      if (a < end && (s[a] === '/' || s[a] === '!' || s[a] === '?')) a++;
      let b = a;
      while (b < end && (part(s[b]) || s[b] === '-' || s[b] === ':')) b++;
      if (b === a) { i++; continue; }
      put(a, b, 'k');
      const name = a === i + 1 ? s.slice(a, b).toLowerCase() : '';
      state = name === 'script' ? 9 : name === 'style' ? 10 : 3;
      i = b;
    } else i++;
  }
  return state;
}
