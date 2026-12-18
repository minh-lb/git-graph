import { setText, rawText } from './i18n.mjs';
const $ = id => document.getElementById(id);
const make = (tag, text) => {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  return element;
};
const diagnostic = error => typeof error === 'string' ? error : error?.message ?? '';

const part = (key, params, tag = 'span') => {
  const element = make(tag);
  setText(element, key, params);
  return element;
};
const progress = { fetch: 'Running Git fetch on origin…', pull: 'Running Git pull on origin…', push: 'Running Git push on origin…' };
const finished = { fetch: 'Git fetch finished.', pull: 'Git pull finished.', push: 'Git push finished.' };

export function installSync({ invoke, snapshot, refreshGraph }) {
  const dialog = $('sync-dialog');
  const status = $('sync-result');
  const checked = () => [...$('cleanup-list').querySelectorAll('input:checked')].map(box => box.value);
  let current;
  let running = false;
  let previewReady = false;

  function controls() {
    $('sync-close').disabled = running;
    $('sync-fetch').disabled = running;
    $('sync-pull').disabled = running || !current?.summary.upstream || current.summary.dirty;
    $('sync-push').disabled = running || !current?.summary.branch;
    $('sync-new-branch').hidden = Boolean(current?.summary.upstream);
    $('cleanup-preview').disabled = running || !current?.fetched_at || !$('cleanup-base').value;
    $('cleanup-delete').disabled = running || !previewReady || !$('cleanup-confirm').checked || !checked().length;
    for (const input of $('cleanup-list').querySelectorAll('input')) input.disabled = running;
    $('cleanup-confirm').disabled = running || !previewReady;
    $('cleanup-base').disabled = running;
  }

  function clearPreview() {
    previewReady = false;
    $('cleanup-confirm').checked = false;
    $('cleanup-list').replaceChildren();
  }

  function show(view) {
    current = view;
    if (!view) {
      setText($('sync-summary'), 'Status unavailable.');
    } else {
      const { summary: s, fetched_at: date } = view;
      const counts = s.ahead == null || s.behind == null ? '' : ' · ↑ ' + s.ahead + ' · ↓ ' + s.behind;
      const summary = $('sync-summary');
      rawText(summary, '');
      const dateTime = date ? new Date(date * 1000) : null;
      summary.append(s.branch ?? part('Detached HEAD'), ' · ', s.upstream ?? part('No upstream'));
      if (s.upstream_gone) summary.append(' ', part('(gone)'));
      summary.append(counts);
      if (s.dirty) summary.append(' · ', part('Uncommitted changes'));
      summary.append(' · ', part('Last fetch:'), ' ', dateTime ? dateTime.toLocaleString() : part('not in this session'));
    }
    controls();
  }

  async function operation(body) {
    if (running) return;
    running = true;
    controls();
    try { await body(); }
    catch (error) { setText(status, 'Git action failed: {detail}', { detail: diagnostic(error) }); }
    finally { running = false; controls(); }
  }

  $('sync-open').addEventListener('click', () => {
    const active = snapshot();
    if (!active || running) return;
    const list = $('cleanup-base');
    list.replaceChildren(part('Select merge base branch', undefined, 'option'));
    list.options[0].value = '';
    for (const ref of active.view.refs.filter(ref => ref.kind === 'branch')) {
      const option = make('option', ref.name);
      option.value = ref.name;
      list.append(option);
    }
    const defaultBase = [...list.options].find(o => ['main', 'master'].includes(o.value));
    if (defaultBase) list.value = defaultBase.value;
    clearPreview();
    $('sync-new-branch').value = '';
    setText(status, 'Reading Git status…');
    show(undefined);
    dialog.showModal();
    void operation(async () => {
      show(await invoke('sync_status', { revision: active.revision }));
      rawText(status, '');
    });
  });
  dialog.addEventListener('cancel', event => { if (running) event.preventDefault(); });
  $('sync-close').addEventListener('click', () => dialog.close());
  for (const action of ['fetch', 'pull', 'push']) {
    $('sync-' + action).addEventListener('click', () => void operation(async () => {
      clearPreview();
      const request = { action };
      if (action === 'push') {
        const name = $('sync-new-branch').value.trim();
        if (!current?.summary.upstream && !name) {
          setText(status, 'Enter the new branch name on origin explicitly before pushing.');
          return;
        }
        request.new_branch = current?.summary.upstream ? null : name;
      }
      setText(status, progress[action]);
      let result;
      try {
        result = await invoke('synchronize', { revision: snapshot().revision, generation: current?.generation, request });
      } catch (error) {
        try { show(await invoke('sync_status', { revision: snapshot().revision })); }
        catch { show(undefined); }
        throw error;
      }
      show(result.view);
      const updated = await refreshGraph();
      if (updated && result.view) {
        try { show(await invoke('sync_status', { revision: snapshot().revision })); }
        catch { show(undefined); }
      }
      rawText(status, '');
      status.append(result.operation_error
        ? part('Fetched origin; pull did not change the checkout. {detail}', { detail: result.operation_error })
        : part(finished[action]));
      if (result.refresh_error) status.append(' ', part('Status refresh failed: {detail}', { detail: result.refresh_error }));
      if (!updated) status.append(' ', part('Select Reload to update history.'));
    }));
  }

  $('cleanup-base').addEventListener('change', () => { clearPreview(); controls(); });
  $('cleanup-confirm').addEventListener('change', controls);
  $('cleanup-preview').addEventListener('click', () => void operation(async () => {
    clearPreview();
    const candidates = await invoke('preview_cleanup', { revision: snapshot().revision, base: $('cleanup-base').value });
    if (!candidates.length) {
      setText(status, 'No tracked, merged branches are eligible for cleanup.');
      return;
    }
    for (const branch of candidates) {
      const label = make('label');
      const check = make('input');
      check.type = 'checkbox';
      check.value = branch.name;
      check.addEventListener('change', controls);
      label.append(check, part(' {branch} ({upstream} gone)', { branch: branch.name, upstream: branch.upstream }));
      $('cleanup-list').append(label);
    }
    previewReady = true;
    setText(status, 'Select local branches to delete. No branch is preselected.');
  }));
  $('cleanup-delete').addEventListener('click', () => void operation(async () => {
    const names = checked();
    const confirmed = $('cleanup-confirm').checked;
    clearPreview();
    const result = await invoke('delete_cleanup', { revision: snapshot().revision, selected: names, confirmed });
    await refreshGraph();
    rawText(status, '');
    result.forEach((branch, index) => {
      if (index) status.append('\n');
      status.append(part(branch.deleted ? 'Deleted {branch}'
        : branch.error ? 'Kept {branch}: {detail}' : 'Kept {branch}: not eligible',
      { branch: branch.name, detail: branch.error }));
    });
  }));
}
