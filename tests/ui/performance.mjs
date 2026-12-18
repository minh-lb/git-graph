import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const count = 500;
const samples = 30;
const root = process.env.GIT_GRAPH_UI_DIR || fileURLToPath(new URL('../../ui/', import.meta.url));
const assets = { '/': 'text/html', '/style.css': 'text/css', '/mark.svg': 'image/svg+xml', '/app.mjs': 'text/javascript', '/model.mjs': 'text/javascript', '/diff.mjs': 'text/javascript', '/working.mjs': 'text/javascript', '/compare.mjs': 'text/javascript', '/sync.mjs': 'text/javascript', '/i18n.mjs': 'text/javascript', '/vi-static.mjs': 'text/javascript', '/vi-app.mjs': 'text/javascript', '/vi-working.mjs': 'text/javascript', '/vi-sync.mjs': 'text/javascript' };
const server = createServer(async (req, res) => {
  if (!Object.hasOwn(assets, req.url)) return res.writeHead(404).end();
  res.writeHead(200, { 'Content-Type': assets[req.url] });
  res.end(await readFile(resolve(root, req.url === '/' ? 'index.html' : req.url.slice(1))));
});
await new Promise(ok => server.listen(0, '127.0.0.1', ok));

function report(label, measurements) {
  const values = measurements.sort((a, b) => a - b);
  const ms = q => values[Math.ceil(values.length * q) - 1].toFixed(2);
  console.log(label + ': p50=' + ms(.5) + ' ms p95=' + ms(.95) + ' ms n=' + values.length);
}

let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.GIT_GRAPH_CHROMIUM || undefined });
  console.log('Chromium ' + browser.version() + '; viewport 1280x800');
  await runCase(browser, false);
  await runCase(browser, true);
} finally {
  await browser?.close();
  server.close();
}

async function runCase(browser, wide) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  try {
    await page.addInitScript(({ count, wide }) => {
      const lanes = wide ? 64 : 1;
      const hex = n => n.toString(16).padStart(40, '0');
      const commits = Array.from({ length: count }, (_, i) => ({
        id: hex(count - i),
        subject: i % 17 === 0 ? 'Refine CSV export ' + i : 'Update README entry ' + i,
        author: 'Demo Author',
        email: 'demo@example.invalid',
        date: '2026-12-17',
        authored: '2026-12-17T08:00:00Z',
        committed: '2026-12-17T08:00:00Z',
        parents: wide && i === 0
          ? Array.from({ length: lanes }, (_, lane) => hex(count - 1 - lane))
          : [hex(count - i - (wide ? lanes : 1) > 0 ? count - i - (wide ? lanes : 1) : 1000 + i)],
      }));
      const refs = Array.from({ length: wide ? lanes + 1 : 24 }, (_, i) => ({
        name: i === 0 ? 'main' : 'work/topic-' + i,
        kind: 'branch',
        target: commits[wide ? i : i * 13].id,
      }));
      const rows = [{ commit: 0, cells: [18], limits: [] }];
      if (wide) {
        // Fan out into parallel paths below the first commit, then give every
        // visible lane an independent history and a truncation marker.
        for (let lane = 1; lane < lanes; lane++) {
          rows.push({ commit: null, cells: [lane === lanes - 1 ? 9 : 11, ...Array(lane - 1).fill(79), 6], limits: [] });
        }
      }
      commits.slice(1).forEach((_, i) => {
        const cells = Array(lanes).fill(3);
        cells[i % lanes] = 19;
        rows.push({ commit: i + 1, cells, limits: [] });
      });
      rows.push({ commit: null, cells: Array(lanes).fill(33), limits: ['History limit'] });
      let revision = 0;
      let selection = { kind: 'all' };
      window.__TAURI__ = { core: { async invoke(command, payload) {
        if (command === 'open_repository' || command === 'load_history') {
          if (payload?.selection && payload.selection.kind !== 'reload') selection = payload.selection;
          let view = { refs, commits, rows, lanes, truncated: true };
          if (wide && selection.kind === 'branch') {
            const branch = selection.index;
            const oneBranch = commits.slice(branch).filter((_, i) => i % lanes === 0);
            view = {
              refs, commits: oneBranch, lanes: 1, truncated: false,
              rows: oneBranch.map((_, i) => ({
                commit: i,
                cells: [16 | (i ? 1 : 0) | (i + 1 < oneBranch.length ? 2 : 0)],
                limits: [],
              })),
            };
          }
          return { revision: ++revision, selection, view: {
            repository: 'performance-fixture', directory: '/demo/performance-fixture', head: 'main',
            ...view,
          } };
        }
        if (command === 'commit_detail') return { message: '', files: [] };
        return null;
      } } };
    }, { count, wide });
    await page.goto('http://127.0.0.1:' + server.address().port);
    await page.getByRole('button', { name: 'Open a folder…' }).click();
    const rows = page.locator('#history tr.commit');
    await rows.first().waitFor();
    assert.equal(await rows.count(), count);
    const layout = await page.evaluate(() => {
      const scroll = document.getElementById('history-scroll');
      const box = scroll.getBoundingClientRect();
      const rows = [...document.querySelectorAll('#history tr.commit')];
      return {
        rowHeight: rows[0].getBoundingClientRect().height,
        visibleCommits: rows.filter(row => row.getBoundingClientRect().bottom <= box.bottom).length,
        branches: document.querySelectorAll('#refs [data-kind="branch"] button').length,
        horizontalScroll: scroll.scrollWidth > scroll.clientWidth,
        edgePaths: document.querySelectorAll('#history svg path.edge').length,
      };
    });
    console.log((wide ? 'Wide graph' : 'Linear history') + ' layout: ' + JSON.stringify(layout));
    if (wide) {
      assert.equal(layout.branches, 65);
      assert.ok(layout.horizontalScroll, 'wide lanes must be horizontally scrollable');
      const dropdown = page.getByRole('combobox', { name: 'Graph branch' });
      if (await dropdown.count()) {
        assert.equal(await dropdown.locator('optgroup[label="Local"] option').count(), 65);
        assert.ok(layout.visibleCommits >= 6, 'merge connectors should not consume the entire viewport');
        await dropdown.selectOption({ label: 'work/topic-64' });
      } else {
        await page.getByRole('button', { name: 'work/topic-64', exact: true }).click();
      }
      await page.waitForFunction(() => document.getElementById('scope').textContent === 'work/topic-64');
      assert.equal(await rows.count(), 7);
      const selected = await page.locator('#history tr.commit.selected .commit-subject').textContent();
      assert.equal(selected, 'Update README entry 64');
      if (await dropdown.count()) await dropdown.selectOption('');
      else await page.locator('#refs button.scope-button').first().click();
      await page.waitForFunction(() => document.querySelectorAll('#history tr.commit').length === 500);
      const third = rows.nth(2);
      await third.click();
      await page.locator('#history tr.commit.selected + tr #details').waitFor();
      assert.equal(await page.locator('.inline-graph line').count(), 64, 'all active lanes stay connected below an expanded row');
      await third.press('Escape');
      assert.equal(await page.locator('#history #details').count(), 0);

    }

    const result = await page.evaluate(async ({ samples, wide }) => {
      const $ = id => document.getElementById(id);
      const reload = $('reload');
      const search = $('query');
      const match = $('matches');
      const paint = () => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
      const loadTimes = [];
      const searchTimes = [];
      const searchWork = [];
      const branchTimes = [];
      for (let i = -3; i < samples; i++) {
        if (wide) {
          const start = performance.now();
          $('refs').querySelector('[aria-label="work/topic-64"]').click();
          await paint();
          if ($('scope').textContent !== 'work/topic-64' || document.querySelectorAll('#history tr.commit').length !== 7) {
            throw new Error('Branch switch did not display the selected branch');
          }
          if (i >= 0) branchTimes.push(performance.now() - start);
        }
        let start = performance.now();
        if (wide) $('refs').querySelector('button.scope-button').click();
        else reload.click();
        await paint();
        if (reload.disabled || document.querySelectorAll('#history tr.commit').length !== 500) {
          throw new Error('History did not render between two frames');
        }
        if (i >= 0) loadTimes.push(performance.now() - start);
        start = performance.now();
        search.value = i % 2 ? 'readme' : 'csv';
        search.dispatchEvent(new Event('input', { bubbles: true }));
        if (i >= 0) searchWork.push(performance.now() - start);
        await paint();
        if (!match.textContent) throw new Error('Search did not update');
        if (i >= 0) searchTimes.push(performance.now() - start);
      }
      return { loadTimes, searchTimes, searchWork, branchTimes };
    }, { samples, wide });
    report(wide ? 'Switch back to all branches (500 rows), including paint' : 'Render 500 rows, including paint', result.loadTimes);
    report('Search 500 rows, including paint', result.searchTimes);
    report('Search handler only', result.searchWork);
    if (wide) report('Switch to one branch, including paint', result.branchTimes);
  } finally {
    await page.close();
  }
}
