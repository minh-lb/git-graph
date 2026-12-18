// Working-tree state is separate from history so inspecting it never creates
// a fake commit node. Entry ids and line numbers are valid for one preview.
import { createDiffView } from './diff.mjs';
import { setText, rawText } from './i18n.mjs';

const $ = id => document.getElementById(id);
const groups = [
  ['staged', 'Staged'],
  ['unstaged', 'Unstaged'],
  ['untracked', 'Untracked'],
  ['conflict', 'Conflicts'],
];
const label = (tag, text, params) => {
  const node = document.createElement(tag);
  if (params) setText(node, text, params);
  else rawText(node, text);
  return node;
};
const diagnostic = error => typeof error === 'string' ? error : (error?.message ?? '');

export function installWorkingChanges({ invoke, draftKey, revision, reveal, setAppBusy, refreshHistory }) {
  const panel = $('working-panel');
  const launcher = $('working-open');
  const commitBox = $('working-message');
  const stageFile = $('working-stage-file');
  const stageLines = $('working-stage-lines');
  const commitButton = $('working-commit');
  const refresh = $('working-refresh');
  const closeButton = $('working-close');
  const discard = $('working-discard');
  const confirmDiscard = $('working-discard-confirmation');
  const keep = $('working-draft-keep');
  const discardNow = $('working-draft-discard');
  const draftStatus = $('working-draft-status');
  const cannotSave = 'Draft could not be saved on this device. Copy it before leaving.';
  let epoch = 0;
  let generation;
  let view;
  let entry;
  let patch;
  let active = false;
  let pending = false;
  let chosen = [];

  const diff = createDiffView({
    viewport: $('working-diff'),
    modeButton: $('working-diff-mode'),
    focusButton: $('working-diff-focus'),
    region: $('working-preview'),
    selectionChanged: () => {
      chosen = diff.getSelection().map(line => line.rawIndex);
      controls();
    },
  });
  const notice = (message, params) => setText($('working-status'), message, params);
  const failure = error => diagnostic(error)
    ? notice('Could not complete the Git action: {details}', { details: diagnostic(error) })
    : notice('Could not complete the Git action.');

  function loadDraft(key) {
    rawText(draftStatus, '');
    if (!key) {
      setText(draftStatus, 'This checkout does not support saving drafts on this device.');
      return '';
    }
    try { return (localStorage.getItem('git-graph.commit-draft.' + key) ?? '').slice(0, 65536); }
    catch {
      setText(draftStatus, 'The saved draft could not be read.');
      return '';
    }
  }

  function saveDraft(key, value) {
    if (!key) return !value;
    try {
      const name = 'git-graph.commit-draft.' + key;
      if (value) localStorage.setItem(name, value);
      else localStorage.removeItem(name);
      return true;
    } catch {
      return false;
    }
  }

  function controls() {
    const conflict = entry?.side === 'conflict';
    const edit = $('working-conflict-editor');
    edit.hidden = !conflict;
    edit.disabled = pending || !view || !entry;
    const count = view?.entries.filter(file => file.side === 'conflict').length ?? 0;
    const guide = $('working-conflict-guide');
    guide.hidden = !count && !view?.operation;
    if (count) setText(guide, count === 1
      ? '{count} unresolved conflict. Open the file in a text editor, resolve and save it, then stage the resolution using Git. Refresh here to verify. For deleted or non-text files, use Git or another tool.'
      : '{count} unresolved conflicts. Open the file in a text editor, resolve and save it, then stage the resolution using Git. Refresh here to verify. For deleted or non-text files, use Git or another tool.', { count });
    else if (view?.operation) setText(guide, 'Git {operation} is in progress. Finish or abort it outside Git Graph, then refresh.', { operation: view.operation });
    else rawText(guide, '');
    const actionable = entry && patch && entry.side !== 'conflict';
    const unstage = entry?.side === 'staged';
    setText(stageFile, unstage ? 'Unstage file' : 'Stage file');
    setText(stageLines, chosen.length
      ? (unstage ? 'Unstage selected lines ({count})' : 'Stage selected lines ({count})')
      : (unstage ? 'Unstage selected lines' : 'Stage selected lines'), { count: chosen.length });
    stageFile.disabled = pending || !actionable;
    stageLines.disabled = pending || !actionable || !patch?.partial || chosen.length === 0;
    commitButton.disabled = pending || !view?.can_commit || !commitBox.value.trim();
    commitBox.readOnly = pending;
    discard.disabled = pending || !commitBox.value;
    keep.disabled = discardNow.disabled = pending;
    if (pending || !commitBox.value) confirmDiscard.hidden = true;
    refresh.disabled = closeButton.disabled = pending;
    for (const button of $('working-files').querySelectorAll('button')) button.disabled = pending;
  }

  function render(next, previous) {
    generation = next.generation;
    view = next.view;
    const list = $('working-files');
    list.replaceChildren();
    entry = undefined;
    patch = undefined;
    chosen = [];
    diff.clear();
    $('working-preview').hidden = true;
    for (const [side, title] of groups) {
      const files = view.entries.filter(file => file.side === side);
      if (!files.length) continue;
      const section = document.createElement('section');
      section.append(label('h3', title + ' · {count}', { count: files.length }));
      for (const file of files) {
        const button = label('button', file.status + '  ' + file.path);
        button.type = 'button';
        button.title = file.path;
        button.addEventListener('click', () => void show(file));
        section.append(button);
      }
      list.append(section);
    }
    if (!view.entries.length) list.append(label('p', 'No uncommitted changes.', {}));
    if (previous) {
      const file = view.entries.find(candidate => candidate.path === previous.path && candidate.side === previous.side);
      if (file) void show(file);
    }
    controls();
  }

  async function show(file) {
    const run = ++epoch;
    const rev = revision();
    entry = file;
    patch = undefined;
    chosen = [];
    rawText($('working-file'), file.path);
    $('working-preview').hidden = false;
    diff.localizedMessage('Loading diff…');
    controls();
    try {
      const result = await invoke('working_diff', { revision: rev, generation, entry: file.id });
      if (!active || run !== epoch || rev !== revision()) return;
      patch = result;
      diff.show(result, { selectable: result.partial && file.side !== 'conflict' });
    } catch (error) {
      if (active && run === epoch) {
        const details = diagnostic(error);
        diff.localizedMessage(details ? 'Could not load the diff: {details}' : 'Could not load the diff.', { details });
      }
    }
    controls();
  }

  async function open() {
    const rev = revision();
    if (rev == null || pending) return;
    if (!active) {
      active = true;
      commitBox.value = loadDraft(draftKey());
      confirmDiscard.hidden = true;
      reveal();
      panel.hidden = false;
      launcher.setAttribute('aria-expanded', 'true');
      launcher.focus({ preventScroll: true });
    }
    const run = ++epoch;
    const previous = entry;
    generation = view = entry = patch = undefined;
    chosen = [];
    $('working-files').replaceChildren();
    $('working-preview').hidden = true;
    notice('Reading working changes…');
    controls();
    try {
      const next = await invoke('working_status', { revision: rev });
      if (!active || run !== epoch || rev !== revision()) return;
      notice('');
      render(next, previous);
    } catch (error) {
      if (active && run === epoch) failure(error);
    }
  }

  async function write(kind, selectedOnly = false) {
    const rev = revision();
    if (!active || pending || rev == null || generation == null) return;
    const key = draftKey();
    const message = commitBox.value;
    const previous = entry;
    const request = kind === 'stage' && patch ? {
      entry: entry.id, version: patch.version,
      lines: selectedOnly ? chosen : null,
      action: entry.side === 'staged' ? 'unstage' : 'stage',
    } : null;
    if (kind === 'stage' && (!request || (selectedOnly && !chosen.length))) return;
    if (kind === 'commit' && (!view?.can_commit || !commitBox.value.trim())) return;
    pending = true;
    const run = ++epoch;
    setAppBusy(true);
    controls();
    notice(kind === 'commit' ? 'Committing staged changes…' : 'Updating the index…');
    let commit;
    let clearFailed = false;
    try {
      const args = { revision: rev, generation };
      const result = kind === 'commit'
        ? await invoke('working_commit', { ...args, message })
        : await invoke('working_stage', { ...args, request });
      commit = result.commit;
      if (commit) clearFailed = !saveDraft(key, '');
      if (!active || run !== epoch || rev !== revision()) return;
      if (commit) commitBox.value = '';
      if (result.next) render(result.next, previous);
      else {
        generation = view = entry = patch = undefined;
        chosen = [];
      }
      notice(result.refresh_error
        ? 'Git action completed. Refresh to see the result. {details}'
        : commit ? 'Committed {commit}.' : 'Index updated.',
      { details: result.refresh_error, commit: commit?.slice(0, 8) });
    } catch (error) {
      generation = view = entry = patch = undefined;
      chosen = [];
      if (active && run === epoch) {
        const details = diagnostic(error);
        notice(details ? 'Could not complete the Git action: {details} Refresh Working Changes before trying again.'
          : 'Could not complete the Git action. Refresh Working Changes before trying again.', { details });
      }
    } finally {
      pending = false;
      setAppBusy(false);
      controls();
    }
    if (commit) await refreshHistory(commit, clearFailed);
  }

  $('working-conflict-editor').addEventListener('click', async () => {
    if (pending || entry?.side !== 'conflict' || !view || generation == null) return;
    pending = true;
    setAppBusy(true);
    controls();
    try {
      await invoke('open_conflict_editor', { revision: revision(), generation, entry: entry.id });
      notice('Editor requested. Save your changes, then refresh after staging the resolution.');
    } catch (error) {
      failure(error);
    } finally {
      pending = false;
      setAppBusy(false);
      controls();
    }
  });
  function close() {
    if (!active || pending) return;
    active = false;
    ++epoch;
    generation = view = entry = patch = undefined;
    chosen = [];
    diff.clear();
    panel.hidden = true;
    launcher.setAttribute('aria-expanded', 'false');
  }
  function dismiss() {
    if (pending) return;
    close();
    launcher.focus();
  }
  launcher.addEventListener('click', () => active ? dismiss() : void open());
  for (const region of [launcher, panel]) {
    region.addEventListener('keydown', event => {
      if (event.key !== 'Escape' || !active || pending || event.defaultPrevented || event.isComposing) return;
      event.preventDefault();
      dismiss();
    });
  }
  closeButton.addEventListener('click', dismiss);
  refresh.addEventListener('click', () => void open());
  stageFile.addEventListener('click', () => void write('stage'));
  stageLines.addEventListener('click', () => void write('stage', true));
  commitBox.addEventListener('input', () => {
    if (saveDraft(draftKey(), commitBox.value)) rawText(draftStatus, '');
    else setText(draftStatus, commitBox.value ? cannotSave : 'The saved draft could not be removed.');
    controls();
  });
  discard.addEventListener('click', () => {
    confirmDiscard.hidden = false;
    keep.focus();
  });
  keep.addEventListener('click', () => {
    confirmDiscard.hidden = true;
    discard.focus();
  });
  discardNow.addEventListener('click', () => {
    if (!saveDraft(draftKey(), '')) {
      setText(draftStatus, 'The saved draft could not be removed.');
      return;
    }
    rawText(draftStatus, '');
    commitBox.value = '';
    confirmDiscard.hidden = true;
    controls();
    commitBox.focus();
  });
  commitButton.addEventListener('click', () => void write('commit'));
  controls();

  return {
    close,
    get pending() { return pending; },
  };
}
