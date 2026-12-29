import { renderChart } from '../shared/chart.ts';
/* The overview uses the same local charts and keyboard renderer as the detail pages. */
import { el, setText as set, node } from '../shared/dom.js';
import { formatDate as dateText, formatTick, setDateInput } from '../shared/dates.js';
import { createAppIcon } from '../shared/icons.js';
import { inspect as inspectChart } from '../shared/charts.js';
import { EVENTS, emit } from '../shared/events.js';
import { region } from '../shared/regions.js';
import { number } from '../shared/format.js';
import { hourlyActivity, hourRange } from '../shared/hourly-activity.js';
import * as K from '../keyboard/keystats-model.js';
import * as T from '../text/text-model.js';
import * as M from './overview-model.js';
import { renderTrendPreview } from './trend-preview.js';

export function showOverviewHeatmap(render, report, onSelect) {
  const heat = render(el('ov-heatmap'), report.heatmap, { onSelect });
  const active = Object.values(heat.counts).filter(count => count > 0).length;
  const detail = report.heatmap ? active + ' 个活跃键标签' : '按键明细不可用';
  set('ov-heatmap-caption', `${dateText(report.date)} · ${number(report.metrics.keys.value)} 次键击事件 · ${detail}`);
}

export function createOverviewView({
  getSpaceSnapshot,
  getActionLabels,
  openKeyboardDay,
  openSpaceDay,
  openWritingDay,
  openTextDay,
  onScoreUpdate,
  renderHeatmapOnUpdate = true
} = {}) {
  if (typeof document === 'undefined' || !el('panel-home')) {
    return { update() {} };
  }

  const num = (v, d = 0) => (M.finite(v) ? v.toLocaleString('zh-CN', { maximumFractionDigits: d }) : '—');
  const state = { date: '', range: 7 }, charts = {};
  let snapshot = {}, visible = false, report = null, topApp = null;

  function facts(id, rows) {
    const box = el(id);
    box.replaceChildren();
    for (const [name, value] of rows) {
      const item = node('div');
      item.append(node('span', name), node('strong', value));
      box.append(item);
    }
  }

  function open(kind, date = report.date, key = null) {
    if (kind === 'keyboard' || kind === 'mouse' || kind === 'heatmap' || kind === 'app') {
      openKeyboardDay?.(date, kind === 'heatmap' ? 'keyboard-heatmap' : kind === 'app' ? 'keyboard-apps' : 'keyboard-overview', {
        key,
        appId: kind === 'app' ? topApp?.id : undefined
      });
    } else if (kind === 'space') openSpaceDay?.(date);
    else if (kind === 'writing') openWritingDay?.(date);
    else openTextDay?.(date, kind === 'rhythm' ? 'text-rhythm' : 'text-calendar');
  }

  function plot(kind) {
    const ChartLib = globalThis.Chart;
    const metric = report.metrics[kind], unit = kind === 'chars' ? '字符' : '次';
    const name = { keys: '键击事件', chars: '输入字符', combos: '快捷键触发' }[kind], id = 'ov-' + kind + '-chart';
    const canvas = el(id);
    set('ov-' + kind + '-period', `${num(metric.periodTotal)} ${unit} · ${metric.periodDays} 天`);
    if (!ChartLib) {
      renderTrendPreview(canvas, metric.series);
      return;
    }
    const chart = charts[kind];
    if (chart && chart.data.labels.length === metric.series.length &&
        metric.series.every((point, i) => chart.data.labels[i] === point.date && chart.data.datasets[0].data[i] === point.value)) return;
    const chartToken = { keys: '--section-keyboard', chars: '--section-text', combos: '--section-space' }[kind];
    const data = { labels: metric.series.map((r) => r.date), datasets: [{ label: name, chartToken, data: metric.series.map((r) => r.value), pointRadius: 3, borderWidth: 2.25 }] };
    const options = {
      responsive: true,
      maintainAspectRatio: false,
      animation: false,
      interaction: { mode: 'index', intersect: false },
      plugins: { legend: { display: false }, tooltip: { callbacks: { title: (items) => dateText(items[0]?.label), label: (item) => `${name}：${num(item.parsed.y)} ${unit}` } } },
      scales: {
        x: { grid: { display: false }, ticks: { maxRotation: 0, maxTicksLimit: 4, font: { size: 12 }, callback(value) { return formatTick(this.getLabelForValue(value)); } } },
        y: { beginAtZero: true, ticks: { precision: 0, maxTicksLimit: 4, font: { size: 12 } } }
      }
    };
    charts[kind] = renderChart(canvas, { type: 'line', data, options });
    canvas.parentElement.querySelector('.ov-trend-preview')?.remove();
    inspectChart(charts[kind], {
      peers: () => Object.values(charts),
      peakFormat: (v) => num(v) + ' ' + unit,
      pick: (i) => {
        const row = metric.series[i];
        if (M.finite(row?.value)) open(kind === 'keys' ? 'keyboard' : kind === 'chars' ? 'text' : 'space', row.date);
      }
    });
  }

  const heatmapRegion = region('总览键位热度', 'home-heatmap');
  let heatmapImport, paintedHeatmap;
  function updateHeatmap() {
    if (document.hidden) return;
    if (!visible || !report || !snapshot.sources.keystats) return;
    heatmapRegion(async () => {
      const { render: renderHeatmap } = await (heatmapImport ??= import('../keyboard/keyboard-heatmap-view.js'));
      if (!visible || (paintedHeatmap?.date === report.date && paintedHeatmap.keyDay === report.keyDay)) return;
      const date = report.date;
      showOverviewHeatmap(renderHeatmap, report, key => open('heatmap', date, key));
      paintedHeatmap = report;
    });
  }

  function renderAppName() {
    if (!visible || !report) return;
    const { keyDay } = report;
    el('ov-app-name').classList.toggle('app-icon-heading', !!topApp);
    if (topApp) el('ov-app-name').replaceChildren(createAppIcon(topApp, true), node('span', topApp.displayName));
    else set('ov-app-name', keyDay ? '暂无应用键击' : '暂无当日应用记录');
  }

  function render() {
    if (!visible) return;
    const space = getSpaceSnapshot?.() || {};
    report = M.build(space, snapshot, state.date, state.range);
    const { date, today, keyboard, text, keyDay, textDay, spaceDay, writingDay, writingDays, metrics } = report;
    const rhythm = hourlyActivity(textDay, keyDay, today, text, keyboard);
    const textStats = T.aggregate(textDay ? [textDay] : [], text.displaySettings?.speedFactor);
    const sourceDates = [...(space.days || []), ...(keyboard.days || []), ...(text.days || []), ...writingDays].map((r) => r.date).filter((d) => d <= today).sort();
    setDateInput(el('ov-date'), date);
    el('ov-date').max = today;
    el('ov-date').min = sourceDates[0] || today;
    el('ov-prev').disabled = date <= (sourceDates[0] || today);
    el('ov-next').disabled = date >= today;
    // Keep the section identity stable; the selected date belongs in the subtitle.
    set('ov-heading', '活动总览');
    set('ov-heading-note', dateText(date) + ' · 键盘、鼠标、快捷键、输入与写作的当日记录' + (date === today ? '，今天尚未结束。' : '。'));
    for (const kind of ['keys', 'chars', 'combos', 'writing']) {
      const m = metrics[kind];
      const reading = el('ov-' + kind), value = num(m.value);
      reading.textContent = value;
      reading.style.setProperty('--ov-characters', String(value.length));
      reading.classList.toggle('is-wide-reading', value.length > 7);
      const baseline = el('ov-' + kind + '-baseline');
      baseline.replaceChildren(node('span', `此前 7 日日均 ${num(m.average)}`),
        node('span', ' · ', 'ov-separator'), node('span', `${m.samples} 天有记录`));
    }
    set('ov-combos-note', `空格按下 ${num(report.presses)} 次`);
    set('ov-clicks', num(metrics.clicks.value));
    set('ov-commits', num(textDay?.commitCount));
    set('ov-press-count', num(report.presses));
    set('ov-writing-note', M.finite(metrics.writing.value) ? (writingDay.wordSource === 'weekly-peak' ? '周报最高字数 · 查看当天' : '每日记录 · 查看或修改') : '点击补记当天字数');
    const availability = { keyboard: keyDay ? 0 : null, space: metrics.combos.value, text: metrics.chars.value, rhythm: rhythm.lines.length ? 0 : null, writing: 0 };
    document.querySelectorAll('[data-overview-open]').forEach((button) => { button.disabled = !M.finite(availability[button.dataset.overviewOpen]); });
    el('ov-keyboard-open').disabled = !keyDay;
    set('ov-trends-caption', `每日键击、文字输入与快捷键 · ${dateText(report.trendStart)} — ${dateText(date)}${date === today ? ' · 末日尚未结束' : ''}`);
    document.querySelectorAll('[data-overview-range]').forEach((b) => b.setAttribute('aria-pressed', String(+b.dataset.overviewRange === state.range)));
    ['keys', 'chars', 'combos'].forEach(plot);

    const action = report.actions?.[0], labels = getActionLabels?.() || {};
    set('ov-action-name', action ? labels[action.id]?.label || '功能 ' + action.id : report.actions ? '没有快捷键触发' : '暂无当日快捷键明细');
    set('ov-action-count', action ? num(action.total) + ' 次触发' : '—');
    set('ov-action-note', action ? `${labels[action.id]?.key ? '空格 + ' + labels[action.id].key : '组合键'} · 当日最常用${metrics.combos.value > 0 ? '，占触发总数 ' + num(action.total / metrics.combos.value * 100, 1) + '%' : ''}` : '');
    facts('ov-space-split', [['左空格', num(spaceDay?.left) + ' 次'], ['右空格', num(spaceDay?.right) + ' 次']]);

    topApp = K.rankedApplications(keyDay ? [keyDay] : [], 'keyPresses', keyboard.days).find((a) => M.finite(a.keyPresses) && a.keyPresses > 0);
    renderAppName();
    set('ov-app-count', topApp ? num(topApp.keyPresses) + ' 次键击' : '—');
    set('ov-app-note', topApp ? '当日键击最多的应用' : '可在键迹中查看完整应用明细。');
    el('ov-app-open').disabled = !topApp;
    facts('ov-mouse-facts', [['光标移动', K.formatDistance(keyDay?.mouseDistance, keyboard.displaySettings)], ['滚轮移动', num(keyDay?.scrollDistance) + ' 刻度']]);

    const { primary, hour } = rhythm;
    set('ov-hour-name', hour !== undefined ? hourRange(hour) : primary ? '尚无活动高峰' : '暂无当日时段记录');
    set('ov-hour-count', hour === undefined ? '—' : num(primary.values[hour]) + ' ' + primary.unit);
    const peak = hour === undefined ? '' : primary.label + '高峰' + rhythm.tie + '。';
    set('ov-hour-note', peak + (rhythm.limited || rhythm.peakNote || (rhythm.chars && !rhythm.keys ? '仅有清风小时记录。' : '可查看各时段的已保存记录。')));
    facts('ov-text-facts', [['输入速度', num(textStats.speed) + ' 字/分'], ['首选率', M.finite(textStats.firstRate) ? num(textStats.firstRate * 100, 1) + '%' : '—']]);

    onScoreUpdate?.(snapshot, date, true);
    if (renderHeatmapOnUpdate) updateHeatmap();
    return report;
  }

  for (const kind of ['keyboard', 'space', 'text', 'rhythm', 'writing']) {
    document.querySelectorAll(`[data-overview-open="${kind}"]`).forEach((button) => button.addEventListener('click', () => open(kind)));
  }
  el('ov-keyboard-open').addEventListener('click', () => open('heatmap'));
  el('ov-app-open').addEventListener('click', () => open('app'));

  function selectDate(date) {
    state.date = date;
    render();
    emit(EVENTS.OVERVIEW_DATE, report.date);
  }
  el('ov-date').addEventListener('change', (event) => { if (event.target.value && event.target.validity.valid) selectDate(event.target.value); });
  el('ov-prev').addEventListener('click', () => selectDate(M.shift(report.date, -1)));
  el('ov-next').addEventListener('click', () => selectDate(M.shift(report.date, 1)));
  el('ov-today').addEventListener('click', () => selectDate(''));
  document.querySelectorAll('[data-overview-range]').forEach((button) => button.addEventListener('click', () => {
    state.range = +button.dataset.overviewRange;
    render();
  }));

  return {
    showDay: selectDate,
    updateAppIcon: renderAppName,
    update(value, isVisible) {
      snapshot = value;
      visible = Boolean(isVisible);
      if (!visible) onScoreUpdate?.(snapshot, state.date || snapshot.today, false);
      return render();
    }
  };
}
