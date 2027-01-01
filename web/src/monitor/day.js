import { formatDate } from '../shared/dates.js';
import { el, node } from '../shared/dom.js';
import { number } from '../shared/format.js';
import { bytes, combine, duration, measured, metric, metricNames, hourlySeries, reference, weekday } from './model.js';

const get = name => el('mon-' + name);
const hh = h => String(h).padStart(2, '0');
const slot = h => hh(h) + ':00–' + hh(h + 1) + ':00';
function bar(value, max, cls) {
  const span = node('span', undefined, cls);
  if (value == null) span.classList.add('mon-missing');
  else {
    span.style.setProperty('--size', (max ? 100 * value / max : 0) + '%');
    span.dataset.positive = String(value > 0);
  }
  return span;
}

function compare(data) {
  const kind = get('series').value;
  const label = kind === 'keys' ? '按键' : '打字';
  const suffix = kind === 'keys' ? ' 次' : ' 字';
  const counts = data[kind]?.hours;
  const measure = get('measure').value;
  const net = measure === 'traffic';
  const title = get('measure').selectedOptions[0].textContent;
  const { points, top, count, sum } = hourlySeries(data.hours, measure);
  const fmt = v => net ? bytes(v) : measured(measure, v);
  const root = get('hours'), caption = get('caption');
  if (!counts && !top) {
    root.replaceChildren(node('p', '这一天没有可对照的小时记录。', 'mon-empty'));
    caption.textContent = net ? '仅有日总量时，不做小时分摊。' : '当天没有' + title + '读数。';
    return;
  }
  const maxInput = counts ? Math.max(...counts) : 0;
  const keys = node('div', undefined, 'mon-axis');
  keys.append(node('span', net ? '流量' : '均值'), node('span', label));
  const chart = node('div', undefined, 'mon-chart');
  const readout = node('div', undefined, 'mon-readout');
  const focusIndex = root.contains(document.activeElement) ? +document.activeElement.dataset.index : -1;
  function show(index) {
    chart.querySelector('[data-current]')?.removeAttribute('data-current');
    const target = chart.children[index];
    if (target) {
      target.dataset.current = '';
      readout.textContent = target.title;
    }
  }
  points.forEach((point, i) => {
    const column = node('button', undefined, 'mon-hour');
    const n = counts?.[i];
    column.type = 'button';
    column.dataset.index = i;
    const reading = title + ' ' + fmt(point?.value) + (point && point.ms < 3599500 ? '（采样 ' + duration(point.ms) + '）' : '');
    column.title = slot(i) + '　' + reading + '　' + label + ' ' + (n == null ? '—' : number(n) + suffix);
    column.setAttribute('aria-label', column.title);
    column.append(bar(point?.value, top?.value, 'mon-traffic'), bar(n, maxInput, 'mon-input'), node('small', i % 4 ? '' : hh(i)));
    column.onclick = column.onmouseenter = column.onfocus = () => show(i);
    column.onkeydown = event => {
      const delta = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
      if (!delta) return;
      event.preventDefault();
      chart.children[(i + delta + 24) % 24].focus();
    };
    chart.append(column);
  });
  const bars = node('div', undefined, 'mon-compare-bars');
  bars.append(keys, chart);
  root.replaceChildren(bars, readout);
  const initial = focusIndex >= 0 ? focusIndex : top?.hour ?? counts.indexOf(maxInput);
  show(initial);
  if (focusIndex >= 0) chart.children[focusIndex].focus({ preventScroll: true });
  if (!top) {
    const missing = net ? '当天没有分时流量' : '当天没有' + title + '读数';
    caption.textContent = missing + '，图中仅展示' + label + '记录。';
    return;
  }
  const when = hh(top.hour) + ' 时';
  const activity = counts ? '同一小时' + label + ' ' + number(counts[top.hour]) + suffix + '。' :
    '当天没有完整的分时' + label + '记录。';
  if (count === 1) {
    caption.textContent = title + '仅在 ' + when + ' 有采样，共 ' + duration(top.ms) + '。' + activity;
  } else if (!net) {
    caption.textContent = title + '在 ' + when + ' 的均值最高，为 ' + fmt(top.value) + '。' + activity;
  } else if (sum === 0) {
    caption.textContent = '已采样时段内未测到网络流量。';
  } else {
    caption.textContent = '已记录的流量在 ' + when + ' 最多，占分时总量的 ' +
      number(100 * top.value / sum, 1) + '%。' + activity;
  }
}

export function dayCard(days, data) {
  const date = data.date;
  const row = days.find(d => d.date === date);
  const { up, down, total } = combine(row ? [row] : []);
  get('date').textContent = formatDate(date) + ' · ' + weekday(date);
  const pair = node('div', undefined, 'mon-pair');
  pair.append(node('span', '↑ 上传 ' + bytes(up)), node('span', '↓ 下载 ' + bytes(down)));
  const split = node('div', undefined, 'mon-split');
  split.style.setProperty('--up', (total ? up / total * 100 : 0) + '%');
  split.hidden = !total;
  const prior = reference(days, date);
  const note = node('p');
  if (total != null && prior.count) {
    const base = '前 30 天' + (prior.count < 30 ? '（有记录 ' + number(prior.count) + ' 天）' : '');
    note.textContent = base + '日均 ' + bytes(prior.average) + ' · 中位数 ' + bytes(prior.median);
    note.title = '不含所选日。中位数取每日总流量排序后的中间值，受大流量日影响较小。';
    if (date !== data.today && prior.average > 0) {
      const diff = total / prior.average - 1;
      note.append(node('br'), '当日较日均' + (Math.abs(diff) < 0.0005 ? '持平' : (diff > 0 ? '高 ' : '低 ') + number(Math.abs(diff) * 100, 1) + '%'));
    }
  } else note.textContent = total == null ? '当天暂无有效流量记录。' : '此前 30 天没有流量记录。';
  get('focus').replaceChildren(node('strong', bytes(total)), split, pair, note);
  const [key, text] = get('activity').querySelectorAll('button');
  for (const [button, field, name, unit] of [[key, 'keys', '按键', ' 次'], [text, 'chars', '打字', ' 字']]) {
    const value = data[field]?.total;
    button.disabled = value == null;
    button.textContent = name + ' ' + (value == null ? '—' : number(value) + unit + ' ↗');
  }
  compare(data);
}

export function hardware(days, data) {
  const selected = days.find(d => d.date === data.date);
  const root = get('hardware');
  get('coverage').textContent = formatDate(data.date) + (selected?.ms ? ' · 采样 ' + duration(selected.ms) : '');
  if (!selected?.ms) {
    root.replaceChildren(node('p', '这一天没有硬件或网速采样。旧流量文件只保留每天的上传和下载总量。', 'mon-empty'));
    get('sources').textContent = '';
    return;
  }
  const header = node('div', undefined, 'mon-sensor mon-columns');
  for (const label of ['指标', '时段均值', '峰值', '峰值时段', '有效采样', '每小时均值　00 — 23 时']) header.append(node('span', label));
  const values = metricNames.map(([kind, label]) => {
    const { bins, avg, peak, ms, at } = metric(data.hours, kind);
    const row = node('div', undefined, 'mon-sensor');
    const strip = node('div', undefined, 'mon-strip');
    const max = Math.max(0, ...bins.map(m => m?.avg ?? 0));
    bins.forEach((m, h) => {
      const tick = bar(m?.avg, max, 'mon-tick');
      tick.title = slot(h) + ' · ' + (m ? '均值 ' + measured(kind, m.avg) + '，峰值 ' + measured(kind, m.peak) + '，采样 ' + duration(m.ms) : '没有读数');
      strip.append(tick);
    });
    row.dataset.kind = kind;
    row.dataset.available = String(Boolean(ms));
    row.append(node('span', label), node('b', measured(kind, avg)), node('span', measured(kind, peak)),
      node('span', at == null ? '—' : slot(at)), node('span', duration(ms)), strip);
    return row;
  });
  root.replaceChildren(header, ...values);
  const extra = selected.unassigned ? '另有 ' + bytes(selected.unassigned) + ' 只有日总量，未分摊到小时。' : '';
  get('sources').textContent = extra + '均值按有效采样时长计算，每行按自身范围绘制。缺读留空，CPU 温度取 Core Temp 共享读数，硬盘取可读取设备中的最高温度。';
}
