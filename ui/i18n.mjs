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
  const selector = document.getElementById('language');
  if (selector) selector.value = language;
  for (const attribute of ['', ...attrs]) {
    const marker = 'data-i18n' + (attribute ? '-' + attribute : '');
    for (const element of document.querySelectorAll('[' + marker + ']')) {
      const translated = t(element.getAttribute(marker), parameters.get(element)?.[marker]);
      if (attribute) element.setAttribute(attribute, translated);
      else if (element.textContent !== translated) element.textContent = translated;
    }
  }
}

if (typeof document !== 'undefined') {
  let saved;
  try { saved = localStorage.getItem(key); } catch { /* Settings are optional. */ }
  setLanguage(chooseLanguage(saved, navigator.languages));
  document.getElementById('language')?.addEventListener('change', event => {
    setLanguage(event.target.value);
    try { localStorage.setItem(key, language); } catch { /* This session still uses the selected language. */ }
  });
}
