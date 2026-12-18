import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import viStatic from '../../ui/vi-static.mjs';
import viApp from '../../ui/vi-app.mjs';
import viWorking from '../../ui/vi-working.mjs';
import viSync from '../../ui/vi-sync.mjs';
import { chooseLanguage, setLanguage, t } from '../../ui/i18n.mjs';

test('chooses a saved supported locale before the OS, otherwise uses a supported OS locale', () => {
  assert.equal(chooseLanguage('en', ['vi-VN']), 'en');
  assert.equal(chooseLanguage('invalid', ['fr-FR', 'vi-VN']), 'vi');
  assert.equal(chooseLanguage(null, ['fr-FR']), 'en');
});

test('translates an app template without changing raw Git data and falls back to English', () => {
  setLanguage('vi');
  assert.equal(t('Open repository…'), 'Mở repo…');
  assert.equal(t('Ref: {name}', { name: 'feature/English-{raw}' }), 'Ref: feature/English-{raw}');
  setLanguage('en');
  assert.equal(t('Open repository…'), 'Open repository…');
});

test('all translated labels exist and keep the original parameter names', () => {
  const html = readFileSync(new URL('../../ui/index.html', import.meta.url), 'utf8');
  for (const match of html.matchAll(/data-i18n(?:-[a-z-]+)?="([^"]+)"/g)) {
    assert.ok(Object.hasOwn(viStatic, match[1]), 'Missing Vietnamese label: ' + match[1]);
  }
  const names = value => [...value.matchAll(/\{([a-zA-Z]\w*)\}/g)].map(match => match[1]).sort();
  for (const dictionary of [viStatic, viApp, viWorking, viSync]) {
    for (const [source, translated] of Object.entries(dictionary)) {
      assert.deepEqual(names(translated), names(source), source);
    }
  }
});
