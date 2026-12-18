import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { chromium } from 'playwright';

const assets = { '/': 'text/html', '/style.css': 'text/css', '/mark.svg': 'image/svg+xml', '/app.mjs': 'text/javascript', '/model.mjs': 'text/javascript', '/diff.mjs': 'text/javascript', '/working.mjs': 'text/javascript', '/compare.mjs': 'text/javascript', '/sync.mjs': 'text/javascript', '/i18n.mjs': 'text/javascript', '/vi-static.mjs': 'text/javascript', '/vi-app.mjs': 'text/javascript', '/vi-working.mjs': 'text/javascript', '/vi-sync.mjs': 'text/javascript' };
const base = new URL('../../ui/', import.meta.url);
const server = createServer(async (request, response) => {
  if (!Object.hasOwn(assets, request.url)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { 'Content-Type': assets[request.url], 'Content-Security-Policy': "default-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'" });
  response.end(await readFile(new URL(request.url === '/' ? 'index.html' : request.url.slice(1), base)));
});
const capture = process.env.GIT_GRAPH_CAPTURE === '1';
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
let browser;
let context;
try {
  browser = await chromium.launch({ executablePath: process.env.GIT_GRAPH_CHROMIUM || undefined });
  context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await context.addInitScript(({ capture }) => {
    const make = (n, subject, author, date, parents = []) => ({
      id: String(n).padEnd(40, 'a'), subject, author, date, parents,
      email: 'dev@example.invalid', authored: date + 'T09:00:00+07:00', committed: date + 'T09:00:00+07:00',
    });
    const older = (capture ? [
      'Set defaults for the workspace', 'Normalize preview timestamps', 'Label the active branch',
      'Handle empty repositories', 'Keep path names readable', 'Add the sample fixture',
      'Show a limited history boundary', 'Improve branch navigation', 'Separate commit metadata',
      'Add the inspector header', 'Support keyboard selection', 'Display a local repository',
      'Choose colors for the lanes', 'Initialize project files',
    ] : []).map((subject, index, all) => make(
      20 + index, subject, index % 2 ? 'Lê Minh' : 'Hà Nguyễn',
      '2026-11-' + String(30 - index).padStart(2, '0'),
      index + 1 < all.length ? [String(21 + index).padEnd(40, 'a')] : [],
    ));
    const initial = make(1, 'Start the demo workspace', 'Lê Minh', '2026-12-11', older.slice(0, 1).map(c => c.id));
    const refine = make(2, 'Refine the CSV export', 'Hà Nguyễn', '2026-12-12', [initial.id]);
    const docs = make(3, 'Document keyboard shortcuts', 'Lê Minh', '2026-12-13', [initial.id]);
    const merge = make(4, 'Merge feature/csv-export', 'Lê Minh', '2026-12-15', [docs.id, refine.id]);
    const release = make(5, 'Prepare the desktop preview', 'Hà Nguyễn', '2026-12-16', [merge.id]);
    const guard = make(6, capture ? 'Polish the repository picker' : '<img src=x onerror=alert(1)> is a commit message', 'Lê Minh', '2026-12-17', [release.id]);
    const full = [guard, release, merge, docs, refine, initial, ...older];
    const remote = make(8, "Origin-only update", "Hà Nguyễn", "2026-12-18", [guard.id]);
    const refs = [
      { name: 'main', kind: 'branch', target: guard.id },
      { name: 'feature/csv-export', kind: 'branch', target: refine.id },
      { name: 'origin/main', kind: 'remote', target: remote.id },
      { name: 'v0.1-demo', kind: 'tag', target: merge.id },
    ];
    let revision = 0;
    let active = { kind: 'all' };
    let includeOrigin = false;
    let picker = 0;
    let repo = 1;
    let recentId = 1;
    const current = selection => {
      active = selection;
      const branch = selection.kind === 'branch' && selection.index === 1;
      const originBranch = selection.kind === 'branch' && selection.index === 2;
      const commits = branch ? [refine, initial, ...older] : includeOrigin ? [remote, ...full] : full;
      const rows = branch
        ? [{ commit: 0, cells: [18], limits: [] }, { commit: 1, cells: [older.length ? 19 : 17], limits: [] }]
        : [
          { commit: 0, cells: [18], limits: [] }, { commit: 1, cells: [19], limits: [] },
          { commit: 2, cells: [19], limits: [] }, { commit: null, cells: [11, 6], limits: [] },
          { commit: 3, cells: [19, 3], limits: [] }, { commit: 4, cells: [3, 19], limits: [] },
          { commit: null, cells: [11, 5], limits: [] }, { commit: 5, cells: [older.length ? 19 : 17], limits: [] },
        ];
      older.forEach((_, index) => rows.push({
        commit: (branch ? 2 : 6) + index, cells: [index + 1 < older.length ? 19 : 17], limits: [],
      }));
      if (includeOrigin && !branch) {
        for (const row of rows) if (row.commit != null) row.commit++;
        rows[0].cells[0] = 19;
        rows.unshift({ commit: 0, cells: [18], limits: [] });
      }
      return { revision: ++revision, repo_id: recentId, draft_key: String(repo), selection, view: { repository: 'git-graph-demo', directory: '/demo/git-graph-demo', head: 'main',
        refs: refs.filter(ref => includeOrigin || ref.kind !== 'remote'), include_origin: includeOrigin, commits, rows,
        lanes: branch && !originBranch ? 1 : 2, truncated: false } };
    };
    const recentRepos = [
      { id: 1, name: 'git-graph-demo', path: '/demo/git-graph-demo', pinned: false, missing: false },
      { id: 2, name: 'git-graph-demo', path: '/work/git-graph-demo', pinned: false, missing: true },
    ];
    let staged = false;
    let fetched = false;
    const working = () => ({
      generation: 90,
      view: { can_commit: staged, entries: [
        { id: 0, path: 'src/working.rs', side: 'unstaged', status: 'M' },
        ...(staged ? [{ id: 1, path: 'src/working.rs', side: 'staged', status: 'M' }] : []),
      ] },
    });
    const workingPatch = {
      text: '@@ -1 +1,2 @@\n context\n+selected update',
      version: 'test-preview', partial: true, binary: false, truncated: false,
    };
    const syncView = () => ({
      generation: 12,
      summary: { branch: 'main', upstream: 'origin/main', ahead: 1, behind: 0, dirty: false },
      fetched_at: fetched ? 1780000000 : null,
    });
    window.__TAURI__ = { core: { async invoke(command, payload) {
      if (command === 'set_color_theme') {
        document.documentElement.dataset.nativeTheme = payload.theme;
        return null;
      }
      if (command === 'recent_repositories') return capture ? [] : recentRepos;
      if (command === 'edit_recent_repository') {
        const index = recentRepos.findIndex(repo => repo.id === payload.id);
        if (payload.pinned === null) recentRepos.splice(index, 1);
        else recentRepos[index].pinned = payload.pinned;
        return null;
      }
      if (command === 'open_recent_repository') { repo = recentId = payload.id; return current({ kind: 'all' }); }
      if (command === 'open_repository') {
        if (window.fixtureNextRepository) {
          [repo, recentId] = window.fixtureNextRepository;
          delete window.fixtureNextRepository;
          return current({ kind: 'all' });
        }
        if (payload?.replaceRecent === 2) return null;
        if (++picker === 1) return null;
        if (picker === 2) throw new Error('not a Git repository');
        return current({ kind: 'all' });
      }
      if (payload.revision !== revision) throw new Error('stale snapshot');
      if (command === 'load_history') {
        if (window.failNextHistory) {
          window.failNextHistory = false;
          throw new Error('Cannot load branch yet.');
        }
        if (payload.selection.kind === 'origin') {
          includeOrigin = payload.selection.include;
          if (!includeOrigin && active.kind === 'branch' && active.index === 2) active = { kind: 'all' };
          return current(active);
        }
        return current(payload.selection.kind === 'reload' ? active : payload.selection);
      }
      if (command === 'working_status' && window.conflictFixture) return {
        generation: 22,
        view: { can_commit: false, operation: 'merge', entries: [
          { id: 0, path: 'note.txt', side: 'conflict', status: 'UU' },
        ] },
      };
      if (command === 'open_conflict_editor') {
        if (payload.entry !== 0 || payload.generation !== 22) throw new Error('Wrong conflicted file');
        return null;
      }
      if (command === 'working_status') return working();
      if (command === 'working_diff') return workingPatch;
      if (command === 'working_stage') {
        if (payload.request.lines && JSON.stringify(payload.request.lines) !== '[2]') throw new Error('Wrong patch line');
        if (payload.request.version !== 'test-preview') throw new Error('Missing preview fingerprint');
        staged = payload.request.action === 'stage';
        return { next: working(), commit: null, refresh_error: null };
      }
      if (command === 'working_commit') {
        if (!staged || payload.message !== 'Commit staging fixture') throw new Error('No staged change');
        staged = false;
        return { next: working(), commit: guard.id, refresh_error: null };
      }
      if (command === 'sync_status') return syncView();
      if (command === 'synchronize') {
        fetched = true;
        return { view: syncView(), refresh_error: null };
      }
      if (command === 'preview_cleanup') {
        if (!fetched) throw new Error('Fetch first.');
        return [{ name: 'topic/done', upstream: 'origin/topic/done', tip: guard.id }];
      }
      if (command === 'delete_cleanup') {
        if (!payload.confirmed || JSON.stringify(payload.selected) !== '["topic/done"]') throw new Error('Explicit selection required.');
        return [{ name: 'topic/done', deleted: true }];
      }
      if (command === 'compare_branches') {
        return { generation: 4, comparison: {
          merge_base: initial.id,
          base_only: [{ id: docs.id, subject: docs.subject }],
          compare_only: [{ id: refine.id, subject: refine.subject }],
          files: [{ path: 'src/working.rs', status: 'M' }],
        } };
      }
      if (command === 'comparison_patch') return workingPatch;
      if (command === 'mutate_branch') {
        document.documentElement.dataset.lastChange = JSON.stringify(payload.change);
        return { snapshot: current(active), refresh_error: null };
      }
      if (command === 'commit_detail') {
        if (payload.id === guard.id) await new Promise(resolve => setTimeout(resolve, 450));
        return {
          message: payload.id === merge.id ? 'CSV export is now available. Historical rows keep their original column names.' : [remote, ...full].find(c => c.id === payload.id).subject,
          base: [remote, ...full].find(c => c.id === payload.id).parents[0],
          files: [{ status: 'M', path: 'src/export.rs' }, { status: 'R100', old: 'docs/export.md', path: 'docs/csv-export.md' }],
        };
      }
      if (command === 'file_patch') {
        if (window.deferNextPatch) {
          window.deferNextPatch = false;
          await new Promise(resolve => { window.finishDeferredPatch = resolve; });
        }
        return {
          binary: false, truncated: false,
          text: payload.index === 0
            ? '@@ -1,3 +1,4 @@\n fn write_csv() {\n-    write_rows(records);\n+    write_header(["date", "message"]);\n+    write_rows(records);\n }'
            : 'rename from docs/export.md\nrename to docs/csv-export.md',
        };
      }
      throw new Error('unknown command ' + command);
    } } };
  }, { capture });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('http://127.0.0.1:' + server.address().port);
  await page.getByRole('heading', { name: 'Explore your Git history' }).waitFor();
  const open = page.getByRole('button', { name: 'Open a folder…' });
  await open.click(); // cancelled picker leaves the welcome state intact
  await open.click(); // invalid folder retains the previous view
  await page.getByText('not a Git repository').waitFor();
  await open.click();
  await page.getByRole('heading', { name: 'git-graph-demo' }).waitFor();
  if (!capture) await page.getByText('<img src=x onerror=alert(1)> is a commit message', { exact: true }).first().waitFor();
  assert.equal(await page.locator('img[src="x"]').count(), 0);
  assert.equal(await page.locator('#history tr.commit').count(), capture ? 20 : 6);
  assert.equal(await page.locator('#history tr.connector').count(), 2);
  assert.equal(await page.locator('#inspector, #toggle-inspector, #resize-inspector').count(), 0);
  assert.equal(await page.locator('#details').isVisible(), false);
  const mergeRow = page.locator('tr.commit').filter({ hasText: 'Merge feature/csv-export' });
  await mergeRow.click();
  assert.equal(await mergeRow.getAttribute('aria-expanded'), 'true');
  await page.locator('tr.commit.selected + tr #details').waitFor();
  assert.ok(await page.locator('tr.commit.selected + tr .inline-graph line').count() > 0);
  await mergeRow.press('Enter');
  assert.equal(await page.locator('#details').isVisible(), false);
  await mergeRow.press('Space');
  await page.getByText(/CSV export is now available/).waitFor();
  await page.getByRole('button', { name: 'M src/export.rs' }).click();
  const commitModal = page.getByRole('dialog', { name: 'File diff: src/export.rs' });
  await commitModal.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
  await page.keyboard.press('Escape');
  await commitModal.waitFor({ state: 'hidden' });
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute('aria-label')), 'M src/export.rs');
  assert.equal(await mergeRow.getAttribute('aria-expanded'), 'true');
  await page.waitForTimeout(460);
  assert.match(await page.locator('#subject').textContent(), /^Merge feature/);
  await page.getByRole('searchbox', { name: 'Search loaded commits' }).fill('csv');
  await page.getByRole('button', { name: 'Next match' }).click();
  assert.equal(await page.locator('#history tr.connector').count(), 2);
  assert.match(await page.locator('#matches').textContent(), /\/ 2/);
  await page.getByRole('button', { name: 'Filters', exact: true }).click();
  await page.locator('#from').fill('2026-12-18');
  await page.locator('#through').fill('2026-12-17');
  await page.getByText('The end date must not precede the start date.').waitFor();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await page.getByRole('searchbox', { name: 'Search loaded commits' }).fill('');
  await page.getByRole('button', { name: 'Filters', exact: true }).click();
  await page.getByRole('button', { name: 'feature/csv-export', exact: true }).click();
  await page.locator('#scope').filter({ hasText: 'feature/csv-export' }).waitFor();
  assert.equal(await page.locator('#history tr.commit').count(), capture ? 16 : 2);
  await page.getByRole('button', { name: 'v0.1-demo', exact: true }).click();
  await page.locator('#subject').filter({ hasText: 'Merge feature/csv-export' }).waitFor();
  assert.equal(await page.locator('#history tr.commit').count(), capture ? 20 : 6);
  await page.getByRole('button', { name: '↻ Reload' }).click();
  await page.locator('#subject').filter({ hasText: 'Merge feature/csv-export' }).waitFor();
  await page.waitForFunction(() => !document.getElementById('reload').disabled);
  await page.getByRole('button', { name: 'M src/export.rs' }).click();
  await page.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
  assert.deepEqual(errors, []);
  if (!capture) {
    const mode = commitModal.getByRole('button', { name: 'Side by side' });
    const pathBeforeMode = await page.locator('#file-name').textContent();
    const selectedLines = await page.evaluate(async () => {
      const { createDiffView } = await import('/diff.mjs');
      const fixture = document.createElement('div');
      const mode = document.createElement('button');
      fixture.append(mode);
      const viewport = document.createElement('div');
      fixture.append(viewport);
      document.body.append(fixture);
      const view = createDiffView({ viewport, modeButton: mode });
      view.show({ text: '--- a\n+++ b\n@@ -2 +2 @@\n-old\n+new\n' }, { selectable: true });
      viewport.querySelector('button.add').click();
      mode.click();
      const rows = view.getSelection().map(item => item.rawIndex);
      if (viewport.querySelector('button.add').getAttribute('aria-pressed') !== 'true') throw new Error('Selection lost when changing mode');
      mode.click();
      fixture.remove();
      return rows;
    });
    assert.deepEqual(selectedLines, [4]);
    await mode.click();
    assert.equal(await mode.getAttribute('aria-pressed'), 'true');
    assert.equal(await mode.locator('svg').count(), 1);
    assert.ok(await page.locator('#patch .diff-pair').count() > 0);
    assert.equal(await page.locator('#file-name').textContent(), pathBeforeMode);
    await commitModal.getByRole('button', { name: 'Close' }).click();
    await commitModal.waitFor({ state: 'hidden' });
    await page.getByRole('button', { name: 'R100 docs/export.md → docs/csv-export.md' }).click();
    const renameModal = page.getByRole('dialog', { name: 'File diff: docs/export.md → docs/csv-export.md' });
    await renameModal.getByText('rename to docs/csv-export.md').waitFor();
    assert.equal(await renameModal.getByRole('button', { name: 'Side by side' }).getAttribute('aria-pressed'), 'true');
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'M src/export.rs' }).click();
    await commitModal.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
    await mode.click();
    await page.keyboard.press('Escape');
    await page.evaluate(() => { window.deferNextPatch = true; });
    await page.getByRole('button', { name: 'R100 docs/export.md → docs/csv-export.md' }).click();
    await renameModal.getByText('Loading diff…').waitFor();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'M src/export.rs' }).click();
    await commitModal.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
    await page.evaluate(() => window.finishDeferredPatch());
    assert.equal(await commitModal.getByText('rename to docs/csv-export.md').isVisible(), false);
    await page.keyboard.press('Escape');
    const branchButton = page.getByRole('button', { name: 'Toggle branches', exact: true });
    const leftHandle = page.getByRole('separator', { name: 'Resize branches' });
    const width = id => page.locator(id).evaluate(node => Math.round(node.getBoundingClientRect().width));
    const drag = async (handle, delta) => {
      await handle.waitFor();
      const bounds = await handle.boundingBox();
      assert.ok(bounds);
      const x = bounds.x + bounds.width / 2;
      const y = bounds.y + bounds.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + delta, y, { steps: 8 });
      await page.mouse.up();
    };
    const leftOriginal = await width('#refs-panel');
    await drag(leftHandle, 68);
    assert.equal(await width('#refs-panel'), leftOriginal + 68);
    await leftHandle.press('Home');
    assert.equal(await width('#refs-panel'), 122);
    await leftHandle.press('End');
    assert.equal(await width('#refs-panel'), Math.floor(1280 * .28));
    await leftHandle.dblclick();
    assert.equal(await width('#refs-panel'), leftOriginal);
    await drag(leftHandle, 68);
    const savedLeftWidth = await width('#refs-panel');
    const before = await page.locator('#history-scroll').evaluate(node => node.clientWidth);
    const rowHeight = await page.locator('#history tr.commit').first().evaluate(node => node.getBoundingClientRect().height);
    assert.ok(rowHeight <= 26, 'commit row height: ' + rowHeight);
    await page.getByRole('button', { name: 'Close branches', exact: true }).click();
    assert.equal(await page.evaluate(() => document.activeElement.id), 'toggle-refs');
    assert.equal(await branchButton.getAttribute('aria-pressed'), 'false');
    assert.equal(await page.locator('#refs-panel').isVisible(), false);
    assert.equal(await leftHandle.isVisible(), false);
    assert.ok(await page.locator('#history-scroll').evaluate(node => node.clientWidth) > before + 120);
    await branchButton.click();
    assert.equal(await page.locator('#refs-panel').isVisible(), true);
    assert.equal(await width('#refs-panel'), savedLeftWidth);
    await page.getByRole('button', { name: 'Close details', exact: true }).click();
    assert.equal(await mergeRow.getAttribute('aria-expanded'), 'false');
    await mergeRow.click();
    await page.setViewportSize({ width: 780, height: 520 });
    await page.waitForFunction(() => document.body.scrollWidth <= innerWidth);
    assert.ok(await width('.history') >= 225, 'commit history remains usable in a narrow window');
    await page.getByRole('button', { name: 'M src/export.rs' }).click();
    const diffBounds = await commitModal.boundingBox();
    assert.ok(diffBounds && diffBounds.x >= 0 && diffBounds.x + diffBounds.width <= 780);
    await page.keyboard.press('Escape');
    const openBounds = await page.getByRole('button', { name: 'Open repository…' }).boundingBox();
    assert.ok(openBounds && openBounds.x >= 0 && openBounds.x + openBounds.width <= 780);
    const scopeBounds = await page.locator('#branch-scope').boundingBox();
    const historyBounds = await page.locator('.history').boundingBox();
    assert.ok(scopeBounds && historyBounds && scopeBounds.x + scopeBounds.width <= historyBounds.x + historyBounds.width);
    await page.setViewportSize({ width: 1280, height: 800 });
    const branch = page.getByRole('combobox', { name: 'Graph branch' });
    const origin = page.getByRole('switch', { name: 'Include origin' });
    assert.equal(await branch.inputValue(), '');
    assert.equal(await origin.isChecked(), false);
    assert.equal(await branch.locator('option', { hasText: 'origin/main' }).count(), 0);
    await origin.focus();
    await origin.press('Space');
    await page.getByText('Origin-only update', { exact: true }).first().waitFor();
    assert.equal(await origin.isChecked(), true);
    if (process.env.GIT_GRAPH_ORIGIN_SCREENSHOT) {
      await page.locator('.history-head').screenshot({ path: process.env.GIT_GRAPH_ORIGIN_SCREENSHOT });
    }
    await branch.selectOption({ label: 'origin/main' });
    await page.locator('#scope').filter({ hasText: 'origin/main' }).waitFor();
    const group = kind => page.locator('details.ref-section[data-kind="' + kind + '"]');
    for (const kind of ['branch', 'remote', 'tag']) {
      const section = group(kind);
      await section.locator('summary').click();
      assert.equal(await section.evaluate(node => node.open), false);
      assert.equal(await section.locator('button').first().isVisible(), false);
      assert.match(await page.locator('#scope').textContent(), /origin\/main/);
      await section.locator('summary').press('Enter');
      assert.equal(await section.evaluate(node => node.open), true);
    }
    await page.locator('.origin-switch > span').last().click();
    await page.locator('#scope').filter({ hasText: 'All branches' }).waitFor();
    assert.equal(await origin.isChecked(), false);
    assert.equal(await branch.inputValue(), '');
    assert.equal(await page.locator('#history tr.commit').count(), 6);
    await branch.selectOption({ label: 'feature/csv-export' });
    await page.locator('#scope').filter({ hasText: 'feature/csv-export' }).waitFor();
    assert.equal(await page.locator('#history tr.commit').count(), 2);
    await branch.selectOption('');
    await page.locator('#scope').filter({ hasText: 'All branches' }).waitFor();

    const manage = page.getByRole('button', { name: 'Manage branches' });
    const editor = page.getByRole('dialog', { name: 'Manage branches' });
    await manage.click();
    await editor.getByLabel('Branch name', { exact: true }).fill('feature/new');
    await editor.getByRole('button', { name: 'Create branch' }).click();
    await editor.waitFor({ state: 'hidden' });
    const change = () => page.evaluate(() => JSON.parse(document.documentElement.dataset.lastChange));
    assert.match((await change()).commit, /^[0-9a-f]{40}$/);
    assert.equal((await change()).target, 'local');
    await manage.click();
    await editor.getByLabel('Action').selectOption('rename');
    await editor.getByLabel('Destination').selectOption('origin');
    await editor.getByLabel('Branch name', { exact: true }).fill('feature/old');
    await editor.getByLabel('New branch name').fill('feature/renamed');
    await editor.getByRole('button', { name: 'Rename branch' }).click();
    assert.equal(await editor.isVisible(), true);
    assert.equal((await change()).action, 'create');
    await editor.getByRole('checkbox', { name: 'I confirm renaming this branch on origin.' }).check();
    await editor.getByRole('button', { name: 'Rename branch' }).click();
    await editor.waitFor({ state: 'hidden' });
    assert.deepEqual(await change(), { action: 'rename', target: 'origin', name: 'feature/old',
      newName: 'feature/renamed', commit: null, confirmed: true });
    await manage.click();
    await editor.getByLabel('Action').selectOption('delete');
    await editor.getByLabel('Branch name', { exact: true }).fill('feature/new');
    await editor.getByRole('checkbox', { name: 'I confirm deleting this local branch.' }).check();
    await editor.getByRole('button', { name: 'Delete branch' }).click();
    await editor.waitFor({ state: 'hidden' });
    assert.equal((await change()).action, 'delete');
    await page.getByText('Merge feature/csv-export', { exact: true }).first().click();
    await page.getByRole('button', { name: 'M src/export.rs' }).click();
    await page.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();

    await page.keyboard.press('Escape');
    const theme = page.getByRole('switch', { name: 'Light mode' });
    assert.equal(await theme.getAttribute('aria-checked', { timeout: 3000 }), 'false');
    const darkBackground = await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor);
    await theme.focus();
    await theme.press('Space');
    assert.equal(await theme.getAttribute('aria-checked'), 'true');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'light');
    assert.notEqual(await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor), darkBackground);
    assert.equal(await page.locator('#history tr.commit').count(), capture ? 20 : 6);
    await page.getByRole('button', { name: 'M src/export.rs' }).click();
    await commitModal.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
    await page.keyboard.press('Escape');
    await page.evaluate(() => { window.failNextHistory = true; });
    await page.keyboard.press('Alt+b');
    const branchSearch = page.locator('#scope-query');
    await branchSearch.fill('CSV-EXPORT');
    await branchSearch.press('Enter');
    await page.getByText('Cannot load branch yet.').waitFor();
    assert.match(await page.locator('#subject').textContent(), /Merge feature/);
    await page.locator('#retry-load').click();
    await page.waitForFunction(() => document.getElementById('scope').textContent.includes('feature/csv-export'));
    await page.locator('#history tr.commit').last().click();
    const selectedSubject = await page.locator('#subject').textContent();
    await group('tag').locator('summary').click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem('git-graph.workspace.1')).collapsedRefGroups.includes('tag'));

    await page.reload();
    assert.equal(await theme.getAttribute('aria-checked'), 'true');
    // Change the global theme before opening the repo; its own theme wins.
    await theme.click();
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'dark');
    const recent = page.locator('#recent-list');
    await recent.getByText('/demo/git-graph-demo', { exact: true }).waitFor();
    await recent.getByText('/work/git-graph-demo', { exact: true }).waitFor();
    await recent.getByRole('button', { name: 'Locate /work/git-graph-demo' }).click();
    await recent.getByRole('button', { name: 'Forget /work/git-graph-demo' }).click();
    await recent.getByText('/work/git-graph-demo', { exact: true }).waitFor({ state: 'detached' });
    await recent.getByRole('button', { name: 'Pin /demo/git-graph-demo' }).click();
    await recent.getByRole('button', { name: 'Unpin /demo/git-graph-demo' }).waitFor();
    await recent.getByRole('button', { name: 'Open /demo/git-graph-demo' }).click();
    await page.getByRole('heading', { name: 'git-graph-demo' }).waitFor();
    await page.waitForFunction(() => document.getElementById('scope').textContent.includes('feature/csv-export'));
    assert.equal(await page.locator('#subject').textContent(), selectedSubject);
    assert.equal(await group('tag').evaluate(node => node.open), false);
    await group('tag').locator('summary').click();
    assert.equal(await width('#refs-panel'), savedLeftWidth);
    assert.equal(await theme.getAttribute('aria-checked'), 'true');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'light');
    assert.equal(await page.locator('html').evaluate(node => getComputedStyle(node).colorScheme), 'light');
    await theme.click();
    assert.equal(await theme.getAttribute('aria-checked'), 'false');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'dark');
    assert.equal(await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor), darkBackground);

    const workingRow = page.getByRole('button', { name: 'Working Changes', exact: true });
    const work = page.getByRole('region', { name: 'Working Changes' });
    assert.equal(await workingRow.getAttribute('aria-expanded'), 'false');
    const workBounds = await workingRow.boundingBox();
    const historyBoundsForWork = await page.locator('#history-scroll').boundingBox();
    assert.ok(workBounds && historyBoundsForWork && workBounds.width >= historyBoundsForWork.width - 24);
    assert.ok(workBounds.y + workBounds.height <= historyBoundsForWork.y, 'working changes appear above the commit list');
    assert.equal(await work.isVisible(), false);
    const commitCount = await page.locator('#history tr.commit').count();
    await workingRow.press('Enter');
    await work.getByRole('button', { name: 'M src/working.rs', exact: true }).waitFor();
    assert.equal(await workingRow.getAttribute('aria-expanded'), 'true');
    assert.equal(await page.locator('#history tr.commit').count(), commitCount, 'working changes are not a commit');
    await workingRow.press('Escape');
    assert.equal(await work.isVisible(), false);
    assert.equal(await workingRow.evaluate(node => node === document.activeElement), true);
    await workingRow.click();
    await work.getByRole('button', { name: 'M src/working.rs', exact: true }).click();
    if (process.env.GIT_GRAPH_WORKING_SCREENSHOT) {
      await work.getByText('+selected update', { exact: true }).waitFor();
      await page.locator('.history').screenshot({ path: process.env.GIT_GRAPH_WORKING_SCREENSHOT });
    }
    await work.getByRole('button', { name: 'Select hunk 1' }).click();
    await work.getByRole('button', { name: 'Stage selected lines (1)', exact: true }).click();
    await work.getByRole('heading', { name: 'Staged · 1', exact: true }).waitFor();
    const message = work.getByRole('textbox', { name: 'Commit message', exact: true });
    await message.fill('Simulate a failed commit');
    await work.getByRole('button', { name: 'Commit staged changes' }).click();
    await work.getByText(/No staged change/).waitFor();
    assert.equal(await message.inputValue(), 'Simulate a failed commit');
    await work.getByRole('button', { name: 'Refresh', exact: true }).click();
    await work.getByRole('heading', { name: 'Staged · 1', exact: true }).waitFor();
    await message.fill('Commit staging fixture');
    await work.getByRole('button', { name: 'Commit staged changes' }).click();
    await page.locator('#notice').filter({ hasText: 'Committed' }).waitFor();

    await page.evaluate(() => { window.conflictFixture = true; });
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    await work.getByText(/1 unresolved conflict/).waitFor();
    await work.getByRole('button', { name: 'UU note.txt' }).click();
    assert.equal(await work.getByRole('button', { name: 'Stage file', exact: true }).isEnabled(), false);
    assert.equal(await work.getByRole('button', { name: 'Commit staged changes' }).isEnabled(), false);
    await work.getByRole('button', { name: 'Open in text editor' }).click();
    await work.getByText(/Editor requested/).waitFor();
    await page.evaluate(() => { window.conflictFixture = false; });
    await work.getByRole('button', { name: 'Refresh' }).click();
    await work.getByText(/1 unresolved conflict/).waitFor({ state: 'hidden' });

    await page.getByRole('button', { name: 'Compare', exact: true }).click();
    const compare = page.getByRole('dialog', { name: 'Compare branches' });
    await compare.getByRole('button', { name: 'Compare branches', exact: true }).click();
    await compare.getByText('Only in compare branch').waitFor();
    await compare.getByRole('button', { name: 'Modified file: src/working.rs' }).click();
    await compare.getByText('+selected update', { exact: true }).waitFor();
    await compare.getByRole('button', { name: 'Close' }).click();

    await page.getByRole('button', { name: 'Sync', exact: true }).click();
    const sync = page.getByRole('dialog', { name: 'Sync with origin' });
    await sync.getByRole('button', { name: 'Fetch origin' }).click();
    await sync.getByText('Git fetch finished.', { exact: true }).waitFor();
    await sync.getByRole('button', { name: 'Preview cleanup' }).click();
    await sync.getByRole('checkbox', { name: 'topic/done (origin/topic/done gone)' }).check();
    assert.equal(await sync.getByRole('button', { name: 'Delete selected' }).isEnabled(), false);
    await sync.getByRole('checkbox', { name: 'Confirm deleting the selected local branches' }).check();
    await sync.getByRole('button', { name: 'Delete selected' }).click();
    await sync.getByText('Deleted topic/done', { exact: true }).waitFor();
    await sync.getByRole('button', { name: 'Close' }).click();
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    assert.equal(await message.inputValue(), '');
    await message.fill('First repository draft\n\nUnfinished body');
    await page.evaluate(() => { window.fixtureNextRepository = [42, 1]; });
    await page.locator('#open').click();
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    assert.equal(await message.inputValue(), '');
    await message.fill('Second repository draft');
    await page.evaluate(() => { window.fixtureNextRepository = [1, 71]; });
    await page.locator('#open').click();
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    assert.equal(await message.inputValue(), 'First repository draft\n\nUnfinished body');

    await page.reload();
    await page.getByRole('button', { name: 'Open /demo/git-graph-demo' }).click();
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    assert.equal(await message.inputValue(), 'First repository draft\n\nUnfinished body');
    await work.getByRole('button', { name: 'Discard draft', exact: true }).click();
    await work.getByRole('button', { name: 'Keep draft', exact: true }).click();
    assert.equal(await message.inputValue(), 'First repository draft\n\nUnfinished body');
    await work.getByRole('button', { name: 'Discard draft', exact: true }).click();
    await work.getByRole('button', { name: 'Confirm discard draft', exact: true }).click();
    assert.equal(await message.inputValue(), '');
    await page.reload();
    await page.getByRole('button', { name: 'Open /demo/git-graph-demo' }).click();
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    assert.equal(await message.inputValue(), '');
    await message.fill('Draft that cannot be discarded');
    await page.evaluate(() => {
      const remove = Storage.prototype.removeItem;
      const write = Storage.prototype.setItem;
      Storage.prototype.removeItem = function (key) {
        if (key.startsWith('git-graph.commit-draft.')) throw new DOMException('Blocked', 'SecurityError');
        return remove.call(this, key);
      };
      Storage.prototype.setItem = function (key, value) {
        if (key.startsWith('git-graph.commit-draft.')) throw new DOMException('Full', 'QuotaExceededError');
        return write.call(this, key, value);
      };
    });
    await work.getByRole('button', { name: 'Discard draft', exact: true }).click();
    await work.getByRole('button', { name: 'Confirm discard draft', exact: true }).click();
    await work.getByText('The saved draft could not be removed.').waitFor({ timeout: 4000 });
    assert.equal(await message.inputValue(), 'Draft that cannot be discarded');
    await work.getByRole('button', { name: 'Keep draft', exact: true }).click();
    await message.fill('Draft while storage is full');
    await work.getByText('Draft could not be saved on this device. Copy it before leaving.').waitFor({ timeout: 4000 });
    assert.equal(await message.inputValue(), 'Draft while storage is full');
    await page.addInitScript(() => {
      const read = Storage.prototype.getItem;
      Storage.prototype.getItem = function (key) {
        if (key.startsWith('git-graph.commit-draft.')) throw new DOMException('Blocked', 'SecurityError');
        return read.call(this, key);
      };
    });
    await page.reload();
    await page.getByRole('button', { name: 'Open /demo/git-graph-demo' }).click();
    await page.getByRole('button', { name: 'Working Changes', exact: true }).click();
    await work.getByText('The saved draft could not be read.').waitFor({ timeout: 4000 });
    // Keyboard-open can switch repositories while a pointer is still held down.
    await page.evaluate(() => { window.fixtureNextRepository = [99, 99]; });
    const grip = await leftHandle.boundingBox();
    assert.ok(grip);
    const gripX = grip.x + grip.width / 2;
    const gripY = grip.y + grip.height / 2;
    await page.mouse.move(gripX, gripY);
    await page.mouse.down();
    await page.keyboard.press('Control+o');
    await page.waitForFunction(() => localStorage.getItem('git-graph.workspace.99') !== null);
    await page.mouse.move(gripX + 90, gripY, { steps: 6 });
    await page.mouse.up();
    assert.equal(await width('#refs-panel'), leftOriginal, 'changing repos cancels an active drag');

    const rawSubject = await page.locator('#history .commit-subject').first().textContent();
    const language = page.locator('#language');
    const menu = page.getByRole('menu');
    const english = page.getByRole('menuitemradio', { name: 'English' });
    const vietnamese = page.getByRole('menuitemradio', { name: 'Tiếng Việt' });
    assert.equal((await language.textContent()).trim(), '', 'toolbar shows only a flag');
    await language.focus();
    await language.press('ArrowDown');
    assert.equal(await english.getAttribute('aria-checked'), 'true');
    await page.keyboard.press('Escape');
    await menu.waitFor({ state: 'hidden' });
    assert.equal(await language.evaluate(node => document.activeElement === node), true);
    await language.click();
    await page.keyboard.press('Tab');
    await menu.waitFor({ state: 'hidden' });
    await language.click();
    await page.locator('.branding').click();
    await menu.waitFor({ state: 'hidden' });
    await language.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    assert.equal(await vietnamese.evaluate(node => document.activeElement === node), true);
    await page.keyboard.press('Enter');
    await menu.waitFor({ state: 'hidden' });
    assert.equal(await page.locator('html').getAttribute('lang'), 'vi');
    assert.equal(await page.locator('#footer-repo').textContent(), '/demo/git-graph-demo');
    await page.getByRole('button', { name: 'Ngôn ngữ: Tiếng Việt' }).waitFor();
    await page.getByRole('button', { name: 'Mở repo…' }).waitFor();
    await page.getByText('Nhánh cục bộ', { exact: true }).waitFor();
    await page.getByText('Tất cả nhánh', { exact: true }).first().waitFor();
    assert.equal(await page.locator('#history .commit-subject').first().textContent(), rawSubject);
    assert.equal(await page.locator('#open svg').count(), 1);
    assert.equal((await page.locator('#open').textContent()).trim(), '');
    await page.setViewportSize({ width: 780, height: 520 });
    await page.waitForFunction(() => document.body.scrollWidth <= innerWidth);
    const languageBounds = await language.boundingBox();
    assert.ok(languageBounds && languageBounds.x + languageBounds.width <= 780);
    await language.click();
    const menuBounds = await menu.boundingBox();
    assert.ok(menuBounds && menuBounds.x >= 0 && menuBounds.x + menuBounds.width <= 780);
    assert.ok(Math.abs(menuBounds.x + menuBounds.width - (languageBounds.x + languageBounds.width)) <= 1);
    if (process.env.GIT_GRAPH_LANGUAGE_SCREENSHOT) {
      await page.screenshot({ path: process.env.GIT_GRAPH_LANGUAGE_SCREENSHOT });
    }
    await page.keyboard.press('Escape');
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.reload();
    await page.getByRole('heading', { name: 'Xem lịch sử Git' }).waitFor();
    await language.click();
    assert.equal(await vietnamese.getAttribute('aria-checked'), 'true');
    await english.click();
    await page.getByRole('heading', { name: 'Explore your Git history' }).waitFor();
    assert.deepEqual(errors, []);
  }
  if (capture) {
    const output = process.env.GIT_GRAPH_CAPTURE_DIR || 'test-results';
    await page.screenshot({ path: join(output, 'desktop-diff.png') });
    await page.keyboard.press('Escape');
    await page.screenshot({ path: join(output, 'desktop-preview.png') });
  }
  console.log('Desktop UI smoke passed: open/cancel/error, lanes, merge detail, patch, stale response, search, dates, branch, tag, reload, compact layout, theme, cached origin, branch management, and persistent repository-scoped commit drafts.');
} finally {
  await context?.close();
  await browser?.close();
  server.close();
}
