import staticVi from './vi-static.mjs';
import appVi from './vi-app.mjs';
import workingVi from './vi-working.mjs';
import syncVi from './vi-sync.mjs';

const dictionaries = { en: {}, vi: { ...staticVi, ...appVi, ...workingVi, ...syncVi } };
const key = 'git-graph.language';
const parameters = new WeakMap();
const attrs = new Set(['aria-label', 'title', 'placeholder', 'label']);
let language = 'en';

export function chooseLanguage(saved, preferred = []) {
  if (Object.hasOwn(dictionaries, saved)) return saved;
  return preferred.map(value => value.toLowerCase().split('-')[0])
    .find(value => Object.hasOwn(dictionaries, value)) ?? 'en';
}

export function t(message, params = {}) {
  const dictionary = dictionaries[language];
  const template = Object.hasOwn(dictionary, message) ? dictionary[message] : message;
  return template.replace(/\{([a-zA-Z]\w*)\}/g, (whole, name) =>
    Object.hasOwn(params, name) ? String(params[name]) : whole);
}

function bind(element, attribute, message, params) {
  const marker = 'data-i18n' + (attribute ? '-' + attribute : '');
  element.setAttribute(marker, message);
  let bindings = parameters.get(element);
  if (!bindings) parameters.set(element, bindings = {});
  bindings[marker] = params;
}

export function setText(element, message, params) {
  bind(element, '', message, params);
  element.textContent = t(message, params);
}

export function rawText(element, value) {
  element.removeAttribute('data-i18n');
  element.textContent = value;
}

export function setAttr(element, attribute, message, params) {
  if (attrs.has(attribute)) bind(element, attribute, message, params);
  element.setAttribute(attribute, t(message, params));
}

export function setLanguage(value) {
  language = chooseLanguage(value);
  if (typeof document === 'undefined') return;
  document.documentElement.lang = language;
  for (const attribute of ['', ...attrs]) {
    const marker = 'data-i18n' + (attribute ? '-' + attribute : '');
    for (const element of document.querySelectorAll('[' + marker + ']')) {
      const translated = t(element.getAttribute(marker), parameters.get(element)?.[marker]);
      if (attribute) element.setAttribute(attribute, translated);
      else if (element.textContent !== translated) element.textContent = translated;
    }
  }
  const trigger = document.getElementById('language');
  if (trigger) {
    const name = t('Language: {name}', { name: language === 'vi' ? 'Tiếng Việt' : 'English' });
    trigger.setAttribute('aria-label', name);
    trigger.title = name;
  }
  for (const item of document.querySelectorAll('#language-menu [data-language]')) {
    item.setAttribute('aria-checked', String(item.dataset.language === language));
  }
}

if (typeof document !== 'undefined') {
  let saved;
  try { saved = localStorage.getItem(key); } catch { /* Settings are optional. */ }
  setLanguage(chooseLanguage(saved, navigator.languages));
  const trigger = document.getElementById('language');
  const menu = document.getElementById('language-menu');
  if (trigger && menu) {
    const items = [...menu.querySelectorAll('[data-language]')];
    const picker = trigger.parentElement;
    const close = (focus = false) => {
      menu.hidden = true;
      trigger.setAttribute('aria-expanded', 'false');
      if (focus) trigger.focus();
    };
    const open = (item = items.find(option => option.dataset.language === language)) => {
      menu.hidden = false;
      trigger.setAttribute('aria-expanded', 'true');
      item?.focus();
    };
    trigger.addEventListener('click', () => menu.hidden ? open() : close(true));
    trigger.addEventListener('keydown', event => {
      if (!['ArrowDown', 'ArrowUp'].includes(event.key)) return;
      event.preventDefault();
      open(event.key === 'ArrowDown' ? items[0] : items.at(-1));
    });
    menu.addEventListener('keydown', event => {
      const index = items.indexOf(document.activeElement);
      switch (event.key) {
        case 'Escape': event.preventDefault(); close(true); break;
        case 'Tab': setTimeout(() => close(), 0); break;
        case 'Home': event.preventDefault(); items[0]?.focus(); break;
        case 'End': event.preventDefault(); items.at(-1)?.focus(); break;
        case 'ArrowUp':
        case 'ArrowDown': {
          event.preventDefault();
          const delta = event.key === 'ArrowUp' ? -1 : 1;
          items[(index + delta + items.length) % items.length]?.focus();
          break;
        }
      }
    });
    for (const item of items) {
      item.addEventListener('click', () => {
        setLanguage(item.dataset.language);
        try { localStorage.setItem(key, language); } catch { /* This session still uses the selected language. */ }
        close(true);
      });
    }
    document.addEventListener('pointerdown', event => {
      if (!menu.hidden && !picker.contains(event.target)) close();
    });
    picker.addEventListener('focusout', event => {
      if (!menu.hidden && event.relatedTarget && !picker.contains(event.relatedTarget)) close();
    });
  }
}
