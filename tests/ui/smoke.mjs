import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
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
const temp = await mkdtemp(join(tmpdir(), 'git-graph-browser-'));
const capture = process.env.GIT_GRAPH_CAPTURE === '1';
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
let browser;
let context;
try {
  browser = await chromium.launch({ executablePath: process.env.GIT_GRAPH_CHROMIUM || undefined });
  context = await browser.newContext({ viewport: { width: 1280, height: 800 }, ...(capture && { recordVideo: { dir: temp, size: { width: 1280, height: 800 } } }) });
  await context.addInitScript(({ capture }) => {
    const make = (n, subject, author, date, parents = []) => ({
      id: String(n).padEnd(40, 'a'), subject, author, date, parents,
      email: 'dev@example.invalid', authored: date + 'T09:00:00+07:00', committed: date + 'T09:00:00+07:00',
    });
    const initial = make(1, 'Start the demo workspace', 'Lê Minh', '2026-12-11');
    const refine = make(2, 'Refine the CSV export', 'Hà Nguyễn', '2026-12-12', [initial.id]);
    const docs = make(3, 'Document keyboard shortcuts', 'Lê Minh', '2026-12-13', [initial.id]);
    const merge = make(4, 'Merge feature/csv-export', 'Lê Minh', '2026-12-15', [docs.id, refine.id]);
    const release = make(5, 'Prepare the desktop preview', 'Hà Nguyễn', '2026-12-16', [merge.id]);
    const guard = make(6, capture ? 'Polish the repository picker' : '<img src=x onerror=alert(1)> is a commit message', 'Lê Minh', '2026-12-17', [release.id]);
    const full = [guard, release, merge, docs, refine, initial];
    const refs = [
      { name: 'main', kind: 'branch', target: guard.id },
      { name: 'feature/csv-export', kind: 'branch', target: refine.id },
      { name: 'origin/main', kind: 'remote', target: guard.id },
      { name: 'v0.1-demo', kind: 'tag', target: merge.id },
    ];
    let revision = 0;
    let active = { kind: 'all' };
    let picker = 0;
    const current = selection => {
      active = selection;
      const branch = selection.kind === 'branch' && selection.index === 1;
      const commits = branch ? [refine, initial] : full;
      const rows = branch
        ? [{ commit: 0, cells: [18], limits: [] }, { commit: 1, cells: [17], limits: [] }]
        : [
          { commit: 0, cells: [18], limits: [] }, { commit: 1, cells: [19], limits: [] },
          { commit: 2, cells: [19], limits: [] }, { commit: null, cells: [11, 6], limits: [] },
          { commit: 3, cells: [19, 3], limits: [] }, { commit: 4, cells: [3, 19], limits: [] },
          { commit: null, cells: [11, 5], limits: [] }, { commit: 5, cells: [17], limits: [] },
        ];
      return { revision: ++revision, selection, view: { repository: 'git-graph-demo', directory: '/demo/git-graph-demo', head: 'main', refs, commits, rows, lanes: branch ? 1 : 2, truncated: false } };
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
      if (command === 'load_history') return current(payload.selection.kind === 'reload' ? active : payload.selection);
      if (command === 'commit_detail') {
        if (payload.id === guard.id) await new Promise(resolve => setTimeout(resolve, 450));
        return {
          message: payload.id === merge.id ? 'CSV export is now available. Historical rows keep their original column names.' : full.find(c => c.id === payload.id).subject,
          base: full.find(c => c.id === payload.id).parents[0],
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
  const pause = () => capture ? page.waitForTimeout(1800) : Promise.resolve();
  await page.goto('http://127.0.0.1:' + server.address().port);
  await page.getByRole('heading', { name: 'Explore your Git history' }).waitFor();
  const open = page.getByRole('button', { name: 'Open a folder…' });
  await pause();
  await open.click(); // cancelled picker leaves the welcome state intact
  await open.click(); // invalid folder retains the previous view
  await page.getByText('not a Git repository').waitFor();
  await open.click();
  await page.getByRole('heading', { name: 'git-graph-demo' }).waitFor();
  if (!capture) await page.getByText('<img src=x onerror=alert(1)> is a commit message', { exact: true }).first().waitFor();
  assert.equal(await page.locator('img[src="x"]').count(), 0);
  assert.equal(await page.locator('#history tr.commit').count(), 6);
  assert.equal(await page.locator('#history tr.connector').count(), 2);
  await page.getByText('Merge feature/csv-export', { exact: true }).first().click();
  await page.getByText(/CSV export is now available/).waitFor();
  await page.getByRole('button', { name: 'M src/export.rs' }).click();
  await page.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
  await page.waitForTimeout(460);
  assert.match(await page.locator('#subject').textContent(), /^Merge feature/);
  await pause();
  await page.getByRole('searchbox', { name: 'Search loaded commits' }).fill('csv');
  await page.getByRole('button', { name: 'Next match' }).click();
  assert.equal(await page.locator('#history tr.connector').count(), 2);
  assert.match(await page.locator('#matches').textContent(), /\/ 2/);
  await pause();
  await page.getByRole('button', { name: 'Filters', exact: true }).click();
  await page.locator('#from').fill('2026-12-18');
  await page.locator('#through').fill('2026-12-17');
  await page.getByText('The end date must not precede the start date.').waitFor();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await page.getByRole('searchbox', { name: 'Search loaded commits' }).fill('');
  await page.getByRole('button', { name: 'Filters', exact: true }).click();
  await page.getByRole('button', { name: 'feature/csv-export', exact: true }).click();
  await page.locator('#scope').filter({ hasText: 'feature/csv-export' }).waitFor();
  assert.equal(await page.locator('#history tr.commit').count(), 2);
  await pause();
  await page.getByRole('button', { name: 'v0.1-demo', exact: true }).click();
  await page.locator('#subject').filter({ hasText: 'Merge feature/csv-export' }).waitFor();
  assert.equal(await page.locator('#history tr.commit').count(), 6);
  await page.getByRole('button', { name: '↻ Reload' }).click();
  await page.locator('#subject').filter({ hasText: 'Merge feature/csv-export' }).waitFor();
  await page.waitForFunction(() => !document.getElementById('reload').disabled);
  await page.getByRole('button', { name: 'M src/export.rs' }).click();
  await page.locator('#patch .add').filter({ hasText: 'write_header' }).waitFor();
  assert.deepEqual(errors, []);
  if (!capture) {
    const theme = page.getByRole('combobox', { name: 'Color theme' });
    assert.equal(await theme.inputValue(), 'dark');
    const darkBackground = await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor);
    await theme.selectOption('light');
    await page.waitForFunction(() => document.documentElement.dataset.nativeTheme === 'light');
    assert.notEqual(await page.locator('html').evaluate(node => getComputedStyle(node).backgroundColor), darkBackground);
    assert.equal(await page.locator('#history tr.commit').count(), 6);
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
    await pause();
    await page.screenshot({ path: join(output, 'desktop-preview.png') });
    const video = page.video();
    await context.close();
    await video.saveAs(join(output, 'desktop-preview.webm'));
  }
  console.log('Desktop UI smoke passed: open/cancel/error, lanes, merge detail, patch, stale response, search, dates, branch, tag, reload.');
} finally {
  await context?.close();
  await browser?.close();
  server.close();
  await rm(temp, { recursive: true, force: true });
}
