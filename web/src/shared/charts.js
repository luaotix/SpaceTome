/* Chart interactions and Lieflat Charts SVG templates. */
import { number } from './format.js';
import { formatDate } from './dates.js';
import { EVENTS, on, emit } from './events.js';
import { CountScale, finite } from './scale.js';
import { StatsTheme } from './theme.js';

const NS = 'http://www.w3.org/2000/svg';
const observers = new WeakMap();
let popup = null;
let initialized = false;

export const format = (v, digits = 0) => (
  finite(v) ? number(v, digits) : '—'
);

export const nice = (value) => {
  if (!finite(value) || value <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(value));
  const r = value / p;
  return (r <= 1 ? 1 : r <= 2 ? 2 : r <= 5 ? 5 : 10) * p;
};

const token = (name) => StatsTheme.color(name);
const roles = () => ({
  ink: token('--ink'),
  muted: token('--secondary'),
  grid: token('--plot-grid') || token('--line'),
  paper: token('--card'),
  data: token('--left'),
  other: token('--right'),
});

const svgEl = (p, t, a = {}, text) => {
  const n = document.createElementNS(NS, t);
  for (const [k, v] of Object.entries(a)) n.setAttribute(k, v);
  if (text !== undefined) n.textContent = text;
  p.append(n);
  return n;
};

const label = (p, x, y, text, a = {}) => svgEl(p, 'text', { x, y, fill: roles().muted, 'font-size': 12, ...a }, text);

function clear(svg) {
  const focus = svg.contains(document.activeElement) ? document.activeElement.dataset.index : null;
  svg.classList.toggle('lf-static', !!svg.dataset.revealed);
  svg.replaceChildren();
  svg.classList.add('lf-svg');
  svg.setAttribute('role', 'group');
  return focus;
}

function empty(svg, text) {
  label(svg, 450, 145, text, { 'text-anchor': 'middle', 'font-size': 14 });
  svg.setAttribute('aria-label', text);
}

function reveal(svg) {
  if (svg.dataset.revealed || observers.has(svg)) return;
  const observer = new IntersectionObserver((entries) => {
    if (entries.some((e) => e.isIntersecting)) {
      svg.dataset.revealed = 'true';
      observer.disconnect();
      observers.delete(svg);
    }
  }, { threshold: 0.15 });
  observers.set(svg, observer);
  observer.observe(svg);
}

function replay(id) {
  const svg = document.getElementById(id);
  if (!svg) return;
  svg.classList.remove('lf-static');
  svg.removeAttribute('data-revealed');
  svg.getBoundingClientRect();
  svg.dataset.revealed = 'true';
}

function bind(svg, rows, { inspect: onInspect, pick, columns = 1, pin = false }, previousFocus) {
  const marks = [...svg.querySelectorAll('.lf-mark')];
  let pinned = pin && svg.dataset.pinned !== undefined ? Number(svg.dataset.pinned) : -1;
  if (pinned >= rows.length) {
    pinned = -1;
    delete svg.dataset.pinned;
  }
  function activate(index) {
    if (pin) pinned = svg.dataset.pinned === undefined ? -1 : Number(svg.dataset.pinned);
    svg.classList.toggle('has-active', index >= 0);
    marks.forEach((mark, i) => {
      mark.classList.toggle('is-active', i === index);
      if (pin) mark.setAttribute('aria-pressed', String(i === pinned));
    });
    onInspect?.(rows[index] || null, index);
  }
  marks.forEach((mark, i) => {
    mark.dataset.index = String(i);
    mark.setAttribute('tabindex', i === 0 ? '0' : '-1');
    mark.setAttribute('role', 'button');
    mark.addEventListener('pointerenter', () => activate(i));
    mark.addEventListener('focus', () => activate(i));
    mark.addEventListener('click', () => {
      if (pin) {
        pinned = i;
        svg.dataset.pinned = String(i);
        activate(i);
      }
      pick?.(rows[i], i);
    });
  });
  svg.onpointerleave = () => activate(pin && svg.dataset.pinned !== undefined ? Number(svg.dataset.pinned) : -1);
  svg.onkeydown = (event) => {
    const mark = event.target.closest('.lf-mark');
    if (!mark) return;
    const index = Number(mark.dataset.index);
    let next = index;
    if (event.key === 'ArrowRight') next = Math.min(rows.length - 1, index + 1);
    else if (event.key === 'ArrowLeft') next = Math.max(0, index - 1);
    else if (event.key === 'ArrowDown') next = Math.min(rows.length - 1, index + columns);
    else if (event.key === 'ArrowUp') next = Math.max(0, index - columns);
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = rows.length - 1;
    else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      mark.dispatchEvent(new MouseEvent('click', { bubbles: true }));
      return;
    } else if (event.key === 'Escape') {
      pinned = -1;
      delete svg.dataset.pinned;
      activate(-1);
      pick?.(null, -1);
      return;
    } else return;
    event.preventDefault();
    marks.forEach((m, i) => m.setAttribute('tabindex', i === next ? '0' : '-1'));
    marks[next]?.focus({ preventScroll: true });
    marks[next]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };
  if (previousFocus != null) marks[Number(previousFocus)]?.focus({ preventScroll: true });
  else activate(pinned);
  reveal(svg);
}

export function paired(svg, rows, options = {}) {
  const focus = clear(svg), c = roles();
  svg.setAttribute('viewBox', '0 0 900 330');
  if (!rows.length) {
    empty(svg, options.empty || '这个范围还没有组合触发记录');
    return { unit: 1 };
  }
  const mode = options.scale || 'linear';
  const max = Math.max(...rows.flatMap((r) => [r.left, r.right]));
  const unit = nice(max / 36);
  const ceilingValue = mode === 'log' ? CountScale.ceiling(max, mode) : Math.max(unit, Math.ceil(max / unit) * unit);
  const ticks = CountScale.ticks(ceilingValue, mode, 5);
  const peakRoom = Number(token('--plot-label-padding')) || 0;
  const margin = peakRoom ? Math.max(0, ...ticks.map(v => format(v, 2).length * 8 - 42)) : 0;
  const base = 254, plotHeight = 202, X0 = 82 + margin, step = (746 - margin) / Math.max(rows.length, 1), HW = Math.min(16, step / 8);
  const map = (v) => base - CountScale.ratio(v, ceilingValue, mode) * plotHeight;
  ticks.forEach((value) => {
    const y = map(value);
    svgEl(svg, 'line', { x1: 60 + margin, y1: y, x2: 874, y2: y, stroke: c.grid, 'stroke-width': 0.65 });
    label(svg, 47 + margin, y + 4, format(value, 2), { 'text-anchor': 'end', 'font-size': 12 });
  });
  rows.forEach((row, i) => {
    const x = X0 + step * (i + 0.5);
    const g = svgEl(svg, 'g', {
      class: 'lf-mark',
      'aria-label': `${row.name}，左侧 ${format(row.left)} 次，右侧 ${format(row.right)} 次`,
      style: `--delay:${i * 80}ms`,
    });
    svgEl(g, 'rect', { x: x - step * 0.46, y: 26, width: step * 0.92, height: 272, rx: 12, fill: 'transparent', class: 'lf-hit' });
    for (const [side, v, dx, tone] of [['left', row.left, -HW - 4, c.data], ['right', row.right, HW + 4, c.other]]) {
      for (let k = 0; k < Math.ceil(v / unit); k++) {
        const portion = Math.min(1, v / unit - k);
        const y = map(Math.min(v, (k + 0.5) * unit));
        svgEl(g, 'line', { x1: x + dx - HW * portion, y1: y, x2: x + dx + HW * portion, y2: y, stroke: tone, 'stroke-width': 1.8, class: 'lf-reveal', style: `--delay:${i * 80 + k * 8}ms` });
      }
      svgEl(g, 'line', { x1: x + dx - HW, y1: map(v), x2: x + dx + HW, y2: map(v), stroke: tone, 'stroke-width': 2, class: 'lf-reveal' });
      // When two long peak labels touch, lift the higher of the two.
      const tight = peakRoom && (format(row.left).length + format(row.right).length) * 4 > 2 * (HW + 4);
      const higher = row.left >= row.right ? side === 'left' : side === 'right';
      const lift = tight && higher ? Math.max(0, peakRoom - Math.abs(map(row.left) - map(row.right))) : 0;
      label(g, x + dx, map(v) - 11 - lift, format(v), { 'text-anchor': 'middle', fill: token(side === 'left' ? '--left-ink' : '--right-ink'), 'font-weight': 650, 'font-size': 12, class: 'lf-reveal' });
    }
    label(g, x, base + 25, row.key, { 'text-anchor': 'middle', fill: c.ink, 'font-weight': 600, 'font-size': 13 });
    label(g, x, base + 45, row.name.length > 9 ? row.name.slice(0, 8) + '…' : row.name, { 'text-anchor': 'middle', 'font-size': 11 });
  });
  bind(svg, rows, options, focus);
  return { unit, ceiling: ceilingValue };
}

export function scatter(svg, rows, options = {}) {
  const focus = clear(svg), c = roles(), light = StatsTheme.isLight;
  svg.setAttribute('viewBox', '0 0 900 350');
  if (!rows.length) {
    empty(svg, '当前范围没有完整的应用键击／点击数据');
    return;
  }
  const mode = options.scale || 'linear', base = 280, top = 34;
  const maxX = CountScale.ceiling(Math.max(...rows.map((r) => r.x)), mode);
  const maxY = CountScale.ceiling(Math.max(...rows.map((r) => r.y)), mode);
  const autoFit = Number(token('--plot-label-padding')) > 0;
  const X0 = autoFit ? Math.max(74, format(maxY).length * 8 + 18) : 74;
  const X1 = autoFit ? Math.min(864, 894 - format(maxX).length * 4) : 864;
  const mapX = (v) => X0 + CountScale.ratio(v, maxX, mode) * (X1 - X0);
  const mapY = (v) => base - CountScale.ratio(v, maxY, mode) * (base - top);
  if (mode === 'linear') {
    for (let i = 0; i <= 20; i++) {
      const x = X0 + (i / 20) * (X1 - X0);
      svgEl(svg, 'line', { x1: x, y1: base, x2: x, y2: base - (i % 5 ? 4 : 8), stroke: c.muted, 'stroke-width': 0.7 });
    }
  }
  for (const v of CountScale.ticks(maxY, mode, 9)) {
    const y = mapY(v);
    svgEl(svg, 'line', { x1: X0, y1: y, x2: X1, y2: y, stroke: c.grid, 'stroke-width': 0.7 });
    label(svg, X0 - 12, y + 4, format(v, 2), { 'text-anchor': 'end', 'font-size': 11 });
  }
  for (const v of CountScale.ticks(maxX, mode, 9)) {
    const x = mapX(v);
    if (mode === 'log') svgEl(svg, 'line', { x1: x, y1: base, x2: x, y2: base - 6, stroke: c.muted, 'stroke-width': 0.7 });
    label(svg, x, base + 22, format(v, 2), { 'text-anchor': 'middle', 'font-size': 11 });
  }
  label(svg, X0, 18, '鼠标点击 / 次' + (mode === 'log' ? ' · 对数刻度' : ''), { 'font-size': 11 });
  label(svg, X1, base + 48, '键盘按键 / 次' + (mode === 'log' ? ' · 对数刻度' : '') + ' →', { 'font-size': 11, 'text-anchor': 'end' });
  if (light) svgEl(svg, 'path', { d: `M${X0} ${top}V${base}H${X1}`, fill: 'none', stroke: c.muted, 'stroke-width': 1 });
  const highX = rows.reduce((a, b) => (b.x > a.x ? b : a));
  const highY = rows.reduce((a, b) => (b.y > a.y ? b : a));
  rows.forEach((r, i) => {
    const x = mapX(r.x), y = mapY(r.y), hero = r === highX || r === highY;
    const g = svgEl(svg, 'g', {
      class: 'lf-mark',
      'aria-label': `${r.name}，键击 ${format(r.x)} 次，点击 ${format(r.y)} 次，点击打开应用详情`,
      style: `--delay:${i * 35}ms`,
    });
    svgEl(g, 'line', { x1: x, y1: base, x2: x, y2: y, stroke: c.muted, 'stroke-width': light ? 1 : 0.65, 'stroke-opacity': light ? 0.6 : 1, class: 'lf-plumb lf-reveal' });
    svgEl(g, 'line', { x1: X0, y1: y, x2: x, y2: y, stroke: c.data, 'stroke-width': light ? 1.5 : 1, 'stroke-dasharray': '3 4', class: 'lf-projection' });
    svgEl(g, 'circle', { cx: x, cy: y, r: light ? (hero ? 6.5 : 5) : (hero ? 5.5 : 4), fill: c.data, stroke: c.paper, 'stroke-width': light ? 1.8 : 1.5, class: 'lf-point lf-reveal' });
    if (light) svgEl(g, 'circle', { cx: x, cy: y, r: 11, fill: 'none', stroke: c.data, 'stroke-width': 1.5, class: 'lf-cell-focus' });
    if (hero) label(g, x + (x > X1 - 140 ? -9 : 9), Math.max(top + 12, y - 11), r.name.length > 13 ? r.name.slice(0, 12) + '…' : r.name, { 'text-anchor': x > X1 - 140 ? 'end' : 'start', fill: c.ink, 'font-size': 12, 'font-weight': 600, class: 'lf-direct-label' });
    svgEl(g, 'circle', { cx: x, cy: y, r: light ? 15 : 13, fill: 'transparent', class: 'lf-hit' });
  });
  bind(svg, rows, options, focus);
}

export function weeklyCells(rows) {
  const weekdays = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];
  return Array.from({ length: 168 }, (_, index) => {
    const weekday = Math.floor(index / 24), hour = index % 24;
    const days = rows.filter((r) => (new Date(r.date + 'T12:00:00Z').getUTCDay() + 6) % 7 === weekday);
    const observed = days.filter((r) => Array.isArray(r.hours) && r.hours.length === 24 && finite(r.hours[hour]));
    const total = observed.length ? observed.reduce((s, r) => s + r.hours[hour], 0) : null;
    return {
      weekday,
      hour,
      name: weekdays[weekday],
      mean: total === null ? null : total / observed.length,
      total,
      observed: observed.length,
      expected: days.length,
      days: observed.map((r) => ({ date: r.date, value: r.hours[hour] })),
    };
  });
}

export function dotHeat(svg, cells, options = {}) {
  const focus = clear(svg), c = roles();
  svg.setAttribute('viewBox', '0 0 1000 318');
  const max = Math.max(0, ...cells.map((r) => r.mean || 0)), step = 36.8;
  const x0 = (j) => 100 + j * step, y0 = (i) => 48 + i * 34;
  const peak = cells.findIndex((r) => max > 0 && r.mean === max);
  for (let i = 0; i < 7; i++) {
    label(svg, 72, y0(i) + 4, cells[i * 24].name, { 'text-anchor': 'end', 'font-weight': 600, 'font-size': 12 });
    svgEl(svg, 'line', { x1: 86, y1: y0(i), x2: 960, y2: y0(i), stroke: c.grid, 'stroke-width': 0.6 });
  }
  for (let j = 0; j < 24; j += 2) label(svg, x0(j), 292, `${String(j).padStart(2, '0')}:00`, { 'text-anchor': 'middle', 'font-size': 11 });
  cells.forEach((r, i) => {
    const x = x0(r.hour), y = y0(r.weekday), level = CountScale.ratio(r.mean, max, options.scale || 'linear'), radius = r.mean > 0 ? Math.sqrt(level) * 12 : 0;
    const g = svgEl(svg, 'g', {
      class: 'lf-mark',
      'aria-label': `${r.name} ${r.hour} 时，${r.mean === null ? '无记录' : `日均 ${format(r.mean, 2)} 字符，${number(r.observed)} 天记录`}`,
      style: `--delay:${r.weekday * 50 + r.hour * 12}ms`,
    });
    svgEl(g, 'rect', { x: x - step / 2 + 1, y: y - 16, width: step - 2, height: 32, rx: 6, fill: 'transparent', class: 'lf-hit' });
    if (r.mean === null) svgEl(g, 'line', { x1: x - 3, y1: y, x2: x + 3, y2: y, stroke: c.muted, 'stroke-width': 1.2, class: 'lf-reveal' });
    else if (r.mean === 0) svgEl(g, 'circle', { cx: x, cy: y, r: 1.8, fill: c.paper, stroke: c.muted, 'stroke-width': 1, class: 'lf-reveal' });
    else svgEl(g, 'circle', { cx: x, cy: y, r: radius, fill: c.data, opacity: StatsTheme.isLight ? 1 : level > 0.66 ? 1 : level > 0.33 ? 0.75 : 0.48, class: 'lf-point lf-reveal', 'data-mean': r.mean });
    if (i === peak) svgEl(g, 'circle', { cx: x, cy: y, r: radius + 3.5, fill: 'none', stroke: c.data, 'stroke-width': 1, 'stroke-dasharray': '2 3', class: 'lf-reveal' });
    svgEl(g, 'rect', { x: x - step / 2 + 1, y: y - 16, width: step - 2, height: 32, rx: 6, fill: 'none', stroke: c.data, 'stroke-width': 1.2, class: 'lf-cell-focus' });
  });
  bind(svg, cells, { ...options, columns: 24, pin: true }, focus);
}

function tooltip({ chart, tooltip: tip }) {
  if (!popup) {
    popup = document.createElement('div');
    popup.className = 'chart-tooltip';
    popup.setAttribute('role', 'tooltip');
    document.body.append(popup);
  }
  if (!tip.opacity || !chart.canvas.getClientRects().length) {
    if (popup.dataset.owner === chart.canvas.id) popup.hidden = true;
    return;
  }
  const dialog = chart.canvas.closest('dialog');
  const host = dialog?.open ? dialog : document.body;
  if (popup.parentElement !== host) host.append(popup);
  popup.dataset.owner = chart.canvas.id;
  popup.replaceChildren();
  const title = document.createElement('strong');
  title.textContent = (tip.title || []).map(formatDate).join(' · ');
  popup.append(title);
  const day=chart.data.labels?.[tip.dataPoints?.[0]?.dataIndex];
  if (typeof day === 'string' && /^\d{4}-\d\d-\d\d$/.test(day)) {
    const owner=document.createElement('small');
    popup.append(owner);
    emit(EVENTS.SOURCE_CAPTION,{element:owner,day});
  }
  (tip.body || []).forEach((body, i) => {
    const row = document.createElement('div'), dot = document.createElement('i'), text = document.createElement('span');
    dot.style.background = tip.labelColors?.[i]?.borderColor || token('--accent');
    text.textContent = [...(body.before || []), ...body.lines, ...(body.after || [])].join(' ');
    row.append(dot, text);
    popup.append(row);
  });
  if (chart.$inspect?.pick) {
    const hint = document.createElement('small');
    hint.textContent = '点击查看明细 · 方向键逐项查看';
    popup.append(hint);
  }
  popup.hidden = false;
  const rect = chart.canvas.getBoundingClientRect(), width = popup.offsetWidth, height = popup.offsetHeight;
  const x = rect.left + tip.caretX, y = rect.top + tip.caretY;
  const bounds = host === document.body ? { left: 0, top: 0, right: innerWidth, bottom: innerHeight } : host.getBoundingClientRect();
  let left = Math.min(bounds.right - width - 12, x + 18);
  let top = Math.max(bounds.top + 12, Math.min(bounds.bottom - height - 12, y - height - 14));
  if (chart.$peakRoom) {
    if (left < x && x - width - 18 >= bounds.left + 12) left = x - width - 18;
    if (top + height > y && y + height + 26 < bounds.bottom) top = y + 14;
  }
  if (host !== document.body) {
    const d = host.getBoundingClientRect();
    left -= d.left + host.clientLeft;
    top = top - d.top + host.scrollTop - host.clientTop;
  }
  popup.style.left = Math.max(host === document.body ? 12 : 0, left) + 'px';
  popup.style.top = top + 'px';
  const status = chart.$inspect?.status;
  if (status) status.textContent = [title.textContent, ...(tip.body || []).map((b) => b.lines.join(' '))].join(' · ');
}

export function activate(chart, index) {
  const active = chart.data.datasets.flatMap((s, i) => (chart.isDatasetVisible(i) && finite(s.data[index]) ? [{ datasetIndex: i, index }] : []));
  chart.setActiveElements(active);
  const point = active.length ? chart.getDatasetMeta(active[0].datasetIndex).data[index] : null;
  chart.tooltip?.setActiveElements(active, point ? { x: point.x, y: point.y } : { x: 0, y: 0 });
  chart.draw();
}

export function inspect(chart, options = {}) {
  const ChartLib = globalThis.Chart;
  const canvas = chart.canvas;
  chart.$inspect = { ...chart.$inspect, ...options };
  canvas.tabIndex = 0;
  canvas.setAttribute('aria-keyshortcuts', 'ArrowLeft ArrowRight Home End Enter Escape');
  if (!canvas.dataset.inspectBound) {
    canvas.dataset.inspectBound = 'true';
    canvas.addEventListener('keydown', (event) => {
      const currentChart = ChartLib?.getChart(canvas);
      if (!currentChart) return;
      let index = currentChart.getActiveElements()[0]?.index ?? currentChart.$inspect.index ?? -1;
      const count = currentChart.data.labels.length;
      if (!count) return;
      if (['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
        event.preventDefault();
        index = event.key === 'Home' ? 0 : event.key === 'End' ? count - 1 : Math.max(0, Math.min(count - 1, index + (event.key === 'ArrowRight' ? 1 : -1)));
        currentChart.$inspect.index = index;
        activate(currentChart, index);
        if (currentChart.$inspect.status && !currentChart.getActiveElements().length) {
          currentChart.$inspect.status.textContent = `${formatDate(currentChart.data.labels[index])} · 没有记录`;
        }
      } else if (event.key === 'Enter' && index >= 0) {
        event.preventDefault();
        currentChart.$inspect.pick?.(index, currentChart.data.labels[index]);
      } else if (event.key === 'Escape') {
        currentChart.$inspect.index = -1;
        activate(currentChart, -1);
        if (popup) popup.hidden = true;
      }
    });
    canvas.addEventListener('blur', () => {
      const currentChart = ChartLib?.getChart(canvas);
      if (currentChart) {
        currentChart.$inspect.index = -1;
        activate(currentChart, -1);
      }
      if (popup) popup.hidden = true;
    });
  }
}

export function initCharts() {
  if (initialized || typeof document === 'undefined') return;
  initialized = true;
  document.addEventListener('click', (e) => {
    const b = e.target.closest('[data-chart-replay]');
    if (b) replay(b.dataset.chartReplay);
  });
  on(EVENTS.TAB_CHANGE, () => { if (popup) popup.hidden = true; });
  on(EVENTS.THEME_CHANGE, () => { if (popup) popup.hidden = true; });
  const ChartLib = globalThis.Chart;
  if (typeof ChartLib !== 'undefined') {
    ChartLib.register({
      id: 'chartExperience',
      beforeUpdate(chart) {
        const opts = chart.config.options, tip = (opts.plugins ||= {}).tooltip;
        if (tip !== false) Object.assign((opts.plugins.tooltip ||= {}), { enabled: false, external: tooltip });
        if (chart.config.type === 'line') {
          chart.data.datasets.forEach((s) => Object.assign(s, {
            cubicInterpolationMode: 'monotone',
            tension: 0.25,
            spanGaps: false,
            pointHitRadius: 16,
            pointHoverRadius: 6,
            borderJoinStyle: 'round',
            borderCapStyle: 'round',
          }));
        }
        if (chart.config.type === 'bar') {
          chart.data.datasets.forEach((s) => {
            s.borderRadius = 5;
            s.maxBarThickness ||= 32;
          });
        }
      },
      afterEvent(chart, args) {
        const info = chart.$inspect, active = chart.getActiveElements();
        if (!info) return;
        if (active.length) info.index = active[0].index;
        if (args.event.type === 'click' && active.length) info.pick?.(active[0].index, chart.data.labels[active[0].index]);
        chart.canvas.style.cursor = active.length && info.pick ? 'pointer' : 'crosshair';
        if (info.peers) {
          for (const peer of info.peers()) {
            if (peer !== chart) {
              const index = active[0]?.index ?? -1;
              peer.setActiveElements(index < 0 ? [] : peer.data.datasets.flatMap((s, i) => (peer.isDatasetVisible(i) && finite(s.data[index]) ? [{ datasetIndex: i, index }] : [])));
              peer.draw();
            }
          }
        }
      },
      beforeDatasetsDraw(chart) {
        if (chart.config.type === 'doughnut') return;
        const active = chart.getActiveElements();
        if (!active.length) return;
        const { ctx, chartArea: a } = chart, p = active[0].element;
        ctx.save();
        ctx.strokeStyle = token('--secondary');
        ctx.globalAlpha = StatsTheme.isLight ? 0.75 : 0.45;
        ctx.lineWidth = 1;
        ctx.setLineDash([3, 4]);
        ctx.beginPath();
        if (chart.options.indexAxis === 'y') { ctx.moveTo(a.left, p.y); ctx.lineTo(a.right, p.y); }
        else { ctx.moveTo(p.x, a.top); ctx.lineTo(p.x, a.bottom); }
        ctx.stroke();
        ctx.restore();
      },
      afterDraw(chart, _args, options) {
        if (chart.config.type !== 'line' || !chart.chartArea || options.peakLabel === false) return;
        const points = chart.data.datasets.flatMap((s, d) => (chart.isDatasetVisible(d) ? s.data.map((v, i) => ({ v, i, d })).filter((p) => finite(p.v)) : []));
        if (!points.length) return;
        const peak = points.reduce((a, b) => (b.v > a.v ? b : a));
        if (!peak.v) return;
        const p = chart.getDatasetMeta(peak.d).data[peak.i], { ctx, chartArea: a } = chart;
        ctx.save();
        ctx.font = '600 12px "Segoe UI", "Microsoft YaHei", sans-serif';
        ctx.fillStyle = token('--secondary');
        const text = '峰值 ' + (chart.$inspect?.peakFormat?.(peak.v) || format(peak.v));
        ctx.textBaseline = 'bottom';
        if (chart.$peakRoom) {
          const half = ctx.measureText(text).width / 2;
          const x = Math.min(a.right - half, Math.max(a.left + half, p.x));
          ctx.textAlign = 'center';
          ctx.lineWidth = 3;
          ctx.strokeStyle = token('--bg-surface');
          ctx.strokeText(text, x, p.y - 9);
          ctx.fillStyle = chart.data.datasets[peak.d].borderColor;
          ctx.fillText(text, x, p.y - 9);
        } else {
          ctx.textAlign = p.x > a.right - 70 ? 'right' : p.x < a.left + 60 ? 'left' : 'center';
          ctx.fillText(text, p.x, Math.max(a.top + 12, p.y - 12));
        }
        ctx.restore();
      },
      beforeDestroy(chart) {
        if (popup?.dataset.owner === chart.canvas.id) popup.hidden = true;
      },
    });
  }
}

export const DashboardCharts = Object.freeze({
  paired,
  scatter,
  dotHeat,
  weeklyCells,
  inspect,
  activate,
  format,
  nice,
});
