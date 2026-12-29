/* Date helpers and shared Chinese calendar picker widget. */
import { EVENTS, on, emit } from './events.js';

const pad = (value) => String(value).padStart(2, '0');

export function validDate(value) {
  if (typeof value !== 'string' || !/^(?!0000)\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const date = new Date(value + 'T12:00:00Z');
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value;
}

export function shiftDate(date, count) {
  if (!validDate(date) || !Number.isInteger(count)) throw new Error('无效的日期');
  const value = new Date(date + 'T12:00:00Z');
  value.setUTCDate(value.getUTCDate() + count);
  return value.toISOString().slice(0, 10);
}

export function weekStart(date) {
  if (!validDate(date)) throw new Error('无效的日期');
  const value = new Date(date + 'T12:00:00Z');
  return shiftDate(date, -((value.getUTCDay() + 6) % 7));
}

export function todayLocal() {
  const d = new Date();
  return d.getFullYear() + '-' + pad(d.getMonth() + 1) + '-' + pad(d.getDate());
}

// A saved source can still be dated yesterday when the first request crosses midnight.
export function forLiveDay(snapshot, day = todayLocal()) {
  const space = snapshot.sources.space;
  if (snapshot.today === day && (!space || space.today === day)) return snapshot;
  return { ...snapshot, today: day, sources: space ? { ...snapshot.sources, space: { ...space, today: day } } : snapshot.sources };
}

export function weekdayName(value) {
  return Number.isInteger(value) ? '周' + '一二三四五六日'[value] : '—';
}

export function formatDate(value) {
  const text = String(value ?? '');
  const parts = /^(\d{4})-(\d{2})(?:-(\d{2}))?$/.exec(text);
  return parts ? parts[1] + '年' + Number(parts[2]) + '月' + (parts[3] ? Number(parts[3]) + '日' : '') : text;
}

export function formatTimestamp(value, seconds = false) {
  if (!value || /^\d{4}-\d{2}-\d{2}$/.test(value)) return formatDate(value);
  const date = new Date(String(value).replace(' ', 'T'));
  if (!Number.isFinite(date.getTime())) return '时间不可用';
  return date.getFullYear() + '年' + (date.getMonth() + 1) + '月' + date.getDate() + '日 ' +
    pad(date.getHours()) + ':' + pad(date.getMinutes()) + (seconds ? ':' + pad(date.getSeconds()) : '');
}

export function formatTick(value) {
  const text = formatDate(value);
  const split = text.indexOf('年');
  return split < 0 ? text : [text.slice(0, split + 1), text.slice(split + 1)];
}

const fields = new WeakMap();
let dialog = null, grid = null, entry = null, error = null;
let active = null, page = '', observer = null;

function find(selector) {
  return dialog.querySelector(selector);
}
const monthMode = () => active?.type === 'month';
const canClear = () => Boolean(active?.hasAttribute('data-optional-date') && !active.required);
const allowed = (value) => (!active.min || value >= active.min) && (!active.max || value <= active.max);

function monthOffset(value, amount) {
  const index = Number(value.slice(0, 4)) * 12 + Number(value.slice(5, 7)) - 1 + amount;
  return String(Math.floor(index / 12)).padStart(4, '0') + '-' + pad((index % 12) + 1);
}

function hasPage(month) {
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(month) || month.startsWith('0000')) return false;
  const length = monthMode() ? 4 : 7;
  const key = month.slice(0, length);
  return (!active.min || key >= active.min.slice(0, length)) && (!active.max || key <= active.max.slice(0, length));
}

function sync(input) {
  const field = fields.get(input);
  if (!field) return;
  const value = formatDate(input.value);
  field.label.textContent = value || (input.type === 'month' ? '选择月份' : '选择日期');
  field.button.setAttribute('aria-label', field.name + (value ? '，' + value : ''));
  field.button.disabled = input.disabled;
  field.host.hidden = input.hidden;
  if (active === input && (input.disabled || input.hidden)) dialog?.close();
}

function headerClearance() {
  return Math.max(0, Math.ceil(document.querySelector('.workspace-header')?.getBoundingClientRect().bottom || 0));
}

function isAnchorOutOfView(rect, topClearance) {
  return rect.bottom <= topClearance + 2 || rect.top >= window.innerHeight - 2
    || rect.right <= 0 || rect.left >= document.documentElement.clientWidth;
}

function position() {
  if (!dialog?.open || !active) return;
  const anchor = fields.get(active)?.button;
  if (!anchor || !anchor.getClientRects().length) { dialog.close(); return; }
  const topClearance = headerClearance();
  const rect = anchor.getBoundingClientRect();
  if (isAnchorOutOfView(rect, topClearance)) { dialog.close(); return; }
  const w = dialog.offsetWidth, h = dialog.offsetHeight, clientW = document.documentElement.clientWidth;
  const viewportLeft = Math.max(8, Math.min(rect.left, clientW - w - 8));
  const spaceBelow = window.innerHeight - rect.bottom - 8;
  const spaceAbove = rect.top - topClearance - 8;
  const placeAbove = spaceBelow < h && spaceAbove > spaceBelow;
  const viewportTop = placeAbove
    ? Math.max(topClearance + 6, rect.top - h - 6)
    : Math.min(rect.bottom + 6, window.innerHeight - h - 6);
  dialog.dataset.placement = placeAbove ? 'top' : 'bottom';
  dialog.style.left = Math.round(viewportLeft + window.scrollX) + 'px';
  dialog.style.top = Math.round(viewportTop + window.scrollY) + 'px';
}

function draw(focusValue = '') {
  const months = monthMode(), year = page.slice(0, 4);
  const now = months ? todayLocal().slice(0, 7) : todayLocal();
  dialog.classList.toggle('jilu-month-mode', months);
  find('.jilu-weekdays').hidden = months;
  find('.jilu-cal-nav strong').textContent = months ? year + '年' : formatDate(page);
  for (const arrow of dialog.querySelectorAll('[data-move]')) {
    const step = Number(arrow.dataset.move);
    arrow.disabled = !hasPage(monthOffset(page, step * (months ? 12 : 1)));
    arrow.setAttribute('aria-label', (step < 0 ? '上一' : '下一') + (months ? '年' : '个月'));
  }
  const start = new Date(page + '-01T12:00:00Z'), end = new Date(start);
  end.setUTCMonth(end.getUTCMonth() + 1, 0);
  const count = months ? 12 : end.getUTCDate(), fragment = document.createDocumentFragment();
  for (let i = 1; i <= count; i++) {
    const value = (months ? year : page) + '-' + pad(i), button = document.createElement('button');
    button.type = 'button'; button.dataset.value = value; button.disabled = !allowed(value);
    button.textContent = months ? i + '月' : String(i);
    button.classList.toggle('jilu-is-today', value === now);
    button.setAttribute('aria-label', formatDate(value)); button.setAttribute('aria-pressed', String(value === active.value));
    if (i === 1 && !months) button.style.gridColumnStart = String((start.getUTCDay() + 6) % 7 + 1);
    button.tabIndex = -1;
    if (!months) emit(EVENTS.SOURCE_CAPTION,{element:button,day:value,calendar:true});
    fragment.append(button);
  }
  grid.replaceChildren(fragment);
  const selected = grid.querySelector('[aria-pressed="true"]:enabled');
  const target = (focusValue && grid.querySelector('[data-value="' + focusValue + '"]:enabled')) || selected || grid.querySelector(':enabled');
  if (target) { target.tabIndex = 0; if (focusValue) target.focus({ preventScroll: true }); }
  find('[data-today]').textContent = months ? '本月' : '今天';
  find('[data-today]').disabled = !allowed(now);
  find('[data-clear]').hidden = !canClear();
}

function openPicker(input) {
  if (input.disabled) return;
  if (dialog.open) {
    if (active === input) { dialog.close(); return; }
    dialog.close();
  }
  active = input;
  fields.get(input)?.button.setAttribute('aria-expanded', 'true');
  let value = input.value || (monthMode() ? todayLocal().slice(0, 7) : todayLocal());
  if (input.max && value > input.max) value = input.max;
  if (input.min && value < input.min) value = input.min;
  page = value.slice(0, 7); entry.value = formatDate(input.value);
  entry.placeholder = monthMode() ? '输入年月' : '输入年月日';
  entry.setAttribute('aria-label', monthMode() ? '手动输入年月' : '手动输入年月日');
  dialog.setAttribute('aria-label', fields.get(input).name);
  error.hidden = true; draw();
  const anchorRect = fields.get(input).button.getBoundingClientRect();
  dialog.style.left = Math.round(Math.max(8, anchorRect.left) + window.scrollX) + 'px';
  dialog.style.top = Math.round(Math.max(headerClearance() + 4, anchorRect.top) + window.scrollY) + 'px';
  dialog.show(); position();
  (grid.querySelector('[tabindex="0"]') || entry).focus({ preventScroll: true });
}

export function setDateInput(input, value) {
  if (!input) return;
  if (input.value !== value) input.value = value;
  sync(input);
}

function commit(value) {
  const input = active;
  const check = input.cloneNode(false);
  check.required = !canClear();
  check.value = value;
  if (check.value !== value || !check.validity.valid) {
    error.textContent = '请输入有效的' + (monthMode() ? '月份' : '日期') +
      (input.min ? '，最早为' + formatDate(input.min) : '') + (input.max ? '，最晚为' + formatDate(input.max) : '') + '。';
    error.hidden = false; position(); return;
  }
  const changed = input.value !== value;
  dialog.close();
  if (changed) {
    setDateInput(input, value);
    for (const ev of ['input', 'change']) input.dispatchEvent(new Event(ev, { bubbles: true }));
  }
}

function ensureDialog() {
  if (dialog || typeof document === 'undefined') return;
  dialog = document.createElement('dialog');
  dialog.className = 'jilu-calendar';
  dialog.setAttribute('aria-label', '选择日期');
  dialog.innerHTML = '<div class="jilu-cal-nav"><button type="button" data-move="-1">‹</button><strong aria-live="polite"></strong><button type="button" data-move="1">›</button></div>' +
    '<div class="jilu-weekdays" aria-hidden="true"><span>一</span><span>二</span><span>三</span><span>四</span><span>五</span><span>六</span><span>日</span></div><div class="jilu-cal-grid"></div>' +
    '<form class="jilu-cal-entry"><input type="text" aria-label="手动输入日期" autocomplete="off"><button type="submit">确定</button></form>' +
    '<p class="jilu-cal-error" role="status" hidden></p><div class="jilu-cal-actions"><button type="button" data-clear>清除</button><button type="button" data-today>今天</button><button type="button" data-close>关闭</button></div>';
  document.body.append(dialog);
  grid = find('.jilu-cal-grid');
  entry = find('.jilu-cal-entry input');
  error = find('.jilu-cal-error');
  find('form').addEventListener('submit', (event) => {
    event.preventDefault();
    const raw = entry.value.trim();
    const parts = (monthMode() ? /^(\d{4})[年./-](\d{1,2})月?$/ : /^(\d{4})[年./-](\d{1,2})[月./-](\d{1,2})日?$/).exec(raw);
    commit(parts ? parts.slice(1).map(pad).join('-') : raw);
  });
  dialog.addEventListener('click', (event) => {
    const button = event.target.closest('button');
    if (!button) return;
    if (button.hasAttribute('data-value')) commit(button.dataset.value);
    else if (button.hasAttribute('data-move')) { page = monthOffset(page, Number(button.dataset.move) * (monthMode() ? 12 : 1)); draw(); position(); }
    else if (button.hasAttribute('data-today')) commit(monthMode() ? todayLocal().slice(0, 7) : todayLocal());
    else if (button.hasAttribute('data-clear')) commit('');
    else if (button.hasAttribute('data-close')) dialog.close();
  });
  grid.addEventListener('keydown', (event) => {
    const value = event.target.dataset.value;
    if (!value) return;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: monthMode() ? -3 : -7, ArrowDown: monthMode() ? 3 : 7 }[event.key];
    if (!step) return;
    event.preventDefault();
    let next;
    if (monthMode()) next = monthOffset(value, step);
    else { const d = new Date(value + 'T12:00:00Z'); d.setUTCDate(d.getUTCDate() + step); next = d.toISOString().split('T')[0]; }
    if (allowed(next) && hasPage(next.slice(0, 7))) { page = next.slice(0, 7); draw(next); position(); }
  });
  dialog.addEventListener('close', () => {
    if (!dialog.open) {
      if (active) fields.get(active)?.button.setAttribute('aria-expanded', 'false');
      active = null;
    }
  });
  document.addEventListener('pointerdown', (event) => {
    if (!dialog?.open) return;
    if (dialog.contains(event.target)) return;
    if (active && fields.get(active)?.host.contains(event.target)) return;
    dialog.close();
  }, true);
  document.addEventListener('keydown', (event) => {
    if (!dialog?.open || event.key !== 'Escape') return;
    event.preventDefault();
    const trigger = active ? fields.get(active)?.button : null;
    dialog.close();
    trigger?.focus({ preventScroll: true });
  });
  document.addEventListener('scroll', (event) => {
    if (!dialog?.open || !active) return;
    if (event.target === dialog || (event.target instanceof Node && dialog.contains(event.target))) return;
    const anchor = fields.get(active)?.button;
    if (!anchor || !anchor.getClientRects().length) { dialog.close(); return; }
    if (event.target === document || event.target === document.documentElement || event.target === document.body) {
      if (isAnchorOutOfView(anchor.getBoundingClientRect(), headerClearance())) dialog.close();
      return;
    }
    if (event.target instanceof Element && event.target.contains(anchor)) position();
  }, { capture: true, passive: true });
  on(EVENTS.TAB_CHANGE, () => { if (dialog?.open) dialog.close(); });
  window.addEventListener('resize', position);
  observer = new MutationObserver((records) => { for (const { target } of records) sync(target); });
}

export function initDatePickers(root = document) {
  if (typeof document === 'undefined' || !root) return;
  ensureDialog();
  for (const input of root.querySelectorAll('input[type="date"],input[type="month"]')) {
    if (fields.has(input)) continue;
    const name = input.getAttribute('aria-label') || input.labels?.[0]?.textContent.trim() || (input.type === 'month' ? '选择月份' : '选择日期');
    let button = input.id && document.getElementById(input.id + '-button');
    let host, label;
    if (button) {
      host = button.parentElement;
      label = document.getElementById(input.id + '-label');
    } else {
      host = document.createElement('span');
      button = document.createElement('button');
      label = document.createElement('span');
      button.type = 'button';
      button.innerHTML = '<svg class="icon" aria-hidden="true"><use href="#icon-calendar"></use></svg>';
      button.prepend(label);
      input.before(host);
      host.append(input, button);
    }
    host.classList.add('jilu-date-field');
    button.classList.add('jilu-date-trigger');
    button.setAttribute('aria-haspopup', 'dialog');
    button.setAttribute('aria-expanded', 'false');
    input.tabIndex = -1;
    input.setAttribute('aria-hidden', 'true');
    fields.set(input, { host, button, label, name });
    button.addEventListener('click', () => openPicker(input));
    button.addEventListener('keydown', (event) => {
      if (event.altKey && event.key === 'ArrowDown') { event.preventDefault(); openPicker(input); }
    });
    input.addEventListener('click', (event) => { event.preventDefault(); openPicker(input); });
    input.addEventListener('focus', () => button.focus({ preventScroll: true }));
    input.addEventListener('input', () => sync(input));
    input.addEventListener('change', () => sync(input));
    observer.observe(input, { attributes: true, attributeFilter: ['disabled', 'hidden', 'value'] });
    sync(input);
  }
}

export const StatsDates = Object.freeze({
  format: formatDate,
  timestamp: formatTimestamp,
  tick: formatTick,
  set: setDateInput,
});
