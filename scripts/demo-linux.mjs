// Native Tauri / WebKit smoke and narrated-by-caption walkthrough.
// The app's real UI drives Git. Only fixture preparation and assertions use CLI.
import assert from 'node:assert/strict';
import { spawn, execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync, renameSync, readFileSync } from 'node:fs';
import { once } from 'node:events';
import { createServer } from 'node:net';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const [app, work] = process.argv.slice(2);
assert(app && work && process.env.DEMO_CAPTION, 'Run via demo-linux.sh');
const repo = join(work, 'git-graph-demo');
const origin = join(work, 'origin.git');
const colleague = join(work, 'colleague-repo');
const run = (exe, args, options) => execFileSync(exe, args, { encoding: 'utf8', timeout: 120000, ...options });
const git = (...args) => run('git', ['-C', repo, ...args]).trim();
const other = (...args) => run('git', ['-C', colleague, ...args]).trim();
const x = (...args) => run('xdotool', args);
const commit = (cmd, message) => cmd('-c', 'commit.gpgsign=false', 'commit', '-qm', message);
const identity = cmd => {
  cmd('config', 'user.name', 'Git Graph Demo');
  cmd('config', 'user.email', 'demo@example.invalid');
};

async function chapter(name) {
  console.log(name);
  const file = process.env.DEMO_CAPTION;
  writeFileSync(file + '.tmp', name + '\n');
  renameSync(file + '.tmp', file);
  await sleep(1200);
}

run('git', ['init', '-qb', 'main', repo]);
run('git', ['init', '--bare', '-qb', 'main', origin]);
identity(git);
const notes = join(repo, 'notes.md');
const base = ['# Release notes', '', 'Welcome to Git Graph.', '', 'Use the visual history to explore a repository.'];
writeFileSync(notes, base.join('\n') + '\n');
git('add', 'notes.md');
commit(git, 'Add release notes');
git('branch', 'retired-docs');
const parent = git('rev-parse', 'HEAD');
let history = '';
for (let n = 1; n <= 510; ++n) {
  const subject = 'Document improvement ' + String(n).padStart(3, '0');
  history += `commit refs/heads/main\nmark :${n}\ncommitter Git Graph Demo <demo@example.invalid> ${1750000000 + n} +0000\ndata ${subject.length}\n${subject}\nfrom ${n === 1 ? parent : ':' + (n - 1)}\n\n`;
}
run('git', ['-C', repo, 'fast-import', '--quiet'], { input: history + 'done\n' });
git('checkout', '-q', '-b', 'feature/search-panel');
writeFileSync(join(repo, 'search.md'), '# Branch search\n\nFind branches by name.\n');
git('add', 'search.md');
commit(git, 'Describe branch search');
git('checkout', '-q', 'main');
git('remote', 'add', 'origin', origin);
git('push', '-q', '-u', 'origin', 'main', 'retired-docs', 'feature/search-panel');
run('git', ['clone', '-q', origin, colleague]);
identity(other);
other('push', '-q', 'origin', ':retired-docs');

const socket = createServer();
await new Promise(resolve => socket.listen(0, '127.0.0.1', resolve));
const port = socket.address().port;
await new Promise(resolve => socket.close(resolve));
const url = 'http://127.0.0.1:' + port;
let driver;
let session;
let logs = '';
async function request(route, method = 'GET', body, signal = AbortSignal.timeout(35000)) {
  const response = await fetch(url + route, {
    method, headers: { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body), signal,
  });
  const result = await response.json();
  if (!response.ok || result.value?.error) throw Error(result.value?.message || result.value?.error || response.statusText);
  return result.value;
}
async function until(description, check, limit = 20000) {
  const deadline = Date.now() + limit;
  do {
    if (await check()) return;
    await sleep(150);
  } while (Date.now() < deadline);
  throw Error('Timed out: ' + description);
}
async function start() {
  logs = '';
  driver = spawn('tauri-driver', ['--port', String(port)], { stdio: ['ignore', 'pipe', 'pipe'] });
  driver.on('error', error => { logs += error.message; });
  for (const stream of [driver.stdout, driver.stderr]) stream.on('data', data => { logs += data; });
  await until('WebDriver starts', async () => {
    try { return await request('/status', 'GET', undefined, AbortSignal.timeout(1000)); } catch { return false; }
  });
  const value = await request('/session', 'POST', {
    capabilities: { alwaysMatch: { browserName: 'wry', 'tauri:options': { application: app } } },
  });
  session = value.sessionId;
  assert(session, 'WebDriver did not create a session');
  await until('native app renders', () => evaluate('return !!document.querySelector("#start")'));
}
async function stop() {
  if (session) await request('/session/' + session, 'DELETE', undefined, AbortSignal.timeout(5000)).catch(() => {});
  session = undefined;
  if (!driver) return;
  if (driver.exitCode === null && driver.signalCode === null && driver.pid) {
    const exited = once(driver, 'exit');
    driver.kill();
    await Promise.race([exited, sleep(2000)]);
    if (driver.exitCode === null && driver.signalCode === null) driver.kill('SIGKILL');
  }
  // WebKit subprocesses can inherit these pipes after the driver exits.
  // Close our ends so a completed walkthrough cannot keep Node alive.
  driver.stdout?.destroy();
  driver.stderr?.destroy();
  driver.unref();
  driver = undefined;
}

const wd = (route, method, body) => request('/session/' + session + route, method, body);
const evaluate = (script, ...args) => wd('/execute/sync', 'POST', { script, args });
const visible = selector => evaluate('return !!document.querySelector(arguments[0])?.getClientRects().length', selector);
const content = selector => evaluate('return document.querySelector(arguments[0])?.textContent ?? ""', selector);
const contains = (selector, text) => until(selector + ' contains ' + text, async () => (await content(selector)).includes(text));
const enabled = selector => evaluate('const e=document.querySelector(arguments[0]); return !!e?.getClientRects().length && !e.disabled', selector);
async function click(selector) {
  await until(selector + ' is actionable', () => enabled(selector));
  const found = await wd('/element', 'POST', { using: 'css selector', value: selector });
  const id = found['element-6066-11e4-a52e-4f735466cecf'];
  // Working Changes now has a scrollable parent in addition to the patch.
  // Center the actual DOM target before WebDriver calculates its click point.
  await evaluate(`const target = document.querySelector(arguments[0]);
    if (target?.closest('#working-panel')) target.scrollIntoView({ block: 'center', inline: 'nearest' });`, selector);
  try {
    await wd('/element/' + id + '/click', 'POST', {});
  } catch (error) {
    const hit = await evaluate(`const target = document.querySelector(arguments[0]);
      if (!target) return 'detached';
      const box = target.getBoundingClientRect();
      const point = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return String(point?.id || point?.className || point?.tagName || 'outside the viewport');`, selector);
    throw new Error('WebDriver click failed for ' + selector + ' (center hit: ' + hit + ')', { cause: error });
  }
  await sleep(450);
}
async function type(selector, value) {
  const read = () => evaluate('return document.querySelector(arguments[0])?.value', selector);
  // Synthetic X11 key events can drop characters on a busy runner. Confirm
  // the field before an action uses it; retry typing, never the Git action.
  for (const delay of ['25', '60', '100']) {
    await click(selector);
    x('key', '--clearmodifiers', 'ctrl+a', 'BackSpace');
    if (value) x('type', '--delay', delay, '--clearmodifiers', '--', value);
    await sleep(350);
    if (await read() === value) return;
  }
  assert.equal(await read(), value, 'native input did not receive the exact text: ' + selector);
}
async function choose(selector, name) {
  const index = await evaluate(`const e=document.querySelector(arguments[0]); return [...e.options].findIndex(o => o.text === arguments[1]);`, selector, name);
  assert(index >= 0, 'No option ' + name + ' in ' + selector);
  // Commit one selection; keyboard-stepping through options would dispatch
  // multiple asynchronous branch loads and rebuild the currently open select.
  await evaluate(`const e=document.querySelector(arguments[0]); e.focus();
    e.selectedIndex=arguments[1]; e.dispatchEvent(new Event('change', { bubbles: true }));`, selector, index);
  await until(selector + ' selected ' + name, () => evaluate(
    'return document.querySelector(arguments[0]).selectedOptions[0]?.text === arguments[1]', selector, name));
  await sleep(450);
}

try {
  await chapter('01  ·  Mở repository bằng hộp chọn thư mục');
  await start();
  const window = run('timeout', ['20s', 'xdotool', 'search', '--sync', '--onlyvisible', '--name', '^Git Graph$']).trim().split('\n')[0];
  x('windowfocus', '--sync', window);
  x('key', '--clearmodifiers', 'ctrl+o');
  const picker = run('timeout', ['15s', 'xdotool', 'search', '--sync', '--onlyvisible', '--name', '^Open a Git repository$']).trim().split('\n')[0];
  const pickerIsOpen = () => spawnSync('xdotool', ['search', '--onlyvisible', '--name', '^Open a Git repository$']).status === 0;
  x('windowfocus', '--sync', picker);
  await sleep(700);
  // GTK's location entry first navigates to the directory; the mnemonic
  // activates the chooser's Open button rather than re-submitting the entry.
  x('key', '--clearmodifiers', 'ctrl+l');
  await sleep(300);
  x('type', '--delay', '20', '--clearmodifiers', '--', repo + '/');
  await sleep(400);
  x('key', '--clearmodifiers', 'Return');
  await sleep(900);
  if (pickerIsOpen()) x('key', '--clearmodifiers', 'alt+o');
  await sleep(700);
  if (pickerIsOpen()) x('key', '--clearmodifiers', 'Return');
  if (pickerIsOpen()) {
    // GTK sometimes rejects synthetic location-entry key events on Xvfb.
    // Still verify the picker opens and cancels, then demonstrate real Git
    // operations by opening the fixture through the normal Recent action.
    x('windowfocus', '--sync', picker);
    for (let attempt = 0; attempt < 3 && pickerIsOpen(); ++attempt) {
      x('key', '--clearmodifiers', 'Escape');
      await sleep(350);
    }
    await until('native folder picker cancels', () => !pickerIsOpen());
  }
  x('windowfocus', '--sync', window);
  await until('opening or cancelling the folder picker settles', () => enabled('#open'));
  if (!await visible('#workspace')) {
    await chapter('01  ·  Mở repository từ danh sách gần đây');
    const data = join(process.env.XDG_DATA_HOME, 'io.github.minh-lb.git-graph');
    mkdirSync(data, { recursive: true });
    writeFileSync(join(data, 'recent-repositories.json'), JSON.stringify({
      next_id: 1, entries: [{ id: 1, path: repo, pinned: false }],
    }));
    await stop();
    await start();
    await click('#recent-list .recent-open');
  }
  await contains('#repo', 'git-graph-demo');
  await contains('#count', '500');
  await sleep(800);

  await chapter('02  ·  Tìm nhánh, xem origin và tải thêm lịch sử');
  await click('#include-origin');
  await click('#scope-find');
  await type('#scope-query', 'feature/search');
  x('key', '--clearmodifiers', 'Return');
  await contains('#scope', 'feature/search-panel');
  await click('#scope-find');
  await choose('#branch-scope', 'All branches');
  await until('older history available', () => enabled('#load-older'));
  await click('#load-older');
  await until('history count exceeds 500', async () => parseInt(await content('#count'), 10) > 500);
  await evaluate('document.querySelector("#history-scroll").scrollTop = 0');
  await type('#query', 'Describe branch search');
  await contains('#matches', '1');
  await type('#query', '');

  await chapter('03  ·  Đổi giao diện và so sánh hai nhánh');
  if (await evaluate('return document.querySelector("#theme").getAttribute("aria-checked")') === 'false') await click('#theme');
  assert.equal(await evaluate('return document.documentElement.dataset.theme'), 'light');
  await click('#compare-open');
  await choose('#compare-base', 'main');
  await choose('#compare-target', 'feature/search-panel');
  await click('#compare-submit');
  await contains('#compare-target-only', 'Describe branch search');
  await click('#compare-files button');
  await contains('#compare-diff', 'Find branches by name.');
  await click('#compare-diff-mode');
  await click('#compare-close');

  await chapter('04  ·  Tạo, đổi tên và xóa nhánh trên local và origin');
  await choose('#branch-scope', 'Current HEAD');
  await until('current HEAD loads', () => enabled('#manage-branches'));
  await until('current HEAD selected', async () => (await content('#scope')).includes('HEAD'));
  const originRef = name => run('git', ['--git-dir=' + origin, 'for-each-ref', '--format=%(refname:short)', 'refs/heads/' + name]).trim();
  for (const target of ['Local', 'origin']) {
    const exists = name => target === 'Local' ? git('branch', '--list', name) : originRef(name);
    const update = async (action, name, newName) => {
      await click('#manage-branches');
      await choose('#branch-action', action);
      await choose('#branch-target', target);
      await type('#branch-name', name);
      if (newName) await type('#branch-new-name', newName);
      if (action === 'Delete' || (target === 'origin' && action === 'Rename')) await click('#branch-confirm');
      await click('#branch-apply');
      await until('branch operation closes the dialog', async () => !await visible('#branch-dialog[open]'));
      await contains('#notice', target === 'Local' ? 'Local branch updated.' : 'Branch updated on origin.');
    };
    await update('Create', 'demo-branch');
    assert.equal(exists('demo-branch'), 'demo-branch');
    await update('Rename', 'demo-branch', 'demo-renamed');
    assert.equal(exists('demo-branch'), '');
    assert.equal(exists('demo-renamed'), 'demo-renamed');
    await update('Delete', 'demo-renamed');
    assert.equal(exists('demo-renamed'), '');
  }

  await chapter('05  ·  Xem thay đổi, so sánh hai cột và mở rộng diff');
  writeFileSync(notes, [...base, '', 'First improvement', 'Second improvement'].join('\n') + '\n');
  writeFileSync(join(repo, 'checklist.md'), '# Release checklist\n\n- Verify the release notes\n');
  assert.equal(await evaluate('return document.querySelector("#working-open").getAttribute("aria-expanded")'), 'false');
  await click('#working-open');
  assert.equal(await evaluate('return document.querySelector("#working-open").getAttribute("aria-expanded")'), 'true');
  await click('#working-files button[title="notes.md"]');
  await contains('#working-diff', 'Second improvement');
  if (await evaluate('return document.querySelector("#working-diff").dataset.mode') === 'split') await click('#working-diff-mode');
  await click('#working-diff-mode');
  assert.equal(await evaluate('return document.querySelector("#working-diff").dataset.mode'), 'split');
  await click('#working-diff-focus');
  await until('full width dialog opens', () => visible('dialog.diff-focus[open]'));
  x('key', '--clearmodifiers', 'Escape');
  await until('full width dialog closes', async () => !await visible('dialog.diff-focus[open]'));

  await chapter('06  ·  Stage từng dòng, từng khối hoặc cả file, rồi commit');
  const first = '#working-diff button[aria-label$=": First improvement"]';
  await click(first);
  await click('#working-stage-lines');
  await contains('#working-status', 'Index updated.');
  assert.match(git('diff', '--cached', '--', 'notes.md'), /^\+First improvement$/m);
  assert.doesNotMatch(git('diff', '--cached', '--', 'notes.md'), /^\+Second improvement$/m);
  await click('#working-files section:first-child button[title="notes.md"]');
  await click(first);
  await click('#working-stage-lines');
  await contains('#working-status', 'Index updated.');
  assert.equal(git('diff', '--cached', '--', 'notes.md'), '');
  await click('#working-files button[title="notes.md"]');
  await click('#working-diff .diff-hunk-select');
  await click('#working-stage-lines');
  await contains('#working-status', 'Index updated.');
  assert.match(git('diff', '--cached', '--', 'notes.md'), /^\+Second improvement$/m);
  await click('#working-files button[title="notes.md"]');
  await click('#working-stage-file');
  await contains('#working-status', 'Index updated.');
  assert.equal(git('diff', '--cached', '--', 'notes.md'), '');
  await click('#working-files button[title="notes.md"]');
  await click('#working-stage-file');
  await contains('#working-status', 'Index updated.');
  await click('#working-files button[title="notes.md"]');
  await click('#working-stage-file');
  await contains('#working-status', 'Index updated.');
  assert.equal(git('diff', '--cached', '--', 'notes.md'), '');
  await click('#working-files button[title="notes.md"]');
  await click('#working-stage-file');
  await click('#working-files button[title="checklist.md"]');
  await click('#working-stage-file');
  await type('#working-message', 'Add release notes and checklist');
  await click('#working-commit');
  await contains('#notice', 'Committed');
  assert.equal(git('log', '-1', '--format=%s'), 'Add release notes and checklist');
  assert.equal(git('status', '--porcelain'), '');

  await chapter('07  ·  Push, fetch và pull fast-forward từ origin');
  await click('#sync-open');
  await contains('#sync-summary', 'origin/main');
  await click('#sync-push');
  await contains('#sync-result', 'Git push finished.');
  assert.equal(run('git', ['--git-dir=' + origin, 'rev-parse', 'main']).trim(), git('rev-parse', 'HEAD'));
  other('pull', '-q', '--ff-only');
  writeFileSync(join(colleague, 'from-origin.md'), '# Changes pushed by a colleague\n');
  other('add', 'from-origin.md');
  commit(other, 'Add companion notes from origin');
  other('push', '-q', 'origin', 'main');
  await click('#sync-fetch');
  await contains('#sync-result', 'Git fetch finished.');
  await contains('#sync-summary', '↓ 1');
  await click('#sync-pull');
  await contains('#sync-result', 'Git pull finished.');
  assert.equal(git('rev-parse', 'HEAD'), other('rev-parse', 'HEAD'));
  assert.match(readFileSync(join(repo, 'from-origin.md'), 'utf8'), /pushed by a colleague/);

  await chapter('08  ·  Xem trước và xác nhận dọn nhánh đã merge');
  await click('#cleanup-preview');
  await contains('#cleanup-list', 'retired-docs');
  await click('#cleanup-list input[value="retired-docs"]');
  await click('#cleanup-confirm');
  await click('#cleanup-delete');
  await contains('#sync-result', 'Deleted retired-docs');
  assert.equal(git('branch', '--list', 'retired-docs'), '');
  await click('#sync-close');

  await chapter('09  ·  Mở lại app: repo, giao diện và bản nháp commit được lưu');
  const draft = 'Document next release highlights';
  const messageValue = () => evaluate('return document.querySelector("#working-message").value');
  const beforeDraft = git('rev-parse', 'HEAD');
  const stagedBeforeDraft = git('diff', '--cached', '--name-status');
  await click('#working-open');
  await type('#working-message', draft);
  assert.equal(await messageValue(), draft);
  await stop();
  await start();
  await contains('#recent-list', 'git-graph-demo');
  assert.equal(await evaluate('return document.documentElement.dataset.theme'), 'light');
  await click('#recent-list button[aria-label^="Pin "]');
  await until('repository pinned', () => enabled('#recent-list button[aria-label^="Unpin "]'));
  await click('#recent-list .recent-open');
  await contains('#repo', 'git-graph-demo');
  await contains('#history', 'Add companion notes from origin');
  await click('#working-open');
  assert.equal(await messageValue(), draft, 'commit draft survives a full native app restart');
  await click('#working-discard');
  await click('#working-draft-keep');
  assert.equal(await messageValue(), draft, 'cancel keeps the commit draft');
  await click('#working-discard');
  await click('#working-draft-discard');
  assert.equal(await messageValue(), '', 'confirmed discard clears the commit draft');
  assert.equal(git('rev-parse', 'HEAD'), beforeDraft);
  assert.equal(git('diff', '--cached', '--name-status'), stagedBeforeDraft);
  await chapter('10  ·  Mở file xung đột trong trình soạn thảo và kiểm tra lại');
  const conflictName = 'git-graph-native-conflict.txt';
  const conflictPath = join(repo, conflictName);
  writeFileSync(conflictPath, 'Common base\n');
  git('add', '--', conflictName);
  commit(git, 'Add conflict fixture');
  git('checkout', '-qb', 'demo-conflict');
  writeFileSync(conflictPath, 'Version from feature branch\n');
  git('add', '--', conflictName);
  commit(git, 'Edit the feature version');
  git('checkout', '-q', 'main');
  writeFileSync(conflictPath, 'Version from main branch\n');
  git('add', '--', conflictName);
  commit(git, 'Edit the main version');
  const merge = spawnSync('git', ['-C', repo, 'merge', '--no-edit', 'demo-conflict'], { encoding: 'utf8' });
  assert.equal(merge.status, 1, merge.stderr);
  const unmerged = git('ls-files', '--unmerged', '--', conflictName);
  const original = readFileSync(conflictPath);
  const originalHead = git('rev-parse', 'HEAD');
  const originalStatus = git('status', '--porcelain=v1');
  assert.equal(unmerged.split('\n').length, 3);
  assert.match(originalStatus, /^UU git-graph-native-conflict[.]txt$/m);
  assert.match(original.toString(), /<<<<<<< HEAD/);

  const editorWindows = () => {
    const search = spawnSync('xdotool', ['search', '--onlyvisible', '--name', 'git-graph-native-conflict[.]txt'], { encoding: 'utf8' });
    return (search.stdout ?? '').trim().split(/\s+/).filter(Boolean).filter(id => {
      const props = spawnSync('xprop', ['-id', id, 'WM_CLASS'], { encoding: 'utf8' });
      return props.status === 0 && /gnome-text-editor|gedit|kate|mousepad/i.test(props.stdout);
    });
  };
  assert.deepEqual(editorWindows(), []);
  await click('#working-refresh');
  await contains('#working-conflict-guide', '1 unresolved conflict');
  assert.equal(await messageValue(), '', 'discarded draft stays cleared');
  await click('#working-files button[title="' + conflictName + '"]');
  assert.equal(await enabled('#working-stage-file'), false);
  assert.equal(await enabled('#working-commit'), false);
  await click('#working-conflict-editor');
  await contains('#working-status', 'Editor requested');
  await until('actual external text editor window for the selected conflict', () => editorWindows().length > 0);
  for (const id of editorWindows()) {
    console.log('Verified external editor: ' + run('xprop', ['-id', id, 'WM_CLASS']).trim());
  }
  await sleep(1200);
  assert.deepEqual(readFileSync(conflictPath), original);
  assert.equal(git('ls-files', '--unmerged', '--', conflictName), unmerged);
  assert.equal(git('status', '--porcelain=v1'), originalStatus);
  assert.equal(git('rev-parse', 'HEAD'), originalHead);
  const graphWindow = x('search', '--onlyvisible', '--name', '^Git Graph$').trim().split('\n')[0];
  x('windowraise', graphWindow);
  x('windowfocus', '--sync', graphWindow);
  writeFileSync(conflictPath, 'Resolution chosen by the user\n');
  git('add', '--', conflictName);
  await click('#working-refresh');
  await contains('#working-conflict-guide', 'Git merge is in progress');
  assert.equal(await enabled('#working-commit'), false);
  commit(git, 'Finish disposable merge outside Git Graph');

  await click('#working-refresh');
  await contains('#working-files', 'No uncommitted changes.');
  assert.equal(await visible('#working-conflict-guide'), false);
  assert.equal(git('status', '--porcelain=v1'), '');
  await chapter('11  ·  Đổi ngôn ngữ và thu gọn nhóm nhánh');
  const originalScope = await content('#scope');
  await click('#language');
  await click('#language-menu button[data-language="vi"]');
  assert.equal(await evaluate('return document.documentElement.lang'), 'vi');
  assert.equal(await evaluate('return document.querySelector("#open").getAttribute("aria-label")'), 'Mở repo…');
  await contains('details[data-kind="branch"] summary', 'Nhánh cục bộ');
  await click('details[data-kind="branch"] summary');
  assert.equal(await evaluate(`return document.querySelector('details[data-kind="branch"]').open`), false);
  await click('#language');
  await click('#language-menu button[data-language="en"]');
  assert.equal(await content('#scope'), originalScope);
  await chapter('12  ·  Mở chi tiết ngay dưới commit và xem diff theo tệp');
  await click('#working-close');
  const companionRow = await evaluate(`return [...document.querySelectorAll('#history > tr')].findIndex(row =>
    row.querySelector('.commit-subject')?.textContent === 'Add companion notes from origin') + 1`);
  assert.ok(companionRow > 0);
  await click('#history > tr.commit:nth-child(' + companionRow + ') .commit-subject');
  await contains('#history tr.commit.selected + tr #details', 'from-origin.md');
  await click('#files button[title="from-origin.md"]');
  await contains('#diff-dialog[open] #patch', 'Changes pushed by a colleague');
  await click('#diff-mode');
  await contains('#diff-dialog[open] #patch', 'Changes pushed by a colleague');
  x('key', '--clearmodifiers', 'Escape');
  await until('commit diff dialog closes', async () => !await visible('#diff-dialog[open]'));
  assert.equal(await evaluate('return document.activeElement.title'), 'from-origin.md');
  await click('#close-details');
  assert.equal(await visible('#history #details'), false);
  await chapter('Hoàn tất  ·  Dữ liệu demo và origin đều là repository thử nghiệm');
} catch (error) {
  if (session) {
    console.error(await evaluate(`return [...document.querySelectorAll('[role=status], [role=alert]')]
      .map(e => e.textContent.trim()).filter(Boolean).join(' | ')`).catch(() => 'No UI diagnostics'));
  }
  console.error(logs);
  throw error;
} finally {
  await stop();
}
