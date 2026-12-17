import { createDiffView } from './diff.mjs';

const $ = id => document.getElementById(id);
const node = (tag, text) => {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  return element;
};
const errorText = error => typeof error === 'string' ? error : error?.message ?? 'Could not compare branches.';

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
    status.textContent = !$('compare-base').options.length ? 'There are no branches to compare.' : '';
    dialog.showModal();
  });
  $('compare-close').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', invalidate);
  for (const select of [$('compare-base'), $('compare-target')]) {
    select.addEventListener('change', () => { invalidate(); status.textContent = ''; });
  }

  const showCommits = (element, commits, truncated) => {
    element.replaceChildren(...commits.map(commit => node('li', commit.id.slice(0, 8) + ' · ' + commit.subject)));
    if (truncated) element.append(node('li', 'More commits omitted.'));
    else if (!commits.length) element.append(node('li', 'No unique commits.'));
  };

  form.addEventListener('submit', async event => {
    event.preventDefault();
    if ($('compare-base').value === '' || $('compare-target').value === '') return;
    invalidate();
    const run = comparisonRun;
    const baseIndex = Number($('compare-base').value);
    const compareIndex = Number($('compare-target').value);
    status.textContent = 'Comparing branches…';
    try {
      const { generation, comparison: result } = await invoke('compare_branches', { revision, baseIndex, compareIndex });
      if (!dialog.open || run !== comparisonRun || revision !== snapshot()?.revision) return;
      status.textContent = 'Merge base: ' + result.merge_base.slice(0, 8);
      $('compare-results').hidden = false;
      showCommits($('compare-base-only'), result.base_only, result.base_truncated);
      showCommits($('compare-target-only'), result.compare_only, result.compare_truncated);
      const files = $('compare-files');
      files.replaceChildren();
      diff.message('Select a file to see its changes from the merge base.');
      result.files.forEach((file, fileIndex) => {
        const button = node('button', file.status + ' · ' + file.path);
        button.type = 'button';
        button.title = file.old ? file.old + ' → ' + file.path : file.path;
        button.addEventListener('click', async () => {
          const seq = ++diffRun;
          diff.message('Loading diff…');
          try {
            const patch = await invoke('comparison_patch', { revision, generation, fileIndex });
            if (dialog.open && run === comparisonRun && seq === diffRun && revision === snapshot()?.revision) diff.show(patch);
          } catch (error) {
            if (dialog.open && seq === diffRun) diff.message(errorText(error));
          }
        });
        files.append(button);
      });
      if (result.files_truncated) files.append(node('p', 'More changed files omitted.'));
      else if (!result.files.length) files.append(node('p', 'No changed files.'));
    } catch (error) {
      if (dialog.open && run === comparisonRun) status.textContent = errorText(error);
    }
  });
}
