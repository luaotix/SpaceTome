/* KeyStats Windows statistics port, based on f07ad1c8 (see KeyStats-LICENSE.txt).
 * Source snapshots stay immutable; the collector persists keyboard corrections.
 */
import { el, node } from '../shared/dom.js';
import { formatDate as dateText, formatTick, setDateInput, validDate } from '../shared/dates.js';
import { createAppIcon, updateAppIcons } from '../shared/icons.js';
import { EVENTS, on } from '../shared/events.js';
import { region } from '../shared/regions.js';
import * as M from './keystats-model.js';
import * as H from './keyboard-heatmap-view.js';
import * as positions from './key-positions.js';
import { createKeyboardContext, keyboardBasis, number, metricNames, label, lineDataset } from './keyboard-state.js';
import { createMouseView } from './mouse-view.js';
import { createKeyRankingView } from './key-ranking-view.js';
import { createHandsView } from './hands-view.js';
import { createAppsView } from './apps-view.js';
import { createKeyboardDetails } from './keyboard-details.js';

export function createKeyboardDashboard({ navigate, navigateDay, refreshIcons, loadKeyboardDays } = {}) {
  const ctx = createKeyboardContext();
  const details = createKeyboardDetails(loadKeyboardDays);
  ctx.keyRows = (span, appId, slot, redraw) => details.read(span, appId, slot, () => { if (ctx.visible) redraw(); });
  ctx.cancelDetail = details.cancel;
  let applicationDays, summaryDays, currentSource, currentIcons, scheduled = 0;
  const mouseView = createMouseView(ctx, { onScopeChange: changeScope });
  const keyRankingView = createKeyRankingView(ctx);
  const handsView = createHandsView(ctx);
  const appsView = createAppsView(ctx, { refreshIcons });

  // Give the heatmap the first paint. Fill the rest even without scrolling
  // so native find, links and printing can use the actual report.
  const sections = new Map([
    ['keyboard-trends', renderTrend], ['keyboard-mouse-buttons', mouseView.renderMouseButtons],
    ['keyboard-ranking', keyRankingView.renderKeys], ['keyboard-apps', appsView.renderApps],
    ['keyboard-hands', handsView.renderHands]
  ].map(([id, draw]) => {
    const area = region(el(id).querySelector('h3').textContent, id);
    return [id, () => area(draw)];
  }));
  const panel = region('键迹', 'panel-keyboard');
  const visibleSections = new Set(), dirtySections = new Set();
  let backgroundTimer = 0;
  const observer = 'IntersectionObserver' in window ? new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) {
      if (isIntersecting) visibleSections.add(target.id);
      else visibleSections.delete(target.id);
    }
    drawVisibleSections();
  }, { rootMargin: '150px 0px' }) : { observe(node) {visibleSections.add(node.id);} };
  for (const id of sections.keys()) observer.observe(el(id));

  function drawSection(id) {
    if (dirtySections.delete(id)) sections.get(id)();
  }

  function drawThrough(target) {
    if (!ctx.visible || !ctx.summary) return;
    for (const id of dirtySections) {
      const section = el(id);
      if (!target || section === target || (section.compareDocumentPosition(target) & Node.DOCUMENT_POSITION_FOLLOWING)) drawSection(id);
    }
  }

  function drawNextSection() {
    if (!ctx.visible || !dirtySections.size || details.pending('ks-period')) return;
    drawSection(dirtySections.values().next().value);
    if (dirtySections.size) backgroundTimer = setTimeout(drawNextSection, 16);
  }

  function scheduleSections() {
    clearTimeout(backgroundTimer);
    if (document.hidden) return;
    // Leave the initial date request and its first painted frame responsive.
    if (ctx.visible && dirtySections.size && !details.pending('ks-period')) backgroundTimer = setTimeout(drawNextSection, 150);
  }

  document.addEventListener('visibilitychange',()=>{ if(document.hidden)clearTimeout(backgroundTimer); else {drawVisibleSections();scheduleSections();} });
  function drawVisibleSections() {
    if (document.hidden) return;
    if (!ctx.visible || !ctx.summary) return;
    for (const id of visibleSections) drawSection(id);
  }

  on(EVENTS.ROUTE_CHANGE, ({ detail: { page, section } }) => {
    if (page === 'keyboard' && sections.has(section)) drawThrough(el(section));
  });
  window.addEventListener('beforeprint', () => drawThrough());
  window.addEventListener('keydown', event => {
    if (((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') || event.key === 'F3') drawThrough();
  }, true);

  function renderTrend() {
    const { source, state, today } = ctx;
    const bounds = M.bounds(source.days, state.trendRange, today);
    const rows = M.dailySeries(source.days, state.trendMetric, bounds);
    const values = rows.filter((r) => r.known), total = values.length ? values.reduce((s, r) => s + r.value, 0) : null;
    el('ks-trend-caption').textContent = `${dateText(bounds.start)} — ${dateText(bounds.end)} · ${number(values.length)} 天有记录 · 合计 ${ctx.valueText(state.trendMetric, total)}`;
    ctx.drawChart('ks-trend-chart', state.trendStyle, rows.map((r) => r.date), [lineDataset(metricNames[state.trendMetric], rows)], {
      onClick: (_, items) => {
        const row = rows[items[0]?.index];
        if (!row?.known) return;
        state.scope = 'day';
        state.date = row.date;
        render();
        if (navigateDay) navigateDay('keyboard-overview', row.date);
        else navigate?.('keyboard-overview');
      },
      plugins: { legend: { display: false }, tooltip: { callbacks: { title: (items) => dateText(items[0]?.label), label: (item) => ctx.valueText(state.trendMetric, item.parsed.y) } } },
      scales: {
        x: { grid: { display: false }, ticks: { maxTicksLimit: 8, maxRotation: 0, callback(value) { return formatTick(this.getLabelForValue(value)); } } },
        y: { beginAtZero: true, grid: { color: '#e7ece2' }, ticks: { callback: (value) => (state.trendMetric === 'mouseDistance' ? M.formatDistance(value, ctx.settings()) : number(value)) } }
      }
    });
  }

  function renderAppDetail() {
    const { summary, state, source, period } = ctx;
    if (!el('ks-app-dialog').open) return;
    const app = summary.appStats[state.selectedApp];
    if (!app) {
      el('ks-app-dialog').close();
      return;
    }
    el('ks-app-title').classList.add('app-icon-heading');
    el('ks-app-title').replaceChildren(createAppIcon(app, true), node('span', app.displayName));
    el('ks-app-period').textContent = `${ctx.periodText()} · ${app.appName} · ${keyboardBasis(source.days, period, true)}`;
    const box = el('ks-app-metrics');
    box.replaceChildren();
    for (const key of ['keyPresses', 'mouseClicks', 'scrollDistance']) {
      const card = node('div', undefined, 'ks-app-metric');
      card.append(node('span', metricNames[key]), node('strong', ctx.valueText(key, app[key])));
      box.append(card);
    }
    const clicks = node('div', undefined, 'ks-app-clicks');
    ctx.clickParts(clicks, app);
    box.append(clicks);
    const rows = M.dailySeries(source.days, 'keyPresses', { ...period, appId: app.id });
    ctx.drawChart('ks-app-trend', 'bar', rows.map((r) => r.date), [lineDataset('键击', rows), lineDataset('点击', M.dailySeries(source.days, 'mouseClicks', { ...period, appId: app.id }), '#dc8055')], {
      plugins: { legend: { display: true }, tooltip: { callbacks: { title: (items) => dateText(items[0]?.label) } } },
      scales: {
        x: { grid: { display: false }, ticks: { maxTicksLimit: 8, maxRotation: 0, callback(value) { return formatTick(this.getLabelForValue(value)); } } },
        y: { beginAtZero: true, ticks: { precision: 0 } }
      }
    });
    const days = ctx.keyRows(period, app.id, 'ks-app-period', renderAppDetail);
    const keys = M.appKeyTotals(days, app.id);
    H.render(el('ks-app-heatmap'), keys.primaryKeyCounts ?? keys.keyPressCounts, { onSelect: (key) => openKey(key, 'heat', app.id) });
    keyRankingView.renderKeyTable(M.keyRanking(keys.keyPressCounts, positions), el('ks-app-keys'), '', 'all', app.id);
  }

  function openApp(id) {
    ctx.state.selectedApp = id;
    appsView.markSelection();
    el('ks-app-dialog').showModal();
    renderAppDetail();
  }

  function renderKeyDetail() {
    const { state, source, summary, period, heatState, heatReport, today } = ctx;
    if (!el('ks-key-dialog').open || !state.selectedKey) return;
    const { key, mode, appId, heatContext, layoutId } = state.selectedKey;
    const detailPeriod = heatContext ? heatReport.period : period;
    const trendPeriod = M.keyTrendWindow(source.days, detailPeriod);
    const detailDays = ctx.keyRows(trendPeriod, appId, 'ks-key-trend-heading', renderKeyDetail);
    const keys = !heatContext && appId
      ? M.appKeyTotals(detailDays.filter(day => day.date >= period.start && day.date <= period.end), appId)
      : summary;
    const eventCounts = heatContext ? heatReport.events : keys.keyPressCounts;
    const counts = mode === 'heat' ? (heatContext ? heatReport.counts : keys.primaryKeyCounts ?? eventCounts) : eventCounts;
    const position = mode === 'heat' ? positions.positionInfo(key, positions.primaryKeyCounts(counts), layoutId) : null;
    const average = heatContext && heatState.mode === 'average';
    const parts = mode === 'heat' ? positions.keyBreakdown(eventCounts || {}, key, layoutId) : M.eventLabelParts(counts, key);
    const partTotal = parts.reduce((s, r) => s + r.count, 0), body = el('ks-key-breakdown');
    const total = counts === null ? null : mode === 'heat' ? positions.positionTotal(counts, key, layoutId) : partTotal;
    body.replaceChildren();
    el('ks-key-title').textContent = position ? position.name : label(key);
    const scope = heatContext ? keyRankingView.heatPeriodText() : ctx.periodText();
    const appName = heatContext ? keyRankingView.heatAppName() : appId ? summary.appStats[appId]?.displayName || appId : '所有应用';
    el('ks-key-caption').textContent = `${scope} · ${appName} · ${counts === null ? '按键明细未完整获取' : average ? `日均 ${number(total)} 次/日 · ${number(heatReport.sampleDays)} 个样本日` : `${number(total)} 次${mode === 'heat' ? '按下' : '事件'}`}`;
    body.closest('table').tHead.rows[0].cells[1].textContent = average ? '日均次数' : '次数';
    if (position?.sourceKeys) el('ks-key-caption').textContent += ` · ${position.sourceKeys.join(' + ')}`;
    if (position?.estimated || position?.measured) el('ks-key-caption').textContent += ' · ' + positions.positionSummary(position, number);
    if (mode === 'heat' && counts !== null && eventCounts !== null && Math.abs(total - partTotal) > Math.max(1, total) * 1e-10) {
      el('ks-key-caption').textContent += ' · 主键计数与事件构成不一致，热度与趋势沿用已保存的主键计数';
    }
    const keyNote = (position || positions.positionInfo(positions.eventKeys(key)[0], undefined, 'standard108')).note;
    if (keyNote) el('ks-key-caption').textContent += '。' + keyNote;
    if (mode === 'heat' && ['Left', 'Right', 'Up', 'Down'].includes(key)) {
      el('ks-key-caption').textContent += ' ' + keyboardBasis(source.days, detailPeriod, !!appId);
    }
    const related = el('ks-fn2-media');
    if (related) {
      related.hidden = mode !== 'heat' || key !== 'Fn2Tap' || !positions.mediaKeys().some(m => m.chord);
      if (!related.hidden) {
        const media = positions.primaryKeyCounts(eventCounts);
        el('ks-fn2-readout').textContent = positions.mediaKeys().filter(item => item.chord).map((item) => item.chord + '（' + item.action + '） ' + (eventCounts === null ? '—' : number(media[item.source] || 0) + (average ? ' 次/日' : ' 次'))).join(' · ');
      }
    }
    for (const part of parts) {
      const row = body.insertRow();
      row.insertCell().textContent = mode === 'heat' && layoutId === 'standard108' ? positions.eventName(part.label) : label(part.label);
      row.insertCell().textContent = number(part.count);
    }
    if (!parts.length) {
      const cell = body.insertRow().insertCell();
      cell.colSpan = 2;
      cell.textContent = eventCounts === null ? '此范围没有可用的事件标签明细。' : '此键在所选范围没有记录。';
    }
    const rows = mode === 'label'
      ? M.keyHistory(detailDays, key, { ...trendPeriod, appId: appId || undefined })
      : M.keyPositionHistory(detailDays, key, { ...trendPeriod, layoutId, appId: appId || undefined }, positions);
    const singleDay = detailPeriod.start === detailPeriod.end, observed = rows.filter((row) => row.known).length;
    el('ks-key-trend-heading').textContent = singleDay ? '近期每日次数' : '每日次数';
    el('ks-key-trend-note').textContent = rows.length
      ? `${dateText(trendPeriod.start)} — ${dateText(trendPeriod.end)} · ${number(observed)} 天有记录${singleDay ? ' · 截至所选日，最多展示近 7 天' : ''}${trendPeriod.end === today ? ' · 今日尚未结束' : ''}。${average ? '图中显示每天次数；上方与构成标签显示日均。' : '下方构成标签仍对应所选范围。'}${position && Object.hasOwn(position, 'historical') ? ' ' + positions.backspaceRule() : ''}`
      : '此范围暂无每日记录。';
    ctx.drawChart('ks-key-trend', 'bar', rows.map((r) => r.date), [lineDataset(mode === 'heat' ? '按下次数' : '按键事件', rows)], {
      plugins: { legend: { display: false }, tooltip: { callbacks: { title: (items) => dateText(items[0]?.label) } } },
      scales: {
        x: { grid: { display: false }, ticks: { maxTicksLimit: 8, maxRotation: 0, callback(value) { return formatTick(this.getLabelForValue(value)); } } },
        y: { beginAtZero: true, ticks: { precision: 0 } }
      }
    });
  }

  function openKey(key, mode, appId, heatContext = false) {
    ctx.state.selectedKey = { key, mode, appId, heatContext, layoutId: H.activeLayout(document) };
    if (!el('ks-key-dialog').open) el('ks-key-dialog').showModal();
    renderKeyDetail();
  }

  ctx.openKey = openKey;
  ctx.openApp = openApp;
  ctx.updateHeatKey = renderKeyDetail;

  function updateReport() {
    const { source, state, period } = ctx;
    const sameDay = period.start === period.end;
    const rows = details.read(period, '', 'ks-period', () => {
      if (ctx.visible) {
        updateReport();
        scheduleSections();
      }
    }, sameDay);
    if (summaryDays !== source.days || ctx.selectedDays.length !== rows.length ||
        rows.some((row, index) => row !== ctx.selectedDays[index])) {
      ctx.selectedDays = rows;
      ctx.summary = M.summarize(rows, source.days);
      summaryDays = source.days;
    }
    window.keyStatsReportState = { state: { ...state }, summary: ctx.summary, period, days: ctx.selectedDays };
  }

  function render() {
    if (!ctx.visible) return;
    cancelAnimationFrame(scheduled);
    scheduled = 0;
    const { source, state, today } = ctx;
    if (source.days !== applicationDays) {
      ctx.applications = M.rankedApplications(source.days);
      applicationDays = source.days;
    }
    ctx.period = M.bounds(source.days, state.scope, today, state.date || today);
    updateReport();
    setDateInput(el('ks-date'), state.date || today);
    el('ks-date').max = today;
    el('ks-date').min = source.days?.[0]?.date || today;
    el('ks-prev').disabled = (state.scope === 'day' ? (state.date || today) : today) <= (source.days?.[0]?.date || today);
    el('ks-next').disabled = ctx.period.end >= today;
    el('ks-scope').value = state.scope;
    const status = el('keyboard-status');
    status.dataset.status = source.status || 'error';
    status.textContent = source.status === 'ok' ? '已获取' : source.status === 'stale' ? '保留上次数据' : '尚未获取';
    const basis = keyboardBasis(source.days, ctx.period);
    const diagnosticDays = ctx.selectedDays.filter(day => day.directVersion === 1);
    const hasDiagnostics = diagnosticDays.length && diagnosticDays.every(day =>
      Number.isSafeInteger(day.repeatKeyDowns) && Number.isSafeInteger(day.injectedKeyDowns));
    const excluded = hasDiagnostics
      ? '直采时段另计长按连发 ' + number(diagnosticDays.reduce((sum, day) => sum + day.repeatKeyDowns, 0))
        + ' 次、模拟按下 ' + number(diagnosticDays.reduce((sum, day) => sum + day.injectedKeyDowns, 0)) + ' 次。'
      : '';
    el('ks-key-source').textContent = basis + excluded;
    el('ks-count-examples')?.toggleAttribute('hidden', diagnosticDays.length === 0);
    const warning = [source.error, source.legacyWarning, source.displaySettingsError, source.archiveWarning].filter(Boolean).join(' ');
    el('keyboard-message').textContent = warning;
    el('keyboard-message').hidden = !warning;
    el('keyboard-imported').textContent = `最近获取 ${ctx.formattedTime(source.lastSuccessAt)}`;
    el('keyboard-saved').textContent = `来源保存 ${ctx.formattedTime(source.sourceUpdatedAt)}`;
    el('ks-period').textContent = `${ctx.periodText()} · ${number(ctx.selectedDays.length)} 天有记录${ctx.period.end === today ? ' · 包含尚未结束的今天' : ''}`;
    for (const key of ['keyPresses', 'mouseClicks', 'scrollDistance', 'peakKPS', 'peakCPS']) {
      el(`ks-${key}`).textContent = number(ctx.summary[key]);
    }
    el('ks-mouseDistance').textContent = M.formatDistance(ctx.summary.mouseDistance, ctx.settings());
    el('ks-distance-unit').value = ctx.settings().mouseDistanceUnit;
    const filter = el('ks-rank-app-filter');
    filter.replaceChildren(new Option('所有应用', ''));
    for (const app of M.apps(ctx.summary, 'keyPresses')) filter.add(new Option(app.displayName, app.id));
    if (!ctx.summary.appStats[state.appFilter]) state.appFilter = '';
    filter.value = state.appFilter;
    keyRankingView.renderHeatmap();
    for (const id of sections.keys()) dirtySections.add(id);
    const linked = location.hash.slice(1);
    if (sections.has(linked)) drawThrough(el(linked));
    drawVisibleSections();
    scheduleSections();
    if (el('ks-app-dialog').open && state.selectedApp) renderAppDetail();
    if (el('ks-key-dialog').open && !state.selectedKey?.heatContext) renderKeyDetail();
  }

  function changeScope() {
    const { state, today } = ctx;
    const day = state.scope === 'day' ? state.date || today : state.scope === 'today' ? today : null;
    ctx.rememberDay(day);
    render();
  }
  ctx.rememberDay = day => {
    if (history.state?.observationDay && history.state.observationDay !== day) {
      navigateDay?.(location.hash.slice(1), day, 'replace');
    }
  };

  function shiftDay(amount) {
    const { state, source, today } = ctx;
    const date = new Date(`${state.scope === 'day' ? (state.date || today) : today}T12:00:00Z`);
    date.setUTCDate(date.getUTCDate() + amount);
    state.date = date.toISOString().slice(0, 10);
    if (state.date > today) state.date = today;
    const first = source.days?.[0]?.date || today;
    if (state.date < first) state.date = first;
    state.scope = 'day';
    changeScope();
  }

  el('ks-scope').addEventListener('change', (event) => { ctx.state.scope = event.target.value; changeScope(); });
  el('ks-date').addEventListener('change', (event) => {
    if (event.target.value && event.target.validity.valid) {
      ctx.state.date = event.target.value;
      ctx.state.scope = 'day';
      changeScope();
    }
  });
  el('ks-prev').addEventListener('click', () => shiftDay(-1));
  el('ks-next').addEventListener('click', () => shiftDay(1));
  el('ks-today').addEventListener('click', () => { ctx.state.scope = 'today'; ctx.state.date = ''; changeScope(); });
  for (const [id, key] of [['ks-trend-range', 'trendRange'], ['ks-trend-metric', 'trendMetric'], ['ks-trend-style', 'trendStyle']]) {
    el(id).addEventListener('change', (event) => { ctx.state[key] = event.target.value; renderTrend(); });
  }
  el('ks-distance-unit').addEventListener('change', (event) => { ctx.state.distanceUnit = event.target.value; render(); });

  for (const name of ['app', 'key']) {
    const dialog = el(`ks-${name}-dialog`);
    dialog.addEventListener('close', () => {
      if (!dialog.open) details.cancel(name === 'app' ? 'ks-app-period' : 'ks-key-trend-heading');
    });
    el(`ks-${name}-close`).addEventListener('click', () => dialog.close());
    dialog.addEventListener('click', (event) => {
      if (event.target === dialog) {
        const rect = dialog.getBoundingClientRect();
        if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) dialog.close();
      }
    });
  }

  on(EVENTS.TAB_CHANGE, (event) => {
    if (event.detail !== 'keyboard') {
      ctx.visible = false;
      for (const id of ['ks-app-dialog', 'ks-key-dialog']) if (el(id).open) el(id).close();
    }
  });
  on(EVENTS.THEME_CHANGE, () => {
    if (ctx.visible) render();
  });

  return {
    state: ctx.state,
    update(value, date, isVisible, scoped = false) {
      const changed = currentSource !== value || currentIcons !== value?.appIcons ||
        ctx.today !== date || ctx.visible !== Boolean(isVisible) || ctx.scoped !== scoped;
      currentSource = value;
      currentIcons = value?.appIcons;
      ctx.source = { days: [], ...value };
      ctx.scoped = scoped;
      details.reset(ctx.source.days, scoped && Boolean(loadKeyboardDays));
      updateAppIcons(ctx.source.appIcons);
      ctx.today = date;
      ctx.visible = Boolean(isVisible);
      if (changed && ctx.visible && !scheduled) scheduled = requestAnimationFrame(() => { scheduled = 0; panel(render); });
    },
    openDay(date, section = 'keyboard-overview', { key = null, appId = null } = {}) {
      if (!validDate(date) || date > ctx.today) return false;
      for (const id of ['ks-app-dialog', 'ks-key-dialog']) if (el(id).open) el(id).close();
      ctx.state.scope = 'day';
      ctx.state.date = date;
      ctx.state.appFilter = '';
      ctx.state.selectedKey = null;
      ctx.state.selectedApp = null;
      ctx.heatState.mode = 'day';
      ctx.heatState.date = date;
      ctx.heatState.appId = '';
      if (navigateDay) navigateDay(section, date);
      else navigate?.(section);
      render();
      if (key) openKey(key, 'heat', '', true);
      else if (appId && ctx.summary.appStats[appId]) openApp(appId);
      return true;
    }
  };
}
