import { setText, setAttr } from './i18n.mjs';

// Parse a Git unified patch without interpreting metadata as file content.
export function parsePatch(text) {
  const raw = text.split('\n');
  if (raw.at(-1) === '') raw.pop();
  let hunk = -1, line = 0, oldLine = 0, newLine = 0, oldLeft = 0, newLeft = 0;
  const entries = [];
  raw.forEach((value, rawIndex) => {
    const header = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(value);
    if (header) {
      ++hunk;
      line = 0;
      oldLine = Number(header[1]);
      newLine = Number(header[3]);
      oldLeft = Number(header[2] ?? 1);
      newLeft = Number(header[4] ?? 1);
      entries.push({ kind: 'hunk', value, rawIndex, hunk });
      return;
    }
    const previous = entries.at(-1);
    if (value.startsWith('\\ ') && previous?.hunk === hunk && !previous.note && ['add', 'remove', 'context'].includes(previous.kind)) {
      previous.note = value;
      ++line;
      return;
    }
    const marker = value[0];
    const hasOld = (marker === ' ' || marker === '-') && oldLeft > 0;
    const hasNew = (marker === ' ' || marker === '+') && newLeft > 0;
    if (hunk < 0 || (marker === ' ' ? !hasOld || !hasNew : !hasOld && !hasNew)) {
      oldLeft = newLeft = 0;
      entries.push({ kind: 'meta', value, rawIndex });
      return;
    }
    entries.push({
      kind: marker === '+' ? 'add' : marker === '-' ? 'remove' : 'context',
      hunk, line: line++, value, rawIndex,
      oldLine: hasOld ? oldLine++ : null,
      newLine: hasNew ? newLine++ : null,
    });
    if (hasOld) --oldLeft;
    if (hasNew) --newLeft;
  });
  return entries;
}

export function splitPatch(entries) {
  const rows = [];
  for (let index = 0; index < entries.length;) {
    const row = entries[index];
    if (row.kind === 'context') {
      rows.push({ before: row, after: row });
      ++index;
    } else if (row.kind === 'add' || row.kind === 'remove') {
      const before = [], after = [];
      while (['add', 'remove'].includes(entries[index]?.kind)) {
        const next = entries[index++];
        (next.kind === 'remove' ? before : after).push(next);
      }
      for (let pair = 0; pair < Math.max(before.length, after.length); ++pair) {
        rows.push({ before: before[pair], after: after[pair] });
      }
    } else {
      rows.push({ metadata: row });
      ++index;
    }
  }
  return rows;
}

const preference = 'git-graph.diff-mode';
const node = (tag, className, value) => {
  const result = document.createElement(tag);
  if (className) result.className = className;
  if (value != null) result.textContent = value;
  return result;
};

function labelControl(button, key) {
  if (button.classList.contains('control-icon')) {
    setAttr(button, 'aria-label', key);
    setAttr(button, 'title', key);
  } else {
    setText(button, key);
  }
}

export function createDiffView({ viewport, modeButton, focusButton, region, selectionChanged }) {
  const preferred = fallback => {
    try { return localStorage.getItem(preference) === 'split' ? 'split' : 'unified'; }
    catch { return fallback; }
  };
  let mode = preferred('unified');
  let entries = [], selected = new Set(), patch = null, selectable = false;
  let frame = null, marker = null;
  const updateButtons = () => {
    if (modeButton) {
      labelControl(modeButton, 'Side by side');
      modeButton.setAttribute('aria-pressed', String(mode === 'split'));
      modeButton.disabled = !patch || patch.binary;
    }
    if (focusButton) {
      labelControl(focusButton, frame ? 'Exit full width' : 'Full width');
      focusButton.setAttribute('aria-expanded', String(Boolean(frame)));
      focusButton.disabled = !patch;
    }
  };
  const getSelection = () => entries.filter(item => selected.has(item.rawIndex));
  const hunkChanges = new Map();
  const renderLine = (entry, lineNo, inSplit) => {
    if (!entry) return node('div', 'diff-placeholder');
    const change = entry.kind === 'add' || entry.kind === 'remove';
    const canSelect = selectable && change;
    const line = node(canSelect ? 'button' : 'div', 'diff-line ' + entry.kind);
    line.dataset.rawIndex = entry.rawIndex;
    if (canSelect) {
      line.type = 'button';
      line.setAttribute('aria-pressed', String(selected.has(entry.rawIndex)));
      setAttr(line, 'aria-label', entry.kind === 'add' ? 'Added line {number}: {source}' : 'Removed line {number}: {source}',
        { number: lineNo, source: entry.value.slice(1) });
      line.addEventListener('click', () => {
        if (selected.has(entry.rawIndex)) selected.delete(entry.rawIndex);
        else selected.add(entry.rawIndex);
        line.setAttribute('aria-pressed', String(selected.has(entry.rawIndex)));
        const hunkControl = viewport.querySelector('[data-hunk-control="' + entry.hunk + '"]');
        hunkControl?.setAttribute('aria-pressed', String(hunkChanges.get(entry.hunk).every(index => selected.has(index))));
        selectionChanged?.(getSelection());
      });
    }
    if (lineNo != null) {
      const gutter = node('span', 'diff-number', lineNo);
      gutter.setAttribute('aria-hidden', 'true');
      line.append(gutter);
    }
    line.append(node('span', 'diff-code', inSplit ? entry.value.slice(1) : entry.value));
    const changes = selectable && entry.kind === 'hunk' ? hunkChanges.get(entry.hunk) : undefined;
    if (changes?.length) {
      const toggle = node('button', 'diff-hunk-select');
      setText(toggle, 'Select hunk');
      toggle.type = 'button';
      toggle.dataset.hunkControl = String(entry.hunk);
      setAttr(toggle, 'aria-label', 'Select hunk {number}', { number: entry.hunk + 1 });
      toggle.setAttribute('aria-pressed', String(changes.every(index => selected.has(index))));
      toggle.addEventListener('click', () => {
        const remove = changes.every(index => selected.has(index));
        for (const index of changes) remove ? selected.delete(index) : selected.add(index);
        render(true);
        viewport.querySelector('[data-hunk-control="' + entry.hunk + '"]')?.focus({ preventScroll: true });
        selectionChanged?.(getSelection());
      });
      line.append(toggle);
    }
    if (entry.note) line.append(node('span', 'diff-code diff-note', entry.note));
    return line;
  };
  const metadata = (message, params) => {
    const element = node('div', 'diff-metadata');
    setText(element, message, params);
    return element;
  };
  const render = (keepPosition = false) => {
    const bounds = viewport.getBoundingClientRect();
    const anchor = keepPosition && [...viewport.querySelectorAll('[data-raw-index]')]
      .find(line => line.getBoundingClientRect().bottom > bounds.top);
    const previousOffset = anchor && anchor.getBoundingClientRect().top - bounds.top;
    const fragment = document.createDocumentFragment();
    viewport.dataset.mode = mode;
    if (patch?.binary) fragment.append(metadata('Binary file; no text diff.'));
    else if (patch?.text === 'Conflicted file: resolve it externally before staging here.') {
      fragment.append(metadata('Conflicted file: resolve it externally before staging here.'));
    } else if (patch && mode === 'split') {
      for (const row of splitPatch(entries)) {
        if (row.metadata) fragment.append(renderLine(row.metadata, null, false));
        else {
          const pair = node('div', 'diff-pair');
          pair.append(renderLine(row.before, row.before?.oldLine, true), renderLine(row.after, row.after?.newLine, true));
          fragment.append(pair);
        }
      }
    } else {
      for (const line of entries) fragment.append(renderLine(line, line.newLine ?? line.oldLine, false));
    }
    if (patch?.truncated) fragment.append(metadata('Diff truncated at the display limit.'));
    viewport.replaceChildren(fragment);
    if (anchor) {
      const next = viewport.querySelector(`[data-raw-index="${anchor.dataset.rawIndex}"]`);
      if (next) viewport.scrollTop += next.getBoundingClientRect().top - viewport.getBoundingClientRect().top - previousOffset;
    } else {
      viewport.scrollTop = viewport.scrollLeft = 0;
    }
    updateButtons();
  };
  const exitFocus = ({ restoreFocus = true } = {}) => {
    if (!frame) return;
    const offset = viewport.scrollTop;
    marker.replaceWith(region);
    frame.close();
    frame.remove();
    frame = marker = null;
    viewport.scrollTop = offset;
    updateButtons();
    if (restoreFocus) focusButton?.focus({ preventScroll: true });
  };
  focusButton?.addEventListener('click', () => {
    if (frame) { exitFocus(); return; }
    if (!region || !patch) return;
    const offset = viewport.scrollTop;
    marker = document.createComment('file diff');
    region.before(marker);
    frame = node('dialog', 'diff-focus');
    setAttr(frame, 'aria-label', 'Full-width file diff');
    frame.append(region);
    document.body.append(frame);
    frame.addEventListener('cancel', event => { event.preventDefault(); exitFocus(); });
    frame.showModal();
    viewport.scrollTop = offset;
    updateButtons();
    focusButton.focus({ preventScroll: true });
  });
  modeButton?.addEventListener('click', () => {
    mode = mode === 'unified' ? 'split' : 'unified';
    try { localStorage.setItem(preference, mode); } catch {}
    render(true);
  });
  updateButtons();
  const reset = () => {
    patch = null;
    entries = [];
    hunkChanges.clear();
    selected = new Set();
    selectable = false;
    exitFocus({ restoreFocus: false });
    updateButtons();
  };
  return {
    show(next, options = {}) {
      mode = preferred(mode);
      patch = next;
      entries = next.binary ? [] : parsePatch(next.text ?? '');
      hunkChanges.clear();
      for (const entry of entries) {
        if (!['add', 'remove'].includes(entry.kind)) continue;
        if (!hunkChanges.has(entry.hunk)) hunkChanges.set(entry.hunk, []);
        hunkChanges.get(entry.hunk).push(entry.rawIndex);
      }
      selected = new Set();
      selectable = Boolean(options.selectable && !next.binary && !next.truncated);
      render();
      selectionChanged?.(getSelection());
    },
    message(text) {
      reset();
      viewport.replaceChildren(node('div', 'diff-metadata', text));
      selectionChanged?.(getSelection());
    },
    localizedMessage(text, params) {
      reset();
      viewport.replaceChildren(metadata(text, params));
      selectionChanged?.(getSelection());
    },
    clear() {
      reset();
      viewport.replaceChildren();
      selectionChanged?.(getSelection());
    },
    getSelection,
  };
}
