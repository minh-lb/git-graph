import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { chromium } from 'playwright';

const assets = { '/': 'text/html', '/style.css': 'text/css', '/mark.svg': 'image/svg+xml', '/app.mjs': 'text/javascript', '/model.mjs': 'text/javascript' };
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
      return { revision: ++revision, selection, view: { repository: 'git-graph-demo', directory: '/demo/git-graph-demo', head: 'main',
        refs: refs.filter(ref => includeOrigin || ref.kind !== 'remote'), include_origin: includeOrigin, commits, rows,
        lanes: branch && !originBranch ? 1 : 2, truncated: false } };
    };
    window.__TAURI__ = { core: { async invoke(command, payload) {
      if (command === 'set_color_theme') {
        document.documentElement.dataset.nativeTheme = payload.theme;
        return null;
      }
      if (command === 'open_repository') {
        if (++picker === 1) return null;
        if (picker === 2) throw new Error('not a Git repository');
        return current({ kind: 'all' });
      }
      if (payload.revision !== revision) throw new Error('stale snapshot');
      if (command === 'load_history') {
        if (payload.selection.kind === 'origin') {
          includeOrigin = payload.selection.include;
          if (!includeOrigin && active.kind === 'branch' && active.index === 2) active = { kind: 'all' };
          return current(active);
        }
        return current(payload.selection.kind === 'reload' ? active : payload.selection);
      }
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
      if (command === 'file_patch') return {
        binary: false, truncated: false,
        text: payload.index === 0
          ? '@@ -1,3 +1,4 @@\n fn write_csv() {\n-    write_rows(records);\n+    write_header(["date", "message"]);\n+    write_rows(records);\n }'
          : 'rename from docs/export.md\nrename to docs/csv-export.md',
      };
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
  await page.getByText('Merge feature/csv-export', { exact: true }).first().click();
  await page.getByText(/CSV export is now available/).waitFor();
  await page.getByRole('button', { name: 'M src/export.rs' }).click();
  await page.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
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
    const branchButton = page.getByRole('button', { name: 'Toggle branches', exact: true });
    const detailButton = page.getByRole('button', { name: 'Toggle commit inspector', exact: true });
    const before = await page.locator('#history-scroll').evaluate(node => node.clientWidth);
    const rowHeight = await page.locator('#history tr.commit').first().evaluate(node => node.getBoundingClientRect().height);
    assert.ok(rowHeight <= 26, 'commit row height: ' + rowHeight);
    await branchButton.click();
    await detailButton.click();
    assert.equal(await branchButton.getAttribute('aria-pressed'), 'false');
    assert.equal(await detailButton.getAttribute('aria-pressed'), 'false');
    assert.equal(await page.locator('#refs-panel').isVisible(), false);
    assert.equal(await page.locator('#inspector').isVisible(), false);
    assert.ok(await page.locator('#history-scroll').evaluate(node => node.clientWidth) > before + 350);
    await branchButton.click();
    await detailButton.click();
    assert.equal(await page.locator('#refs-panel').isVisible(), true);
    assert.equal(await page.locator('#inspector').isVisible(), true);
    assert.match(await page.locator('#patch').textContent(), /write_header/);
    await page.setViewportSize({ width: 780, height: 520 });
    assert.equal(await page.locator('body').evaluate(node => node.scrollWidth <= innerWidth), true);
    assert.equal(await page.getByRole('button', { name: 'Open repository…' }).isVisible(), true);
    await page.setViewportSize({ width: 1280, height: 800 });
    const branch = page.getByRole('combobox', { name: 'Graph branch' });
    const origin = page.getByRole('checkbox', { name: 'Include origin' });
    assert.equal(await branch.inputValue(), '');
    assert.equal(await origin.isChecked(), false);
    assert.equal(await branch.locator('option', { hasText: 'origin/main' }).count(), 0);
    await origin.check();
    await page.getByText('Origin-only update', { exact: true }).first().waitFor();
    await branch.selectOption({ label: 'origin/main' });
    await page.locator('#scope').filter({ hasText: 'origin/main' }).waitFor();
    await origin.uncheck();
    await page.locator('#scope').filter({ hasText: 'All branches' }).waitFor();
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

    const theme = page.getByRole('combobox', { name: 'Color theme' });
    assert.equal(await theme.inputValue(), 'dark');
    const darkBackground = await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor);
    await theme.selectOption('light');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'light');
    assert.notEqual(await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor), darkBackground);
    assert.equal(await page.locator('#history tr.commit').count(), capture ? 20 : 6);
    assert.match(await page.locator('#patch').textContent(), /write_header/);
    await page.reload();
    assert.equal(await theme.inputValue(), 'light');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'light');
    assert.equal(await page.locator('html').evaluate(node => getComputedStyle(node).colorScheme), 'light');
    await theme.selectOption('dark');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'dark');
    assert.equal(await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor), darkBackground);
  }
  if (capture) {
    const output = process.env.GIT_GRAPH_CAPTURE_DIR || 'test-results';
    await page.screenshot({ path: join(output, 'desktop-preview.png') });
  }
  console.log('Desktop UI smoke passed: open/cancel/error, lanes, merge detail, patch, stale response, search, dates, branch, tag, reload, compact layout, theme, cached origin and branch management.');
} finally {
  await context?.close();
  await browser?.close();
  server.close();
}
