// The writing area. It shows Markdown as finished text and reveals the symbols where the cursor is.
// Rust owns everything else: `send` hands it each change, and it calls the functions in `window.tide`.
import { Annotation, EditorState, StateEffect, Compartment, EditorSelection, Prec, Transaction } from '@codemirror/state';
import { EditorView, ViewPlugin, Decoration, WidgetType, keymap, placeholder, layer, RectangleMarker } from '@codemirror/view';
import { history, historyKeymap, standardKeymap, indentMore, indentLess } from '@codemirror/commands';
import { syntaxTree } from '@codemirror/language';
import { markdown, commonmarkLanguage, insertNewlineContinueMarkup, deleteMarkupBackward } from '@codemirror/lang-markdown';
import { Strikethrough, TaskList } from '@lezer/markdown';
import { colors, codey, langOf, nameOf, LANGS } from './code.js';
import { autocompletion, startCompletion, acceptCompletion, closeCompletion, moveCompletionSelection, completionStatus, currentCompletions, selectedCompletion, setSelectedCompletion } from '@codemirror/autocomplete';

// The open pages: the main one, and one beside it.
const slots = { main: null, right: null };
const views = () => Object.values(slots).filter(Boolean);
const id = v => v.tide.vault + '/' + v.tide.title;
let names = [], focusing = false, last = null;
// Marks a change that was made somewhere else: in the other page, or in another window.
const far = Annotation.define();
let tell = null;
const early = [];
const send = m => tell ? tell(m) : early.push(m);
const focusMode = new Compartment();

// Typing goes to Rust a few times a blink instead of at every letter. Leaving the page or the window sends the rest.
const late = new Map();
let timer = 0;
function flush() {
  clearTimeout(timer);
  timer = 0;
  const all = [...late.values()];
  late.clear();
  for (const l of all) send({ kind: 'text', vault: l.vault, title: l.title, text: l.doc.toString() });
}
addEventListener('pagehide', flush);
addEventListener('blur', flush);
document.addEventListener('visibilitychange', flush);

// Pages left lately keep their undo and their cursor.
const left = new Map();

// Things drawn in place of symbols.

class Mark extends WidgetType {
  constructor(kind) { super(); this.kind = kind; }
  eq(o) { return o.kind === this.kind; }
  toDOM() { const s = document.createElement('span'); s.className = 'md-' + this.kind; if (this.kind === 'dot') s.textContent = '•'; return s; }
}
class Box extends WidgetType {
  constructor(on) { super(); this.on = on; }
  eq(o) { return o.on === this.on; }
  toDOM(v) {
    const s = document.createElement('span'), b = document.createElement('input');
    s.className = 'md-box'; b.type = 'checkbox'; b.checked = this.on; b.tabIndex = -1; b.setAttribute('aria-label', 'Done');
    b.onmousedown = e => { e.preventDefault(); toggleTask(v, v.posAtDOM(s)); };
    b.onclick = e => e.preventDefault();
    s.append(b);
    return s;
  }
  ignoreEvent() { return true; }
}
class Photo extends WidgetType {
  constructor(name, alt) { super(); this.name = name; this.alt = alt; }
  eq(o) { return o.name === this.name && o.alt === this.alt; }
  toDOM(v) {
    const i = document.createElement('img');
    i.className = 'md-photo'; i.src = '/photos/' + this.name; i.alt = this.alt || 'Photo';
    i.onload = () => v.requestMeasure();
    i.onerror = () => { i.replaceWith(Object.assign(document.createElement('span'), { className: 'md-lost', textContent: 'Missing photo: ' + this.name })); };
    return i;
  }
}

/// Over a block of code: its language, which can be pressed to pick another.
class Lang extends WidgetType {
  constructor(name) { super(); this.name = name; }
  eq(o) { return o.name === this.name; }
  toDOM(v) {
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'md-lang'; b.textContent = this.name; b.title = 'Pick the language'; b.tabIndex = -1;
    b.onmousedown = e => { if (e.button) return; e.preventDefault(); v.dispatch({ selection: { anchor: v.state.doc.lineAt(v.posAtDOM(b)).to } }); v.focus(); startCompletion(v); };
    return b;
  }
  ignoreEvent() { return true; }
}
class Copy extends WidgetType {
  eq() { return true; }
  toDOM(v) {
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'md-copy'; b.textContent = 'Copy'; b.tabIndex = -1;
    b.onmousedown = e => e.preventDefault();
    b.onclick = () => {
      const c = blockAt(v.state, v.posAtDOM(b));
      if (!c) return;
      const text = insides(v.state.doc, c);
      // Handed over in the copying itself, which works in every window.
      addEventListener('copy', e => { e.clipboardData.setData('text/plain', text); e.preventDefault(); e.stopImmediatePropagation(); }, { capture: true, once: true });
      document.execCommand('copy');
      b.textContent = 'Copied';
      clearTimeout(b.wait);
      b.wait = setTimeout(() => { b.textContent = 'Copy'; }, 1400);
    };
    // Takes no room itself, so the cursor beside it stays with the words.
    const s = document.createElement('span');
    s.append(b);
    return s;
  }
  ignoreEvent() { return true; }
}

/// The block of code a place is in: its first and last line, and whether it is closed.
function blockAt(state, pos) {
  const l = state.doc.lineAt(pos);
  for (let n = syntaxTree(state).resolveInner(l.from, 1); n; n = n.parent) if (n.name === 'FencedCode') return block(state.doc, n);
  return null;
}
function block(doc, n) {
  const first = doc.lineAt(n.from).number, last = doc.lineAt(n.to).number, end = n.lastChild;
  return { first, last, closed: last > first && end.name === 'CodeMark' && doc.lineAt(end.from).number === last };
}
const insides = (doc, c) => { const z = c.closed ? c.last - 1 : c.last; return c.first < z ? doc.sliceString(doc.line(c.first + 1).from, doc.line(z).to) : ''; };
const infoOf = text => text.replace(/^[\s>]*(?:`{3,}|~{3,})/, '');
/// Whether a place is among code, in a block or a line.
const inCode = (state, pos) => { for (let n = syntaxTree(state).resolveInner(pos, -1); n; n = n.parent) if (n.name === 'FencedCode' || n.name === 'InlineCode') return true; return false; };
/// The block a place is in, where it is not on the marks around it.
const within = (state, pos) => { const c = blockAt(state, pos), n = c && state.doc.lineAt(pos).number; return c && n > c.first && !(c.closed && n === c.last) ? c : null; };

const LINK = /\[\[([^\[\]\n]*[^\[\]\s][^\[\]\n]*)\]\]|(?<![\p{L}\p{N}@#])[@#][\p{L}\p{N}_-]+/gu;
const hide = Decoration.replace({});
const styles = { StrongEmphasis: 'md-bold', Emphasis: 'md-italic', Strikethrough: 'md-strike', InlineCode: 'md-code' };
const symbols = new Set(['EmphasisMark', 'StrikethroughMark', 'CodeMark']);

function dress(v) {
  const { state } = v, { doc } = state, out = [];
  // With the cursor elsewhere everything looks finished.
  const picks = v.hasFocus ? state.selection.ranges : [];
  const near = (a, b) => picks.some(r => r.from <= b && r.to >= a);
  const inside = (a, b) => picks.some(r => r.from < b && r.to > a || r.empty && r.from > a && r.from < b);
  const nearLine = p => { const l = doc.lineAt(p); return near(l.from, l.to); };
  const add = (a, b, d) => { if (b > a) out.push(d.range(a, b)); };
  const mark = (a, b, c) => add(a, b, Decoration.mark({ class: c }));
  const line = (p, c) => out.push(Decoration.line({ class: c }).range(doc.lineAt(p).from));
  // Code in colors, one line after another from where the block starts.
  const source = (n, from, to) => {
    const c = block(doc, n), info = infoOf(doc.line(c.first).text), z = c.closed ? c.last - 1 : c.last;
    let lang = langOf(info), open = 0;
    const lines = [];
    for (let i = c.first + 1; i <= z && doc.line(i).from <= to; i++) lines.push(doc.line(i));
    // Something else is written there, or nothing says it is code. Very long ones stay plain.
    if (!lang && (info.trim() || !codey(lines.map(l => l.text))) || lines.length > 5000) lang = null;
    const dress = (l, more) => out.push(Decoration.line({ class: 'md-src' + more, attributes: { spellcheck: 'false' } }).range(l.from));
    const head = doc.line(c.first);
    if (head.to >= from) {
      dress(head, ' md-src-top' + (c.last === c.first ? ' md-src-end' : ''));
      if (near(head.from, head.to)) mark(n.from, head.to, 'md-sign'); else add(n.from, head.to, Decoration.replace({ widget: new Lang(nameOf(info)) }));
      out.push(Decoration.widget({ widget: new Copy(), side: 1 }).range(head.to));
    }
    for (const l of lines) {
      const [parts, next] = colors(l.text, lang, open);
      open = next;
      if (l.to < from) continue;
      dress(l, l.number === c.last ? ' md-src-end' : '');
      for (const [a, b, k] of parts) mark(l.from + a, l.from + b, 'c-' + k);
    }
    if (c.closed && doc.line(c.last).from <= to) {
      const l = doc.line(c.last);
      dress(l, ' md-src-end md-src-shut');
      if (near(l.from, l.to)) mark(l.from, l.to, 'md-sign'); else add(l.from, l.to, hide);
    }
  };
  for (const { from, to } of v.visibleRanges) {
    const codes = [];
    syntaxTree(state).iterate({ from, to, enter(n) {
      const name = n.name;
      if (name === 'FencedCode') { codes.push([n.from, n.to]); source(n.node, from, to); return false; }
      if (name.startsWith('ATXHeading')) line(n.from, 'md-h' + Math.min(3, +name.slice(10)));
      else if (name === 'HeaderMark') { if (!nearLine(n.from)) { const end = doc.lineAt(n.from).to; add(n.from, Math.min(end, n.to + 1), hide); } }
      else if (styles[name]) { if (name === 'InlineCode') { out.push(Decoration.mark({ class: 'md-code', attributes: { spellcheck: 'false' } }).range(n.from, n.to)); codes.push([n.from, n.to]); } else mark(n.from, n.to, styles[name]); }
      else if (symbols.has(name)) { const p = n.node.parent; if (!near(p.from, p.to)) add(n.from, n.to, hide); else mark(n.from, n.to, 'md-sign'); }
      else if (name === 'Blockquote') { for (let p = Math.max(n.from, from); p <= Math.min(n.to, to);) { const l = doc.lineAt(p); line(p, 'md-quote'); p = l.to + 1; } }
      else if (name === 'QuoteMark') { if (!nearLine(n.from)) add(n.from, doc.sliceString(n.to, n.to + 1) === ' ' ? n.to + 1 : n.to, hide); else mark(n.from, n.to, 'md-sign'); }
      else if (name === 'HorizontalRule') { if (!nearLine(n.from)) add(n.from, n.to, Decoration.replace({ widget: new Mark('rule') })); else mark(n.from, n.to, 'md-sign'); }
      else if (name === 'ListMark') {
        line(n.from, 'md-item');
        const task = n.node.nextSibling?.name === 'Task' ? n.node.nextSibling.firstChild : null;
        if (task) {
          const on = /x/i.test(doc.sliceString(task.from, task.to)), end = Math.min(task.to + 1, doc.lineAt(n.from).to);
          if (!inside(n.from, end)) add(n.from, end, Decoration.replace({ widget: new Box(on) }));
          if (on) mark(end, doc.lineAt(n.from).to, 'md-done');
        } else if (/[-*+]/.test(doc.sliceString(n.from, n.to))) {
          const end = Math.min(n.to + 1, doc.lineAt(n.from).to);
          if (!inside(n.from, end)) add(n.from, end, Decoration.replace({ widget: new Mark('dot') }));
        } else mark(n.from, n.to, 'md-number');
      }
      else if (name === 'Image') {
        const [, alt, name] = doc.sliceString(n.from, n.to).match(/^!\[([^\]]*)\]\((?:\.\.\/)*photos\/([\w.-]+)\)$/) || [];
        if (name && !inside(n.from, n.to)) add(n.from, n.to, Decoration.replace({ widget: new Photo(name, alt) }));
        return false;
      }
      else if (name === 'Link' && n.node.getChild('URL')) {
        const marks = n.node.getChildren('LinkMark'), url = n.node.getChild('URL');
        out.push(Decoration.mark({ class: 'md-link', attributes: { title: 'Ctrl+click to open', 'data-url': doc.sliceString(url.from, url.to) } }).range(n.from, n.to));
        if (!near(n.from, n.to) && marks.length > 1) { add(marks[0].from, marks[0].to, hide); add(marks[1].from, n.to, hide); }
      }
    } });
    for (let p = from; p <= to;) {
      const l = doc.lineAt(p);
      for (const m of l.text.matchAll(LINK)) {
        const a = l.from + m.index, b = a + m[0].length;
        if (codes.some(c => c[0] < b && c[1] > a)) continue;
        const page = m[1] !== undefined;
        out.push(Decoration.mark({ class: page ? 'Page' : m[0][0] === '@' ? 'Person' : 'Tag', attributes: { title: 'Ctrl+click to open', 'data-name': page ? m[1] : m[0] } }).range(a, b));
        if (page && !near(a, b)) { add(a, a + 2, hide); add(b - 2, b, hide); }
      }
      p = l.to + 1;
    }
  }
  return Decoration.set(out, true);
}

const dressed = ViewPlugin.fromClass(class {
  constructor(v) { this.decorations = dress(v); }
  update(u) { if (u.docChanged || u.selectionSet || u.viewportChanged || u.focusChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) this.decorations = dress(u.view); }
}, { decorations: p => p.decorations });

// Focus mode lights the paragraph being written.
const lit = ViewPlugin.fromClass(class {
  constructor(v) { this.decorations = this.find(v.state); }
  update(u) { if (u.docChanged || u.selectionSet) this.decorations = this.find(u.state); }
  find({ doc, selection }) {
    let a = doc.lineAt(selection.main.head).number, b = a;
    while (a > 1 && doc.line(a).text.trim() && doc.line(a - 1).text.trim()) a--;
    while (b < doc.lines && doc.line(b).text.trim() && doc.line(b + 1).text.trim()) b++;
    const out = [];
    for (let i = a; i <= b; i++) out.push(Decoration.line({ class: 'md-now' }).range(doc.line(i).from));
    return Decoration.set(out);
  }
}, { decorations: p => p.decorations });

// Changes to the text.

function wrap(sign) {
  return v => {
    const { state } = v, n = sign.length;
    v.dispatch(state.changeByRange(r => {
      if (r.empty) {
        const w = state.wordAt(r.from);
        if (!w) return { changes: { from: r.from, insert: sign + sign }, range: EditorSelection.cursor(r.from + n) };
        r = w;
      }
      const at = (a, b) => state.sliceDoc(Math.max(0, a), b);
      // One star beside another belongs to bold, not italics.
      const lone = n > 1 || !(at(r.from - 2, r.from) === sign + sign && at(r.from - 3, r.from) !== sign.repeat(3));
      if (lone && at(r.from - n, r.from) === sign && at(r.to, r.to + n) === sign)
        return { changes: [{ from: r.from - n, to: r.from }, { from: r.to, to: r.to + n }], range: EditorSelection.range(r.from - n, r.to - n) };
      return { changes: [{ from: r.from, insert: sign }, { from: r.to, insert: sign }], range: EditorSelection.range(r.from + n, r.to + n) };
    }), { userEvent: 'input', scrollIntoView: true });
    return true;
  };
}

const LEAD = /^(\s*)(?:#{1,6} |> |[-*+] \[[ xX]\] |[-*+] |\d+[.)] )?/;
/// Gives each picked line this start, or takes it away where every line has it.
function lead(sign) {
  return v => {
    const { state } = v, lines = [];
    for (const r of state.selection.ranges) for (let p = r.from; p <= r.to;) { const l = state.doc.lineAt(p); lines.push(l); p = l.to + 1; }
    const had = l => l.text.match(LEAD)[0].slice(l.text.match(LEAD)[1].length);
    const off = lines.every(l => had(l) === sign);
    let n = 0;
    const changes = lines.map(l => { const from = l.from + l.text.match(LEAD)[1].length; n++; return { from, to: from + had(l).length, insert: off ? '' : sign === '1. ' ? n + '. ' : sign }; });
    const set = state.changes(changes);
    v.dispatch({ changes: set, selection: state.selection.map(set, 1), userEvent: 'input', scrollIntoView: true });
    return true;
  };
}

// Code. A block closes itself as it is started, so nothing after it turns into code.

/// Three marks at the start of a line.
const fence = EditorView.inputHandler.of((v, from, to, text) => {
  if (text !== '`' || from !== to || v.state.selection.ranges.length > 1) return false;
  const { doc } = v.state, l = doc.lineAt(from);
  if (from !== l.to || !/^ {0,3}``$/.test(l.text)) return false;
  const c = blockAt(v.state, from);
  if (!c) {
    v.dispatch({ changes: { from, insert: '`\n```' + (l.to === doc.length ? '\n' : '') }, selection: { anchor: from + 1 }, userEvent: 'input.type' });
    return true;
  }
  // Someone closing it themselves goes past the one that is there.
  if (!c.closed || doc.sliceString(l.to, doc.line(c.last).from).trim()) return false;
  const end = doc.line(c.last).to, on = end < doc.length;
  v.dispatch({ changes: [{ from: l.from, to: doc.line(c.last).from }, ...(on ? [] : [{ from: end, insert: '\n' }])], selection: { anchor: l.from + end - doc.line(c.last).from + 1 }, userEvent: 'input' });
  return true;
});

/// A new block, or one around the picked lines.
function code(v) {
  const { state } = v, r = state.selection.main, a = state.doc.lineAt(r.from), b = state.doc.lineAt(r.to), had = a.text.trim() !== '' || a !== b && r.from !== r.to;
  const end = b.to === state.doc.length ? '\n' : '';
  if (!r.empty) {
    const text = state.sliceDoc(a.from, b.to);
    v.dispatch({ changes: { from: a.from, to: b.to, insert: '```\n' + text + '\n```' + end }, selection: { anchor: a.from + 4 + text.length }, userEvent: 'input', scrollIntoView: true });
  } else {
    const lead = had ? '\n' : '';
    v.dispatch({ changes: { from: a.to, insert: lead + '```\n\n```' + end }, selection: { anchor: a.to + lead.length + 4 }, userEvent: 'input', scrollIntoView: true });
  }
  return true;
}
const ticks = wrap('`');
const asCode = v => { const r = v.state.selection.main; return v.state.sliceDoc(r.from, r.to).includes('\n') ? code(v) : ticks(v); };

const inBlock = f => v => { const c = within(v.state, v.state.selection.main.head); return !!c && f(v, c); };
const stepOf = (state, c) => ['javascript', 'typescript', 'html', 'css', 'json', 'yaml', 'ruby'].includes(langOf(infoOf(state.doc.line(c.first).text))) ? '  ' : '    ';
const codeKeys = {
  // The next line starts where this one does.
  enter: inBlock(v => { const r = v.state.selection.main, l = v.state.doc.lineAt(r.from); v.dispatch(v.state.replaceSelection('\n' + v.state.sliceDoc(l.from, r.from).match(/^[ \t]*/)[0]), { userEvent: 'input', scrollIntoView: true }); return true; }),
  /// Out of an empty block, which goes away.
  back: inBlock((v, c) => {
    const { doc, selection } = v.state;
    if (!selection.main.empty || !c.closed || c.last !== c.first + 2 || doc.line(c.first + 1).length) return false;
    v.dispatch({ changes: { from: doc.line(c.first).from, to: doc.line(c.last).to }, userEvent: 'delete' });
    return true;
  }),
  out: inBlock((v, c) => {
    const at = v.state.doc.line(c.last).to, on = at < v.state.doc.length;
    v.dispatch({ changes: on ? [] : { from: at, insert: c.closed ? '\n' : '\n```\n' }, selection: { anchor: at + (on || c.closed ? 1 : 5) }, userEvent: 'input', scrollIntoView: true });
    return true;
  }),
  tab: less => inBlock((v, c) => {
    const { state } = v, r = state.selection.main, step = stepOf(state, c);
    if (r.empty && !less) { v.dispatch(state.replaceSelection(step), { userEvent: 'input', scrollIntoView: true }); return true; }
    const changes = [];
    for (let i = state.doc.lineAt(r.from).number; i <= state.doc.lineAt(r.to).number; i++) {
      const l = state.doc.line(i), n = Math.min(step.length, l.text.match(/^ */)[0].length);
      if (!less) { if (l.length) changes.push({ from: l.from, insert: step }); } else if (l.text[0] === '\t') changes.push({ from: l.from, to: l.from + 1 }); else if (n) changes.push({ from: l.from, to: l.from + n });
    }
    v.dispatch({ changes, userEvent: 'input' });
    return true;
  }),
};

function link(v) {
  const r = v.state.selection.main, text = v.state.sliceDoc(r.from, r.to);
  if (text.includes('\n')) return true;
  v.dispatch({ changes: { from: r.from, to: r.to, insert: `[[${text}]]` }, selection: { anchor: r.to + (r.empty ? 2 : 4) }, userEvent: 'input' });
  return true;
}

function toggleTask(v, pos) {
  const l = v.state.doc.lineAt(pos), m = l.text.match(/^(\s*(?:[-*+]|\d+[.)]) \[)([ xX])\]/);
  if (!m) return false;
  const from = l.from + m[1].length;
  v.dispatch({ changes: { from, to: from + 1, insert: m[2] === ' ' ? 'x' : ' ' }, userEvent: 'input' });
  return true;
}

const PHOTOS = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' };
let asked = 0;
const waiting = new Map();
function addPhotos(v, files) {
  const good = [...files].filter(f => PHOTOS[f.type]);
  for (const f of good) {
    const r = new FileReader(), id = ++asked, t = v.tide;
    r.onload = () => { waiting.set(id, v); send({ kind: 'photo', vault: t.vault, title: t.title, id, type: PHOTOS[f.type], data: r.result.split(',')[1] }); };
    r.readAsDataURL(f);
  }
  return good.length > 0;
}
function pickPhoto(v) {
  const i = document.createElement('input');
  i.type = 'file'; i.accept = Object.keys(PHOTOS).join(','); i.multiple = true;
  i.onchange = () => { addPhotos(v, i.files); v.focus(); };
  i.click();
}

// Menus: links while typing [[, @ or #, and blocks after a slash.

const blocks = [
  ['Heading', 'Big title', lead('# ')], ['Subheading', 'Smaller title', lead('## ')], ['To-do', 'A box to check off', lead('- [ ] ')],
  ['List', 'Bullet points', lead('- ')], ['Numbered list', '1, 2, 3', lead('1. ')], ['Quote', 'Set words apart', lead('> ')],
  ['Divider', 'A line across', v => { const l = v.state.doc.lineAt(v.state.selection.main.head), s = (l.text.trim() ? '\n\n' : '') + '---\n'; v.dispatch({ changes: { from: l.to, insert: s }, selection: { anchor: l.to + s.length }, userEvent: 'input' }); }],
  ['Code', 'For code or commands', code], ['Photo', 'From your files', pickPhoto],
  ['Time', 'Right now', v => { const s = new Date().toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) + ' ', p = v.state.selection.main.head; v.dispatch({ changes: { from: p, insert: s }, selection: { anchor: p + s.length }, userEvent: 'input' }); }],
].map(([label, detail, run], i) => ({ label, detail, type: 'block', boost: 50 - i, apply(v, _, from, to) { v.dispatch({ changes: { from: from - 1, to }, selection: { anchor: from - 1 } }); run(v); } }));

function offerBlocks(c) {
  const m = c.matchBefore(/(?:^|\s)\/[\w-]*$/);
  return m && !inCode(c.state, c.pos) && { from: m.from + m.text.indexOf('/') + 1, options: blocks, validFor: /^[\w -]*$/ };
}
/// Languages, after the marks that start a block.
function offerLangs(c) {
  const l = c.state.doc.lineAt(c.pos), m = l.text.match(/^ {0,3}```([\w+#-]*)$/), b = m && c.pos === l.to && blockAt(c.state, c.pos);
  if (!b || b.first !== l.number) return null;
  const from = l.to - m[1].length;
  const options = LANGS.map(([id, label, more], i) => ({ label, detail: id === 'text' ? 'No colors' : '', type: 'lang', boost: -i, id, also: [id, ...more.split(' ')], apply(v) {
    const h = v.state.doc.lineAt(v.state.selection.main.head), c = blockAt(v.state, h.from), a = h.to - infoOf(h.text).length, bare = !c || c.closed && c.last === c.first + 1;
    // On to the first line of code.
    v.dispatch({ changes: { from: a, to: h.to, insert: id + (bare ? '\n' : '') }, selection: { anchor: a + id.length + 1 }, userEvent: 'input.complete' });
  } }));
  if (c.explicit) return { from, options, filter: false };
  const want = m[1].toLowerCase();
  const good = options.filter(o => o.label.toLowerCase().startsWith(want) || o.also.some(a => a.startsWith(want)));
  return good.length ? { from, options: good, filter: false } : null;
}
function offerNames(c) {
  if (inCode(c.state, c.pos)) return null;
  const page = c.matchBefore(/\[\[[^\[\]\n]*$/);
  if (page) return {
    from: page.from + 2, validFor: /^[^\[\]\n]*$/,
    options: names.filter(n => !/^[@#]/.test(n)).map((n, i) => ({ label: n, type: 'Page', boost: -i / 100, apply(v, _, from, to) {
      const end = v.state.sliceDoc(to, to + 2) === ']]' ? to + 2 : to;
      v.dispatch({ changes: { from, to: end, insert: n + ']]' }, selection: { anchor: from + n.length + 2 }, userEvent: 'input.complete' });
    } })),
  };
  const m = c.matchBefore(/(?<![\p{L}\p{N}@#])(?:@[\p{L}\p{N}_-]*|#[\p{L}\p{N}_-]+)$/u);
  return m && { from: m.from, validFor: /^[@#][\p{L}\p{N}_-]*$/u, options: names.filter(n => n[0] === m.text[0] && n !== m.text).map((n, i) => ({ label: n, type: n[0] === '@' ? 'Person' : 'Tag', boost: -i / 100, apply: n + ' ' })) };
}
/// Enter always takes a block, but takes a name only once one is picked, so it still ends a line after #tag.
const accept = always => v => {
  if (completionStatus(v.state) !== 'active') return false;
  if (!selectedCompletion(v.state)) {
    if (!always && currentCompletions(v.state)[0]?.type !== 'block') { closeCompletion(v); return false; }
    v.dispatch({ effects: setSelectedCompletion(0) });
  }
  return acceptCompletion(v);
};

// A small bar over picked words. It is built once and only moved, and waits for the mouse button to come up.
const actions = [["B", "Bold", "Ctrl+B", wrap("**"), "md-bold"], ["I", "Italic", "Ctrl+I", wrap("*"), "md-italic"], ["S", "Strike through", "", wrap("~~"), "md-strike"], ["</>", "Code", "", asCode], ["H", "Heading", "Ctrl+1", lead("# ")], ["“", "Quote", "", lead("> ")], ["[[ ]]", "Link to a page", "", link]];
// Letters take other widths once the font has loaded.
const settled = StateEffect.define();
document.fonts?.addEventListener("loadingdone", () => { for (const v of views()) { v.requestMeasure(); v.dispatch({ effects: settled.of(null) }); } });

// The typing cursor. The browser makes its own as tall as the line and offers no say in it; look.css shapes this one.
const caret = layer({
  above: true,
  class: "md-carets",
  update(u, dom) {
    // Solid while typing or moving: starting the blink over.
    if (u.docChanged || u.selectionSet) dom.style.animationName = dom.style.animationName === "blink" ? "blink2" : "blink";
    return u.docChanged || u.selectionSet || u.geometryChanged || u.transactions.some(t => t.effects.some(e => e.is(settled)));
  },
  markers: v => v.state.selection.ranges.filter(r => r.empty).flatMap(r => RectangleMarker.forRange(v, "md-caret", EditorSelection.cursor(r.head, r.assoc))),
});

const bubble = ViewPlugin.fromClass(class {
  constructor(v) {
    this.v = v;
    this.held = this.shown = false;
    this.dom = document.createElement("div");
    this.dom.className = "md-bubble";
    for (const [text, name, keys, run, c] of actions) {
      const b = document.createElement("button");
      b.type = "button"; b.textContent = text; b.dataset.tip = keys ? name + "  " + keys : name; b.setAttribute("aria-label", name); b.className = c || ""; b.tabIndex = -1;
      b.onmousedown = e => { e.preventDefault(); if (!e.button) { run(v); v.focus(); } };
      this.dom.append(b);
    }
    v.dom.append(this.dom);
    this.down = e => { if (!e.button) this.held = true; };
    this.up = () => { if (this.held) { this.held = false; this.place(); } };
    v.contentDOM.addEventListener("mousedown", this.down, true);
    addEventListener("mouseup", this.up);
    addEventListener("blur", this.up);
    this.spot = { key: this, read: () => this.find(), write: p => this.show(p) };
  }
  update(u) {
    const r = u.state.selection.main;
    if (r.empty) this.show(null);
    else if (!this.held && (u.selectionSet || u.docChanged || u.geometryChanged)) u.view.requestMeasure(this.spot);
  }
  place() { const v = this.v; if (!v.state.selection.main.empty) v.requestMeasure(this.spot); }
  find() {
    const v = this.v, r = v.state.selection.main;
    if (r.empty || this.held) return null;
    const a = v.coordsAtPos(r.from, 1), z = v.coordsAtPos(r.to, -1);
    if (!a || !z) return null;
    const box = v.dom.getBoundingClientRect(), { offsetWidth: w, offsetHeight: h } = this.dom;
    // Under the words where there is no room above them.
    const top = a.top - h - 6 > 48 ? a.top - h - 6 : z.bottom + 6;
    return { x: Math.round(Math.max(0, Math.min(a.left - box.left, box.width - w))), y: Math.round(top - box.top) };
  }
  show(p) {
    if (p) this.dom.style.transform = `translate(${p.x}px,${p.y}px)`;
    if (!!p !== this.shown) { this.shown = !!p; this.dom.classList.toggle("on", this.shown); }
  }
  destroy() { removeEventListener("mouseup", this.up); removeEventListener("blur", this.up); this.v.contentDOM.removeEventListener("mousedown", this.down, true); this.dom.remove(); }
});

const inList = f => v => /^\s*(?:[-*+]|\d+[.)]) /.test(v.state.doc.lineAt(v.state.selection.main.head).text) && f(v);
const keys = [
  { key: 'Enter', run: accept(false) }, { key: 'Tab', run: accept(true) }, { key: 'Escape', run: closeCompletion, stopPropagation: true },
  { key: 'ArrowDown', run: moveCompletionSelection(true) }, { key: 'ArrowUp', run: moveCompletionSelection(false) },
  { key: 'Enter', run: codeKeys.enter }, { key: 'Backspace', run: codeKeys.back }, { key: 'Tab', run: codeKeys.tab(false), shift: codeKeys.tab(true) }, { key: 'Mod-Enter', run: codeKeys.out },
  { key: 'Enter', run: insertNewlineContinueMarkup }, { key: 'Backspace', run: deleteMarkupBackward },
  { key: 'Tab', run: inList(indentMore), shift: inList(indentLess) },
  { key: 'Mod-b', run: wrap('**') }, { key: 'Mod-i', run: wrap('*') }, { key: 'Mod-Enter', run: v => toggleTask(v, v.state.selection.main.head) || lead('- [ ] ')(v) },
  { key: 'Mod-1', run: lead('# ') }, { key: 'Mod-2', run: lead('## ') }, { key: 'Mod-3', run: lead('### ') },
];

function follow(e, v) {
  if (!(e.ctrlKey || e.metaKey) || e.button) return false;
  const at = e.target.closest?.('[data-name],[data-url]');
  if (!at) return false;
  e.preventDefault();
  flush();
  if (at.dataset.name) send({ kind: 'open', name: at.dataset.name, slot: v.tide.slot });
  else if (/^(https?:|mailto:)/i.test(at.dataset.url)) location.href = at.dataset.url;
  return true;
}

function close(slot = 'main') {
  flush();
  const view = slots[slot];
  if (!view) return;
  left.delete(id(view));
  left.set(id(view), view.state);
  if (left.size > 20) left.delete(left.keys().next().value);
  slots[slot] = null;
  if (last === view) last = null;
  view.destroy();
}

// The same page in both places changes in both at once.
function typed(u) {
  if (!u.docChanged || u.transactions.some(tr => tr.annotation(far))) return;
  const { vault, title } = u.view.tide;
  late.set(id(u.view), { vault, title, doc: u.state.doc });
  timer ||= setTimeout(flush, 30);
  for (const v of views()) if (v !== u.view && id(v) === id(u.view)) v.dispatch({ changes: u.changes, annotations: [far.of(true), Transaction.addToHistory.of(false)] });
}

window.tide = {
  listen(to) { tell = to; early.splice(0).forEach(to); },
  open({ vault, title, text, hint, slot = 'main' }) {
    close(slot);
    const parent = document.getElementById(slot === 'main' ? 'write' : 'write-' + slot);
    if (!parent) return;
    // Where it is open already, what is there is newest.
    const twin = views().find(v => id(v) === vault + '/' + title);
    if (twin) text = twin.state.doc.toString();
    const plain = text.replace(/\r\n?/g, '\n'), old = left.get(vault + '/' + title);
    // Only if nothing else changed the page meanwhile.
    const known = old?.doc.toString() === plain ? old : null;
    const view = new EditorView({ parent, state: known || EditorState.create({ doc: text, selection: { anchor: plain.length }, extensions: [
      history(), EditorView.lineWrapping, placeholder(hint), dressed, bubble, caret, fence, focusMode.of(focusing ? lit : []),
      // Plain writing should never turn into something by accident, so drop indented code, underlined headings and HTML.
      markdown({ base: commonmarkLanguage, addKeymap: false, completeHTMLTags: false, pasteURLAsLink: true, extensions: [Strikethrough, TaskList, { remove: ['SetextHeading', 'IndentedCode', 'HTMLBlock', 'HTMLTag', 'LinkReference'] }] }),
      autocompletion({ override: [offerLangs, offerNames, offerBlocks], defaultKeymap: false, icons: false, selectOnOpen: false, interactionDelay: 0, activateOnTypingDelay: 40, maxRenderedOptions: 30, optionClass: o => o.type }),
      Prec.high(keymap.of(keys)), keymap.of([...historyKeymap, ...standardKeymap]),
      EditorView.contentAttributes.of({ 'aria-label': 'Entry', spellcheck: 'true', autocapitalize: 'sentences' }),
      EditorView.updateListener.of(typed),
      EditorView.domEventHandlers({
        blur: () => { flush(); return false; },
        focus: (e, v) => { last = v; return false; },
        mousedown: follow,
        paste: (e, v) => {
          const c = e.clipboardData;
          if (!c || c.getData('text/plain')) return false;
          const f = c.files.length ? [...c.files] : [...c.items].filter(i => i.kind === 'file').map(i => i.getAsFile()).filter(Boolean);
          if (addPhotos(v, f)) { e.preventDefault(); return true; }
          // Some systems only hand a copied picture over when asked for it this way.
          navigator.clipboard?.read?.().then(async all => {
            for (const i of all) { const type = i.types.find(t => PHOTOS[t]); if (type) addPhotos(v, [await i.getType(type)]); }
          }).catch(() => {});
          return false;
        },
        drop: (e, v) => { const f = e.dataTransfer?.files; if (f?.length && addPhotos(v, f)) { e.preventDefault(); return true; } return false; },
      }),
    ] }) });
    view.tide = { vault, title, slot };
    slots[slot] = view;
    if (known) view.dispatch({ effects: [focusMode.reconfigure(focusing ? lit : []), EditorView.scrollIntoView(known.selection.main.head)] });
    view.focus();
  },
  close,
  /// Leaves a page that is gone, wherever it is open.
  shut(vault, title) { for (const v of views()) if (id(v) === vault + '/' + title) close(v.tide.slot); },
  /// The vault has another name. Pages in it stay open, and keep what can be undone.
  moved(from, to) {
    flush();
    for (const v of views()) if (v.tide.vault === from) v.tide.vault = to;
    for (const [name, state] of [...left]) if (name.startsWith(from + '/')) { left.delete(name); left.set(to + name.slice(from.length), state); }
  },
  /// A page's text as another window has it. Only what differs changes, so the cursor stays where it was.
  sync(vault, title, text) {
    const name = vault + '/' + title, to = text.replace(/\r\n?/g, '\n');
    // Something typed here is newer.
    if (late.has(name)) return flush();
    for (const v of views().filter(v => id(v) === name)) {
      const was = v.state.doc.toString();
      if (was === to) continue;
      let a = 0, b = 0;
      const most = Math.min(was.length, to.length);
      while (a < most && was[a] === to[a]) a++;
      while (b < most - a && was[was.length - 1 - b] === to[to.length - 1 - b]) b++;
      v.dispatch({ changes: { from: a, to: was.length - b, insert: to.slice(a, to.length - b) }, annotations: [far.of(true), Transaction.addToHistory.of(false)] });
    }
  },
  focus() { (last || slots.main)?.focus(); },
  names(all) { names = all; },
  /// For the rest of the page: what was typed goes first.
  say(m) { flush(); send(m); },
  /// Puts words at the start of an empty page, or on a line of their own at the end.
  add(text, slot = 'main') {
    const view = slots[slot];
    if (!view) return;
    const { doc } = view.state, s = (doc.length ? '\n\n' : '') + text;
    view.dispatch({ changes: { from: doc.length, insert: s }, selection: { anchor: doc.length + s.length }, userEvent: 'input', scrollIntoView: true });
    view.focus();
  },
  photo(id, name, up) {
    const v = waiting.get(id);
    waiting.delete(id);
    // The page may have been left while the photo was saved.
    if (!v || !views().includes(v)) return;
    const r = v.state.selection.main, l = v.state.doc.lineAt(r.from);
    const s = (l.text.trim() ? '\n' : '') + `![](${up}photos/${name})\n`;
    v.dispatch({ changes: { from: r.from, to: r.to, insert: s }, selection: { anchor: r.from + s.length }, userEvent: 'input', scrollIntoView: true });
  },
  focusing(on) {
    focusing = on;
    const view = slots.main;
    view?.dispatch({ effects: [focusMode.reconfigure(on ? lit : []), EditorView.scrollIntoView(view.state.selection.main.head, { y: on ? 'center' : 'nearest' })] });
    view?.focus();
  },
};
