import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const count = 500;
const samples = 30;
const root = process.env.GIT_GRAPH_UI_DIR || fileURLToPath(new URL('../../ui/', import.meta.url));
const assets = { '/': 'text/html', '/style.css': 'text/css', '/mark.svg': 'image/svg+xml', '/app.mjs': 'text/javascript', '/model.mjs': 'text/javascript' };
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
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  await page.addInitScript(count => {
    const hex = n => n.toString(16).padStart(40, '0');
    const commits = Array.from({ length: count }, (_, i) => ({
      id: hex(count - i),
      subject: i % 17 === 0 ? 'Refine CSV export ' + i : 'Update README entry ' + i,
      author: 'Demo Author',
      email: 'demo@example.invalid',
      date: '2026-12-17',
      authored: '2026-12-17T08:00:00Z',
      committed: '2026-12-17T08:00:00Z',
      parents: [hex(count - i - 1)],
    }));
    const refs = Array.from({ length: 24 }, (_, i) => ({
      name: i === 0 ? 'main' : 'work/topic-' + i,
      kind: 'branch',
      target: commits[i * 13].id,
    }));
    const rows = commits.map((_, i) => ({ commit: i, cells: [i ? 19 : 18], limits: [] }));
    rows.push({ commit: null, cells: [33], limits: ['History limit'] });
    let revision = 0;
    window.__TAURI__ = { core: { async invoke(command) {
      if (command === 'open_repository' || command === 'load_history') {
        return { revision: ++revision, selection: { kind: 'all' }, view: {
          repository: 'performance-fixture', directory: '/demo/performance-fixture', head: 'main',
          refs, commits, rows, lanes: 1, truncated: true,
        } };
      }
      if (command === 'commit_detail') return { message: '', files: [] };
      return null;
    } } };
  }, count);
  await page.goto('http://127.0.0.1:' + server.address().port);
  await page.getByRole('button', { name: 'Open a folder…' }).click();
  const rows = page.locator('#history tr.commit');
  await rows.first().waitFor();
  assert.equal(await rows.count(), count);
  const layout = await page.evaluate(() => {
    const box = document.getElementById('history-scroll').getBoundingClientRect();
    const rows = [...document.querySelectorAll('#history tr.commit')];
    return {
      rowHeight: rows[0].getBoundingClientRect().height,
      visibleCommits: rows.filter(row => row.getBoundingClientRect().bottom <= box.bottom).length,
    };
  });
  console.log('Layout: ' + JSON.stringify(layout));

  const result = await page.evaluate(async samples => {
    const reload = document.getElementById('reload');
    const search = document.getElementById('query');
    const match = document.getElementById('matches');
    const paint = () => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    const loadTimes = [];
    const searchTimes = [];
    const searchWork = [];
    for (let i = -3; i < samples; i++) {
      let start = performance.now();
      reload.click();
      await paint();
      if (reload.disabled) throw new Error('History did not render between two frames');
      if (i >= 0) loadTimes.push(performance.now() - start);
      start = performance.now();
      search.value = i % 2 ? 'readme' : 'csv';
      search.dispatchEvent(new Event('input', { bubbles: true }));
      if (i >= 0) searchWork.push(performance.now() - start);
      await paint();
      if (!match.textContent) throw new Error('Search did not update');
      if (i >= 0) searchTimes.push(performance.now() - start);
    }
    return { loadTimes, searchTimes, searchWork };
  }, samples);
  report('Render 500 rows, including paint', result.loadTimes);
  report('Search 500 rows, including paint', result.searchTimes);
  report('Search handler only', result.searchWork);
} finally {
  await browser?.close();
  server.close();
}
