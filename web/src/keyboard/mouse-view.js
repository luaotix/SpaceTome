/* Mouse overview, 5-button ranking table, daily trend chart and day inspector. */
import { el, node } from '../shared/dom.js';
import { formatDate as dateText, formatTick, setDateInput } from '../shared/dates.js';
import { StatsTheme } from '../shared/theme.js';
import * as M from './keystats-model.js';
import {
  number, mouseName, mouseShareText, mouseDateSpan, moveRankFocus, lineDataset
} from './keyboard-state.js';

export function createMouseView(ctx, { onScopeChange } = {}) {
  function mouseStatistics(rows, currentDate) {
    const readings = {};
    for (const metric of ['mouseClicks', ...Object.keys(M.mouseButtons)]) {
      readings[metric] = { total: 0, knownDays: 0, closedTotal: 0, closedDays: 0, average: null };
    }
    for (const day of rows) {
      for (const [metric, reading] of Object.entries(readings)) {
        const value = metric === 'mouseClicks' ? M.mouseClickTotal(day) : day[metric];
        if (!Number.isFinite(value) || value < 0) continue;
        reading.total += value;
        reading.knownDays++;
        if (day.date < currentDate) {
          reading.closedTotal += value;
          reading.closedDays++;
        }
      }
    }
    for (const reading of Object.values(readings)) {
      if (!reading.knownDays) reading.total = null;
      if (reading.closedDays) reading.average = reading.closedTotal / reading.closedDays;
    }
    return readings;
  }

  function createMouseRow(metric) {
    const row = node('tr'), heading = node('th'), button = node('button');
    row.dataset.button = metric;
    heading.scope = 'row';
    button.type = 'button';
    button.dataset.mouseSelect = metric;
    heading.append(button);
    row.append(heading);
    const rank = node('span', undefined, 'kr-number'), track = node('span', undefined, 'kr-track');
    rank.setAttribute('aria-hidden', 'true');
    track.setAttribute('aria-hidden', 'true');
    button.append(rank, node('span', M.mouseButtons[metric], 'kr-keycap'));
    track.append(node('i', undefined, 'kr-stem'), node('i', undefined, 'kr-dot'));
    const meter = node('div', undefined, 'km-rank-meter'), cell = node('td', undefined, 'km-rank-share');
    meter.append(track, node('span', undefined, 'kr-share'));
    cell.append(meter);
    row.append(cell);
    row.append(node('td', undefined, 'km-range-value'), node('td', undefined, 'ks-mouse-count'), node('td', undefined, 'km-mouse-avg'));
    return row;
  }

  function renderMouseOverview(days, day) {
    if (!el('km-sum-day')) return;
    const { period, today, source } = ctx;
    const week = M.bounds(days, '7', period.end);
    const weekly = mouseStatistics(days.filter((row) => row.date >= week.start), today).mouseClicks;
    const history = mouseStatistics(days, today).mouseClicks;
    const latest = new Date(source.sourceUpdatedAt || source.lastSuccessAt);
    const showTime = period.end === today && Number.isFinite(latest.getTime()) && latest.toLocaleDateString('sv-SE') === today;
    el('km-sum-day').textContent = number(M.mouseClickTotal(day));
    el('km-day-span').textContent = dateText(period.end) + (showTime ? ' · 截至 ' + latest.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false }) : period.end === today ? ' · 今日进行中' : '');
    el('km-sum-week').textContent = number(weekly.total);
    el('km-week-span').textContent = mouseDateSpan(week.start, week.end) + (weekly.knownDays < 7 ? ' · ' + weekly.knownDays + '/7 天有记录' : '');
    el('km-sum-all').textContent = number(history.total);
    el('km-all-span').textContent = days.length ? dateText(days[0].date) + '起 · ' + number(history.knownDays) + ' 天有记录' : '暂无记录';
    el('km-sum-mean').textContent = number(history.average === null ? null : Math.round(history.average));
    for (const id of ['km-sum-day', 'km-sum-week', 'km-sum-all', 'km-sum-mean']) {
      const reading = el(id);
      reading.classList.toggle('is-wide-reading', reading.textContent.length > 7);
    }
    el('km-mean-span').textContent = number(history.closedDays) + ' 个已结束的记录日';
    el('km-sum-mean').title = history.closedDays ? number(history.closedTotal) + ' 次 ÷ ' + number(history.closedDays) + ' 天 = ' + number(history.average) + ' 次／日' : '暂无已结束的记录日';
  }

  function renderMouseTable(body, days, day) {
    const { mouseHistory, period, today } = ctx;
    const single = mouseHistory.rankRange === 'today';
    const span = M.bounds(days, mouseHistory.rankRange, period.end);
    const rows = single ? days : days.filter((row) => row.date >= span.start);
    const readings = mouseStatistics(rows, today);
    const start = single ? days[0]?.date : span.start;
    const current = single ? day : null;
    mouseHistory.statistics = { single, start, end: period.end, days: rows.length, readings, current };
    const rangeHeading = el('km-table-range-label'), totalHeading = el('km-table-total-label');
    rangeHeading.textContent = single ? '当日次数' : '累计点击';
    totalHeading.textContent = single ? '历史累计' : '累计';
    totalHeading.hidden = !single;
    const full = readings.mouseClicks;
    const denominator = single ? M.mouseClickTotal(current) : full.knownDays === rows.length ? full.total : null;
    const valueFor = (metric) => (single ? current?.[metric] : readings[metric].total);
    const metrics = Object.keys(M.mouseButtons);
    metrics.sort((a, b) => (valueFor(b) ?? -1) - (valueFor(a) ?? -1));
    const active = metrics.filter((metric) => valueFor(metric) > 0).length;
    const anyKnown = metrics.some((metric) => Number.isFinite(valueFor(metric)));
    let summaryLabel = '所选范围暂无按键记录';
    if (denominator === 0) summaryLabel = '五个按键均为 0 次';
    else if (denominator > 0) summaryLabel = `${number(active)} 种按键有点击 · 五键合计 ${number(denominator)} 次`;
    else if (anyKnown) summaryLabel = `已记录 ${number(active)} 种按键有点击 · 部分记录缺项`;
    el('km-rank-summary').textContent = summaryLabel;
    const existing = new Map(Array.from(body.rows, (row) => [row.dataset.button, row]));
    const focused = body.contains(document.activeElement) ? document.activeElement : null;
    for (const [i, metric] of metrics.entries()) {
      const row = existing.get(metric) || createMouseRow(metric);
      if (row !== body.rows[i]) body.insertBefore(row, body.rows[i] || null);
      const reading = readings[metric], value = valueFor(metric);
      const percent = denominator > 0 && Number.isFinite(value) ? 100 * value / denominator : null;
      const share = percent === null ? '—' : mouseShareText(percent);
      const button = row.querySelector('[data-mouse-select]');
      const shareLabel = single ? '当日占比' : '范围占比';
      const description = M.mouseButtons[metric] + ' · ' + (percent === null ? shareLabel + '不可计算' : shareLabel + ' ' + share);
      button.title = description;
      button.setAttribute('aria-label', description);
      const rangeCell = row.querySelector('.km-range-value'), totalCell = row.querySelector('.ks-mouse-count'), averageCell = row.querySelector('.km-mouse-avg');
      const totalTitle = reading.knownDays < rows.length ? `已知合计，${number(rows.length)} 个记录日中有 ${number(reading.knownDays)} 天可用` : `${number(reading.knownDays)} 个记录日的累计点击`;
      const shareTitle = percent !== null ? description : full.knownDays < rows.length ? '部分日期的按键记录不完整' : '暂无可计算占比的点击';
      row.style.setProperty('--rank-ratio', String((percent ?? 0) / 100));
      row.querySelector('.kr-number').textContent = Number.isFinite(value) ? String(i + 1).padStart(2, '0') : '—';
      row.querySelector('.kr-track').hidden = percent === null;
      row.querySelector('.kr-share').textContent = share;
      row.querySelector('.km-rank-share').title = shareTitle;
      rangeCell.textContent = number(value);
      rangeCell.title = single ? dateText(period.end) : totalTitle;
      totalCell.hidden = !single;
      totalCell.textContent = number(reading.total);
      totalCell.title = totalTitle;
      averageCell.textContent = number(reading.average);
      averageCell.title = reading.closedDays ? `${number(reading.closedTotal)} 次 ÷ ${number(reading.closedDays)} 个已结束的有效记录日` : '暂无已结束的有效记录日';
    }
    if (focused && document.activeElement !== focused) focused.focus({ preventScroll: true });
  }

  function renderMouseTotals(metric) {
    const stats = ctx.mouseHistory.statistics;
    if (!stats) return;
    const reading = stats.readings[metric];
    const all = metric === 'mouseClicks';
    el('km-stat-title').textContent = all ? '鼠标键位' : mouseName(metric);
    el('km-stat-total').closest('dl').hidden = all;
    if (all) {
      el('km-stat-note').textContent = '点选鼠标键位，可查看这个键的点击趋势。';
      el('km-stat-note').removeAttribute('title');
      return;
    }
    el('km-total-label').textContent = stats.single ? '历史累计' : '累计点击';
    el('km-average-label').textContent = stats.single ? '历史日均' : '日均点击';
    el('km-stat-total').textContent = number(reading.total);
    el('km-stat-average').textContent = number(reading.average);
    const rangeStat = el('km-range-stat');
    if (rangeStat) {
      rangeStat.hidden = !stats.single;
      el('km-range-label').textContent = stats.end === ctx.today ? '今日点击' : '当日点击';
      el('km-stat-range').textContent = number(stats.current?.[metric]);
    }
    const span = mouseDateSpan(stats.start, stats.end);
    const partial = reading.knownDays < stats.days ? ` · 已知合计 ${number(reading.knownDays)}/${number(stats.days)} 天` : '';
    el('km-stat-note').textContent = `${span}${partial} · 日均按 ${number(reading.closedDays)} 个有效日计算`;
    el('km-stat-note').title = '日均计入已结束且本项有记录的日期，含零次。今天的次数计入累计。';
  }

  function mouseAppReading(day, metric) {
    if (!day) return '暂无当日应用记录';
    const appList = M.rankedApplications([day], metric, ctx.source.days);
    if (!appList.length) return '暂无当日应用记录';
    if (appList.some((app) => !Number.isFinite(app[metric]))) return '应用点击明细不完整';
    const top = appList[0], amount = top[metric];
    if (amount === 0) return '各应用均为 0 次';
    const ties = appList.filter((app) => app[metric] === amount).length;
    const activity = metric === 'mouseClicks' ? '点击' : mouseName(metric);
    return `当天${activity}最多的应用是${top.displayName}，${number(amount)} 次` + (ties > 1 ? `（${number(ties)} 个应用并列）` : '');
  }

  function renderMouseDay() {
    const { metric, date, series, trendAverage } = ctx.mouseHistory;
    const { today, source } = ctx;
    const picker = el('km-inspect-date');
    picker.min = series[0]?.date || '';
    picker.max = series.at(-1)?.date || '';
    setDateInput(picker, date);
    el('km-prev-day').disabled = date <= picker.min;
    el('km-next-day').disabled = date >= picker.max;
    const day = source.days.find((item) => item.date === date);
    const clicks = M.mouseClickTotal(day);
    const value = metric === 'mouseClicks' ? clicks : M.dayMetric(day, metric), name = metric === 'mouseClicks' ? '总点击' : mouseName(metric);
    const title = el('km-readout-title');
    if (title) title.textContent = '当日合计 · ' + (Number.isFinite(clicks) ? number(clicks) + ' 次' : '暂无记录');
    const comparison = el('km-day-comparison');
    if (comparison) {
      comparison.hidden = date === today || !Number.isFinite(value) || !Number.isFinite(trendAverage);
      if (!comparison.hidden) {
        const diff = value - trendAverage;
        comparison.textContent = name + (Math.abs(diff) < .005 ? '与时段日均持平' : '比时段日均' + (diff > 0 ? '多 ' : '少 ') + number(Math.abs(diff)) + ' 次');
      } else comparison.textContent = '';
    }
    el('km-day-app').textContent = mouseAppReading(day, 'mouseClicks');
    const items = Object.entries(M.mouseButtons).map(([field, buttonLabel]) => {
      const item = node('div');
      item.dataset.button = field;
      item.dataset.active = String(field === metric);
      item.append(node('dt', buttonLabel), node('dd', number(M.dayMetric(day, field))));
      return item;
    });
    el('km-inspect-buttons').replaceChildren(...items);
  }

  function selectMouseDay(date) {
    if (!date || date === ctx.mouseHistory.date || !ctx.mouseHistory.series.some((row) => row.date === date)) return;
    ctx.mouseHistory.date = date;
    renderMouseDay();
    ctx.charts['km-trend']?.update('none');
  }

  // Reapply the selected key's theme color after the shared chart theme updates.
  const mouseDailyTrend = {
    id: 'mouseDailyTrend',
    beforeUpdate(chart) {
      const { mouseHistory, today } = ctx;
      const series = chart.data.datasets[0], dates = chart.data.labels;
      const history = chart.canvas.closest('.km-history');
      const accent = (history && getComputedStyle(history).getPropertyValue('--rank-tone').trim()) || StatsTheme.color('--left');
      const paper = StatsTheme.color('--card');
      series.borderColor = accent;
      if (chart.config.type === 'line') {
        series.backgroundColor = `color-mix(in srgb, ${accent} 8%, transparent)`;
        series.pointRadius = dates.map((date, i) => (date === mouseHistory.date || date === today ? 5 : dates.length <= 90 || series.data[i] === 0 ? 3 : 0));
        series.pointBackgroundColor = dates.map((date) => (date === today ? paper : accent));
        series.pointBorderColor = dates.map((date) => (date === today ? accent : paper));
        series.pointBorderWidth = dates.map((date) => (date === today || date === mouseHistory.date ? 2 : 1));
        series.pointHoverBackgroundColor = series.pointBackgroundColor;
        series.pointHoverBorderColor = series.pointBorderColor;
        series.segment = { borderDash: (context) => (dates[context.p1DataIndex] === today ? [5, 4] : undefined) };
        return;
      }
      const solid = `color-mix(in srgb, ${accent} 65%, ${paper})`;
      series.backgroundColor = dates.map((date) => (date === today ? 'transparent' : date === mouseHistory.date ? accent : solid));
      series.hoverBackgroundColor = dates.map((date) => (date === today ? 'transparent' : accent));
      series.hoverBorderColor = accent;
      series.borderWidth = dates.map((date) => (date === today ? (date === mouseHistory.date ? 2.5 : 1.75) : 0));
      series.borderSkipped = false;
      series.borderRadius = 3;
    },
    beforeEvent(chart, args) {
      if (args.event.type !== 'click' || !args.inChartArea) return;
      // Hitting a gap should open that date, even when Chart.js finds a nearby known bar.
      const index = chart.scales.x.getValueForPixel(args.event.x);
      selectMouseDay(chart.data.labels[index]);
      return false;
    },
    afterDatasetsDraw(chart, _args, { average, peak }) {
      const { ctx: canvasCtx, chartArea: area } = chart;
      canvasCtx.save();
      const meanY = Number.isFinite(average) && chart.scales.y ? chart.scales.y.getPixelForValue(average) : null;
      if (meanY !== null) {
        canvasCtx.strokeStyle = StatsTheme.color('--secondary');
        canvasCtx.lineWidth = 1.25;
        canvasCtx.setLineDash([5, 4]);
        canvasCtx.beginPath();
        canvasCtx.moveTo(area.left, meanY);
        canvasCtx.lineTo(area.right, meanY);
        canvasCtx.stroke();
      }
      canvasCtx.setLineDash([]);
      canvasCtx.strokeStyle = chart.data.datasets[0].borderColor;
      const marks = chart.getDatasetMeta(0).data;
      if (chart.config.type === 'bar') {
        chart.data.datasets[0].data.forEach((value, index) => {
          if (value !== 0) return;
          const bar = marks[index], half = Math.min(5, bar.width / 2);
          canvasCtx.lineWidth = chart.data.labels[index] === ctx.mouseHistory.date ? 3 : 2;
          canvasCtx.beginPath();
          canvasCtx.moveTo(bar.x - half, area.bottom - 1.5);
          canvasCtx.lineTo(bar.x + half, area.bottom - 1.5);
          canvasCtx.stroke();
        });
      }
      canvasCtx.font = '600 11px ' + StatsTheme.color('--numbers');
      canvasCtx.fillStyle = StatsTheme.color('--ink');
      canvasCtx.textAlign = 'center';
      canvasCtx.textBaseline = 'bottom';
      const values = chart.data.datasets[0].data;
      const slot = area.width / Math.max(1, marks.length);
      const allFit = chart.config.type === 'bar' && values.every((v) => v === null || canvasCtx.measureText(number(v)).width + 6 <= slot);
      const selected = chart.data.labels.indexOf(ctx.mouseHistory.date);
      let lastRight = -Infinity;
      marks.forEach((mark, index) => {
        if (!Number.isFinite(values[index]) || (!allFit && index !== peak && index !== selected)) return;
        const text = number(values[index]), half = canvasCtx.measureText(text).width / 2;
        const x = Math.max(area.left + half, Math.min(area.right - half, mark.x));
        if (x - half < lastRight + 2) return;
        let bottom = mark.y - (chart.config.type === 'line' ? 7 : 4);
        if (meanY !== null && meanY > bottom - 15 && meanY < bottom + 2) bottom = meanY - 4;
        canvasCtx.fillText(text, x, Math.max(13, bottom));
        lastRight = x + half;
      });
      canvasCtx.restore();
    }
  };

  function renderMouseHistory() {
    const { mouseHistory, period, source, today } = ctx;
    const { metric } = mouseHistory;
    const name = mouseName(metric);
    const history = el('km-trend').closest('.km-history');
    if (history) history.dataset.button = metric;
    renderMouseTotals(metric);
    el('km-all').setAttribute('aria-pressed', String(metric === 'mouseClicks'));
    const list = el('km-button-stats');
    for (const row of list.children) {
      const button = row.querySelector('[data-mouse-select]');
      const active = row.dataset.button === metric;
      row.dataset.active = String(active);
      button.setAttribute('aria-pressed', String(active));
    }
    for (const button of document.querySelectorAll('[data-mouse-key]')) {
      const key = button.dataset.mouseKey;
      const stats = mouseHistory.statistics;
      const value = stats && !stats.single ? stats.readings[key].total : stats?.current?.[key];
      const known = Number.isFinite(value);
      const totalCount = stats?.single ? M.mouseClickTotal(stats.current) : stats?.readings.mouseClicks.total;
      const percent = totalCount > 0 && known && (stats.single || stats.readings.mouseClicks.knownDays === stats.days) ? 100 * value / totalCount : null;
      button.style.setProperty('--km-heat', (percent ?? 0) + '%');
      button.dataset.known = String(known);
      button.setAttribute('aria-pressed', String(key === metric));
      const partial = stats && !stats.single && stats.readings[key].knownDays < stats.days;
      const description = M.mouseButtons[key] + ' · ' + (known ? (partial ? '已知合计 ' : '') + number(value) + ' 次' : '暂无记录')
        + (percent === null ? '' : ' · 占比 ' + mouseShareText(percent));
      button.setAttribute('title', description);
      button.setAttribute('aria-label', description);
      const svgTitle = button.querySelector('title');
      if (svgTitle) svgTitle.textContent = description;
    }
    const span = M.bounds(source.days, mouseHistory.trendRange, period.end);
    for (const button of document.querySelectorAll('[data-mouse-range]')) {
      button.setAttribute('aria-pressed', String(button.dataset.mouseRange === mouseHistory.trendRange));
    }
    const rows = M.dailySeries(source.days, metric, span);
    mouseHistory.series = rows;
    if (mouseHistory.date < span.start || mouseHistory.date > span.end) mouseHistory.date = span.end;
    const observed = rows.filter((row) => row.known).length;
    el('km-history-title').textContent = metric === 'mouseClicks' ? '每日点击' : name + ' · 每日点击';
    el('km-history-span').textContent = `${mouseDateSpan(span.start, span.end)} · ${number(observed)} 天有记录`;
    const completed = rows.filter((row) => row.known && row.date < today);
    const average = completed.length ? completed.reduce((sum, row) => sum + row.value, 0) / completed.length : null;
    mouseHistory.trendAverage = average;
    const averageKey = el('km-chart-average'), todayKey = el('km-chart-today');
    if (averageKey) {
      averageKey.hidden = !Number.isFinite(average) || !observed;
      averageKey.textContent = '时段日均 ' + number(average);
    }
    if (todayKey) todayKey.hidden = !rows.some((row) => row.date === today && row.known);
    const peak = rows.reduce((index, row, i) => (
      row.date < today && row.known && row.value > (rows[index]?.value ?? 0) ? i : index), -1);
    const peakLabel = peak < 0 ? '' : `，已结束日峰值为 ${dateText(rows[peak].date)} 的 ${number(rows[peak].value)} 次`;
    const style = el('km-trend-style')?.value === 'line' ? 'line' : 'bar';
    if (history) history.dataset.style = style;
    const chartName = style === 'line' ? '折线图' : '柱图';
    el('km-trend').setAttribute('aria-label', name + '的每日点击' + chartName + peakLabel + '，方向键选择日期，按 Enter 查看当天明细');
    const dataset = style === 'line' ? lineDataset(name, rows) : { label: name, data: rows.map((row) => row.value), categoryPercentage: .76, barPercentage: .82, maxBarThickness: 66 };
    ctx.drawChart('km-trend', style, rows.map((row) => row.date), [dataset], {
      onClick: (_, items) => selectMouseDay(rows[items[0]?.index]?.date),
      layout: { padding: { top: 18 } },
      plugins: { mouseDailyTrend: { average, peak }, chartExperience: { peakLabel: false }, legend: { display: false }, tooltip: { callbacks: { title: (items) => dateText(items[0]?.label), label: (item) => `${name}：${number(item.parsed.y)} 次` } } },
      scales: {
        x: {
          grid: { display: false },
          ticks: {
            maxTicksLimit: 10,
            maxRotation: 0,
            callback(value) {
              const date = this.getLabelForValue(value);
              return date === today ? '今天' : formatTick(date);
            }
          }
        },
        y: { beginAtZero: true, suggestedMax: average ?? 0, ticks: { precision: 0, maxTicksLimit: 5 } }
      }
    }, [mouseDailyTrend]);
    const empty = el('km-trend-empty');
    if (empty) {
      empty.hidden = typeof globalThis.Chart !== 'undefined' && observed > 0;
      empty.textContent = typeof globalThis.Chart === 'undefined' ? '图表未能载入，仍可按日期查看明细。' : '这段时间没有该项的点击记录。';
    }
    renderMouseDay();
  }

  function renderMouseButtons() {
    const { period, source, state, mouseHistory, today } = ctx;
    el('ks-mouse-period').textContent = '左键、右键、中键和两个侧键的点击次数';
    const days = M.range(source.days, 'all', period.end);
    const day = days.findLast((row) => row.date === period.end);
    renderMouseOverview(days, day);
    const pageRange = state.scope + ':' + period.start + '/' + period.end;
    if (pageRange !== mouseHistory.pageRange) {
      mouseHistory.pageRange = pageRange;
      mouseHistory.rankRange = ['7', '30', 'all'].includes(state.scope) ? state.scope : 'today';
    }
    renderMouseTable(el('km-button-stats'), days, day);
    el('km-scope').value = mouseHistory.rankRange;
    const dateInput = el('km-scope-date');
    setDateInput(dateInput, period.end);
    dateInput.min = el('ks-date').min;
    dateInput.max = today;
    if (mouseHistory.series.at(-1)?.date !== period.end) mouseHistory.date = period.end;
    renderMouseHistory();
  }

  if (el('km-trend')) {
    const section = el('keyboard-mouse-buttons');
    const keyAt = (target) => {
      const control = target?.closest?.('[data-mouse-key],[data-mouse-select],#km-button-stats tr[data-button],#km-all');
      return control?.dataset.mouseKey || control?.dataset.mouseSelect || control?.dataset.button || (control?.id === 'km-all' ? 'mouseClicks' : '');
    };
    const selectKey = (event) => {
      const field = keyAt(event.target);
      if (field === ctx.mouseHistory.metric || (field !== 'mouseClicks' && !Object.hasOwn(M.mouseButtons, field))) return;
      const table = el('km-button-stats'), previous = ctx.mouseHistory.metric;
      ctx.mouseHistory.metric = field;
      renderMouseHistory();
      if (table && field === 'mouseClicks' && event.detail === 0) {
        table.querySelector(`[data-mouse-select="${previous}"]`)?.focus({ preventScroll: true });
      }
    };
    let pointerKey = '', focusKey = '', previewKey = '';
    const updatePreview = () => {
      const key = pointerKey || focusKey;
      if (key === previewKey) return;
      previewKey = key;
      for (const item of section.querySelectorAll('[data-mouse-key],#km-button-stats tr[data-button]')) {
        if ((item.dataset.mouseKey || item.dataset.button) === key) item.dataset.preview = 'true';
        else delete item.dataset.preview;
      }
    };
    section.addEventListener('pointerover', (event) => { pointerKey = keyAt(event.target); updatePreview(); });
    section.addEventListener('pointerout', (event) => { pointerKey = keyAt(event.relatedTarget); updatePreview(); });
    section.addEventListener('focusin', (event) => {
      focusKey = event.target.matches(':focus-visible') ? keyAt(event.target) : '';
      if (focusKey) pointerKey = '';
      updatePreview();
    });
    section.addEventListener('focusout', () => { focusKey = ''; updatePreview(); });
    section.addEventListener('click', selectKey);
    section.addEventListener('keydown', (event) => {
      if (!event.target.matches('g[data-mouse-key]') || !['Enter', ' '].includes(event.key)) return;
      event.preventDefault();
      if (!event.repeat) selectKey(event);
    });
    const rankedBody = section.querySelector('.km-ranked-data tbody');
    rankedBody?.addEventListener('keydown', (event) => moveRankFocus(event, rankedBody, '[data-mouse-select]'));
    el('km-trend-style')?.addEventListener('change', renderMouseHistory);
    el('km-scope').addEventListener('change', (event) => {
      ctx.mouseHistory.rankRange = event.target.value;
      renderMouseButtons();
    });
    for (const button of section.querySelectorAll('[data-mouse-range]')) {
      button.addEventListener('click', () => {
        if (ctx.mouseHistory.trendRange === button.dataset.mouseRange) return;
        ctx.mouseHistory.trendRange = button.dataset.mouseRange;
        renderMouseHistory();
      });
    }
    el('km-scope-date').addEventListener('change', (event) => {
      if (event.target.value && event.target.validity.valid) {
        ctx.state.date = event.target.value;
        ctx.state.scope = 'day';
        onScopeChange?.();
      }
    });
    el('km-today')?.addEventListener('click', () => {
      ctx.mouseHistory.date = ctx.today;
      ctx.state.date = '';
      ctx.state.scope = 'today';
      onScopeChange?.();
    });
    el('km-inspect-date').addEventListener('change', (event) => {
      if (event.target.value && event.target.validity.valid) selectMouseDay(event.target.value);
      event.target.value = ctx.mouseHistory.date;
    });
    for (const [id, offset] of [['km-prev-day', -1], ['km-next-day', 1]]) {
      el(id).addEventListener('click', () => {
        const index = ctx.mouseHistory.series.findIndex((row) => row.date === ctx.mouseHistory.date);
        selectMouseDay(ctx.mouseHistory.series[index + offset]?.date);
      });
    }
  }

  return { renderMouseButtons };
}
