/* Presentation consumes the same reviewed source as the ledger and its exports. */
import { el, setText as set, node, svgNode } from '../shared/dom.js';
import { number, signed, percent, duration } from '../shared/format.js';
import { formatDate as dateText, formatTimestamp, weekdayName as weekday, setDateInput } from '../shared/dates.js';
import { EVENTS, on } from '../shared/events.js';
import * as M from './writing-model.js';
import { createWritingEditor, entryFactsText, trendMark, weekFigures, figureCaption } from './writing-editor.js';

const clone = (value) => (value == null ? null : JSON.parse(JSON.stringify(value)));

export function createWritingDashboard({ navigate, acceptWriting } = {}) {
  if (typeof document === 'undefined' || !el('panel-writing')) {
    return { state: {}, showDay() {}, update() {} };
  }

  const state = { date: '', week: '', month: '', history: '30', start: '', end: '' };
  let source = { ...M.emptySource(), weeklyReports: [], historySnapshots: [], evidence: [] };
  let today = '', visible = false, problem = '', analysis = null, week = null;
  let rawDays = [], rawWriting = null;
  const rowAt = (date) => rawDays.find((row) => row.date === date) || null;

  const editor = createWritingEditor({
    getContext: () => ({ state, source, rawWriting, rawDays, today, rowAt }),
    acceptWriting,
    onDaySaved(savedDate) {
      state.date = savedDate;
      state.month = savedDate.slice(0, 7);
      state.week = M.weekStart(savedDate);
    },
    onSelectWeek(start) {
      selectWeek(start);
    },
  });

  function metric(container, label, value, note = '') {
    const item = node('div');
    item.append(node('span', label), node('strong', value));
    if (note) item.append(node('small', note));
    container.append(item);
    return item;
  }

  function factsText(row) {
    return row?.words != null ? number(row.words) + ' 字' : '此日期尚无写作字数';
  }

  function sourceNote(metricItem, kind) {
    if (metricItem.source === 'summary') {
      return `历史汇总 · ${analysis.historySnapshot?.observedOn === metricItem.asOf ? '记录于' : '截至'} ${dateText(metricItem.asOf)}`;
    }
    if (kind === 'duration') return metricItem.knownDays ? '已记录的每日时长合计' : '';
    return metricItem.source === 'records' ? `已录入每日记录${kind === 'highest' ? '最高' : '合计'} · ${number(metricItem.recordedDays)} 天` : '尚无可用记录';
  }

  function renderOverview() {
    const report = M.overview(source, state.date || today);
    const historySnapshot = analysis.historySnapshot;
    const hasData = report.hasData || source.weeklyReports.length > 0 || Boolean(historySnapshot);
    el('wr-empty').hidden = hasData;
    el('wr-metrics').hidden = false;
    setDateInput(el('wr-day'), state.date || today);
    el('wr-day').max = today;
    el('wr-today').disabled = (state.date || today) === today;
    set('wr-day-label', (state.date || today) === today ? '今日写作' : dateText(state.date) + '写作');
    set('wr-day-words', number(report.daily?.words));
    set('wr-day-note', report.daily ? `${dateText(report.daily.date)}${report.daily.wordSource === 'weekly-peak' ? ' · 周报峰值' : ''}` : '此日期尚未录入，不能按 0 计算');
    set('wr-total-words', number(report.totalWords.value));
    set('wr-total-words-note', sourceNote(report.totalWords, 'words'));
    const useHours = historySnapshot && historySnapshot.observedOn >= String(report.totalMinutes.asOf || '');
    set('wr-total-time', useHours ? number(historySnapshot.totalHours, 1) + ' 小时' : duration(report.totalMinutes.value));
    set('wr-total-time-note', useHours ? `记录于 ${dateText(historySnapshot.observedOn)} · 约计至一位小数` : sourceNote(report.totalMinutes, 'duration'));
    set('wr-highest-words', number(report.highest.value));
    set('wr-highest-note', sourceNote(report.highest, 'highest') + (report.highest.date ? ' · ' + dateText(report.highest.date) : ''));

    const life = el('wr-lifetime');
    life.replaceChildren();
    life.hidden = !historySnapshot;
    if (historySnapshot) {
      metric(life, '加入写作平台', dateText(historySnapshot.joinedOn));
      metric(life, '累计码字日', number(historySnapshot.writingDays) + ' 天');
      metric(life, '本次连续', number(historySnapshot.currentStreakDays) + ' 天');
      metric(life, '历史最长连续', number(historySnapshot.longestStreakDays) + ' 天');
      metric(life, '单日最长时间', number(historySnapshot.longestDayHours, 1) + ' 小时', '约计至一位小数');
    }

    const coverage = analysis.coverage;
    el('wr-coverage').hidden = coverage.totalWords === null || !analysis.reports.length;
    if (!el('wr-coverage').hidden) {
      set('wr-coverage-title', `${number(coverage.words)} 字 · ${percent(coverage.ratio)}`);
      el('wr-coverage-fill').style.width = Math.min(100, Math.max(0, (coverage.ratio || 0) * 100)) + '%';
      set('wr-coverage-note', `${number(coverage.reportCount)} 份周报，加上周报范围外 ${number(coverage.outsideDays.length)} 个日期的 ${number(coverage.outsideDays.reduce((n, r) => n + r.words, 0))} 字，去重后覆盖上述字数。${coverage.gap >= 0 ? `另有 ${number(coverage.gap)} 字累计历史未被这些明细覆盖。` : '明细合计超过累计快照，需继续核对统计范围。'}每日与周报中的重叠部分不再相加。`);
    }
    set('writing-status', hasData ? '已录入' : '尚无记录');
    set('wr-updated', `${number(source.days.length)} 条每日记录 · ${number(source.weeklyReports.length)} 份周报${source.lastSuccessAt ? ' · 最近更新 ' + formatTimestamp(source.lastSuccessAt, true) : ''}`);
  }

  function selectDay(date) {
    if (!M.validDate(date) || date > today) return;
    state.date = date;
    editor.selectEntryDay(date);
    renderOverview();
    renderDayDetail();
    document.querySelectorAll('#panel-writing [data-writing-date]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.writingDate === date)));
    const row = analysis.rows.find((r) => r.date === date);
    set('wr-week-selection', `${dateText(date)} · ${factsText(row)}`);
  }

  function selectWeek(start) {
    if (editor.weekBusy || !M.validDate(start) || start > today) return;
    state.week = M.weekStart(start);
    renderWeek();
    renderTrends();
  }

  function keyboardMark(mark, action, selector) {
    mark.addEventListener('click', action);
    mark.addEventListener('keydown', (event) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        action();
      } else if (['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
        event.preventDefault();
        const list = [...mark.closest('svg').querySelectorAll(selector)];
        const index = list.indexOf(mark);
        const next = event.key === 'Home' ? 0 : event.key === 'End' ? list.length - 1 : (index + (event.key === 'ArrowRight' ? 1 : -1) + list.length) % list.length;
        const target = list[next];
        target?.focus({ preventScroll: true });
        const scroll = mark.closest('.wr-chart-scroll');
        if (target && scroll) {
          const box = target.getBoundingClientRect(), view = scroll.getBoundingClientRect();
          if (box.left < view.left || box.right > view.right) scroll.scrollLeft += box.left - view.left - view.width / 2;
        }
      }
    });
  }

  // SVG coordinates stay in the source time scale. Extra gutter width keeps
  // longer dates and numeric ticks readable when a theme uses larger type.
  const plotInset = (chart) => Number(getComputedStyle(chart).getPropertyValue?.('--wr-plot-inset')) || 0;
  const guide = (x, top, bottom) => svgNode('path', {
    class: 'wr-chart-guide', d: `M${x} ${top} V${bottom}`, display: 'none', 'aria-hidden': true
  });

  function renderTrends() {
    const rows = analysis.reports, chart = el('wr-trend-chart'), facts = el('wr-trend-facts');
    const focusedWeek = chart.contains(document.activeElement) ? document.activeElement.dataset.weekStart : null;
    const focusedSeries = document.activeElement?.classList.contains('wr-series-time') ? 'wr-series-time' : 'wr-series-words';
    chart.replaceChildren();
    facts.replaceChildren();
    el('wr-trend-empty').hidden = rows.length > 0;
    el('wr-trend-scroll').hidden = !rows.length;
    set('wr-trend-caption', rows.length ? `${dateText(rows[0].start)} — ${dateText(rows.at(-1).end)} · ${number(rows.length)} 份周报，缺少的周不填补` : '周报，字数与时长分别比较。');
    if (!rows.length) {
      set('wr-trend-empty', source.weeklyReports.length ? '本周尚未结束，结束后在此显示趋势。' : '尚未收录周报。');
      set('wr-week-insight', '');
      return;
    }
    metric(facts, '已收录周报字数', number(analysis.weeklyWords) + ' 字');
    metric(facts, '已收录周报时长', duration(analysis.weeklyMinutes));
    metric(facts, '按总量折算', analysis.weeklyMinutes > 0 ? number(analysis.weeklyWords / analysis.weeklyMinutes * 60) + ' 字／小时' : '—');
    const selected = rows.find((r) => r.start === state.week) || analysis.latest;
    const previous = rows.find((r) => r.start === M.shift(selected.start, -7));
    const maxWords = Math.max(...rows.map((r) => r.words));
    let insight = `${dateText(selected.start)}—${dateText(selected.end)}写下 ${number(selected.words)} 字，投入 ${duration(selected.durationMinutes)}`;
    if (selected.words === maxWords) insight += `，是这 ${number(rows.length)} 份已收录周报中的最高周`;
    if (previous) {
      const delta = selected.words - previous.words;
      insight += `；较前周 ${number(previous.words)} 字${delta >= 0 ? '增加' : '减少'} ${number(Math.abs(delta))} 字${previous.words ? '（' + signed(delta / previous.words * 100, 1) + '%）' : ''}`;
    }
    if (selected.durationMinutes > 0) {
      insight += `。本周折算 ${number(selected.words / selected.durationMinutes * 60)} 字／小时${previous?.durationMinutes > 0 ? '，前周 ' + number(previous.words / previous.durationMinutes * 60) + ' 字／小时' : ''}`;
    }
    set('wr-week-insight', insight + '。');

    const stamp = (date) => Date.parse(date + 'T12:00:00Z');
    const first = stamp(rows[0].start), span = Math.max(7 * 86400000, stamp(rows.at(-1).start) - first);
    const inset = plotInset(chart), left = inset || 58, right = inset ? 900 - inset : 868;
    const x = (date) => left + (stamp(date) - first) / span * (right - left);
    for (let i = 1; i < rows.length; i++) {
      if (M.shift(rows[i - 1].start, 7) !== rows[i].start) {
        const a = x(M.shift(rows[i - 1].start, 7)), b = x(rows[i].start);
        chart.append(svgNode('rect', { x: a, y: 18, width: Math.max(0, b - a), height: 271, class: 'wr-chart-gap' }));
        if (b - a > (inset ? 145 : 100)) chart.append(svgNode('text', { x: (a + b) / 2, y: 155, 'text-anchor': 'middle', class: 'wr-chart-label' }, '这段时间未提供周报'));
      }
    }
    for (const [field, label, top, height, cls] of [['words', '字数', 25, 112, 'wr-series-words'], ['durationMinutes', '分钟', 186, 90, 'wr-series-time']]) {
      const maximum = Math.max(1, ...rows.map((r) => r[field])), y = (v) => top + height - (v / maximum) * height;
      chart.append(svgNode('text', { x: 8, y: top - (inset ? 12 : 7), class: 'wr-chart-label' }, label));
      for (const value of [0, maximum / 2, maximum]) {
        chart.append(svgNode('path', { d: `M${left} ${y(value)} H${right + 2}`, class: 'wr-chart-grid' }));
        chart.append(svgNode('text', { x: left - 11, y: y(value) + 4, 'text-anchor': 'end', class: 'wr-chart-tick' }, number(value)));
      }
      let segment = [];
      const draw = () => {
        if (segment.length > 1) chart.append(svgNode('path', { d: segment.map((r, i) => `${i ? 'L' : 'M'}${x(r.start)} ${y(r[field])}`).join(' '), class: 'wr-chart-line ' + cls }));
        segment = [];
      };
      rows.forEach((r, i) => {
        if (i && M.shift(rows[i - 1].start, 7) !== r.start) draw();
        segment.push(r);
      });
      draw();
      for (const r of rows) {
        const mark = svgNode('g', { tabindex: 0, role: 'button', 'aria-label': `${dateText(r.start)} 至 ${dateText(r.end)}，${number(r[field])} ${label}`, 'aria-pressed': r.start === state.week, class: 'wr-chart-mark ' + cls, 'data-week-start': r.start });
        mark.append(svgNode('circle', { cx: x(r.start), cy: y(r[field]), r: 11, class: 'wr-chart-hit' }), svgNode('circle', { cx: x(r.start), cy: y(r[field]), r: r.start === state.week ? 5 : 3.5, class: 'wr-chart-dot' }), svgNode('title', {}, `${dateText(r.start)}—${dateText(r.end)} · ${number(r[field])} ${label}`));
        if (inset && field === 'words') mark.prepend(guide(x(r.start), 18, 289));
        keyboardMark(mark, () => selectWeek(r.start), '[data-week-start]');
        chart.append(mark);
      }
    }
    let lastLabel = -100, lastLabelNode = null;
    rows.forEach((r, i) => {
      const xx = x(r.start);
      if (i === rows.length - 1 && xx - lastLabel < (inset ? 120 : 70)) lastLabelNode?.remove();
      if (xx - lastLabel >= (inset ? 120 : 90) || i === rows.length - 1) {
        lastLabelNode = svgNode('text', { x: xx, y: 310, 'text-anchor': 'middle', class: 'wr-chart-tick wr-x-tick' }, dateText(r.start));
        chart.append(lastLabelNode);
        lastLabel = xx;
      }
    });
    if (focusedWeek) chart.querySelector(`.${focusedSeries}[data-week-start="${focusedWeek}"]`)?.focus({ preventScroll: true });
  }

  function renderWeek() {
    week = M.weekEvidence(source, today, state.week || today);
    const daily = week.daily, report = week.report, known = week.observed.filter((r) => r.words !== null);
    const lookup = new Map(week.observed.map((r) => [r.date, r]));
    const picker = el('wr-report-select');
    const starts = new Set(source.weeklyReports.map((row) => row.start));
    picker.replaceChildren();
    set('wr-week-dates', '至 ' + dateText(daily.end));
    picker.add(new Option('历史周报', ''));
    picker.disabled = !starts.size;
    editor.renderSheetFigures(report);
    el('wr-week-content').querySelector('.wr-week-facts').classList.toggle('has-report', Boolean(report));
    for (const start of [...starts].sort().reverse()) picker.add(new Option(`${dateText(start)}—${dateText(M.shift(start, 6))}`, start));
    picker.value = '';
    el('wr-week-next').disabled = daily.start >= M.weekStart(today);
    el('wr-week-this').disabled = daily.start === M.weekStart(today);
    if (editor.hasWeekForm) editor.renderWeekEditor();
    const hasData = Boolean(report) || week.observed.length > 0;
    el('wr-week-empty').hidden = hasData;
    el('wr-week-content').hidden = !hasData;
    if (!hasData) return;
    set('wr-week-words-label', report ? '周报总字数' : '已知日期字数');
    set('wr-week-words', number(report?.words ?? week.observedWords) + ' 字');
    set('wr-week-time-label', report ? '周报总时长' : '已知日期时长');
    set('wr-week-time', duration(report?.durationMinutes ?? week.observedMinutes));
    set('wr-week-time-note', report ? (report.origin === 'manual' ? '手动录入周报' : '周报') : week.knownTimes ? '已记录的每日时长合计' : '');
    set('wr-week-coverage', `${week.knownWords} / 7 天`);
    set('wr-week-coverage-note', '已记录字数的日期');
    set('wr-week-active', number(known.filter((r) => r.words > 0).length) + ' 天');
    set('wr-week-average', known.length ? number(week.observedWords / known.length, 1) + ' 字' : '—');
    set('wr-week-average-note', `仅除以 ${number(known.length)} 个字数已知日期，不能代表缺失日期`);
    const change = week.comparison;
    el('wr-week-change').hidden = !change;
    set('wr-week-change', change ? `较前周 ${signed(change.delta)} 字${change.ratio !== null ? ' · ' + signed(change.ratio * 100, 1) + '%' : ''}` : '');
    const reconciliation = week.reconciliation;
    set('wr-week-reconciliation', reconciliation
      ? `每日记录中 ${number(reconciliation.calendarDays)} 天合计 ${number(reconciliation.dailyWords)} 字，与周报 ${number(reconciliation.sourceWords)} 字${reconciliation.equal ? '一致' : '尚未对齐'}。${reconciliation.calendarDays < 7 ? '合计一致也不把未显示数字的日期补成 0。' : ''}`
      : report ? '这一周只有周报及其明确给出的单日峰值，尚无可核对的每日合计。' : '尚无对应周报，只展示可确认的日期。');

    const days = el('wr-week-days');
    days.replaceChildren();
    const maximum = Math.max(1, ...known.map((r) => r.words));
    for (const cell of daily.cells) {
      const row = lookup.get(cell.date) || null, knownWord = row?.words !== null && row?.words !== undefined;
      const button = node('button', undefined, 'wr-week-day' + (cell.future ? ' is-future' : !knownWord ? ' is-missing' : row.words === 0 ? ' is-zero' : '') + (row?.wordSource === 'weekly-peak' ? ' is-peak' : ''));
      button.type = 'button';
      button.disabled = cell.future;
      button.dataset.writingDate = cell.date;
      if (cell.date === today) button.setAttribute('aria-current', 'date');
      button.setAttribute('aria-pressed', String(cell.date === state.date));
      button.setAttribute('aria-label', `${dateText(cell.date)}，${cell.future ? '未来日期' : factsText(row)}`);
      const label = node('span', weekday(cell.weekday), 'wr-week-label');
      label.append(node('small', Number(cell.date.slice(8)) + '日'));
      const track = node('span', undefined, 'wr-week-track');
      track.setAttribute('aria-hidden', 'true');
      if (knownWord) {
        track.style.setProperty('--wr-ratio', String(row.words / maximum));
        track.append(node('i', undefined, 'wr-week-stem'), node('i', undefined, 'wr-week-dot'));
      } else {
        track.append(node('span', cell.future ? '·' : '—', 'wr-week-missing'));
      }
      button.append(label, track, node('span', knownWord ? number(row.words) : '—', 'wr-week-value'), node('span', cell.future ? '未到' : row?.wordSource === 'weekly-peak' ? '周报峰值' : knownWord ? '字' : '未知', 'wr-week-state'));
      button.addEventListener('click', () => selectDay(cell.date));
      days.append(button);
    }
    const selected = lookup.get(state.date);
    set('wr-week-selection', selected ? `${dateText(state.date)} · ${factsText(selected)}` : '点击日期查看日历与周报中可确认的单日事实。');
  }

  function renderDayDetail() {
    const row = analysis.rows.find((r) => r.date === state.date), box = el('wr-day-detail');
    box.replaceChildren();
    box.append(node('strong', dateText(state.date || today)), node('p', factsText(row)));
    if (row?.conflicts.some((item) => item.startsWith('words：'))) box.append(node('small', '每日记录与周报峰值存在差异，以已保存的每日记录为准。'));
    else if (row?.wordSource === 'weekly-peak') box.append(node('small', '周报中已明确这一日的最高字数。'));
  }

  function renderMonth() {
    const first = [analysis.rows[0]?.date, state.date, today].filter(Boolean).sort()[0].slice(0, 7);
    const last = today.slice(0, 7), picker = el('wr-month');
    picker.replaceChildren();
    for (let month = first; month <= last;) {
      picker.add(new Option(dateText(month), month));
      const d = new Date(month + '-01T12:00:00Z');
      d.setUTCMonth(d.getUTCMonth() + 1);
      month = d.toISOString().slice(0, 7);
    }
    if (state.month < first || state.month > last) state.month = last;
    picker.value = state.month;
    el('wr-month-prev').disabled = state.month <= first;
    el('wr-month-next').disabled = state.month >= last;
    const report = M.monthReport(source, state.month, today);
    set('wr-month-caption', `${number(report.knownWords)} 天字数已知 · 合计 ${number(report.totalWords)} 字 · ${number(report.calendarDays)} 天有每日记录`);

    const calendar = el('wr-calendar');
    calendar.replaceChildren();
    for (const label of '一二三四五六日') calendar.append(node('span', label, 'wr-calendar-weekday'));
    for (let i = 0; i < report.offset; i++) calendar.append(node('span', undefined, 'wr-calendar-padding'));
    for (const cell of report.days) {
      const row = cell.row, known = row?.words !== null && row?.words !== undefined;
      const button = node('button', undefined, 'wr-calendar-day' + (cell.future ? ' is-future' : !known ? ' is-missing' : '') + (row?.wordSource === 'weekly-peak' ? ' is-peak' : ''));
      button.type = 'button';
      button.disabled = cell.future;
      button.dataset.writingDate = cell.date;
      if (cell.date === today) button.setAttribute('aria-current', 'date');
      button.setAttribute('aria-pressed', String(cell.date === state.date));
      button.setAttribute('aria-label', `${dateText(cell.date)}，${cell.future ? '未来日期' : factsText(row)}`);
      button.style.setProperty('--wr-heat', known ? String(report.maximum ? row.words / report.maximum : 0) : '0');
      button.append(node('span', String(+cell.date.slice(8))), node('strong', known ? number(row.words) : '—'));
      button.addEventListener('click', () => selectDay(cell.date));
      calendar.append(button);
    }

    const chart = el('wr-daily-chart');
    chart.replaceChildren();
    const inset = plotInset(chart), left = inset || 38, right = inset ? 594 : 603;
    const maximum = Math.max(1, report.maximum), x = (index) => left + index / Math.max(1, report.days.length - 1) * (right - left), y = (value) => 145 - value / maximum * 120;
    for (const value of [0, maximum / 2, maximum]) {
      chart.append(svgNode('path', { d: `M${left} ${y(value)} H${right + 2}`, class: 'wr-chart-grid' }), svgNode('text', { x: left - 8, y: y(value) + 4, 'text-anchor': 'end', class: 'wr-chart-tick' }, number(value)));
    }
    let segment = [];
    const draw = () => {
      if (segment.length > 1) {
        const line = svgNode('path', { d: segment.map(([r, i], j) => `${j ? 'L' : 'M'}${x(i)} ${y(r.words)}`).join(' '), class: 'wr-chart-line wr-series-words' });
        chart.insertBefore(line, inset ? chart.querySelector('.wr-chart-mark') : null);
      }
      segment = [];
    };
    report.days.forEach((cell, i) => {
      const row = cell.row;
      if (cell.future || row?.words == null) { draw(); return; }
      segment.push([row, i]);
      const mark = svgNode('g', { tabindex: 0, role: 'button', 'aria-label': `${dateText(cell.date)}，${number(row.words)} 字`, 'aria-pressed': cell.date === state.date, 'data-writing-date': cell.date, class: 'wr-chart-mark wr-series-words' + (row.wordSource === 'weekly-peak' ? ' is-peak' : '') });
      mark.append(svgNode('circle', { cx: x(i), cy: y(row.words), r: 10, class: 'wr-chart-hit' }), svgNode('circle', { cx: x(i), cy: y(row.words), r: 3.5, class: 'wr-chart-dot' }), svgNode('title', {}, `${dateText(cell.date)} · ${number(row.words)} 字`));
      if (inset) mark.prepend(guide(x(i), 18, 150));
      keyboardMark(mark, () => selectDay(cell.date), '[data-writing-date]');
      chart.append(mark);
    });
    draw();
    for (const i of [0, 7, 14, 21, report.days.length - 1]) chart.append(svgNode('text', { x: x(i), y: 175, 'text-anchor': 'middle', class: 'wr-chart-tick' }, String(i + 1) + '日'));

    const rhythm = el('wr-weekday-rhythm');
    rhythm.replaceChildren();
    const top = Math.max(1, ...report.weekdays.map((r) => r.average || 0));
    for (const item of report.weekdays) {
      const col = node('div');
      col.append(node('span', weekday(item.weekday)));
      const bar = node('div', undefined, 'wr-rhythm-track'), stem = node('i');
      stem.style.height = (item.average === null ? 0 : item.average / top * 100) + '%';
      bar.append(stem);
      col.append(bar, node('strong', number(item.average)), node('small', number(item.days) + ' 天'));
      rhythm.append(col);
    }
    renderDayDetail();
  }

  function renderHistory() {
    el('wr-custom-range').hidden = state.history !== 'custom';
    let start = '', end = '', error = '';
    if (state.history === '30') {
      start = M.shift(today, -29);
      end = today;
    } else if (state.history === 'custom') {
      start = state.start;
      end = state.end;
      if (!M.validDate(start) || !M.validDate(end) || start > end) error = '请选择有效的起止日期，开始不能晚于结束。';
    }
    const rows = error ? [] : analysis.rows.filter((r) => r.words !== null && (!start || r.date >= start) && (!end || r.date <= end)).reverse();
    set('wr-record-count', `${number(analysis.knownWordDays)} 个日期`);
    set('wr-history-caption', `当前显示 ${number(rows.length)} / ${number(analysis.knownWordDays)} 个有字数记录的日期`);
    set('wr-history-error', error);
    el('wr-history-error').hidden = !error;
    const body = el('wr-history-body');
    body.replaceChildren();
    for (const row of rows) {
      const tr = node('tr'), date = node('button', dateText(row.date), 'wr-date-button');
      date.type = 'button';
      date.addEventListener('click', () => {
        state.month = row.date.slice(0, 7);
        selectDay(row.date);
        renderMonth();
        navigate?.('writing-history');
      });
      const td = node('td');
      td.append(date);
      const provenance = row.wordSource === 'weekly-peak' ? '周报最高字数' : '每日记录';
      tr.append(td, node('td', number(row.words)), node('td', provenance));
      body.append(tr);
    }
    if (!rows.length) {
      const tr = node('tr'), td = node('td', error || '此范围尚无已知日期。', 'wr-table-empty');
      td.colSpan = 3;
      tr.append(td);
      body.append(tr);
    }
  }

  function renderReportTable() {
    const body = el('wr-report-body');
    body.replaceChildren();
    set('wr-report-count', number(source.weeklyReports.length) + ' 份');
    for (const r of [...source.weeklyReports].reverse()) {
      const tr = node('tr'), date = node('button', dateText(r.start) + ' — ' + dateText(r.end), 'wr-date-button');
      date.type = 'button';
      date.addEventListener('click', () => {
        selectWeek(r.start);
        navigate?.('writing-weekly');
      });
      const dateCell = node('td');
      dateCell.append(date);
      tr.append(dateCell);
      for (const figure of weekFigures(r)) {
        const td = node('td', figureCaption(figure));
        if (figure.trend) td.append(trendMark(figure.trend));
        tr.append(td);
      }
      body.append(tr);
    }
    if (!source.weeklyReports.length) {
      const tr = node('tr'), td = node('td', '尚无周报。', 'wr-table-empty');
      td.colSpan = 7;
      tr.append(td);
      body.append(tr);
    }
  }

  function render() {
    if (!visible || !today) return;
    analysis = M.reportAnalysis(source, today);
    set('wr-message', problem);
    el('wr-message').hidden = !problem;
    renderOverview();
    renderTrends();
    renderWeek();
    renderMonth();
    renderHistory();
    renderReportTable();
    editor.renderEntry();
  }

  el('wr-day').addEventListener('change', (e) => selectDay(e.target.value));
  el('wr-today').addEventListener('click', () => selectDay(today));
  el('wr-report-select').addEventListener('change', (e) => selectWeek(e.target.value));
  for (const [id, difference] of [['wr-week-prev', -7], ['wr-week-next', 7]]) {
    el(id).addEventListener('click', () => selectWeek(M.shift(M.weekStart(state.week || today), difference)));
  }
  el('wr-week-this').addEventListener('click', () => selectWeek(today));
  el('wr-month').addEventListener('change', (e) => { state.month = e.target.value; renderMonth(); });
  for (const [id, difference] of [['wr-month-prev', -1], ['wr-month-next', 1]]) {
    el(id).addEventListener('click', () => {
      const date = new Date(state.month + '-01T12:00:00Z');
      date.setUTCMonth(date.getUTCMonth() + difference);
      state.month = date.toISOString().slice(0, 7);
      renderMonth();
    });
  }
  el('wr-history-range').addEventListener('change', (e) => { state.history = e.target.value; renderHistory(); });
  for (const [id, key] of [['wr-history-start', 'start'], ['wr-history-end', 'end']]) {
    const input = el(id);
    input.setAttribute('data-optional-date', '');
    input.addEventListener('change', (e) => { state[key] = e.target.value; renderHistory(); });
  }

  on(EVENTS.THEME_CHANGE, () => { if (visible) render(); });
  on(EVENTS.TAB_CHANGE, (event) => { if (event.detail !== 'writing') visible = false; });

  return {
    state,
    showDay(date) {
      if (!M.validDate(date) || date > today) return;
      navigate?.('writing-history');
      state.month = date.slice(0, 7);
      selectDay(date);
      renderMonth();
    },
    update(value, date, isVisible, refreshWarning = '') {
      visible = Boolean(isVisible);
      if (!M.validDate(date)) {
        problem = '当前日期不可用，保留上次有效写作记录。';
        render();
        return;
      }
      const previous = today;
      today = date;
      const normalized = M.normalize(value);
      if (normalized.valid) {
        source = { version: 1, ...normalized };
        rawWriting = clone(value);
        rawDays = rawWriting.days;
        problem = refreshWarning;
      } else {
        problem = '新记录校验失败，保留上次有效内容：' + normalized.errors.join('；').replace(/\b\d{4}-\d{2}-\d{2}\b/g, dateText);
      }
      if (!state.date || state.date === previous) state.date = today;
      if (!state.week) state.week = editor.restoreWeekSelection() || source.weeklyReports?.filter((r) => r.end < today).at(-1)?.start || M.weekStart(today);
      if (!state.month) state.month = today.slice(0, 7);
      if (!state.start) state.start = M.shift(today, -29);
      if (!state.end || state.end === previous) state.end = today;
      editor.restoreEntry();
      editor.syncEntryWithSource(rowAt);
      setDateInput(el('wr-history-start'), state.start);
      setDateInput(el('wr-history-end'), state.end);
      render();
    }
  };
}
