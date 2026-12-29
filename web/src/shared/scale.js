/* Nonnegative count scales keep raw datasets untouched, including zero and null.
 * log1p is explicit: it can display zero, unlike a strict logarithmic axis. */
import { KEYS, readLocalJson, writeLocalJson } from './storage.js';

export const finite = (v) => typeof v === 'number' && Number.isFinite(v) && v >= 0;
export const appComparisonMode = (saved) => (saved === 'linear' ? 'linear' : 'log');
export const transform = (value, mode) => (finite(value) ? (mode === 'log' ? Math.log1p(value) : value) : null);
export const inverse = (value, mode) => (finite(value) ? (mode === 'log' ? Math.expm1(value) : value) : null);
export const ratio = (value, max, mode) => (
  !finite(value) ? null : !(max > 0) ? 0 : Math.min(1, transform(value, mode) / transform(max, mode))
);

export function ceiling(max, mode) {
  if (!(max > 0)) return 1;
  const p = 10 ** Math.floor(Math.log10(max));
  const r = max / p;
  return mode === 'log' ? 10 ** Math.ceil(Math.log10(max)) : (r <= 1 ? 1 : r <= 2 ? 2 : r <= 5 ? 5 : 10) * p;
}

export function ticks(max, mode, limit = 6) {
  if (mode !== 'log') return Array.from({ length: 5 }, (_, i) => (max * i) / 4);
  const values = [0];
  const start = Math.min(0, Math.floor(Math.log10(max)));
  for (let e = start; e <= Math.ceil(Math.log10(max)); e++) {
    const v = 10 ** e;
    if (v <= max) values.push(v);
  }
  if (values.at(-1) < max) values.push(max);
  const unique = [...new Set(values)];
  if (unique.length <= limit) return unique;
  return [...new Set(Array.from({ length: limit }, (_, i) => unique[Math.round((i * (unique.length - 1)) / (limit - 1))]))];
}

export const CountScale = Object.freeze({
  finite,
  appComparisonMode,
  transform,
  inverse,
  ratio,
  ceiling,
  ticks,
});

let savedScales = null;
let appMode = 'log';

function ensureScaleState() {
  if (savedScales !== null) return;
  const loaded = readLocalJson(KEYS.scales, {});
  savedScales = loaded && typeof loaded === 'object' && !Array.isArray(loaded) ? loaded : {};
  appMode = appComparisonMode(savedScales['ks-apps']);
}

export function mountAppComparisonScale(target, redraw) {
  if (typeof document === 'undefined' || !target) return 'log';
  ensureScaleState();
  if (document.querySelector('[data-scale-for="ks-apps"]')) return appMode;
  const row = document.createElement('div');
  const label = document.createElement('label');
  const input = document.createElement('input');
  row.className = 'scale-control';
  row.dataset.scaleFor = 'ks-apps';
  row.dataset.scaleKey = 'ks-apps';
  row.dataset.mode = appMode;
  label.className = 'scale-toggle';
  label.title = '同时切换应用散点图的两轴和表格数量条，次数与排序保持原值。';
  input.type = 'checkbox';
  input.dataset.scaleLog = '';
  input.checked = appMode === 'log';
  input.setAttribute('aria-label', '应用比较：对数显示');
  input.addEventListener('change', () => {
    appMode = input.checked ? 'log' : 'linear';
    row.dataset.mode = appMode;
    savedScales['ks-apps'] = appMode;
    writeLocalJson(KEYS.scales, savedScales);
    redraw();
  });
  label.append(input, document.createTextNode('对数'));
  row.append(label);
  target.before(row);
  return appMode;
}

export default CountScale;
