import { t, setText, setAttr, rawText } from './i18n.mjs';
import { matches, nextMatch, graphStrokes, graphParts } from './model.mjs';
import { installWorkingChanges } from './working.mjs';
import { installCompare } from './compare.mjs';
import { installSync } from './sync.mjs';
import { createDiffView } from './diff.mjs';

const $ = id => document.getElementById(id);
const detailRow = $('commit-detail-row');
const patchDialog = $('diff-dialog');
const commitDiff = createDiffView({ viewport: $('patch'), modeButton: $('diff-mode') });
const invoke = (command, args) => {
  const bridge = window.__TAURI__?.core;
  if (!bridge) return Promise.reject(new Error(t('Open Git Graph as a desktop app to access a repository.')));
  return bridge.invoke(command, args);
};
const el = (tag, value, cls) => {
  const node = document.createElement(tag);
  if (value != null) node.textContent = value;
  if (cls) node.className = cls;
  return node;
};
const svg = (tag, attributes) => {
  const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  return node;
};
const errorText = error => typeof error === 'string' ? error : error?.message ?? t('Unexpected error');
let snapshot, busy = false, selected = -1, detailTicket = 0, patchTicket = 0;
let rows = [], hits = [], labels = new Map();
let expanded = false;
let refreshNeeded = false;
let retry = null;
let saveTimer;
let restoring = false;
let savedFilter = ['', '', ''];
const unavailableRecent = new Set();
const collapsedRefGroups = new Set();

let feedbackKey;
function feedback(text, params, raw = false) {
  feedbackKey = raw ? undefined : text;
  for (const [id, active] of [['welcome-status', !snapshot], ['notice', Boolean(snapshot)]]) {
    if (!active || raw || !text) rawText($(id), active ? text : '');
    else setText($(id), text, params);
  }
  $('notice').hidden = !snapshot || !text;
}

function setBusy(value) {
  busy = value;
  for (const btn of [$('open'), $('start'), ...$('refs').querySelectorAll('button'), ...$('recent-list').querySelectorAll('button')]) btn.disabled = value;
  $('reload').disabled = value || !snapshot;
  $('toggle-refs').disabled = !snapshot;
  $('branch-scope').disabled = $('include-origin').disabled = $('scope-find').disabled = $('scope-query').disabled = value || !snapshot;
  $('manage-branches').disabled = value || !snapshot || refreshNeeded;
  $('working-open').disabled = $('compare-open').disabled = $('sync-open').disabled = $('load-older').disabled = value || !snapshot;
  $('history-scroll').setAttribute('aria-busy', value ? 'true' : 'false');
}

function loadPreferences(id) {
  if (!Number.isInteger(id)) return null;
  try { return JSON.parse(localStorage.getItem('git-graph.workspace.' + id)); }
  catch { return null; }
}

function persistWorkspace() {
  if (restoring || !Number.isInteger(snapshot?.repo_id)) return;
  const { selection, view } = snapshot;
  const ref = selection.kind === 'branch' ? view.refs[selection.index] : undefined;
  const scroll = $('history-scroll');
  try {
    localStorage.setItem('git-graph.workspace.' + snapshot.repo_id, JSON.stringify({
      kind: selection.kind, branch: ref?.name, refKind: ref?.kind, includeOrigin: view.include_origin,
      commit: view.commits[selected]?.id, top: scroll.scrollTop, left: scroll.scrollLeft,
      hideRefs: $('refs-panel').hidden, expanded, panelWidths, theme: document.documentElement.dataset.theme,
      collapsedRefGroups: [...collapsedRefGroups],
    }));
  } catch { /* Browsing does not require storage. */ }
}

const workspace = $('workspace');
const panelConfigs = [
  { key: 'refs', panel: 'refs-panel', toolbar: 'toggle-refs', min: 122, limit: .28, direction: 1 },
];
const panelWidths = {};

function setPanelHidden(key, hidden) {
  const config = panelConfigs.find(panel => panel.key === key);
  const handle = $('resize-' + key);
  if (hidden) config.cancelDrag?.();
  $(config.panel).hidden = handle.hidden = hidden;
  workspace.classList.toggle('hide-' + key, hidden);
  $(config.toolbar).setAttribute('aria-pressed', String(!hidden));
}

function setPanelWidth(key, width) {
  const valid = Number.isFinite(width) && width > 0;
  panelWidths[key] = valid ? width : undefined;
  if (valid) workspace.style.setProperty('--' + key + '-custom', width + 'px');
  else workspace.style.removeProperty('--' + key + '-custom');
}

function applyPanels(prefs) {
  collapsedRefGroups.clear();
  if (Array.isArray(prefs?.collapsedRefGroups)) {
    for (const kind of prefs.collapsedRefGroups) {
      if (['branch', 'remote', 'tag'].includes(kind)) collapsedRefGroups.add(kind);
    }
  }
  setPanelHidden('refs', prefs?.hideRefs === true);
  setPanelWidth('refs', prefs?.panelWidths?.refs);
}

async function restoreScope(prefs) {
  if (!prefs) return '';
  try {
    if (prefs.includeOrigin) {
      snapshot = await invoke('load_history', { revision: snapshot.revision, selection: { kind: 'origin', include: true } });
    }
    let selection;
    if (prefs.kind === 'head') selection = { kind: 'head' };
    if (prefs.kind === 'branch') {
      const indexes = snapshot.view.refs
        .map((ref, index) => ref.name === prefs.branch && ref.kind === prefs.refKind ? index : -1)
        .filter(index => index !== -1);
      if (indexes.length !== 1) return 'The saved branch is no longer available. Showing all branches.';
      selection = { kind: 'branch', index: indexes[0] };
    }
    if (selection) snapshot = await invoke('load_history', { revision: snapshot.revision, selection });
    return '';
  } catch {
    return 'Could not restore the previous view. Showing the available history.';
  }
}

function setRetry(task) {
  retry = task;
  $('retry-load').hidden = !task;
}

$('retry-load').addEventListener('click', () => { if (!busy) void retry?.(); });
$('history-scroll').addEventListener('scroll', () => {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(persistWorkspace, 180);
});
window.addEventListener('pagehide', persistWorkspace);

async function renderRecentRepositories() {
  if (!window.__TAURI__?.core || snapshot) return;
  const recent = await invoke('recent_repositories').catch(() => []);
  if (snapshot) return;
  const list = $('recent-list');
  list.replaceChildren();
  $('recent-section').hidden = !Array.isArray(recent) || !recent.length;
  if (!Array.isArray(recent)) return;
  for (const repo of recent) {
    const item = el('li', null, 'recent-item');
    const caption = el('div', null, 'recent-caption');
    const name = el('strong', repo.name);
    const path = el('span', repo.path, 'recent-path');
    path.title = repo.path;
    caption.append(name, path);
    const unavailable = repo.missing || unavailableRecent.has(repo.id);
    if (unavailable) {
      const status = el('span', null, 'recent-missing');
      setText(status, repo.missing ? 'Folder not found' : 'Open failed');
      caption.append(status);
    }
    const openRepo = el('button', null, 'recent-open');
    setText(openRepo, unavailable ? 'Locate…' : 'Open');
    setAttr(openRepo, 'aria-label', unavailable ? 'Locate {path}' : 'Open {path}', { path: repo.path });
    openRepo.addEventListener('click', async () => {
      const command = unavailable ? 'open_repository' : 'open_recent_repository';
      const args = unavailable ? { replaceRecent: repo.id } : { id: repo.id };
      if (!(await switchView(() => invoke(command, args), { newRepo: true }))) {
        if (!unavailable) unavailableRecent.add(repo.id);
        await renderRecentRepositories();
      } else unavailableRecent.delete(repo.id);
    });
    const pin = el('button');
    setText(pin, repo.pinned ? 'Unpin' : 'Pin');
    setAttr(pin, 'aria-label', repo.pinned ? 'Unpin {path}' : 'Pin {path}', { path: repo.path });
    pin.addEventListener('click', () => void editRecent(repo.id, !repo.pinned));
    const forget = el('button');
    setText(forget, 'Forget');
    setAttr(forget, 'aria-label', 'Forget {path}', { path: repo.path });
    forget.addEventListener('click', () => void editRecent(repo.id, null));
    item.append(caption, openRepo, pin, forget);
    list.append(item);
  }
}

async function editRecent(id, pinned) {
  if (busy) return;
  setBusy(true);
  try {
    await invoke('edit_recent_repository', { id, pinned });
    if (pinned === null) {
      try { localStorage.removeItem('git-graph.workspace.' + id); } catch { /* Optional view state. */ }
    }
    feedback('');
    await renderRecentRepositories();
  } catch (error) {
    feedback(errorText(error), undefined, true);
  } finally {
    setBusy(false);
  }
}

async function switchView(request, { preserve = false, newRepo = false } = {}) {
  if (busy) return false;
  if (newRepo) for (const panel of panelConfigs) panel.cancelDrag?.();
  persistWorkspace();
  clearTimeout(saveTimer);
  setRetry(null);
  setBusy(true);
  feedback(newRepo ? 'Opening repository…' : 'Loading history…');
  const previousId = preserve ? snapshot?.view.commits[selected]?.id : undefined;
  try {
    const result = await request();
    let message = '';
    if (result) {
      snapshot = result;
      refreshNeeded = false;
      if (newRepo) {
        $('query').value = '';
        $('author').value = $('from').value = $('through').value = '';
        savedFilter = ['', '', ''];
        $('scope-query').value = '';
        setScopeSearch(false);
        restoring = true;
        const prefs = loadPreferences(snapshot.repo_id);
        message = await restoreScope(prefs);
        applyPanels(prefs);
        if (prefs?.theme === 'dark' || prefs?.theme === 'light') applyTheme(prefs.theme);
        render(prefs?.commit, prefs?.expanded === true);
        const scroll = $('history-scroll');
        scroll.scrollTop = Number.isFinite(prefs?.top) ? prefs.top : 0;
        scroll.scrollLeft = Number.isFinite(prefs?.left) ? prefs.left : 0;
      } else {
        render(previousId);
      }
    }
    feedback(message);
    return Boolean(result);
  } catch (error) {
    feedback(errorText(error), undefined, true);
    if (!newRepo) setRetry(() => switchView(request, { preserve }));
    return false;
  } finally {
    restoring = false;
    syncScopeControls();
    setBusy(false);
    persistWorkspace();
  }
}

function load(selection, preserve = false) {
  const revision = snapshot.revision;
  return switchView(() => invoke('load_history', { revision, selection }), { preserve });
}

function scopeButton(name, selection, cls = '') {
  const button = el('button', name, cls);
  button.disabled = busy;
  if (selection.kind === 'branch') {
    button.title = name;
    button.setAttribute('aria-label', name);
  } else {
    setText(button, name);
    setAttr(button, 'title', name);
    setAttr(button, 'aria-label', name);
  }
  if (JSON.stringify(selection) === JSON.stringify(snapshot.selection)) button.setAttribute('aria-current', 'true');
  button.addEventListener('click', () => { if (!button.hasAttribute('aria-current')) void load(selection, true); });
  return button;
}

function renderRefs() {
  const nav = $('refs');
  nav.replaceChildren(scopeButton('All branches', { kind: 'all' }, 'scope-button'), scopeButton('Current HEAD', { kind: 'head' }, 'scope-button'));
  for (const [kind, title] of [['branch', 'Local branches'], ['remote', 'Origin branches'], ['tag', 'Tags']]) {
    const group = el('details', null, 'ref-section');
    group.dataset.kind = kind;
    group.open = !collapsedRefGroups.has(kind);
    const summary = el('summary');
    const heading = el('h2');
    setText(heading, title);
    summary.append(heading);
    group.append(summary);
    group.addEventListener('toggle', () => {
      if (!group.isConnected || group.open === !collapsedRefGroups.has(kind)) return;
      if (group.open) collapsedRefGroups.delete(kind);
      else collapsedRefGroups.add(kind);
      persistWorkspace();
    });
    snapshot.view.refs.forEach((ref, index) => {
      if (ref.kind !== kind) return;
      if (kind !== 'tag') {
        group.append(scopeButton(ref.name, { kind: 'branch', index }));
        return;
      }
      const tag = el('button', ref.name);
      tag.disabled = busy;
      tag.title = ref.name;
      tag.setAttribute("aria-label", ref.name);
      tag.addEventListener('click', async () => {
        if (busy) return;
        let index = snapshot.view.commits.findIndex(commit => commit.id === ref.target);
        if (index < 0 && snapshot.selection.kind !== 'all') {
          if (!(await load({ kind: 'all' }))) return;
          index = snapshot.view.commits.findIndex(commit => commit.id === ref.target);
        }
        if (index < 0) feedback('This tag is outside the loaded history.');
        else pick(index, true);
      });
      group.append(tag);
    });
    if (group.childElementCount > 1) nav.append(group);
  }
}

function syncScopeControls() {
  if (!snapshot) return;
  const { selection, view } = snapshot;
  $('branch-scope').value = selection.kind === 'branch' ? String(selection.index)
    : selection.kind === 'head' ? 'head' : '';
  $('include-origin').checked = Boolean(view.include_origin);
}

function setScopeSearch(open) {
  $('scope-search').hidden = !open;
  $('scope-find').setAttribute('aria-expanded', String(open));
  if (open) $('scope-query').focus();
  else if ($('scope-query').value) {
    $('scope-query').value = '';
    if (snapshot) renderScopeControls();
  }
}

$('scope-find').addEventListener('click', () => setScopeSearch($('scope-search').hidden));
$('scope-query').addEventListener('input', renderScopeControls);
$('scope-query').addEventListener('keydown', event => {
  if (event.key === 'Escape') {
    setScopeSearch(false);
    $('scope-find').focus();
  } else if (event.key === 'ArrowDown' || event.key === 'Enter') {
    event.preventDefault();
    const option = [...$('branch-scope').options].find(item => item.dataset.match === 'true');
    if (option) $('branch-scope').value = option.value;
    $('branch-scope').focus();
    if (option && event.key === 'Enter') $('branch-scope').dispatchEvent(new Event('change'));
  }
});
document.addEventListener('keydown', event => {
  if (snapshot && !busy && event.altKey && event.code === 'KeyB' && !document.querySelector('dialog[open]')) {
    event.preventDefault();
    setScopeSearch(true);
  }
});

function renderScopeControls() {
  const option = (value, name) => {
    const item = el('option', name);
    if (value === '' || value === 'head') setText(item, name);
    item.value = value;
    return item;
  };
  const dropdown = $('branch-scope');
  const query = $('scope-query').value.trim().toLocaleLowerCase();
  let count = 0;
  dropdown.replaceChildren(option('', 'All branches'), option('head', 'Current HEAD'));
  for (const [kind, name] of [['branch', 'Local'], ['remote', 'origin']]) {
    const group = el('optgroup');
    if (kind === 'branch') setAttr(group, 'label', name);
    else group.label = name;
    snapshot.view.refs.forEach((ref, index) => {
      if (ref.kind !== kind) return;
      const match = !query || ref.name.toLocaleLowerCase().includes(query);
      const selected = snapshot.selection.kind === 'branch' && snapshot.selection.index === index;
      if (match) count++;
      if (match || selected) {
        const row = option(String(index), ref.name);
        row.dataset.match = String(match);
        group.append(row);
      }
    });
    if (group.childElementCount) dropdown.append(group);
  }
  if (query) setText($('scope-result'), count === 1 ? '{count} matching branch' : '{count} matching branches', { count });
  else rawText($('scope-result'), '');
  syncScopeControls();
}

$('branch-scope').addEventListener('change', event => {
  const value = event.currentTarget.value;
  const selection = value === '' ? { kind: 'all' } : value === 'head' ? { kind: 'head' }
    : { kind: 'branch', index: Number(value) };
  void load(selection, true);
});
$('include-origin').addEventListener('change', event => {
  void load({ kind: 'origin', include: event.currentTarget.checked }, true);
});

function drawGraph(row, lanes) {
  const height = row.commit != null ? 26 : row.limits.length ? 18 : lanes > 16 ? 6 : 10;
  const middle = height / 2;
  const graph = svg('svg', { width: Math.max(lanes * 16, 37), height, 'aria-hidden': 'true' });
  const { edges, dots } = graphStrokes(row.cells, height);
  for (const [style, d] of edges) graph.append(svg('path', { class: 'edge ' + style, d }));
  for (const { style, x, dot } of dots) {
    graph.append(svg('circle', { class: 'node ' + style + (dot ? '' : ' end'), cx: x, cy: middle, r: dot ? 4.6 : 3.2 }));
  }
  return graph;
}

function displayGraph() {
  const body = document.createDocumentFragment();
  const view = snapshot.view;
  rows = [];
  for (const row of view.rows) {
    const tr = el('tr');
    const graphic = el('td', null, 'graph');
    graphic.append(drawGraph(row, view.lanes));
    tr.append(graphic);
    if (row.commit == null) {
      tr.className = row.limits.length ? 'boundary' : 'connector';
      const labels = el('td', [...new Set(row.limits)].join(' · '));
      labels.colSpan = 4;
      if (!row.limits.length) tr.setAttribute('aria-hidden', 'true');
      tr.append(labels);
    } else {
      const index = row.commit;
      const commit = view.commits[index];
      const message = el('td', null, 'commit-text');
      const subject = el('span', commit.subject, 'commit-subject');
      if (commit.subject) message.title = commit.subject;
      else {
        setText(subject, '(no subject)');
        setAttr(message, 'title', '(no subject)');
      }
      const refs = labels.get(commit.id) ?? [];
      if (refs.length) {
        const badges = el('span', null, 'badges');
        for (const ref of refs.slice(0, 3)) {
          const badge = el('span', ref.name, 'badge');
          badge.dataset.kind = ref.kind;
          badge.title = ref.name;
          badges.append(badge);
        }
        if (refs.length > 3) {
          const more = el('span', '+' + (refs.length - 3), 'badge');
          more.title = refs.slice(3).map(ref => ref.name).join(', ');
          badges.append(more);
        }
        message.append(badges);
      }
      message.append(subject);
      const author = el('td', commit.author, 'author');
      author.title = commit.author;
      tr.append(message, author, el('td', commit.date, 'date'), el('td', commit.id.slice(0, 8), 'code'));
      tr.className = 'commit';
      tr.tabIndex = -1;
      tr.setAttribute('aria-expanded', 'false');
      tr.addEventListener('click', () => toggleCommit(index));
      tr.addEventListener('keydown', event => {
        if (!['ArrowDown', 'ArrowUp', 'Home', 'End', 'Enter', ' '].includes(event.key)) return;
        event.preventDefault();
        const next = event.key === 'Home' ? 0 : event.key === 'End' ? view.commits.length - 1
          : index + (event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0);
        if (event.key === 'Enter' || event.key === ' ') toggleCommit(index);
        else if (view.commits[next]) pick(next, true, true, expanded);
      });
      rows[index] = tr;
    }
    body.append(tr);
  }
  $('detail-parking').append(detailRow);
  $('history').replaceChildren(body);
}

function render(previousId, keepExpanded = expanded) {
  const { view, selection } = snapshot;
  $('empty').hidden = true;
  $('workspace').hidden = false;
  $('repo').textContent = view.repository;
  $('repo').title = view.directory;
  $('head').textContent = $('working-head').textContent = 'HEAD · ' + view.head;
  $('working-head').title = view.head;
  rawText($('footer-repo'), view.directory);
  $('footer-repo').title = view.directory;
  const scope = $('scope');
  if (selection.kind === 'branch') {
    const name = view.refs[selection.index].name;
    rawText(scope, name);
    setAttr(scope, 'title', '{name}', { name });
  } else {
    const key = selection.kind === 'head' ? 'Current HEAD' : 'All branches';
    setText(scope, key);
    setAttr(scope, 'title', key);
  }
  setText($('count'), '{count} commits', { count: view.commits.length + (view.truncated ? '+' : '') });
  $('no-commits').hidden = view.commits.length !== 0;
  $('load-older').hidden = !view.can_load_older;
  labels = new Map();
  for (const ref of view.refs) {
    if (!labels.has(ref.target)) labels.set(ref.target, []);
    labels.get(ref.target).push(ref);
  }
  renderRefs();
  renderScopeControls();
  displayGraph();
  selected = -1;
  updateSearch();
  const index = view.commits.findIndex(commit => commit.id === previousId);
  if (index < 0) $('history-scroll').scrollTop = 0;
  pick(index < 0 ? 0 : index, false, index >= 0, index >= 0 && keepExpanded);
}

function updateSearch() {
  if (!snapshot) return;
  const query = $('query').value.trim();
  const nextFilter = [$('author').value, $('from').value, $('through').value];
  const [, from, through] = nextFilter;
  const invalid = from && through && from > through;
  $('through').setCustomValidity(invalid ? t('The end date must not precede the start date.') : '');
  if (invalid) {
    feedback('The end date must not precede the start date.');
  } else {
    if (feedbackKey === 'The end date must not precede the start date.') feedback('');
    savedFilter = nextFilter;
  }
  hits = [];
  snapshot.view.commits.forEach((commit, index) => {
    const names = (labels.get(commit.id) ?? []).map(ref => ref.name);
    const eligible = matches(commit, names, query, ...savedFilter);
    rows[index].classList.toggle('dim', !eligible);
    rows[index].classList.toggle('match', Boolean(query) && eligible);
    if (eligible && query) hits.push(index);
  });
  $('prev').disabled = $('next').disabled = hits.length === 0;
  showMatchCount();
}

function showMatchCount() {
  const hit = hits.indexOf(selected);
  const matches = $('matches');
  if (!$('query').value.trim()) rawText(matches, '');
  else if (!hits.length) setText(matches, 'No matches');
  else if (hit < 0) setText(matches, '{count} matches', { count: hits.length });
  else rawText(matches, (hit + 1) + ' / ' + hits.length);
}

function seek(reverse) {
  const next = nextMatch(hits, selected, reverse);
  if (next !== undefined) pick(next, false, true);
}

function toggleCommit(index) {
  if (!busy) pick(index, true, true, selected !== index || !expanded);
}

function closePatch() {
  ++patchTicket;
  if (patchDialog.open) patchDialog.close();
  commitDiff.clear();
}

$('diff-close').addEventListener('click', closePatch);
patchDialog.addEventListener('cancel', event => { event.preventDefault(); closePatch(); });

function collapseDetails(focus = false) {
  ++detailTicket;
  closePatch();
  $('detail-parking').append(detailRow);
  const row = rows[selected];
  row?.setAttribute('aria-expanded', 'false');
  row?.removeAttribute('aria-controls');
  if (focus) row?.focus({ preventScroll: true });
  expanded = false;
}

$('close-details').addEventListener('click', () => {
  collapseDetails(true);
  persistWorkspace();
});
$('history').addEventListener('keydown', event => {
  if (event.key === 'Escape' && expanded) {
    event.preventDefault();
    collapseDetails(true);
    persistWorkspace();
  }
});

function pick(index, focus, scroll = focus, expand = true) {
  if (working.pending) return;
  working.close();
  const commit = snapshot.view.commits[index];
  collapseDetails();
  if (rows[selected]) {
    rows[selected].classList.remove('selected');
    rows[selected].removeAttribute('aria-selected');
    rows[selected].tabIndex = -1;
  }
  selected = commit ? index : -1;
  showMatchCount();
  if (!commit) return;
  const row = rows[index];
  row.classList.add('selected');
  row.setAttribute('aria-selected', 'true');
  row.tabIndex = 0;
  if (expand) showDetails(row, commit);
  if (scroll) {
    const spaceBelow = $('history-scroll').getBoundingClientRect().bottom - row.getBoundingClientRect().bottom;
    row.scrollIntoView({ block: expand && spaceBelow < 110 ? 'start' : 'nearest', inline: 'nearest' });
  }
  if (focus) row.focus({ preventScroll: true });
  if (!busy) persistWorkspace();
}

function showDetails(row, commit) {
  const graph = snapshot.view.rows.find(item => item.commit === selected);
  const tracks = svg('svg', { width: Math.max(snapshot.view.lanes * 16, 37), 'aria-hidden': 'true' });
  graph.cells.forEach((mask, lane) => {
    if (!graphParts(mask).down) return;
    const x = lane * 16 + 8;
    tracks.append(svg('line', { class: 'edge lane-' + lane % 6, x1: x, x2: x, y2: '100%' }));
  });
  detailRow.firstElementChild.replaceChildren(tracks);
  row.after(detailRow);
  expanded = true;
  row.setAttribute('aria-expanded', 'true');
  row.setAttribute('aria-controls', 'details');
  $('message').hidden = $('base').hidden = true;
  $('files').replaceChildren();
  $('file-count').textContent = '';
  $('hash').textContent = commit.id;
  $('hash').title = commit.id;
  setAttr($('copy'), 'title', 'Copy commit hash');
  if (commit.subject) rawText($('subject'), commit.subject);
  else setText($('subject'), '(no subject)');
  $('metadata').textContent = commit.author + ' · ' + commit.email + ' · ' + commit.authored;
  const dateDifferent = commit.committed !== commit.authored;
  setText($('parents'), commit.parents.length
    ? (dateDifferent ? 'Parents: {ids} · Committed {date}' : 'Parents: {ids}')
    : (dateDifferent ? 'Root commit · Committed {date}' : 'Root commit'), {
    ids: commit.parents.map(id => id.slice(0, 8)).join(', '), date: commit.committed,
  });
  setText($('detail-status'), 'Loading commit…');
  void loadDetail(commit.id, detailTicket);
}

async function loadDetail(id, ticket) {
  try {
    const detail = await invoke('commit_detail', { revision: snapshot.revision, id });
    if (ticket !== detailTicket) return;
    $('message').textContent = detail.message.trim();
    $('message').hidden = !detail.message.trim() || detail.message.trim() === $('subject').textContent;
    $('file-count').textContent = '· ' + detail.files.length;
    if (!detail.files_error && !detail.files.length) setText($('detail-status'), 'No changed files.');
    else rawText($('detail-status'), detail.files_error || '');
    $('base').hidden = !detail.base;
    if (detail.base) setText($('base'), 'Compared with parent {id}', { id: detail.base.slice(0, 8) });
    else rawText($('base'), '');
    detail.files.forEach((file, index) => {
      const listItem = el('li');
      const button = el('button');
      const display = file.old ? file.old + ' → ' + file.path : file.path;
      button.type = 'button';
      button.setAttribute('aria-haspopup', 'dialog');
      button.title = display;
      button.setAttribute("aria-label", file.status + " " + display);
      button.append(el('span', file.status[0], 'status-code'), document.createTextNode(display));
      button.addEventListener('click', () => void openPatch(id, index, display, button));
      listItem.append(button);
      $('files').append(listItem);
    });
  } catch (error) {
    if (ticket === detailTicket) rawText($('detail-status'), errorText(error));
  }
}

async function openPatch(id, index, display, opener) {
  if (busy || patchDialog.open) return;
  const ticket = ++patchTicket;
  $('file-name').textContent = display;
  commitDiff.localizedMessage('Loading diff…');
  opener.focus({ preventScroll: true });
  patchDialog.showModal();
  try {
    const patch = await invoke('file_patch', { revision: snapshot.revision, id, index });
    if (ticket !== patchTicket) return;
    commitDiff.show(patch);
  } catch (error) {
    if (ticket === patchTicket) commitDiff.message(errorText(error));
  }
}

for (const config of panelConfigs) {
  const { key, panel, toolbar, min, limit, direction } = config;
  const button = $(toolbar);
  const pane = $(panel);
  const handle = $('resize-' + key);
  const currentWidth = () => Math.round(pane.getBoundingClientRect().width);
  const maximum = () => Math.max(min, Math.floor(workspace.clientWidth * limit));
  const clamp = width => Math.max(min, Math.min(maximum(), Math.round(width)));
  const resizeAria = () => {
    if (handle.hidden || workspace.hidden) return;
    handle.setAttribute('aria-valuemin', String(min));
    handle.setAttribute('aria-valuemax', String(maximum()));
    handle.setAttribute('aria-valuenow', String(clamp(currentWidth())));
  };
  new ResizeObserver(resizeAria).observe(pane);
  new ResizeObserver(resizeAria).observe(workspace);
  const toggle = () => {
    setPanelHidden(key, !pane.hidden);
    if (pane.hidden) button.focus();
    persistWorkspace();
  };
  button.addEventListener('click', toggle);
  for (const close of workspace.querySelectorAll('[data-close-panel="' + key + '"]')) {
    close.addEventListener('click', toggle);
  }

  let drag;
  config.cancelDrag = () => {
    if (!drag) return;
    const { id } = drag;
    drag = undefined;
    handle.classList.remove('dragging');
    if (handle.hasPointerCapture(id)) handle.releasePointerCapture(id);
  };
  handle.addEventListener('pointerdown', event => {
    if (drag || event.button !== 0 || !event.isPrimary) return;
    event.preventDefault();
    handle.focus({ preventScroll: true });
    drag = { id: event.pointerId, x: event.clientX, width: currentWidth() };
    handle.setPointerCapture(event.pointerId);
    handle.classList.add('dragging');
  });
  handle.addEventListener('pointermove', event => {
    if (drag?.id !== event.pointerId || pane.hidden) return;
    const width = clamp(drag.width + direction * (event.clientX - drag.x));
    if (width !== currentWidth()) setPanelWidth(key, width);
  });
  const finish = event => {
    if (drag?.id !== event.pointerId) return;
    config.cancelDrag();
    persistWorkspace();
  };
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) handle.addEventListener(type, finish);
  handle.addEventListener('dblclick', () => { setPanelWidth(key, undefined); persistWorkspace(); });
  handle.addEventListener('keydown', event => {
    if (event.key === 'Enter') {
      event.preventDefault();
      toggle();
      return;
    }
    const width = {
      ArrowLeft: currentWidth() - 16 * direction, ArrowRight: currentWidth() + 16 * direction,
      Home: min, End: maximum(),
    }[event.key];
    if (width === undefined) return;
    event.preventDefault();
    if (clamp(width) !== currentWidth()) setPanelWidth(key, clamp(width));
    persistWorkspace();
  });
}

const branchForm = $('branch-form');
const branchDialog = $('branch-dialog');

function refreshBranchForm() {
  const action = $('branch-action').value;
  const target = $('branch-target').value;
  const destructive = action === 'delete' || (action === 'rename' && target === 'origin');
  const commit = snapshot?.view.commits[selected];
  $('branch-new-label').hidden = action !== 'rename';
  $('branch-new-name').required = action === 'rename';
  $('branch-confirm-label').hidden = !destructive;
  $('branch-confirm').required = destructive;
  $('branch-confirm').checked = false;
  setText($('branch-confirm-text'), action === 'delete'
    ? target === 'local' ? 'I confirm deleting this local branch.' : 'I confirm deleting this branch on origin.'
    : 'I confirm renaming this branch on origin.');
  setText($('branch-help'), action === 'create'
    ? (commit ? 'Start at selected commit {id}.' : 'Select a commit before creating a branch.')
    : target === 'origin' ? 'Uses the configured origin and your existing Git authentication.'
      : action === 'delete' ? 'Git will refuse to delete an unmerged or checked-out local branch.'
        : 'Renaming a branch does not switch your checkout.', { id: commit?.id.slice(0, 8) });
  rawText($('branch-status'), '');
  setText($('branch-apply'), action === 'create' ? 'Create branch' : action === 'rename' ? 'Rename branch' : 'Delete branch');
  $('branch-apply').disabled = action === 'create' && !commit;
  $('branch-suggestions').replaceChildren();
  if (action !== 'create') {
    const kind = target === 'origin' ? 'remote' : 'branch';
    for (const ref of snapshot.view.refs.filter(item => item.kind === kind)) {
      const name = target === 'origin' ? ref.name.replace(/^origin\//, '') : ref.name;
      const option = el('option');
      option.value = name;
      $('branch-suggestions').append(option);
    }
  }
}

$('manage-branches').addEventListener('click', () => {
  if (!snapshot || busy || refreshNeeded) return;
  branchForm.reset();
  $('branch-repo').textContent = snapshot.view.directory;
  refreshBranchForm();
  branchDialog.showModal();
});
for (const name of ['branch-action', 'branch-target']) $(name).addEventListener('change', refreshBranchForm);
for (const name of ['branch-name', 'branch-new-name']) $(name).addEventListener('input', () => { $('branch-confirm').checked = false; });
$('branch-cancel').addEventListener('click', () => branchDialog.close());
branchDialog.addEventListener('cancel', event => { if (busy) event.preventDefault(); });
branchForm.addEventListener('submit', async event => {
  event.preventDefault();
  if (busy || !branchForm.reportValidity()) return;
  const action = $('branch-action').value;
  const target = $('branch-target').value;
  const commit = snapshot.view.commits[selected]?.id;
  const change = {
    action, target, name: $('branch-name').value.trim(),
    newName: action === 'rename' ? $('branch-new-name').value.trim() : null,
    commit: action === 'create' ? commit : null,
    confirmed: $('branch-confirm').checked,
  };
  setText($('branch-status'), 'Working…');
  const controls = [...branchForm.elements];
  controls.forEach(control => { control.disabled = true; });
  setBusy(true);
  try {
    const result = await invoke('mutate_branch', { revision: snapshot.revision, change });
    if (result.snapshot) {
      snapshot = result.snapshot;
      render(commit);
    } else {
      refreshNeeded = true;
    }
    branchDialog.close();
    feedback(result.refresh_error
      ? 'Branch changed, but the history could not refresh. Select Reload. {error}'
      : target === 'local' ? 'Local branch updated.' : 'Branch updated on origin.', { error: result.refresh_error });
  } catch (error) {
    rawText($('branch-status'), errorText(error));
  } finally {
    controls.forEach(control => { control.disabled = false; });
    setBusy(false);
  }
});

const themeKey = 'git-graph-theme';

function applyTheme(value) {
  const theme = value === 'light' ? 'light' : 'dark';
  document.documentElement.dataset.theme = theme;
  const light = theme === 'light';
  $('theme').setAttribute('aria-checked', String(light));
  setAttr($('theme'), 'title', light ? 'Switch to dark mode' : 'Switch to light mode');
  try { localStorage.setItem(themeKey, theme); } catch { /* storage may be disabled */ }
  if (window.__TAURI__?.core) {
    void invoke('set_color_theme', { theme }).catch(error => console.warn('Native theme:', error));
  }
}

let storedTheme;
try { storedTheme = localStorage.getItem(themeKey); } catch { /* use Dark */ }
applyTheme(storedTheme);
$('theme').addEventListener('click', () => {
  applyTheme(document.documentElement.dataset.theme === 'light' ? 'dark' : 'light');
  persistWorkspace();
});

const working = installWorkingChanges({
  invoke,
  draftKey: () => snapshot?.draft_key,
  revision: () => snapshot?.revision,
  reveal: collapseDetails,
  setAppBusy: setBusy,
  refreshHistory: async (id, clearFailed) => {
    const refreshed = await load({ kind: 'reload' }, false);
    const index = snapshot?.view.commits.findIndex(commit => commit.id === id) ?? -1;
    if (index >= 0) pick(index, false, true);
    feedback(refreshed
      ? (clearFailed ? 'Committed {id}. The saved draft could not be removed.' : 'Committed {id}.')
      : (clearFailed ? 'Committed {id}. History could not refresh. The saved draft could not be removed.'
        : 'Committed {id}. History could not refresh.'), { id: id.slice(0, 8) });
  },
});

installCompare({ invoke, snapshot: () => snapshot });
installSync({ invoke, snapshot: () => snapshot, refreshGraph: () => load({ kind: 'reload' }, true) });
$('load-older').addEventListener('click', async () => {
  if (!snapshot || busy) return;
  const scroll = $('history-scroll');
  const previousTop = scroll.scrollTop;
  if (await load({ kind: 'older' }, true)) scroll.scrollTop = previousTop;
});

const open = () => switchView(() => invoke('open_repository'), { newRepo: true });
const nativeEvents = window.__TAURI__?.event;
if (nativeEvents?.listen) {
  void nativeEvents.listen('repository-dropped', () => {
    if (busy || document.querySelector('dialog[open]')) { feedback('Finish the current Git action, then drop the folder again.'); return; }
    void switchView(() => invoke('open_dropped_repository'), { newRepo: true });
  }).catch(error => console.warn('Folder drop unavailable:', error));
}
$('open').addEventListener('click', open);
$('start').addEventListener('click', open);
$('reload').addEventListener('click', () => load({ kind: 'reload' }, true));
for (const id of ['query', 'author', 'from', 'through']) $(id).addEventListener('input', updateSearch);
$('query').addEventListener('keydown', event => { if (event.key === 'Enter') seek(event.shiftKey); });
$('prev').addEventListener('click', () => seek(true));
$('next').addEventListener('click', () => seek(false));
$('filter').addEventListener('click', () => {
  $('filters').hidden = !$('filters').hidden;
  $('filter').setAttribute('aria-expanded', String(!$('filters').hidden));
  if (!$('filters').hidden) $('author').focus();
});
$('clear').addEventListener('click', () => {
  $('author').value = $('from').value = $('through').value = '';
  updateSearch();
});
$('copy').addEventListener('click', async () => {
  const hash = $('hash').textContent;
  try {
    await navigator.clipboard.writeText(hash);
    if ($('hash').textContent === hash) setAttr($('copy'), 'title', 'Copied');
  } catch {
    const range = document.createRange();
    range.selectNodeContents($('hash'));
    window.getSelection().removeAllRanges();
    window.getSelection().addRange(range);
  }
});
document.addEventListener('keydown', event => {
  if (!(event.metaKey || event.ctrlKey) || document.querySelector('dialog[open]')) return;
  if (event.key.toLowerCase() === 'o') {
    event.preventDefault();
    void open();
  }
  if (event.key.toLowerCase() === 'f' && snapshot) {
    event.preventDefault();
    $('query').focus();
    $('query').select();
  }
});

void renderRecentRepositories();
