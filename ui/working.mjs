// Working-tree state is separate from history so inspecting it never creates
// a fake commit node. Entry ids and line numbers are valid for one preview.
import { createDiffView } from './diff.mjs';

const $ = id => document.getElementById(id);
const groups = [
  ['staged', 'Staged'],
  ['unstaged', 'Unstaged'],
  ['untracked', 'Untracked'],
  ['conflict', 'Conflicts'],
];
const label = (tag, text) => {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
};
const diagnostic = error => typeof error === 'string' ? error : (error?.message ?? 'Could not complete the Git action.');

export function installWorkingChanges({ invoke, revision, reveal, setAppBusy, refreshHistory }) {
  const panel = $('working-panel');
  const launcher = $('working-open');
  const commitBox = $('working-message');
  const stageFile = $('working-stage-file');
  const stageLines = $('working-stage-lines');
  const commitButton = $('working-commit');
  const refresh = $('working-refresh');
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
  const notice = message => { $('working-status').textContent = message; };

  function controls() {
    const conflict = entry?.side === 'conflict';
    const edit = $('working-conflict-editor');
    edit.hidden = !conflict;
    edit.disabled = pending || !view || !entry;
    const count = view?.entries.filter(file => file.side === 'conflict').length ?? 0;
    const guide = $('working-conflict-guide');
    guide.hidden = !count && !view?.operation;
    guide.textContent = count
      ? count + (count === 1 ? ' unresolved conflict. ' : ' unresolved conflicts. ')
        + 'Open the file in a text editor, resolve and save it, then stage the resolution using Git. Refresh here to verify. For deleted or non-text files, use Git or another tool.'
      : view?.operation ? 'Git ' + view.operation + ' is in progress. Finish or abort it outside Git Graph, then refresh.' : '';
    const actionable = entry && patch && entry.side !== 'conflict';
    const word = entry?.side === 'staged' ? 'Unstage' : 'Stage';
    stageFile.textContent = word + ' file';
    stageLines.textContent = word + ' selected lines' + (chosen.length ? ' (' + chosen.length + ')' : '');
    stageFile.disabled = pending || !actionable;
    stageLines.disabled = pending || !actionable || !patch?.partial || chosen.length === 0;
    commitButton.disabled = pending || !view?.can_commit || !commitBox.value.trim();
    refresh.disabled = pending;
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
      section.append(label('h3', title + ' · ' + files.length));
      for (const file of files) {
        const button = label('button', file.status + '  ' + file.path);
        button.type = 'button';
        button.title = file.path;
        button.addEventListener('click', () => void show(file));
        section.append(button);
      }
      list.append(section);
    }
    if (!view.entries.length) list.append(label('p', 'No uncommitted changes.'));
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
    $('working-file').textContent = file.path;
    $('working-preview').hidden = false;
    diff.message('Loading diff…');
    controls();
    try {
      const result = await invoke('working_diff', { revision: rev, generation, entry: file.id });
      if (!active || run !== epoch || rev !== revision()) return;
      patch = result;
      diff.show(result, { selectable: result.partial && file.side !== 'conflict' });
    } catch (error) {
      if (active && run === epoch) diff.message(diagnostic(error));
    }
    controls();
  }

  async function open() {
    const rev = revision();
    if (rev == null || pending) return;
    if (!active) {
      active = true;
      reveal();
      panel.hidden = false;
      launcher.setAttribute('aria-pressed', 'true');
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
      if (active && run === epoch) notice(diagnostic(error));
    }
  }

  async function write(kind, selectedOnly = false) {
    const rev = revision();
    if (!active || pending || rev == null || generation == null) return;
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
    try {
      const args = { revision: rev, generation };
      const result = kind === 'commit'
        ? await invoke('working_commit', { ...args, message: commitBox.value })
        : await invoke('working_stage', { ...args, request });
      if (!active || run !== epoch || rev !== revision()) return;
      commit = result.commit;
      if (commit) commitBox.value = '';
      if (result.next) render(result.next, previous);
      else {
        generation = view = entry = patch = undefined;
        chosen = [];
      }
      notice(result.refresh_error
        ? 'Git action completed. Refresh to see the result. ' + result.refresh_error
        : commit ? 'Committed ' + commit.slice(0, 8) + '.' : 'Index updated.');
    } catch (error) {
      generation = view = entry = patch = undefined;
      chosen = [];
      if (active && run === epoch) notice(diagnostic(error) + ' Refresh Working Changes before trying again.');
    } finally {
      pending = false;
      setAppBusy(false);
      controls();
    }
    if (commit) await refreshHistory(commit);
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
      notice(diagnostic(error));
    } finally {
      pending = false;
      setAppBusy(false);
      controls();
    }
  });
  launcher.addEventListener('click', () => void open());
  refresh.addEventListener('click', () => void open());
  stageFile.addEventListener('click', () => void write('stage'));
  stageLines.addEventListener('click', () => void write('stage', true));
  commitBox.addEventListener('input', controls);
  commitButton.addEventListener('click', () => void write('commit'));
  controls();

  return {
    close() {
      if (!active) return;
      active = false;
      ++epoch;
      generation = view = entry = patch = undefined;
      chosen = [];
      diff.clear();
      panel.hidden = true;
      launcher.setAttribute('aria-pressed', 'false');
    },
    get pending() { return pending; },
  };
}
