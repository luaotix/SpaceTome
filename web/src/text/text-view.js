import { renderChart } from '../shared/chart.ts';
/* Text dashboard: saved-source metrics, history and linked day detail. */
import { el, setText as set, node } from '../shared/dom.js';
import { number as formatNumber, shareFraction } from '../shared/format.js';
import { formatDate as dateText, formatTimestamp, formatTick, setDateInput, validDate } from '../shared/dates.js';
import { StatsTheme } from '../shared/theme.js';
import { inspect as inspectChart, weeklyCells as computeWeeklyCells, dotHeat } from '../shared/charts.js';
import { EVENTS, on } from '../shared/events.js';
import { colorForCount } from '../keyboard/keyboard-heatmap-view.js';
import * as M from './text-model.js';
import { hourlyActivity, hourLabel, hourRange } from '../shared/hourly-activity.js';

export function createTextDashboard({ navigate, onShowWordDay, getKeyboardSource } = {}) {
  if (typeof document === 'undefined' || !el('panel-text')) {
    return { state: {}, showDay() {}, updateKeyHours() {}, update() {} };
  }

  const finite = M.finite;
  const number = (v, d = 0) => formatNumber(v, d);
  const percent = (v) => (!finite(v) ? '—' : shareFraction(v));
  const timeText = (s) => (s ? formatTimestamp(s, true) : '尚无记录');
  const metricNames = { totalChars: '输入字符', speed: '输入速度', avgCodeLen: '平均码长', firstRate: '首选率' };
  const metricValue = (v, metric) => number(v, metric === 'avgCodeLen' ? 2 : metric === 'firstRate' ? 1 : 0)
    + (metric === 'speed' ? ' 字/分钟' : metric === 'avgCodeLen' ? ' 码' : metric === 'firstRate' ? '%' : ' 字符');

  const state = {
    range: '30', metric: 'totalChars', scope: 'day', date: '', month: '',
    calendarDate: '', hourMode: 'average', hourDate: '', hourRange: 'all', hourType: 'all', includeToday: false
  };
  let source = { days: [] }, today = '', visible = false, weekCells = [];
  let autoHourMode = true;
  const charts = {};
  const factor = () => source.displaySettings?.speedFactor;
  const duration = (ms) => (finite(ms) ? `${number(ms / 60000, 1)} 分钟活跃输入` : '没有活跃时长明细');

  function chart(id, type, labels, datasets, { pick, status, pointLabel, format = (v) => number(v), ...extra } = {}) {
    const ChartLib = globalThis.Chart;
    if (!visible || typeof ChartLib === 'undefined') return;
    const options = {
      responsive: true,
      maintainAspectRatio: false,
      animation: false,
      interaction: { mode: 'index', intersect: false },
      plugins: {
        legend: { display: datasets.length > 1, labels: { font: { size: 11 } } },
        tooltip: {
          callbacks: {
            title: (items) => dateText(items[0]?.label),
            label: pointLabel || ((item) => `${item.dataset.label}: ${format(type === 'doughnut' ? item.parsed : item.parsed[extra.indexAxis === 'y' ? 'x' : 'y'])}`)
          }
        }
      },
      scales: type === 'doughnut' ? {} : { x: { grid: { display: false }, ticks: { maxRotation: 0, maxTicksLimit: 8 } }, y: { beginAtZero: true, ticks: { precision: 0 } } },
      ...extra
    };
    if (id === 'text-hours-chart' && StatsTheme.color('--hour-axis-step')) {
      const step = Number(StatsTheme.color('--hour-axis-step'));
      options.plugins.legend.labels.font.size = 12;
      options.scales.x.ticks = {
        autoSkip: false, maxRotation: 0,
        callback(value) {
          // Keep the clock aligned to midnight through chart resizes.
          const interval = this.width < 330 ? 6 : this.width < 600 ? 4 : this.width < 850 ? 3 : step;
          return value % interval ? null : this.getLabelForValue(value);
        }
      };
    }
    charts[id] = renderChart(el(id), { type, data: { labels, datasets }, options });
    inspectChart(charts[id], { pick, status: status ? el(status) : undefined, peakFormat: format });
  }

  const line = (label, data, index = 0) => ({
    label,
    data,
    borderColor: StatsTheme.color(index ? '--right' : '--left'),
    backgroundColor: StatsTheme.color(index ? '--right' : '--left'),
    borderDash: index ? [5, 4] : [],
    pointRadius: data.length > 90 ? 0 : 2.5,
    borderWidth: 2.3
  });

  function renderOverview(days) {
    const info = M.overview(source, today);
    const status = el('text-status');
    status.dataset.status = source.status || 'error';
    status.textContent = source.status === 'ok' ? '已获取' : source.status === 'stale' ? '保留上次数据' : '尚未获取';
    const warning = [source.error, source.displaySettingsError].filter(Boolean).join(' ');
    set('text-message', warning);
    el('text-message').hidden = !warning;
    set('text-today', number(info.day?.totalChars));
    set('text-total', number(info.total));
    set('text-today-caption', dateText(today) + (info.day ? ' · 今日尚未结束' : ' · 暂无记录'));
    set('text-coverage', info.firstDay ? `${dateText(info.firstDay)}起 · ${number(info.recordDays)} 天有记录` : '尚无可用记录');
    set('text-commits', number(info.day?.commitCount));
    set('text-record-days', number(info.recordDays));
    set('text-imported', '最近获取 ' + timeText(source.lastSuccessAt));
    set('text-saved', '来源保存 ' + timeText(source.sourceUpdatedAt));
    set('text-week-total', number(info.week));
    set('text-week-range', dateText(M.range(days, today, 'week').start) + '起 · 周日为一周开始');
    set('text-month-total', number(info.month));
    set('text-daily-average', number(info.dailyAverage));
    set('text-streak', `连续 ${number(info.streakCurrent)} 天 · 最长 ${number(info.streakMax)} 天`);
    set('text-max-day', number(info.highest?.totalChars));
    set('text-max-date', info.highest ? dateText(info.highest.date) + ' · 近 90 天' : '近 90 天暂无记录');
    set('text-today-speed', number(info.todaySpeed));
    set('text-overall-speed', number(info.overallSpeed));
    set('text-history-speed', number(info.historySpeed));
    const sum = M.sum(days, 'totalChars');
    set('text-summary-note', `有输入的日子 ${number(info.activeDays)} 天 · 今日速度与平均速度均沿用清风口径${finite(info.total) && finite(sum) && sum !== info.total ? ' · 来源累计与逐日合计暂不一致，累计保留来源保存值' : ''}`);
    return info;
  }

  function showDay(date, target = 'text-efficiency', { allowMissing = false } = {}) {
    if (!validDate(date) || date > today) return;
    const hasKeyHours = target === 'text-rhythm' && getKeyboardSource?.()?.days?.some(row => row.date === date && row.hourlyKeyPresses);
    if (!allowMissing && !hasKeyHours && !(source.days || []).some(row => row.date === date)) return;
    state.scope = 'day';
    state.date = date;
    state.calendarDate = date;
    state.hourDate = date;
    state.month = date.slice(0, 7);
    if (target === 'text-rhythm') { autoHourMode = false; state.hourMode = 'day'; }
    render();
    navigate?.(target);
  }

  function renderTrend(days) {
    const rows = M.dailySeries(days, today, state.range, state.metric, factor()), known = rows.filter((r) => finite(r.value));
    set('text-period', rows.length ? `${dateText(rows[0].date)} — ${dateText(rows.at(-1).date)} · ${number(known.length)} 天有该指标` : '暂无记录');
    document.querySelectorAll('[data-source-range="text"]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.days === state.range)));
    set('text-chart-note', state.metric === 'totalChars'
      ? `所选范围合计 ${number(known.reduce((s, r) => s + r.value, 0))} 字符；点击日期查看明细，缺失记录留空。`
      : `${metricNames[state.metric]}按每天的原始分量计算；缺失记录留空，点击日期查看明细。`);
    chart('text-chart', 'line', rows.map((r) => r.date), [line(metricNames[state.metric], rows.map((r) => r.value))], {
      format: (v) => metricValue(v, state.metric),
      pick: (i) => { if (finite(rows[i]?.value)) showDay(rows[i].date, 'text-efficiency'); },
      scales: {
        x: { grid: { display: false }, ticks: { maxRotation: 0, maxTicksLimit: 8, callback(value) { return formatTick(this.getLabelForValue(value)); } } },
        y: { beginAtZero: true, max: state.metric === 'firstRate' ? 100 : undefined, ticks: { precision: state.metric === 'avgCodeLen' ? 1 : 0 } }
      }
    });
  }

  function renderCalendar(days) {
    const month = state.month || today.slice(0, 7), first = month + '-01', date = new Date(first + 'T12:00:00Z');
    const offset = (date.getUTCDay() + 6) % 7, last = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0)).getUTCDate();
    const lookup = new Map(days.map((r) => [r.date, r])), monthRows = days.filter((r) => r.date.startsWith(month));
    setDateInput(el('text-calendar-month'), month);
    el('text-calendar-month').min = days[0]?.date.slice(0, 7) || today.slice(0, 7);
    el('text-calendar-month').max = today.slice(0, 7);
    el('text-month-prev').disabled = month <= (days[0]?.date.slice(0, 7) || today.slice(0, 7));
    el('text-month-next').disabled = month >= today.slice(0, 7);
    const grid = el('text-calendar-grid');
    grid.replaceChildren();
    const maximum = Math.max(0, ...monthRows.map((r) => r.totalChars || 0));
    set('text-calendar-caption', `${number(M.sum(monthRows, 'totalChars'))} 字符 · ${number(monthRows.length)} 天有记录 · 本月色阶 0—${number(maximum)} 字符 · 点击日期查看明细`);
    for (let i = 0; i < offset; i++) {
      const empty = node('span');
      empty.setAttribute('aria-hidden', 'true');
      grid.append(empty);
    }
    const selected = state.calendarDate || state.date || today;
    for (let day = 1; day <= last; day++) {
      const key = month + '-' + String(day).padStart(2, '0'), row = lookup.get(key), future = key > today;
      const button = node('button', undefined, 'tx-calendar-day');
      button.type = 'button';
      button.dataset.calendarDate = key;
      button.disabled = future;
      button.dataset.level = !row ? 'missing' : row.totalChars === 0 ? '0' : row.totalChars < 500 ? '1' : row.totalChars < 2000 ? '2' : row.totalChars < 5000 ? '3' : '4';
      if (row && finite(row.totalChars)) {
        const color = colorForCount(row.totalChars, maximum, 'linear', StatsTheme.name);
        button.style.backgroundColor = color.background;
        button.style.color = color.color;
        button.style.borderColor = StatsTheme.color('--line');
      }
      button.setAttribute('aria-pressed', String(key === selected));
      if (key === today) button.setAttribute('aria-current', 'date');
      button.setAttribute('aria-label', `${dateText(key)}，${future ? '尚未到来' : row ? number(row.totalChars) + ' 字符' : '没有记录'}`);
      button.append(node('span', String(day)), node('small', future ? '' : row ? number(row.totalChars) : '—'));
      button.addEventListener('click', () => {
        const keepFocus = document.activeElement === button;
        state.calendarDate = key;
        state.scope = 'day';
        state.date = key;
        state.hourDate = key;
        render();
        if (keepFocus) grid.querySelector('[aria-pressed="true"]')?.focus({ preventScroll: true });
      });
      grid.append(button);
    }
    const row = lookup.get(selected), stats = row ? M.aggregate([row], factor()) : {};
    set('text-calendar-selected', dateText(selected));
    set('text-calendar-chars', number(row?.totalChars));
    const facts = el('text-calendar-facts');
    facts.replaceChildren();
    for (const [name, value] of [['输入次数', number(row?.commitCount)], ['速度', metricValue(stats.speed, 'speed')], ['平均码长', number(stats.avgCodeLen, 2)], ['首选率', percent(stats.firstRate)]]) {
      facts.append(node('dt', name), node('dd', value));
    }
    el('text-calendar-open').disabled = !row;
  }

  function weekSelection(cell) {
    el('text-week-selection').hidden = !cell;
    const box = el('text-week-days');
    box.replaceChildren();
    if (!cell) return;
    set('text-week-selection-label', `${cell.name} ${String(cell.hour).padStart(2, '0')}:00 · 对应日期`);
    if (!cell.days.length) box.append(node('span', '此时段没有记录'));
    for (const day of cell.days) {
      const button = node('button', `${dateText(day.date)} · ${number(day.value)} 字符`);
      button.type = 'button';
      button.dataset.weekDate = day.date;
      button.addEventListener('click', () => showDay(day.date, 'text-rhythm'));
      box.append(button);
    }
  }

  const profileDates = profile => profile.start <= profile.end ? `${dateText(profile.start)} — ${dateText(profile.end)}` : '尚无已结束日期的记录';

  function renderHours(days, profile = M.profile(days, today, { range: state.hourRange, dayType: state.hourType, includeToday: state.includeToday })) {
    const date = state.hourDate || today, day = days.find((r) => r.date === date);
    const keyboard = getKeyboardSource?.(), keyDays = keyboard?.days || [];
    const activity = hourlyActivity(day, keyDays.find(r => r.date === date), today, source, keyboard);
    if (autoHourMode) state.hourMode = activity.keys ? 'day' : 'average';
    const average = state.hourMode === 'average';
    const daily = activity.chars?.values || Array(24).fill(null), values = average ? profile.mean : daily;
    const compare = !average && Boolean(activity.keys);
    setDateInput(el('text-hour-date'), date);
    el('text-hour-date').min = [days[0]?.date, keyDays.find(r => r.hourlyKeyPresses)?.date, today].filter(Boolean).sort()[0];
    el('text-hour-date').max = today;
    el('text-average-controls').hidden = !average;
    document.querySelectorAll('[data-hour-mode]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.hourMode === state.hourMode)));
    set('text-rhythm-caption', average ? `${profileDates(profile)} · 清风历史平均与${dateText(date)}对照`
      : `${dateText(date)} · ${compare ? '每小时占各自已记录总数的比例' : '清风逐小时字符数'}${date === today ? ' · 今天尚未结束' : ''}`);
    set('text-hour-coverage', average ? `平均基于 ${profile.observed} / ${number(profile.expected)} 个日期的完整记录`
      : compare ? activity.lines.map(s => `${s.label} ${number(s.total)}`).join(' · ')
        : (activity.chars ? '仅有清风小时记录' : '这一天没有小时记录'));
    const maximum = Math.max(0, ...values.map((v) => v || 0)), peak = maximum > 0 ? values.indexOf(maximum) : null;
    const focus = compare ? activity.hour : peak;
    set('text-hour-peak', focus == null ? '暂无高峰' : (compare ? activity.primary.label : '清风') + '高峰 ' + hourRange(focus) + (compare ? activity.tie : ''));
    set('text-active-hours', values.some(finite) ? number(values.filter((v) => v > 0).length) : '—');
    const labels = Array.from({ length: 24 }, (_, i) => hourLabel(i));
    el('text-hour-readout').hidden = !compare;
    if (compare) {
      const note = [activity.limited || activity.peakNote, activity.gapNote];
      if (!activity.chars) note.push('这一天缺少清风小时记录。');
      if (date === today) {
        const times = [[activity.chars, '清风'], [activity.keys, '键鼠']].filter(([s]) => s?.savedTime);
        note.push(times.length ? '最近保存 ' + times.map(([s, label]) => label + ' ' + s.savedTime).join('、') + '。' : '曲线到已记录的时段为止。');
      }
      if (activity.lines.every(s => s.total === 0)) note.push('已记录的各项合计均为零，暂无高峰。');
      set('text-hours-note', note.filter(Boolean).join(''));
      set('text-hour-readout', '在图上悬停，或用左右方向键查看每小时的实际次数。');
      const datasets = activity.lines.map(s => ({
        ...line(s.label, s.shares.map(n => n === null ? null : n * 100)),
        chartToken: s === activity.chars ? '--left' : s === activity.keys ? '--right' : '--chart-3',
        borderDash: s === activity.chars ? [] : s === activity.keys ? [6, 3] : [2, 3],
        pointStyle: s === activity.chars ? 'circle' : s === activity.keys ? 'rect' : 'triangle'
      }));
      chart('text-hours-chart', 'line', labels, datasets, {
        format: n => number(n, 1) + '%',
        status: 'text-hour-readout',
        pointLabel: item => {
          const s = activity.lines[item.datasetIndex], h = item.dataIndex;
          return `${s.label} ${number(s.values[h])} ${s.unit} · ${percent(s.shares[h])}`;
        },
        scales: { x: { grid: { display: false }, ticks: { maxRotation: 0, maxTicksLimit: 8 } },
          y: { beginAtZero: true, ticks: { callback: n => n + '%' } } }
      });
    } else {
      set('text-hours-note', average
        ? (profile.observed ? `每个小时用该时段字符合计除以 ${number(profile.observed)} 个有完整记录日，${state.includeToday ? '含尚未结束的今天' : '默认排除今天'}。有记录的零值参与平均。` : '当前筛选没有可计算的历史小时记录。')
        : (activity.chars ? `当天已记录 ${number(day.totalChars)} 字符。这一天没有键鼠小时记录。` : '该日期的小时分布尚无记录。'));
      const datasets = average ? [line('清风历史平均 · ' + number(profile.observed) + ' 天', profile.mean), line(dateText(date), daily, 1)] : [{ label: '清风字符', data: daily }];
      chart('text-hours-chart', average ? 'line' : 'bar', labels, datasets, { format: v => number(v, average ? 1 : 0) + ' 字符' });
    }
    return { profile, hours: values, hourTotal: average ? profile.dailyMean : activity.chars?.total ?? null };
  }

  function renderWeek(profile) {
    weekCells = computeWeeklyCells(profile.rows);
    set('text-week-caption', `${profileDates(profile)} · ${number(profile.observed)} 个完整记录日${state.includeToday ? ' · 包含今天' : ' · 不含今天'} · 各星期分别求平均`);
    if (visible) {
      dotHeat(el('text-week-chart'), weekCells, {
        scale: 'linear',
        inspect: (cell) => set('text-week-readout', cell ? `${cell.name} ${String(cell.hour).padStart(2, '0')}:00 — ${String(cell.hour + 1).padStart(2, '0')}:00　${cell.mean === null ? '无记录' : `日均 ${number(cell.mean, 2)} 字符 · 合计 ${number(cell.total)} 字符 · ${number(cell.observed)} 天有记录`}` : '点击查看对应的历史日期。'),
        pick: weekSelection
      });
    }
    const pinned = el('text-week-chart').dataset.pinned;
    weekSelection(pinned === undefined ? null : weekCells[Number(pinned)]);
  }

  function distribution(id, readout, names, values, description) {
    const total = values?.reduce((a, b) => a + b, 0);
    set(readout, values ? `${description} · 合计 ${number(total)} 次；悬停或方向键查看，点击固定数值。` : '所选范围没有完整的分布明细。');
    const explain = (index) => `${names[index]} · ${number(values?.[index])} 次 · ${total > 0 ? percent(values[index] / total) : '—'}`;
    const ticks = { autoSkip: false, maxRotation: 0 };
    const chartToken = id === 'text-code-chart' ? '--code-chart-ink' : '--candidate-chart-ink';
    const dataset = { label: '输入次数', data: values || names.map(() => null) };
    if (StatsTheme.color(chartToken)) {
      dataset.chartToken = chartToken;
      if (id === 'text-candidate-chart') ticks.callback = function (value) {
        const label = this.getLabelForValue(value);
        return this.width < 345 && label.length > 2 ? [label.slice(0, 2), label.slice(2)] : label;
      };
    }
    chart(id, 'bar', names, [dataset], {
      format: (v) => number(v) + ' 次' + (total > 0 ? ' · ' + percent(v / total) : ''),
      pick: (i) => set(readout, explain(i)),
      status: readout,
      scales: { x: { grid: { display: false }, ticks }, y: { beginAtZero: true, ticks: { precision: 0 } } }
    });
  }

  function renderEfficiency(stats) {
    set('text-efficiency-caption', '平均码长、首选率、输入速度与候选分布');
    set('text-code-average', number(stats.avgCodeLen, 2));
    set('text-first-rate', percent(stats.firstRate));
    set('text-range-speed', number(stats.speed) + ' 字/分');
    set('text-range-commits', number(stats.commitCount));
    set('text-code-sample', `${number(stats.codeLenSum)} 码 / ${number(stats.codeLenCount)} 次有编码输入`);
    set('text-candidate-sample', `${number(stats.candidateDist?.[0])} 次首选 / ${number(stats.selections)} 次选词`);
    set('text-active-time', duration(stats.activeMillis));
    set('text-chars-per-commit', stats.commitCount > 0 ? `平均每次 ${number(stats.totalChars / stats.commitCount, 2)} 字符` : '暂无输入样本');
    distribution('text-code-chart', 'text-code-readout', ['1 码', '2 码', '3 码', '4 码', '5 码', '6 码+'], stats.codeLenDist, '有编码的输入');
    distribution('text-candidate-chart', 'text-candidate-readout', ['首选', '第二候选', '第三候选', '第四候选', '第五及以后'], stats.candidateDist, '候选选择');
    set('text-speed-method', `速度沿用清风模型：计速字符 × 60000 ÷ 活跃毫秒 × ${number(factor(), 2)} 修正系数；分母最低按 5 秒计算，多日先合并分子与分母。计速字符与实际输入字符分开保存，活跃时长只包含清风认定的连续输入间隔。当前范围计速字符 ${number(stats.speedChars)}，${duration(stats.activeMillis)}${stats.legacySpeedDays ? `，其中 ${number(stats.legacySpeedDays)} 天只有秒级记录，按秒换算` : ''}。`);
  }

  function renderComposition(stats, caption) {
    const keys = ['chinese', 'english', 'punct', 'other'], names = ['中文', '英文', '标点', '其他'], values = keys.map((k) => stats[k]);
    set('text-composition-caption', caption);
    set('text-composition-total', number(stats.totalChars));
    keys.forEach((key, i) => {
      set('text-' + key, number(values[i]));
      set('text-' + key + '-share', stats.totalChars > 0 ? percent(values[i] / stats.totalChars) : '—');
      el('text-' + key + '-bar').style.width = stats.totalChars > 0 ? 100 * (values[i] || 0) / stats.totalChars + '%' : '0%';
    });
    chart('text-composition-chart', 'doughnut', names, [{ label: '输入字符', data: values, backgroundColor: StatsTheme.categories(), borderWidth: 3, hoverOffset: 4 }], {
      cutout: '77%',
      format: (v) => number(v) + ' 字符' + (stats.totalChars > 0 ? ' · ' + percent(v / stats.totalChars) : '')
    });
    const sources = stats.bySource || Array(13).fill(null), total = stats.bySource?.reduce((a, b) => a + b, 0);
    set('text-source-caption', stats.bySource ? `来源合计 ${number(total)} 字符 · 悬停查看每种输入路径${total !== stats.totalChars ? '；来源合计与字符合计不同，保留两者原值' : ''}` : '没有完整的输入来源明细');
    chart('text-source-chart', 'bar', sources.map((_, i) => M.sourceNames[i] || '来源 ' + (i + 1)), [{ label: '字符数', data: sources }], {
      indexAxis: 'y',
      format: (v) => number(v) + ' 字符' + (total > 0 ? ' · ' + percent(v / total) : ''),
      scales: { x: { beginAtZero: true, ticks: { precision: 0 } }, y: { grid: { display: false }, ticks: { autoSkip: false } } }
    });
  }

  function render() {
    const days = source.days || [], info = renderOverview(days), date = state.date || today;
    const period = M.range(days, today, state.scope, date), rows = period.rows, stats = M.aggregate(rows, factor());
    const caption = `${dateText(period.start)}${period.start !== period.end ? ' — ' + dateText(period.end) : ''} · ${number(rows.length)} 天有记录 · ${number(stats.totalChars)} 字符`;
    el('text-detail-scope').value = state.scope;
    setDateInput(el('text-detail-date'), date);
    el('text-detail-date').min = days[0]?.date || today;
    el('text-detail-date').max = today;
    el('text-detail-day').hidden = state.scope !== 'day';
    el('text-detail-prev').disabled = date <= (days[0]?.date || today);
    el('text-detail-next').disabled = date >= today;
    el('text-detail-today').disabled = state.scope === 'day' && date === today;
    set('text-detail-caption', caption);
    renderTrend(days);
    renderCalendar(days);
    const rhythm = renderHours(days);
    renderWeek(rhythm.profile);
    renderEfficiency(stats);
    renderComposition(stats, caption);
    window.textReportState = {
      today, rows, values: ['chinese', 'english', 'punct', 'other'].map((k) => stats[k]),
      total: stats.totalChars, ...rhythm, visible, weekly: weekCells, overview: info, detail: stats, state: { ...state }
    };
  }

  function change(id, key) {
    el(id).addEventListener('change', (e) => {
      if (!e.target.validity.valid) return;
      if (key === 'hourDate') autoHourMode = false;
      state[key] = e.target.type === 'checkbox' ? e.target.checked : e.target.value;
      render();
    });
  }
  change('text-detail-scope', 'scope');
  change('text-detail-date', 'date');
  change('text-trend-metric', 'metric');
  change('text-hour-date', 'hourDate');
  change('text-hour-range', 'hourRange');
  change('text-hour-type', 'hourType');
  change('text-hour-today', 'includeToday');
  change('text-calendar-month', 'month');
  document.querySelectorAll('[data-source-range="text"]').forEach((b) => b.addEventListener('click', () => { state.range = b.dataset.days; render(); }));
  document.querySelectorAll('[data-hour-mode]').forEach((b) => b.addEventListener('click', () => {
    autoHourMode = false;
    state.hourMode = b.dataset.hourMode;
    render();
  }));
  document.querySelectorAll('[data-text-filter]').forEach((b) => b.addEventListener('click', () => {
    el('text-analysis-scope').scrollIntoView({ block: 'center' });
    el('text-detail-scope').focus({ preventScroll: true });
  }));
  for (const [id, delta] of [['text-detail-prev', -1], ['text-detail-next', 1]]) {
    el(id).addEventListener('click', () => {
      if (state.scope !== 'day') return;
      const date = M.shift(state.date || today, delta), first = source.days[0]?.date || today;
      if (date < first || date > today) return;
      state.date = date;
      render();
    });
  }
  el('text-detail-today').addEventListener('click', () => { state.scope = 'day'; state.date = today; render(); });
  for (const [id, delta] of [['text-month-prev', -1], ['text-month-next', 1]]) {
    el(id).addEventListener('click', () => {
      const d = new Date((state.month || today.slice(0, 7)) + '-01T12:00:00Z');
      d.setUTCMonth(d.getUTCMonth() + delta);
      state.month = d.toISOString().slice(0, 7);
      renderCalendar(source.days);
    });
  }
  el('text-calendar-open').addEventListener('click', () => showDay(state.calendarDate || state.date || today, 'text-rhythm'));
  el('word-calendar-open')?.addEventListener('click', () => {
    navigate?.('text-words');
    onShowWordDay?.(state.calendarDate || today);
  });
  el('text-week-clear').addEventListener('click', () => {
    const svg = el('text-week-chart');
    delete svg.dataset.pinned;
    svg.classList.remove('has-active');
    svg.querySelectorAll('[aria-pressed]').forEach((mark) => {
      mark.setAttribute('aria-pressed', 'false');
      mark.classList.remove('is-active');
    });
    weekSelection(null);
    set('text-week-readout', '悬停查看时段，点击固定并查看对应日期。');
  });

  on(EVENTS.TAB_CHANGE, (event) => { if (event.detail !== 'text') visible = false; });
  on(EVENTS.THEME_CHANGE, () => { if (visible) render(); });

  return {
    state,
    showDay,
    updateKeyHours() {
      if (visible && window.textReportState) {
        Object.assign(window.textReportState, renderHours(source.days, window.textReportState.profile), { state: { ...state } });
      }
    },
    update(value, date, isVisible) {
      source = { days: [], ...value };
      source.days = [...source.days].sort((a, b) => a.date.localeCompare(b.date));
      today = date;
      visible = Boolean(isVisible);
      render();
    }
  };
}
