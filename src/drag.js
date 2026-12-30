// Dragging: tabs into another order, and notes and folders into folders. Rust hears only where something was let go.
// A note let go over the page opens on the right. `data-open` is the note for that.
// `data-home` is the folder a thing is in, and `data-into` the folder that takes what is dropped there.
(() => {
  // With no title bar, the empty parts of the top row stand in for one.
  addEventListener('mousedown', e => {
    if (e.button || !document.querySelector('.app.bare') || e.target.closest('button,input,a,[data-tab]')) return;
    if (!e.target.closest('.tabs,.head,.frame,.strip') && !(e.target.classList.contains('side') && e.clientY < 16)) return;
    e.preventDefault();
    tide.say({ kind: 'window', act: e.detail > 1 ? 'size' : 'drag' });
  });

  // The mouse's own back button.
  addEventListener('mouseup', e => { if (e.button === 3) { e.preventDefault(); tide.say({ kind: 'back' }); } });

  let held = null;
  const all = (q, el = document) => [...el.querySelectorAll(q)];
  addEventListener('dragstart', e => { if (e.target.closest?.('[data-tab],[data-note],[data-folder],[data-open]')) e.preventDefault(); });
  addEventListener('pointerdown', e => {
    if (e.button || e.pointerType === 'touch' || e.target.closest('.shut,.chev,input')) return;
    const el = e.target.closest('[data-tab],[data-note],[data-folder],[data-open]');
    if (el) held = { el, x: e.clientX, y: e.clientY, tab: el.dataset.tab, note: el.dataset.note, open: el.dataset.open ?? el.dataset.note, folder: el.dataset.folder, home: el.dataset.home || '' };
  }, true);
  addEventListener('pointermove', e => {
    if (!held) return;
    if (!e.buttons) return end(false);
    if (!held.on) {
      if (Math.hypot(e.clientX - held.x, e.clientY - held.y) < 6) return;
      held.on = true;
      document.body.classList.add('carrying');
      if (held.tab !== undefined) lineUp();
      scroll();
    }
    held.at = [e.clientX, e.clientY];
    const bar = held.tabs && held.bar.getBoundingClientRect();
    // A tab slides along the bar, and a note pulled out of it can go into a folder.
    if (bar && (held.open === undefined || e.clientY < bar.bottom + 24 && e.clientX > bar.left)) { put(); slide(); } else { settle(); carry(); }
  }, true);
  addEventListener('pointerup', () => { if (held) end(held.on); }, true);
  addEventListener('pointercancel', () => end(false));
  addEventListener('blur', () => end(false));
  addEventListener('keydown', e => { if (held?.on && e.key === 'Escape') { e.stopPropagation(); end(false); } }, true);

  function lineUp() {
    held.bar = held.el.closest('.tabs');
    held.tabs = all('.tab', held.bar);
    held.boxes = held.tabs.map(t => t.getBoundingClientRect());
    held.i = held.to = held.tabs.indexOf(held.el);
    held.bar.classList.add('sorting');
    held.el.classList.add('held');
  }
  function slide() {
    const { boxes, tabs, i } = held, me = boxes[i], middle = r => r.left + r.width / 2;
    const dx = Math.min(boxes.at(-1).right - me.right, Math.max(boxes[0].left - me.left, held.at[0] - held.x));
    held.to = boxes.filter((r, j) => j !== i && (j < i ? middle(r) < me.left + dx : middle(r) < me.right + dx)).length;
    const step = me.width + 4;
    tabs.forEach((t, j) => { t.style.transform = `translateX(${j === i ? dx : j > i && j <= held.to ? -step : j < i && j >= held.to ? step : 0}px)`; });
  }
  function settle() {
    if (!held.tabs) return;
    held.to = held.i;
    held.tabs.forEach(t => { t.style.transform = ''; });
  }

  function carry() {
    if (!held.ghost) {
      held.ghost = document.querySelector('.app').appendChild(Object.assign(document.createElement('div'), { className: 'ghost', textContent: held.el.querySelector('.name')?.textContent || (held.open ?? held.folder.split('/').pop()) }));
    }
    const [x, y] = held.at;
    held.ghost.style.transform = `translate(${x + 12}px,${y + 8}px)`;
    const under = document.elementFromPoint(x, y), spot = held.note === undefined && held.folder === undefined ? null : under?.closest('[data-into]');
    // Over the page a note goes beside it, unless it was picked up there.
    const page = held.open !== undefined && !held.el.closest('.halves') && under?.closest('.halves');
    if (page && !held.half) held.half = document.querySelector('.app').appendChild(Object.assign(document.createElement('div'), { className: 'half' }));
    if (page) place(page); else { held.half?.remove(); held.half = null; }
    let onto = null, into = spot?.dataset.into;
    // The sidebar takes things out of folders, from the list of notes down.
    const list = document.querySelector('.list'), over = !spot?.classList.contains('side') || y >= list.getBoundingClientRect().top;
    if (spot && over && into !== held.home && into !== held.folder && !(held.folder && into.startsWith(held.folder + '/')))
      onto = into ? document.querySelector(`.list .dir[data-into="${CSS.escape(into)}"]`) || spot : list;
    else if (held.note !== undefined && held.tab === undefined) onto = under?.closest('.tabs');
    if (onto === held.onto) return;
    held.onto?.classList.remove('onto');
    onto?.classList.add('onto');
    clearTimeout(held.wait);
    Object.assign(held, { onto, into: onto && !onto.classList.contains('tabs') ? into : undefined });
    // Resting on a closed folder opens it.
    held.wait = onto && setTimeout(() => onto.querySelector(':scope > .chev[aria-expanded=false]')?.click(), 650);
  }
  // Marks where the note would open.
  function place(page) {
    const all = page.getBoundingClientRect(), there = page.querySelector(':scope > .right')?.getBoundingClientRect();
    const part = parseFloat(getComputedStyle(page).getPropertyValue('--split')) / 100 || .5, low = innerWidth <= 760;
    const box = there || (low ? new DOMRect(all.left, all.top + all.height / 2, all.width, all.height / 2) : new DOMRect(all.right - all.width * part, all.top, all.width * part, all.height));
    Object.assign(held.half.style, { left: box.left + 8 + 'px', top: box.top + 6 + 'px', width: box.width - 16 + 'px', height: box.height - 14 + 'px' });
  }
  function put() {
    held.ghost?.remove();
    held.half?.remove();
    held.half = null;
    held.onto?.classList.remove('onto');
    clearTimeout(held.wait);
    held.ghost = held.onto = null;
    held.into = undefined;
  }
  function scroll() {
    if (!held) return;
    const list = document.querySelector('.list'), r = list?.getBoundingClientRect();
    if (held.ghost && r && held.at[0] < r.right) list.scrollTop += held.at[1] < r.top + 24 ? -5 : held.at[1] > r.bottom - 24 ? 5 : 0;
    requestAnimationFrame(scroll);
  }

  function end(done) {
    if (!held) return;
    const h = held, { into, onto } = h, beside = done && h.on && h.half;
    if (h.on) {
      put();
      document.body.classList.remove('carrying');
      // Letting go is not a click.
      const quiet = e => { e.stopPropagation(); e.preventDefault(); };
      addEventListener('click', quiet, true);
      setTimeout(() => removeEventListener('click', quiet, true), 60);
    }
    held = null;
    if (h.tabs) {
      const moved = done && h.to !== h.i, still = () => {
        watch.disconnect();
        h.bar.classList.remove('sorting');
        h.el.classList.remove('held');
        h.tabs.forEach(t => { t.style.transform = ''; });
      };
      // Keep the tabs where they were let go until Rust has put them there for real.
      const watch = new MutationObserver(still);
      if (moved) {
        watch.observe(h.bar, { subtree: true, childList: true, characterData: true });
        setTimeout(still, 250);
        return tide.say({ kind: 'tab', from: h.i, to: h.to });
      }
      still();
    }
    if (beside) return tide.say({ kind: 'beside', name: h.open, tab: h.tab === undefined ? null : +h.tab });
    if (!done || !h.on || !onto) return;
    if (into === undefined) tide.say({ kind: 'open tab', name: h.note });
    else tide.say(h.note !== undefined ? { kind: 'move note', name: h.note, into } : { kind: 'move folder', name: h.folder, into });
  }
})();
