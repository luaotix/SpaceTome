import { formatDate } from '../shared/dates.js';
import { el, node } from '../shared/dom.js';
import { number } from '../shared/format.js';
import { KEYS, readLocalJson, writeLocalJson } from '../shared/storage.js';
import { bytes, calendar, adjacentMonth, combine, extent, groupKey, groups, intensity, weekday } from './model.js';

const pageSize = 12;
const get = key => el('mon-' + key);
const range = n => Array.from({ length: n }, (_, i) => i);
const button = cls => Object.assign(node('button', undefined, cls), { type: 'button' });

function fillOptions(field, options, value) {
  const input = get(field);
  const signature = options.map(o => o.value).join(',');
  if (input.dataset.keys !== signature) {
    input.replaceChildren(...options);
    input.dataset.keys = signature;
  }
  input.value = value;
}

function paintBar(cell, group, max, scale) {
  cell.dataset.volume = intensity(group);
  cell.style.setProperty('--fill', extent(group.total, max, scale) * 100 + '%');
  cell.dataset.positive = String(group.total > 0);
}

export function totals(days, today, limit) {
  const chunks = [['今日', today], ['本月', today.slice(0, 7)], ['今年', today.slice(0, 4)], ['累计', '']];
  const cards = chunks.map(([name, prefix]) => {
    const total = combine(days.filter(r => r.date.startsWith(prefix)));
    const card = node('div', undefined, 'mon-summary');
    const heading = node('div', name);
    if (prefix === '') heading.append(node('small', number(total.count) + ' 天'));
    if (name === '今日' && limit && total.count) {
      const tag = node('small', '提醒值的 ' + number(total.total / limit * 100, 1) + '%');
      tag.title = '今日流量提醒值 ' + bytes(limit);
      if (total.total >= limit) tag.className = 'mon-over';
      heading.append(tag);
    }
    const pair = node('span', undefined, 'mon-pair');
    pair.append(node('span', '↑ ' + bytes(total.up)), node('span', '↓ ' + bytes(total.down)));
    card.append(heading, node('strong', bytes(total.total)), pair);
    return card;
  });
  get('totals').replaceChildren(...cards);
}

export function historyView(choose) {
  const prefs = readLocalJson(KEYS.monitor, {}) || {};
  let mode = prefs.mode === 'calendar' ? 'calendar' : 'list';
  let days = [], selected = '', today = '', month = '', page = 0, filter = null, pageCount = 0;
  const controls = ['scale', 'period', 'sort', 'series', 'measure'];
  for (const name of controls) {
    if ([...get(name).options].some(o => o.value === prefs[name])) get(name).value = prefs[name];
  }
  function save() {
    writeLocalJson(KEYS.monitor, { mode, ...Object.fromEntries(controls.map(n => [n, get(n).value])) });
  }
  const scale = () => get('scale').value;
  const period = () => get('period').value;
  const setMonth = next => { month = next; draw(); };
  function selectDay(day) {
    selected = day;
    highlight();
    choose(day);
  }
  function drawList() {
    const unit = period();
    const input = filter ? days.filter(d => groupKey(d.date, filter.unit) === filter.id) : days;
    const rows = groups(input, unit, get('sort').value);
    const max = rows.reduce((m, r) => Math.max(m, r.total ?? 0), 0);
    pageCount = Math.max(1, Math.ceil(rows.length / pageSize));
    page = Math.min(pageCount - 1, Math.max(0, page));
    get('reset').hidden = !filter;
    if (filter) get('reset').textContent = filter.label + ' ×';
    get('list').dataset.unit = unit;
    const items = rows.slice(page * pageSize, (page + 1) * pageSize).map(group => {
      const row = button('mon-row mon-data');
      const date = node('span', group.label, 'mon-stamp');
      if (unit === 'day') date.replaceChildren(node('span', group.label.slice(0,5), 'mon-stamp-year'),
        node('span', group.label.slice(5)), node('small', weekday(group.id)));
      const bar = node('span', undefined, 'mon-bar');
      row.append(date, node('span', bytes(group.up)), node('span', bytes(group.down)), node('b', bytes(group.total)), bar);
      paintBar(row, group, max, scale());
      row.dataset.key = group.id;
      row.title = unit === 'day' ? '查看 ' + group.label + ' 的分时数据' : group.label + ' · ' + number(group.count) + ' 天有流量记录，点击展开';
      row.onclick = () => {
        if (unit === 'day') return selectDay(group.id);
        filter = { id: group.id, label: group.label, unit };
        page = 0;
        get('period').value = 'day';
        draw();
        get('reset').focus({ preventScroll: true });
      };
      return row;
    });
    if (!items.length) items.push(node('p', '还没有流量记录。', 'mon-empty'));
    get('rows').replaceChildren(...items);
    get('count').textContent = number(rows.length) + ' 条' + (filter ? ' · ' + bytes(combine(input).total) : '');
    fillOptions('page', range(pageCount).map(i => new Option((i + 1) + ' / ' + pageCount, i)), page);
    get('first').disabled = get('prev').disabled = page === 0;
    get('last').disabled = get('next').disabled = page === pageCount - 1;
  }
  function drawCalendar() {
    const first = days.at(-1)?.date.slice(0, 7) || today.slice(0, 7);
    const last = today.slice(0, 7);
    month = month < first ? first : month > last ? last : month;
    const year = month.slice(0, 4);
    const end = +last.slice(0, 4);
    fillOptions('year', range(end - Number(first.slice(0, 4)) + 1).map(i => new Option(end - i + '年', end - i)), year);
    fillOptions('month', range(12).map(i => {
      const key = String(i + 1).padStart(2, '0');
      const value = year + '-' + key;
      return Object.assign(new Option(i + 1 + '月', key), { disabled: value < first || value > last });
    }), month.slice(5));
    get('before').disabled = month === first;
    get('after').disabled = month === last;
    const rows = days.filter(d => d.date.startsWith(month));
    const sum = combine(rows);
    const values = new Map(rows.map(r => [r.date, combine([r])]));
    const max = rows.reduce((m, r) => Math.max(m, (r.up ?? 0) + (r.down ?? 0)), 0);
    get('dates').replaceChildren(...calendar(month).map(date => {
      if (!date) return node('span');
      const day = button('mon-cell');
      const data = values.get(date);
      day.dataset.key = date;
      day.disabled = !data;
      const value = node('b', bytes(data?.total));
      value.dataset.compact = value.textContent.replace(/^([\d,]+(?:\.\d+)?) ([KMGTPE])B$/, (_, text, u) => {
        const n = Number(text.replaceAll(',', ''));
        const digits = n >= 10 ? 0 : 1;
        return n.toLocaleString('zh-CN', { minimumFractionDigits: digits, maximumFractionDigits: digits }) + u;
      });
      day.append(node('span', Number(date.slice(-2))), value);
      if (data) paintBar(day, data, max, scale());
      const label = formatDate(date) + ' · ' + (data?.count ? '上传 ' + bytes(data.up) + '，下载 ' + bytes(data.down) : '无流量数据');
      day.title = label;
      day.setAttribute('aria-label', label);
      day.onclick = () => selectDay(date);
      return day;
    }));
    get('month-sum').replaceChildren(node('span', number(sum.count) + ' 天有记录'), node('span', '↑ ' + bytes(sum.up) + '　↓ ' + bytes(sum.down)), node('b', bytes(sum.total)));
  }
  function highlight() {
    const key = mode === 'list' ? groupKey(selected, period()) : selected;
    for (const b of get(mode).querySelectorAll('[data-key]')) b.setAttribute('aria-pressed', String(b.dataset.key === key));
  }
  function draw() {
    if (!today) return;
    const focus = document.activeElement?.dataset.key;
    get('list').hidden = get('periods').hidden = mode !== 'list';
    get('calendar').hidden = get('month-nav').hidden = mode !== 'calendar';
    for (const b of get('grid').querySelectorAll('[data-mode]')) b.setAttribute('aria-pressed', String(b.dataset.mode === mode));
    if (mode === 'list') drawList(); else drawCalendar();
    highlight();
    if (focus) [...get(mode).querySelectorAll('[data-key]')].find(b => b.dataset.key === focus)?.focus({ preventScroll: true });
  }
  for (const b of get('grid').querySelectorAll('[data-mode]')) b.onclick = () => {
    if (mode === b.dataset.mode) return;
    mode = b.dataset.mode;
    if (mode === 'calendar') month = selected.slice(0, 7);
    draw(); save();
  };
  for (const name of controls) get(name).addEventListener('change', () => {
    if (name === 'period') filter = null;
    if (name === 'period' || name === 'sort') page = 0;
    draw(); save();
  });
  get('reset').onclick = () => {
    get('period').value = filter.unit;
    filter = null;
    draw();
    get('period').focus({ preventScroll: true });
  };
  get('before').onclick = () => setMonth(adjacentMonth(month, -1));
  get('after').onclick = () => setMonth(adjacentMonth(month, 1));
  get('month').onchange = get('year').onchange = () => setMonth(get('year').value + '-' + get('month').value);
  get('first').onclick = () => { page = 0; draw(); };
  get('prev').onclick = () => { page--; draw(); };
  get('next').onclick = () => { page++; draw(); };
  get('last').onclick = () => { page = pageCount - 1; draw(); };
  get('page').onchange = () => { page = +get('page').value; draw(); };
  return (rows, data, locate) => {
    days = rows;
    today = data.today;
    selected = data.date;
    if (locate || !month) {
      month = selected.slice(0, 7);
      filter = null;
      const unit = period();
      const found = groups(days, unit, get('sort').value).findIndex(r => r.id === groupKey(selected, unit));
      page = Math.max(0, Math.floor(found / pageSize));
    }
    draw();
  };
}
