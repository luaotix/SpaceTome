import { ordinaryKeys } from '../shared/device-profile.js';
import { renderChart } from '../shared/chart.ts';
/* Shared state, formatters and Chart.js helper for the keyboard dashboard views. */
import { el, node } from '../shared/dom.js';
import { number as formatNumber } from '../shared/format.js';
import { formatDate as dateText, formatTimestamp } from '../shared/dates.js';
import { inspect as inspectChart } from '../shared/charts.js';
import * as M from './keystats-model.js';
import * as positions from './key-positions.js';

export const number = (value) => formatNumber(value, 2);

export const metricNames = {
  keyPresses: '键盘按键',
  mouseClicks: '鼠标点击',
  mouseDistance: '鼠标移动',
  scrollDistance: '滚轮移动'
};

export const rankPercent = (share) => (
  !Number.isFinite(share) ? '—' : share > 0 && share < .0001 ? '<0.01%' : `${(share * 100).toFixed(2)}%`
);

export const mouseName = (metric) => M.mouseButtons[metric] || '全部按键';
export const mouseShareText = (percent) => (
  percent > 0 && percent < 0.1 ? '<0.1%' : percent.toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + '%'
);

export function mouseDateSpan(start, end) {
  if (!start || start === end) return dateText(end);
  return dateText(start) + ' – ' + dateText(end);
}

export function keyboardBasis(days, period, application = false) {
  const rows = days.filter(day => day.date >= period.start && day.date <= period.end);
  if (!rows.length) return '此范围暂无键鼠记录。';
  const cutover = rows.find(day => day.intradayAt);
  if (cutover) {
    return formatTimestamp(cutover.intradayAt, true) + ' 交接。此前沿用 KeyStats 记录，此后按键迹直采的实体首次按下计数。';
  }
  const direct = rows.filter(day => day.directVersion === 1).length;
  if (direct === rows.length) return '键迹直采按实体首次按下计数，长按连发和模拟输出不计入键帽。';
  if (direct) return '此范围合计 KeyStats 历史记录和键迹直采的实体按下次数。';
  return application ? '历史应用数据沿用 KeyStats 方向事件，退格按当时的键位规则归集。'
                     : '历史全局方向逐日按 AHK 同标签输出校正，左右空格优先采用 AHK 按下次数。';
}

export function label(key) {
  if (ordinaryKeys()) return positions.eventName(key);
  return ({
    Key124: '右空格 F13',
    F13: '右空格 F13',
    Key133: 'F22',
    F22: 'F22',
    Key232: '辅助键码 0xE8',
    Key0: '未知虚拟键 0x00'
  }[key] || positions.mediaLabel(key));
}

export function moveRankFocus(event, list, selector) {
  const steps = { ArrowDown: 1, ArrowUp: -1, Home: -Infinity, End: Infinity };
  if (!Object.hasOwn(steps, event.key)) return;
  const buttons = Array.from(list.querySelectorAll(selector));
  const from = buttons.indexOf(event.target.closest(selector));
  if (from < 0) return;
  event.preventDefault();
  const to = Math.max(0, Math.min(buttons.length - 1, from + steps[event.key]));
  buttons[to].focus();
}

export function lineDataset(name, rows, color = '#218572') {
  return {
    label: name,
    data: rows.map((r) => r.value),
    borderColor: color,
    backgroundColor: color,
    pointRadius: rows.length > 90 ? 0 : 3,
    borderWidth: 2.2,
    tension: 0,
    spanGaps: false
  };
}

export function createKeyboardContext() {
  const ctx = {
    source: { days: [] },
    today: '',
    visible: false,
    summary: null,
    selectedDays: [],
    period: null,
    state: {
      scope: 'today',
      date: '',
      trendRange: '7',
      trendMetric: 'keyPresses',
      trendStyle: 'line',
      appFilter: '',
      appSort: 'keyPresses',
      distanceUnit: null,
      selectedApp: null,
      selectedKey: null
    },
    mouseHistory: {
      metric: 'mouseClicks',
      pageRange: '',
      rankRange: 'today',
      trendRange: '7',
      date: '',
      series: [],
      statistics: null,
      trendAverage: null
    },
    handState: {
      range: 'all',
      date: '',
      appId: '',
      includeToday: false,
      extended: true,
      value: 'count',
      selected: null,
      style: 'soft'
    },
    handReport: null,
    heatState: { mode: 'today', date: '', appId: '' },
    heatReport: null,
    applications: [],
    charts: {},
    openKey: null,
    openApp: null,
  };

  ctx.settings = () => ({
    ...ctx.source.displaySettings,
    mouseDistanceUnit: ctx.state.distanceUnit || ctx.source.displaySettings?.mouseDistanceUnit || 'px'
  });

  ctx.valueText = (metric, value) => (
    metric === 'mouseDistance' ? M.formatDistance(value, ctx.settings()) : `${number(value)} ${metric === 'scrollDistance' ? '刻度' : '次'}`
  );

  ctx.periodText = () => (
    ctx.period.start === ctx.period.end ? dateText(ctx.period.start) : `${dateText(ctx.period.start)} — ${dateText(ctx.period.end)}`
  );

  ctx.formattedTime = (value) => (value ? formatTimestamp(value, true) : '尚未获取');

  ctx.clickParts = (container, record) => {
    container.replaceChildren();
    for (const [field, name] of Object.entries(M.mouseButtons)) {
      const item = node('div', undefined, 'ks-click-item');
      item.append(node('span', name), node('strong', number(record?.[field])));
      container.append(item);
    }
  };

  ctx.drawChart = (id, type, labels, datasets, extra = {}, localPlugins = []) => {
    const ChartLib = globalThis.Chart;
    if (typeof ChartLib === 'undefined') return;
    const options = {
      responsive: true,
      maintainAspectRatio: false,
      animation: false,
      interaction: { mode: 'index', intersect: false },
      plugins: { legend: { display: datasets.length > 1 }, tooltip: { backgroundColor: '#192b25', padding: 12, cornerRadius: 12 } },
      scales: {
        x: { grid: { display: false }, ticks: { maxTicksLimit: 8, maxRotation: 0 } },
        y: { beginAtZero: true, ticks: { precision: 0 }, grid: { color: '#e7ece2' } }
      },
      ...extra,
      onClick: undefined
    };
    ctx.charts[id] = renderChart(el(id), { type, data: { labels, datasets }, options, plugins: localPlugins });
    inspectChart(ctx.charts[id], {
      pick: extra.onClick ? ((index) => extra.onClick(null, [{ index }])) : undefined,
      peakFormat: id === 'ks-trend-chart' ? ((value) => (ctx.state.trendMetric === 'mouseDistance' ? M.formatDistance(value, ctx.settings()) : number(value))) : undefined
    });
  };

  return ctx;
}
