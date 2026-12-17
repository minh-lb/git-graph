import { matches, nextMatch, graphParts } from './model.mjs';

const $ = id => document.getElementById(id);
const invoke = (command, args) => {
  const bridge = window.__TAURI__?.core;
  if (!bridge) return Promise.reject(new Error('Open Git Graph as a desktop app to access a repository.'));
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
const errorText = error => typeof error === 'string' ? error : error?.message ?? 'Unexpected error';
let snapshot, busy = false, selected = -1, detailTicket = 0, patchTicket = 0;
let rows = [], hits = [], labels = new Map();
let savedFilter = ['', '', ''];

function feedback(text) {
  $('welcome-status').textContent = snapshot ? '' : text;
  $('notice').textContent = snapshot ? text : '';
  $('notice').hidden = !snapshot || !text;
}

function setBusy(value) {
  busy = value;
  for (const btn of [$('open'), $('start'), ...$('refs').querySelectorAll('button')]) btn.disabled = value;
  $('reload').disabled = value || !snapshot;
  $('toggle-refs').disabled = $('toggle-inspector').disabled = !snapshot;
  $('history-scroll').setAttribute('aria-busy', value ? 'true' : 'false');
}

async function switchView(request, { preserve = false, newRepo = false } = {}) {
  if (busy) return false;
  setBusy(true);
  feedback('Loading repository…');
  const id = preserve ? snapshot?.view.commits[selected]?.id : undefined;
  try {
    const result = await request();
    if (result) {
      snapshot = result;
      if (newRepo) {
        $('query').value = '';
        $('author').value = $('from').value = $('through').value = '';
        savedFilter = ['', '', ''];
      }
      render(id);
    }
    feedback('');
    return Boolean(result);
  } catch (error) {
    feedback(errorText(error));
    return false;
  } finally {
    setBusy(false);
  }
}

function load(selection, preserve = false) {
  return switchView(() => invoke('load_history', { revision: snapshot.revision, selection }), { preserve });
}

function scopeButton(name, selection, cls = '') {
  const button = el('button', name, cls);
  button.disabled = busy;
  button.title = name;
  button.setAttribute("aria-label", name);
  if (JSON.stringify(selection) === JSON.stringify(snapshot.selection)) button.setAttribute('aria-current', 'true');
  button.addEventListener('click', () => { if (!button.hasAttribute('aria-current')) void load(selection, true); });
  return button;
}

function renderRefs() {
  const nav = $('refs');
  nav.replaceChildren(scopeButton('All references', { kind: 'all' }, 'scope-button'), scopeButton('Current HEAD', { kind: 'head' }, 'scope-button'));
  for (const [kind, title] of [['branch', 'Local branches'], ['remote', 'Remote branches'], ['tag', 'Tags']]) {
    const group = el('section', null, 'ref-section');
    group.dataset.kind = kind;
    group.append(el('h2', title));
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

function drawGraph(row, lanes) {
  const height = row.commit != null ? 26 : row.limits.length ? 18 : 10;
  const middle = height / 2;
  const graph = svg('svg', { width: Math.max(lanes * 16, 37), height, 'aria-hidden': 'true' });
  row.cells.forEach((mask, lane) => {
    if (!mask) return;
    const { up, down, left, right, dot, end, crossing } = graphParts(mask);
    const x = lane * 16 + 8;
    const color = 'lane-' + lane % 6;
    if (left || right) {
      const segments = crossing
        ? 'M' + (x - 8) + ' ' + middle + 'H' + (x - 3) + 'M' + (x + 3) + ' ' + middle + 'H' + (x + 8)
        : 'M' + (left ? x - 8 : x) + ' ' + middle + 'H' + (right ? x + 8 : x);
      graph.append(svg('path', { class: 'edge' + (crossing || mask === 12 ? ' cross' : ' ' + color), d: segments }));
    }
    if (up || down) {
      graph.append(svg('path', { class: 'edge ' + color, d: 'M' + x + ' ' + (up ? 0 : middle) + 'V' + (down ? height : middle) }));
    }
    if (dot || end) graph.append(svg('circle', { class: 'node ' + color + (end ? ' end' : ''), cx: x, cy: middle, r: dot ? 4.6 : 3.2 }));
  });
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
      const subject = el('span', commit.subject || '(no subject)', 'commit-subject');
      message.title = subject.textContent;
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
      tr.addEventListener('click', () => pick(index, true));
      tr.addEventListener('keydown', event => {
        if (!['ArrowDown', 'ArrowUp', 'Home', 'End', 'Enter', ' '].includes(event.key)) return;
        event.preventDefault();
        const next = event.key === 'Home' ? 0 : event.key === 'End' ? view.commits.length - 1
          : index + (event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0);
        if (view.commits[next]) pick(next, true);
      });
      rows[index] = tr;
    }
    body.append(tr);
  }
  $('history').replaceChildren(body);
}

function render(previousId) {
  const { view, selection } = snapshot;
  $('empty').hidden = true;
  $('workspace').hidden = false;
  $('repo').textContent = view.repository;
  $('repo').title = view.directory;
  $('head').textContent = 'HEAD · ' + view.head;
  $('footer-repo').textContent = view.directory;
  $('footer-repo').title = view.directory;
  $('scope').textContent = selection.kind === 'branch' ? view.refs[selection.index].name : selection.kind === 'head' ? 'Current HEAD' : 'All references';
  $('scope').title = $('scope').textContent;
  $('count').textContent = view.commits.length + (view.truncated ? '+' : '') + ' commits';
  $('no-commits').hidden = view.commits.length !== 0;
  labels = new Map();
  for (const ref of view.refs) {
    if (!labels.has(ref.target)) labels.set(ref.target, []);
    labels.get(ref.target).push(ref);
  }
  renderRefs();
  displayGraph();
  selected = -1;
  updateSearch();
  const index = view.commits.findIndex(commit => commit.id === previousId);
  if (index < 0) $('history-scroll').scrollTop = 0;
  pick(index < 0 ? 0 : index, false, index >= 0);
}

function updateSearch() {
  if (!snapshot) return;
  const query = $('query').value.trim();
  const nextFilter = [$('author').value, $('from').value, $('through').value];
  const [, from, through] = nextFilter;
  const invalid = from && through && from > through;
  $('through').setCustomValidity(invalid ? 'The end date must not precede the start date.' : '');
  if (invalid) {
    feedback('The end date must not precede the start date.');
  } else {
    if ($('notice').textContent === 'The end date must not precede the start date.') feedback('');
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
  $('matches').textContent = !$('query').value.trim() ? '' : !hits.length ? 'No matches'
    : hit < 0 ? hits.length + ' matches' : (hit + 1) + ' / ' + hits.length;
}

function seek(reverse) {
  const next = nextMatch(hits, selected, reverse);
  if (next !== undefined) pick(next, false, true);
}

function pick(index, focus, scroll = focus) {
  const commit = snapshot.view.commits[index];
  ++detailTicket;
  ++patchTicket;
  if (rows[selected]) {
    rows[selected].classList.remove('selected');
    rows[selected].removeAttribute('aria-selected');
    rows[selected].tabIndex = -1;
  }
  selected = commit ? index : -1;
  $('details').hidden = !commit;
  $('no-selection').hidden = Boolean(commit);
  $('diff-region').hidden = $('message').hidden = $('base').hidden = true;
  $('files').replaceChildren();
  $('file-count').textContent = '';
  $('inspector').scrollTop = 0;
  showMatchCount();
  if (!commit) return;
  const row = rows[index];
  row.classList.add('selected');
  row.setAttribute('aria-selected', 'true');
  row.tabIndex = 0;
  if (scroll) row.scrollIntoView({ block: 'nearest' });
  if (focus) row.focus({ preventScroll: true });
  $('hash').textContent = commit.id;
  $('hash').title = commit.id;
  $('copy').textContent = 'Copy';
  $('subject').textContent = commit.subject || '(no subject)';
  $('metadata').textContent = commit.author + ' · ' + commit.email + ' · ' + commit.authored;
  $('parents').textContent = (commit.parents.length ? 'Parents: ' + commit.parents.map(id => id.slice(0, 8)).join(', ') : 'Root commit')
    + (commit.committed !== commit.authored ? ' · Committed ' + commit.committed : '');
  $('detail-status').textContent = 'Loading commit…';
  void loadDetail(commit.id, detailTicket);
}

async function loadDetail(id, ticket) {
  try {
    const detail = await invoke('commit_detail', { revision: snapshot.revision, id });
    if (ticket !== detailTicket) return;
    $('message').textContent = detail.message.trim();
    $('message').hidden = !detail.message.trim() || detail.message.trim() === $('subject').textContent;
    $('file-count').textContent = '· ' + detail.files.length;
    $('detail-status').textContent = detail.files_error || (!detail.files.length ? 'No changed files.' : '');
    $('base').hidden = !detail.base;
    $('base').textContent = detail.base ? 'Compared with parent ' + detail.base.slice(0, 8) : '';
    detail.files.forEach((file, index) => {
      const listItem = el('li');
      const button = el('button');
      const display = file.old ? file.old + ' → ' + file.path : file.path;
      button.title = display;
      button.setAttribute("aria-label", file.status + " " + display);
      button.append(el('span', file.status[0], 'status-code'), document.createTextNode(display));
      button.addEventListener('click', () => void openPatch(id, index, display, button));
      listItem.append(button);
      $('files').append(listItem);
    });
  } catch (error) {
    if (ticket === detailTicket) $('detail-status').textContent = errorText(error);
  }
}

async function openPatch(id, index, display, button) {
  const ticket = ++patchTicket;
  for (const file of $('files').querySelectorAll('button')) file.dataset.active = String(file === button);
  $('file-name').textContent = display;
  $('patch').textContent = 'Loading diff…';
  $('diff-region').hidden = false;
  $('diff-region').scrollIntoView({ block: 'nearest' });
  try {
    const patch = await invoke('file_patch', { revision: snapshot.revision, id, index });
    if (ticket !== patchTicket) return;
    const fragment = document.createDocumentFragment();
    if (patch.binary) fragment.append(el('span', 'Binary file; no text diff.'));
    for (const line of patch.text.split('\n')) {
      const coloring = line.startsWith('@@') ? 'hunk' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'remove' : '';
      fragment.append(el('span', line, coloring));
    }
    if (patch.truncated) fragment.append(el('span', 'Diff truncated at the display limit.'));
    $('patch').replaceChildren(fragment);
    $('patch').scrollTop = $('patch').scrollLeft = 0;
  } catch (error) {
    if (ticket === patchTicket) $('patch').textContent = errorText(error);
  }
}

for (const [buttonId, panelId, collapsed] of [
  ['toggle-refs', 'refs-panel', 'hide-refs'],
  ['toggle-inspector', 'inspector', 'hide-inspector'],
]) {
  const button = $(buttonId);
  const panel = $(panelId);
  button.addEventListener('click', () => {
    panel.hidden = !panel.hidden;
    $('workspace').classList.toggle(collapsed, panel.hidden);
    button.setAttribute('aria-pressed', String(!panel.hidden));
  });
}

const themeKey = 'git-graph-theme';

function applyTheme(value) {
  const theme = value === 'light' ? 'light' : 'dark';
  document.documentElement.dataset.theme = theme;
  $('theme').value = theme;
  try { localStorage.setItem(themeKey, theme); } catch { /* storage may be disabled */ }
  if (window.__TAURI__?.core) {
    void invoke('set_color_theme', { theme }).catch(error => console.warn('Native theme:', error));
  }
}

let storedTheme;
try { storedTheme = localStorage.getItem(themeKey); } catch { /* use Dark */ }
applyTheme(storedTheme);
$('theme').addEventListener('change', event => applyTheme(event.currentTarget.value));

const open = () => switchView(() => invoke('open_repository'), { newRepo: true });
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
    if ($('hash').textContent === hash) $('copy').textContent = 'Copied';
  } catch {
    const range = document.createRange();
    range.selectNodeContents($('hash'));
    window.getSelection().removeAllRanges();
    window.getSelection().addRange(range);
  }
});
document.addEventListener('keydown', event => {
  if (!(event.metaKey || event.ctrlKey)) return;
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
