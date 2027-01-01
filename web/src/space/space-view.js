import { ordinaryKeys } from '../shared/device-profile.js';
import { renderChart } from '../shared/chart.ts';
/* Space and shortcut dashboard view; refresh orchestration lives in app.js. */
import { el, node } from '../shared/dom.js';
import { formatDate as displayDate, formatTimestamp, formatTick, setDateInput, validDate } from '../shared/dates.js';
import { shareText } from '../shared/format.js';
import { CountScale } from '../shared/scale.js';
import { StatsTheme } from '../shared/theme.js';
import { paired as drawPairedChart, inspect as inspectChart } from '../shared/charts.js';
import { EVENTS, emit, on } from '../shared/events.js';
import * as KeyStatsModel from '../keyboard/keystats-model.js';
import * as KeyPositions from '../keyboard/key-positions.js';

export function createSpaceView({ initialSpace, initialLabels, initialKeystats, navigate } = {}) {
  if (typeof document === 'undefined' || !el('panel-space')) {
    return { getSnapshot: () => initialSpace || {}, get labels() { return initialLabels || {}; }, update() {}, showDay: () => false };
  }

  let original = initialSpace || {};
  const mediaDays = (source) => KeyStatsModel.fn2MediaDays(source?.days || [], KeyPositions);
  let mediaHistory = mediaDays(initialKeystats);
  const labels = { ...(initialLabels || {}) };
  const metrics = ['left', 'right', 'leftCombo', 'rightCombo'];
  const fmt = new Intl.NumberFormat('zh-CN');
  const font = '"Segoe UI", "Microsoft YaHei", sans-serif';
  const colors = ['--left', '--right'].map((name) => StatsTheme.color(name));
  const charts = [];
  let data = original, range = '30', demo = false;
  let detailScope = 'day', detailDate = '', actionPie = null, pieParts = [], pieTotal = 0, actionView = 'paired';

  const asDate = (date) => new Date(`${date}T12:00:00Z`);
  const dayString = (date) => date.toISOString().slice(0, 10);
  const sum = (rows, key) => rows.reduce((total, row) => total + (row[key] ?? 0), 0);

  function makeDemo() {
    const days = [];
    for (let i = 29; i >= 0; i--) {
      const date = asDate(original.today);
      date.setUTCDate(date.getUTCDate() - i);
      const weekend = [0, 6].includes(date.getUTCDay()) ? 0.55 : 1;
      const left = Math.round((440 + Math.sin(i * 1.7) * 120 + (29 - i) * 5) * weekend);
      const right = Math.round((230 + Math.cos(i * 1.2) * 90 + (29 - i) * 3) * weekend);
      days.push({ date: dayString(date), left, right, leftCombo: Math.round(left * .63), rightCombo: Math.round(right * .42) });
    }
    const ids = [5, 7, 4, 6, 11, 13, 8, 9, 17, 38, 39, 40, 41, 42];
    const weights = [[28, 23, 8, 9, 6, 6, 5, 3, 3, 2, 2, 2, 1, 2], [18, 20, 9, 8, 5, 5, 4, 3, 4, 4, 8, 3, 3, 6]];
    const accumulated = new Map(ids.map((id) => [id, { id, left: 0, right: 0 }]));
    for (const day of days) {
      const counts = weights.map((parts, side) => {
        const total = day[side ? 'rightCombo' : 'leftCombo'];
        const distributed = parts.map((weight) => Math.floor(total * weight / 100));
        distributed[0] += total - distributed.reduce((a, b) => a + b, 0);
        return distributed;
      });
      day.actions = ids.map((id, index) => ({ id, left: counts[0][index], right: counts[1][index] }));
      for (const action of day.actions) {
        accumulated.get(action.id).left += action.left;
        accumulated.get(action.id).right += action.right;
      }
    }
    const actions = [...accumulated.values()];
    return { ...original, days, actions, warning: '', started: `${days[0].date} 00:00` };
  }

  function visibleDays() {
    const sorted = [...data.days].sort((a, b) => a.date.localeCompare(b.date));
    if (!sorted.length) return [];
    const end = asDate(data.today);
    let begin = asDate(sorted[0].date);
    if (range !== 'all') {
      const requested = asDate(data.today);
      requested.setUTCDate(requested.getUTCDate() - Number(range) + 1);
      if (requested > begin) begin = requested;
    }
    const lookup = new Map(sorted.map((row) => [row.date, row]));
    const rows = [];
    for (let cursor = new Date(begin); cursor <= end; cursor.setUTCDate(cursor.getUTCDate() + 1)) {
      const date = dayString(cursor);
      rows.push(lookup.get(date) || { date, left: null, right: null, leftCombo: null, rightCombo: null });
    }
    return rows;
  }

  function updateBalance(id, left, right) {
    const total = left + right;
    const leftShare = total ? left * 100 / total : 0;
    const rightShare = total ? right * 100 / total : 0;
    const block = el(`${id}-balance`);
    block.style.setProperty('--share-left', `${leftShare}%`);
    block.style.setProperty('--share-right', `${rightShare}%`);
    el(`${id}-left-share`).textContent = total ? shareText(left, total) : '—';
    el(`${id}-right-share`).textContent = total ? shareText(right, total) : '—';
  }

  const actionInfo = (id) => labels[id] || { label: `功能 ${id}`, key: '—' };
  const actionColors = { 4: '#95b881', 5: '#218572', 6: '#76aba3', 7: '#dc8055', 38: '#b6c491', 39: '#487c65', 40: '#d0aa60', 41: '#9dbbb0', 42: '#a29583' };
  const actionColor = (id) => (StatsTheme.isLight ? StatsTheme.palette()[id % 10] : actionColors[id] || `hsl(${145 + (id * 47) % 85} 34% ${43 + (id * 13) % 20}%)`);

  function renderPaired(detail) {
    const rows = detail.actions.slice(0, 6).map((action) => ({ ...action, name: actionInfo(action.id).label, key: actionInfo(action.id).key }));
    const shown = rows.reduce((total, row) => total + row.left + row.right, 0);
    el('action-paired-heading').textContent = ordinaryKeys() ? '来源对比' : '左右对比';
    el('action-paired-caption').textContent = `${detail.label} · 前 ${fmt.format(rows.length)} 项 / 共 ${fmt.format(detail.actions.length)} 项${detail.total ? ` · 覆盖 ${shareText(shown, detail.total)} 的触发` : ''}${rows.length ? ` · 最常用：${rows[0].key}` : ''}`;
    const result = drawPairedChart(el('action-paired-chart'), rows, {
      empty: detail.empty,
      inspect: (row) => {
        el('action-paired-readout').textContent = row
          ? `${row.key} · ${row.name}　${ordinaryKeys() ? '空格' : '左侧'} ${fmt.format(row.left)} 次 · ${ordinaryKeys() ? '历史右空格' : '右侧'} ${fmt.format(row.right)} 次 · 合计 ${fmt.format(row.left + row.right)} 次`
          : '悬停或用方向键对照两组次数，点击定位下方明细。';
      },
      pick: (row) => {
        if (!row) return;
        document.querySelectorAll('#detail-body .chart-selected').forEach((item) => item.classList.remove('chart-selected'));
        const tr = [...el('detail-body').rows].find((item) => item.dataset.actionId === String(row.id));
        if (tr) {
          tr.classList.add('chart-selected');
          tr.tabIndex = -1;
          tr.focus({ preventScroll: true });
          tr.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
        }
      }
    });
    el('action-paired-source').textContent = `快捷键 · 每档 ${fmt.format(result.unit)} 次，末档按实际余量显示；两组使用相同刻度。`;
    el('action-paired').hidden = actionView !== 'paired';
    el('action-breakdown').hidden = actionView !== 'share';
    document.querySelectorAll('[data-action-view]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.actionView === actionView)));
  }

  function selectSpaceDay(date, allowMissing = false) {
    if (!allowMissing && !data.days.some(row => row.date === date)) return;
    detailScope = 'day';
    detailDate = date === data.today ? '' : date;
    update();
    navigate?.('space-actions');
  }

  function detailContext() {
    const date = detailDate || data.today;
    const day = data.days.find((row) => row.date === date);
    const known = detailScope === 'total' || (!!day && Array.isArray(day.actions));
    const available = detailScope === 'total' ? data.actions : day?.actions || [];
    const actions = [...available].filter((action) => action.left + action.right > 0)
      .sort((a, b) => (b.left + b.right) - (a.left + a.right) || a.id - b.id);
    const label = detailScope === 'total' ? '累计' : date === data.today ? '今日' : displayDate(date);
    const empty = detailScope === 'day' && !day ? '这一天没有统计记录。'
      : !known ? '这份快照没有按日明细，请按空格＋F6 重新打开统计页。'
        : detailScope === 'day' ? '这一天没有组合键触发记录。' : '还没有组合键记录，使用一次快捷键后就会显示在这里。';
    return { scope: detailScope, date, known, label, actions, total: sum(actions, 'left') + sum(actions, 'right'), empty };
  }

  function renderPie(detail) {
    const grouped = detail.actions.length > 7;
    const leading = grouped ? detail.actions.slice(0, 6) : detail.actions;
    pieTotal = detail.total;
    pieParts = leading.map((action) => {
      const info = actionInfo(action.id);
      return { id: action.id, key: `空格＋${info.key}`, label: info.label, count: action.left + action.right, color: actionColor(action.id) };
    });
    if (grouped) {
      const rest = detail.actions.slice(6);
      pieParts.push({ id: 'other', key: '其他', label: `${fmt.format(rest.length)} 个组合键`, count: sum(rest, 'left') + sum(rest, 'right'), color: StatsTheme.color('--chart-neutral') });
    }
    const legend = el('pie-legend');
    legend.replaceChildren();
    for (const part of pieParts) {
      const row = document.createElement('li');
      row.dataset.actionId = String(part.id);
      const swatch = document.createElement('span');
      swatch.className = 'pie-swatch';
      swatch.style.background = part.color;
      swatch.setAttribute('aria-hidden', 'true');
      const label = document.createElement('span');
      label.className = 'pie-label';
      const key = document.createElement('span');
      key.className = 'pie-key';
      key.textContent = part.key;
      const name = document.createElement('span');
      name.className = 'pie-function';
      name.textContent = part.label;
      label.append(key, name);
      const value = document.createElement('span');
      value.className = 'pie-value';
      value.textContent = `${fmt.format(part.count)} 次`;
      const share = document.createElement('span');
      share.className = 'pie-share';
      share.textContent = shareText(part.count, pieTotal);
      row.append(swatch, label, value, share);
      legend.append(row);
    }
    el('pie-total').textContent = detail.known ? `${detail.label} ${fmt.format(detail.total)} 次` : `${detail.label} · 暂无记录`;
    el('pie-note').hidden = !grouped;
    el('pie-note').textContent = grouped ? '显示前 6 项，其余合并为“其他”；完整项目见下方明细。' : '';
    el('pie-empty').hidden = detail.total > 0;
    el('pie-empty').textContent = detail.empty;
    el('action-pie-plot').hidden = !detail.total || !actionPie;
    el('action-breakdown').classList.toggle('is-empty', !detail.total || !actionPie);
    el('action-pie').setAttribute('aria-label', `${detail.label}组合键占比，共 ${fmt.format(detail.total)} 次；各项目的次数与百分比见旁边列表。`);
    if (actionPie) {
      actionPie.data.labels = pieParts.map((part) => part.key);
      actionPie.data.datasets[0].data = pieParts.map((part) => part.count);
      actionPie.data.datasets[0].backgroundColor = pieParts.map((part) => part.color);
      actionPie.update('none');
    }
  }

  function renderMediaDetails(detail) {
    const section = el('fn2-combos');
    if (!section) return;
    section.hidden = demo;
    if (demo) return;
    const days = detail.scope === 'total' ? mediaHistory : mediaHistory.filter((day) => day.date === detail.date);
    const known = days.filter((day) => day.counts !== null);
    const scope = detail.scope === 'total' ? '累计' : displayDate(detail.date);
    el('fn2-combos-scope').textContent = scope + ' · 键鼠记录 · ' + (known.length ? fmt.format(known.length) + ' 天有按键明细' : '缺少按键明细') + (KeyPositions.mediaKeys().some(item => item.chord) ? '。导入配列中指定的媒体操作同时计入对应方向键。' : '。媒体按键单独统计。');
    const body = el('fn2-combos-body');
    body.replaceChildren();
    KeyPositions.mediaKeys().forEach((item, index) => {
      const row = body.insertRow();
      const chord = row.insertCell();
      if (!item.chord) chord.append(node('span',item.source,'media-cap'));
      else for (const part of item.chord.split(/(\s*\+\s*)/)) {
        chord.append(node('span', part, part.trim() === '+' ? 'media-join' : 'media-cap'));
      }
      row.insertCell().textContent = item.action;
      row.insertCell().textContent = known.length ? fmt.format(known.reduce((total, day) => total + day.counts[index], 0)) : '—';
    });
  }

  function renderDetails(totals) {
    const detail = detailContext();
    renderMediaDetails(detail);
    const today = data.days.find((day) => day.date === data.today);
    document.querySelectorAll('[data-detail-scope]').forEach((button) => button.setAttribute('aria-pressed', String(button.dataset.detailScope === detailScope)));
    el('detail-date-controls').hidden = detailScope !== 'day';
    const dateInput = el('detail-date');
    setDateInput(dateInput, detail.date);
    dateInput.min = [...data.days, ...(demo ? [] : mediaHistory)].map((day) => day.date).sort()[0] || data.today;
    dateInput.max = data.today;
    el('detail-overview').textContent = `今日 ${fmt.format((today?.leftCombo || 0) + (today?.rightCombo || 0))} 次 · 累计 ${fmt.format(totals.leftCombo + totals.rightCombo)} 次`;
    el('detail-caption').textContent = `${detailScope === 'day' ? displayDate(detail.date) : '累计'} · 按使用次数排列`;
    renderPie(detail);
    renderPaired(detail);
    const body = el('detail-body');
    body.replaceChildren();
    const actions = detail.actions;
    el('action-count').textContent = detail.known ? `空格 ${fmt.format(actions.length)} 项` : '暂无记录';
    el('detail-total').textContent = detail.known ? `${detail.label}共 ${fmt.format(detail.total)} 次触发` : `${detail.label} · 暂无记录`;
    if (!actions.length) {
      const cell = body.insertRow().insertCell();
      cell.colSpan = 5;
      cell.className = 'empty-row';
      cell.textContent = detail.empty;
      return detail;
    }
    const maximum = actions[0].left + actions[0].right;
    for (const action of actions) {
      const info = actionInfo(action.id);
      const tr = body.insertRow();
      tr.dataset.actionId = String(action.id);
      const shortcut = document.createElement('div');
      shortcut.className = 'shortcut-cell';
      ['空格', ...info.key.split(/[＋+]/)].forEach((key, index) => {
        if (index) {
          const join = document.createElement('span');
          join.className = 'key-join';
          join.textContent = '＋';
          shortcut.append(join);
        }
        const cap = document.createElement('kbd');
        cap.textContent = key.trim();
        shortcut.append(cap);
      });
      tr.insertCell().append(shortcut);
      tr.insertCell().textContent = info.label;
      [action.left, action.right].forEach((count) => {
        const cell = tr.insertCell();
        cell.textContent = fmt.format(count);
        if (!count) cell.className = 'zero';
      });
      const total = document.createElement('div');
      total.className = 'total-cell';
      const value = document.createElement('span');
      value.className = 'row-total';
      value.textContent = fmt.format(action.left + action.right);
      const bar = document.createElement('span');
      bar.className = 'mini-bar';
      bar.setAttribute('aria-hidden', 'true');
      const width = CountScale.ratio(action.left + action.right, maximum, 'linear') * 100;
      bar.style.setProperty('--left-width', `${width * action.left / (action.left + action.right)}%`);
      bar.style.setProperty('--right-width', `${width * action.right / (action.left + action.right)}%`);
      for (const side of ['left', 'right']) {
        const part = document.createElement('span');
        part.className = `mini-${side}`;
        bar.append(part);
      }
      total.append(value, bar);
      tr.insertCell().append(total);
    }
    return detail;
  }

  function update() {
    const totals = Object.fromEntries(metrics.map((key) => [key, sum(data.days, key)]));
    const today = data.days.find((row) => row.date === data.today) || {};
    metrics.forEach((key) => {
      el(`total-${key}`).textContent = fmt.format(totals[key]);
      const reading = el(`today-${key}`);
      reading.textContent = fmt.format(today[key] || 0);
      reading.classList.toggle('is-wide-reading', reading.textContent.length > 7);
    });
    el('press-total').textContent = fmt.format((today.left || 0) + (today.right || 0));
    el('combo-total').textContent = fmt.format((today.leftCombo || 0) + (today.rightCombo || 0));
    updateBalance('press', today.left || 0, today.right || 0);
    updateBalance('combo', today.leftCombo || 0, today.rightCombo || 0);
    el('demo-notice').hidden = !demo;
    el('demo-label').textContent = demo ? '返回我的统计' : '查看示例';
    el('demo-toggle').setAttribute('aria-pressed', String(demo));
    el('demo-toggle').setAttribute('aria-label', demo ? '返回我的统计' : '查看示例');
    el('warning').hidden = !data.warning;
    el('warning').textContent = data.warning || '';
    const started = typeof data.started === 'string' ? data.started.slice(0,10) : '';
    const beginning = validDate(started) ? '开始于 ' + displayDate(started) + ' · ' : '';
    el('subtitle').textContent = demo ? '示例预览 · 30 天的使用记录' : `${beginning}已记录 ${fmt.format(data.days.length)} 天`;
    el('stamp').textContent = `${demo ? '示例快照' : '数据快照'} ${formatTimestamp(data.generated, true)}`;
    el('empty-notice').hidden = data.days.length !== 1;
    document.querySelectorAll('[data-range]').forEach((button) => button.setAttribute('aria-pressed', String(button.dataset.range === range)));
    const rows = visibleDays();
    const daysWithData = rows.filter((row) => row.left !== null).length;
    el('period-caption').textContent = rows.length ? `${displayDate(rows[0].date)} — ${displayDate(rows.at(-1).date)} · ${fmt.format(daysWithData)} 天有记录` : '暂无记录';
    el('period-press').textContent = fmt.format(sum(rows, 'left') + sum(rows, 'right'));
    el('period-combo').textContent = fmt.format(sum(rows, 'leftCombo') + sum(rows, 'rightCombo'));
    charts.forEach((chart, index) => {
      const keys = index === 0 ? ['left', 'right'] : ['leftCombo', 'rightCombo'];
      chart.data.labels = rows.map((row) => row.date);
      chart.data.datasets.forEach((series, i) => {
        series.data = rows.map((row) => row[keys[i]]);
        series.pointRadius = rows.length <= 7 ? 4 : rows.length > 90 ? 0 : 2.5;
      });
      chart.update('none');
    });
    const detail = renderDetails(totals);
    window.usageReportState = { demo, range, totals, visibleDays: rows, detail, pieParts };
    emit(EVENTS.SPACE_UPDATED);
  }

  const ChartLib = globalThis.Chart;
  if (typeof ChartLib === 'undefined') {
    el('chart-error').hidden = false;
  } else {
    ChartLib.defaults.font.family = font;
    ChartLib.defaults.font.size = 13;
    ChartLib.defaults.color = '#748078';
    ['press-chart', 'combo-chart'].forEach((id, index) => {
      charts.push(renderChart(el(id), {
        type: 'line',
        data: {
          labels: [],
          datasets: colors.map((color, side) => ({
            label: ordinaryKeys() ? (side ? '历史右空格' : '空格') + (index ? '组合' : '')
              : index ? (side ? '右侧组合' : '左侧组合') : (side ? '右空格' : '左空格'),
            data: [],
            borderColor: color,
            backgroundColor: color,
            pointBorderColor: '#ffffff',
            pointBorderWidth: 1.5,
            pointRadius: 3,
            pointHoverRadius: 6,
            pointHoverBorderWidth: 2,
            pointStyle: side ? 'rectRot' : 'circle',
            borderWidth: 2.3,
            borderDash: side ? [5, 3] : [],
            tension: 0,
            spanGaps: false
          }))
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          animation: false,
          interaction: { mode: 'index', intersect: false },
          layout: { padding: { top: 8, right: 7, bottom: 0, left: 0 } },
          plugins: {
            legend: { display: false },
            tooltip: {
              backgroundColor: '#192b25',
              titleColor: '#fff',
              bodyColor: '#f4f7ef',
              padding: 14,
              cornerRadius: 9,
              boxPadding: 6,
              usePointStyle: true,
              titleFont: { family: font, size: 13, weight: 'normal' },
              bodyFont: { family: font, size: 14 },
              bodySpacing: 7,
              titleMarginBottom: 10,
              callbacks: {
                title: (items) => displayDate(items[0]?.label || ''),
                label: (context) => ` ${context.dataset.label}  ${fmt.format(context.parsed.y)} 次`
              }
            }
          },
          scales: {
            x: {
              grid: { display: false },
              border: { display: false },
              offset: true,
              ticks: { maxTicksLimit: 6, maxRotation: 0, padding: 9, font: { size: 12 }, callback(value) { return formatTick(this.getLabelForValue(value)); } }
            },
            y: {
              beginAtZero: true,
              border: { display: false },
              grace: '10%',
              ticks: { precision: 0, maxTicksLimit: 5, padding: 10, font: { size: 12 }, callback: (value) => fmt.format(value) },
              grid: { color: '#e7ece2', drawTicks: false }
            }
          }
        }
      }));
    });
    charts.forEach((chart) => inspectChart(chart, { pick: (_, date) => selectSpaceDay(date), peers: () => charts, status: el(chart.canvas.id + '-readout') }));
    document.querySelectorAll('[data-chart-series]').forEach((button) => button.addEventListener('click', () => {
      const chart = ChartLib.getChart(button.dataset.chartSeries), index = Number(button.dataset.series);
      if (!chart) return;
      const visible = !chart.isDatasetVisible(index);
      chart.setDatasetVisibility(index, visible);
      button.setAttribute('aria-pressed', String(visible));
      chart.update();
    }));
    actionPie = renderChart(el('action-pie'), {
      type: 'doughnut',
      data: { labels: [], datasets: [{ data: [], backgroundColor: [], borderColor: '#ffffff', borderWidth: 2, hoverOffset: 5 }] },
      options: {
        responsive: true,
        maintainAspectRatio: false,
        animation: false,
        cutout: '66%',
        layout: { padding: 6 },
        plugins: {
          legend: { display: false },
          tooltip: {
            backgroundColor: '#192b25',
            titleColor: '#fff',
            bodyColor: '#f4f7ef',
            padding: 13,
            cornerRadius: 9,
            titleFont: { family: font, size: 13, weight: 'normal' },
            bodyFont: { family: font, size: 14 },
            callbacks: {
              title: (items) => {
                const part = pieParts[items[0]?.dataIndex];
                return part ? [part.key, part.label] : '';
              },
              label: (context) => ` ${fmt.format(context.parsed)} 次 · ${shareText(context.parsed, pieTotal)}`
            }
          }
        }
      }
    });
  }

  document.querySelectorAll('[data-action-view]').forEach((button) => button.addEventListener('click', () => {
    actionView = button.dataset.actionView;
    renderPaired(detailContext());
    if (actionView === 'share') actionPie?.resize();
  }));
  document.querySelectorAll('[data-range]').forEach((button) => button.addEventListener('click', () => { range = button.dataset.range; update(); }));
  document.querySelectorAll('[data-detail-scope]').forEach((button) => button.addEventListener('click', () => { detailScope = button.dataset.detailScope; update(); }));
  el('detail-date').addEventListener('change', (event) => {
    if (!validDate(event.target.value) || !event.target.validity.valid) return;
    detailDate = event.target.value === data.today ? '' : event.target.value;
    update();
  });
  el('demo-toggle').addEventListener('click', () => { demo = !demo; data = demo ? makeDemo() : original; update(); });
  el('action-details').addEventListener('toggle', () => {
    el('details-toggle-label').textContent = el('action-details').open ? '收起' : '展开';
    if (el('action-details').open && actionPie) actionPie.resize();
  });
  on(EVENTS.TAB_CHANGE, (event) => {
    if (event.detail !== 'space') return;
    charts.forEach((chart) => chart.resize());
    if (actionPie) actionPie.resize();
  });
  on(EVENTS.THEME_CHANGE, update);

  update();

  return {
    getSnapshot: () => original,
    get labels() { return labels; },
    update(value, catalog, keyboard) {
      mediaHistory = mediaDays(keyboard);
      original = value;
      Object.assign(labels, catalog);
      data = original;
      demo = false;
      update();
    },
    showDay(date, section, { allowMissing = false } = {}) {
      if (!validDate(date) || date > original.today) return false;
      if (!allowMissing && !original.days.some(row => row.date === date)) return false;
      demo = false;
      data = original;
      selectSpaceDay(date, allowMissing);
      return true;
    }
  };
}
