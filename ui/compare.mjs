import { setText, setAttr, rawText } from './i18n.mjs';
import { createDiffView } from './diff.mjs';

const $ = id => document.getElementById(id);
const node = (tag, text) => {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  return element;
};
const statusLabel = {
  A: 'Added file: {path}', D: 'Deleted file: {path}', M: 'Modified file: {path}',
  R: 'Renamed file: {path}', C: 'Copied file: {path}', T: 'Changed file type: {path}',
};
const errorText = error => typeof error === 'string' ? error : error?.message ?? '';

const translated = (tag, key) => {
  const element = node(tag);
  setText(element, key);
  return element;
};

export function installCompare({ invoke, snapshot }) {
  const dialog = $('compare-dialog');
  const form = $('compare-form');
  const status = $('compare-status');
  const diff = createDiffView({
    viewport: $('compare-diff'),
    region: $('compare-preview'),
    modeButton: $('compare-diff-mode'),
    focusButton: $('compare-diff-focus'),
  });
  let comparisonRun = 0;
  let diffRun = 0;
  let revision;

  function invalidate() {
    ++comparisonRun;
    ++diffRun;
    $('compare-results').hidden = true;
    diff.clear();
  }
  $('compare-open').addEventListener('click', () => {
    const current = snapshot();
    if (!current) return;
    invalidate();
    revision = current.revision;
    const options = () => current.view.refs.flatMap((ref, index) => {
      if (ref.kind !== 'branch' && ref.kind !== 'remote') return [];
      const option = node('option', ref.name);
      option.value = String(index);
      return [option];
    });
    $('compare-base').replaceChildren(...options());
    $('compare-target').replaceChildren(...options());
    const base = current.view.refs.findIndex(ref => ref.kind === 'branch' && ref.name === current.view.head);
    if (base >= 0) $('compare-base').value = String(base);
    if (current.selection.kind === 'branch') $('compare-target').value = String(current.selection.index);
    else if ($('compare-target').options.length > 1) $('compare-target').selectedIndex = $('compare-base').selectedIndex === 0 ? 1 : 0;
    $('compare-submit').disabled = !$('compare-base').options.length;
    if (!$('compare-base').options.length) setText(status, 'There are no branches to compare.');
    else rawText(status, '');
    dialog.showModal();
  });
  $('compare-close').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', invalidate);
  for (const select of [$('compare-base'), $('compare-target')]) {
    select.addEventListener('change', () => { invalidate(); rawText(status, ''); });
  }

  const showCommits = (element, commits, truncated) => {
    element.replaceChildren(...commits.map(commit => node('li', commit.id.slice(0, 8) + ' · ' + commit.subject)));
    if (truncated) element.append(translated('li', 'More commits omitted.'));
    else if (!commits.length) element.append(translated('li', 'No unique commits.'));
  };

  form.addEventListener('submit', async event => {
    event.preventDefault();
    if ($('compare-base').value === '' || $('compare-target').value === '') return;
    invalidate();
    const run = comparisonRun;
    const baseIndex = Number($('compare-base').value);
    const compareIndex = Number($('compare-target').value);
    setText(status, 'Comparing branches…');
    try {
      const { generation, comparison: result } = await invoke('compare_branches', { revision, baseIndex, compareIndex });
      if (!dialog.open || run !== comparisonRun || revision !== snapshot()?.revision) return;
      setText(status, 'Merge base: {sha}', { sha: result.merge_base.slice(0, 8) });
      $('compare-results').hidden = false;
      showCommits($('compare-base-only'), result.base_only, result.base_truncated);
      showCommits($('compare-target-only'), result.compare_only, result.compare_truncated);
      const files = $('compare-files');
      files.replaceChildren();
      diff.localizedMessage('Select a file to see its changes from the merge base.');
      result.files.forEach((file, fileIndex) => {
        const button = node('button', file.status + ' · ' + file.path);
        button.type = 'button';
        setAttr(button, 'aria-label', statusLabel[file.status[0]] ?? 'Changed file: {path}', { path: file.path });
        button.title = file.old ? file.old + ' → ' + file.path : file.path;
        button.addEventListener('click', async () => {
          const seq = ++diffRun;
          diff.localizedMessage('Loading diff…');
          try {
            const patch = await invoke('comparison_patch', { revision, generation, fileIndex });
            if (dialog.open && run === comparisonRun && seq === diffRun && revision === snapshot()?.revision) diff.show(patch);
          } catch (error) {
            if (dialog.open && seq === diffRun) diff.localizedMessage('Could not load diff: {detail}', { detail: errorText(error) });
          }
        });
        files.append(button);
      });
      if (result.files_truncated) files.append(translated('p', 'More changed files omitted.'));
      else if (!result.files.length) files.append(translated('p', 'No changed files.'));
    } catch (error) {
      if (dialog.open && run === comparisonRun) setText(status, 'Could not compare branches: {detail}', { detail: errorText(error) });
    }
  });
}
