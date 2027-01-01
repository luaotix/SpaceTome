/* Keyboard heatmap, top-key ranking, category composition and key table. */
import { el, node } from '../shared/dom.js';
import { formatDate as dateText, setDateInput } from '../shared/dates.js';
import { StatsTheme } from '../shared/theme.js';
import * as M from './keystats-model.js';
import * as H from './keyboard-heatmap-view.js';
import * as positions from './key-positions.js';
import { number, keyboardBasis, rankPercent, label, moveRankFocus } from './keyboard-state.js';

export function createKeyRankingView(ctx) {
  const rankTones = {
    character: '--chart-1',
    editing: '--chart-2',
    navigation: '--chart-3',
    modifier: '--chart-4',
    function: '--chart-5',
    other: '--chart-neutral'
  };
  let rankLimit = 10;

  function renderKeyTable(profile, body, query = '', mode = 'all', appId = ctx.state.appFilter) {
    body.replaceChildren();
    const search = query.trim().toLocaleLowerCase();
    const rows = profile.items.filter(({ key, sourceLabels }) => {
      const combo = key.replaceAll('Num+', 'NumPlus').includes('+') || positions.mediaForKey(positions.eventKeys(key)[0]);
      return (!search || [key, label(key), ...sourceLabels].some(name => name.toLocaleLowerCase().includes(search)))
        && (mode === 'all' || (mode === 'combo' ? combo : !combo));
    });
    for (const { key, count, share } of rows) {
      const tr = body.insertRow(), button = node('button', label(key), 'ks-key-link');
      button.type = 'button';
      button.addEventListener('click', () => ctx.openKey(key, 'label', appId));
      tr.insertCell().append(button);
      tr.insertCell().textContent = number(count);
      if (body.id === 'ks-keys-body') tr.insertCell().textContent = rankPercent(share);
    }
    if (!rows.length) {
      const td = body.insertRow().insertCell();
      td.colSpan = body.id === 'ks-keys-body' ? 3 : 2;
      td.className = 'ks-empty';
      td.textContent = !profile.known ? '此范围的按键明细未完整获取。' : search ? '没有匹配的按键标签。' : '此范围没有按键记录。';
    }
    return rows.length;
  }

  function heatPeriodText() {
    const { start, end } = ctx.heatReport.period;
    if (start > end) return '暂无已结束记录';
    const dates = start === end ? dateText(start) : `${dateText(start)} — ${dateText(end)}`;
    return `${{ today: '今日', all: '总计', average: '日均', day: '指定日期' }[ctx.heatState.mode]} · ${dates}`;
  }

  function heatAppName() {
    return ctx.heatState.appId ? ctx.applications.find((a) => a.id === ctx.heatState.appId)?.displayName || ctx.heatState.appId : '所有应用';
  }

  function renderHeatmap() {
    const { source, today, heatState } = ctx;
    if (heatState.appId && !ctx.applications.some((a) => a.id === heatState.appId)) heatState.appId = '';
    const filter = el('ks-app-filter');
    filter.replaceChildren(new Option('所有应用', ''));
    for (const app of ctx.applications) filter.add(new Option(app.displayName, app.id));
    filter.value = heatState.appId;
    const span = M.bounds(source.days, heatState.mode === 'average' ? 'all' : heatState.mode, today, heatState.date || today);
    const days = ctx.keyRows(span, heatState.appId, 'ks-key-scope', renderHeatmap);
    ctx.heatReport = M.heatmapProfile(days, { ...heatState, date: heatState.date || today, today });
    document.querySelectorAll('[data-heat-mode]').forEach((button) => button.setAttribute('aria-pressed', String(button.dataset.heatMode === heatState.mode)));
    el('ks-heat-date-controls').hidden = heatState.mode !== 'day';
    const date = el('ks-heat-date');
    setDateInput(date, heatState.date || today);
    date.min = source.days?.[0]?.date || today;
    date.max = today;
    el('ks-heat-prev').disabled = date.value <= date.min;
    el('ks-heat-next').disabled = date.value >= today;
    const average = heatState.mode === 'average';
    const scopeText = `${heatPeriodText()} · ${heatAppName()} · `;
    H.render(el('ks-heatmap'), ctx.heatReport.counts, {
      average,
      onSelect: (key) => ctx.openKey(key, 'heat', heatState.appId, true),
      onRender: (heatmap) => {
        el('ks-key-scope').textContent = scopeText + (ctx.heatReport.counts === null ? '没有可用的按键明细' : `${number(ctx.heatReport.total)} ${average ? '次/日' : '次按下'} · ${number(ctx.heatReport.sampleDays)} 个${average ? '已结束样本日' : '有记录日期'} · ${number(heatmap.activeKeys)} 个活跃键位`);
      }
    });
    const averaging = average
      ? (ctx.heatReport.sampleDays ? `日均按 ${number(ctx.heatReport.sampleDays)} 个已结束且有明细的日期计算，包含零值，排除缺失和今天。` : '日均需要至少一个已结束且有明细的日期。')
      : ctx.heatReport.includesToday ? '包含尚未结束的今天。' : '';
    el('ks-heatmap-note').textContent = averaging + keyboardBasis(source.days, ctx.heatReport.period, !!heatState.appId) + ' 点击键位查看同一范围的构成和每日变化。';
    window.keyHeatmapReportState = { state: { ...heatState }, report: ctx.heatReport };
    if (ctx.state.selectedKey?.heatContext) ctx.updateHeatKey();
  }

  function highlightRank(category) {
    for (const item of el('ks-rank-list').querySelectorAll('[data-rank-category]')) item.classList.toggle('is-related', item.dataset.rankCategory === category);
    for (const item of el('ks-rank-categories').querySelectorAll('[data-rank-category]')) item.classList.toggle('is-related', item.dataset.rankCategory === category);
  }

  function renderKeys() {
    const { state, summary } = ctx;
    const counts = state.appFilter
      ? M.appKeyTotals(ctx.keyRows(ctx.period, state.appFilter, 'ks-rank-scope', renderKeys), state.appFilter).keyPressCounts
      : summary.keyPressCounts;
    if (!state.appFilter) ctx.cancelDetail('ks-rank-scope');
    const profile = M.keyRanking(counts, positions);
    const top = profile.items.slice(0, rankLimit), total = profile.total;
    const tone = (category) => StatsTheme.color(rankTones[category]);
    const categories = new Map(profile.categories.map((group) => [group.id, group]));
    const known = profile.known, hasData = profile.items.length > 0;
    el('ks-rank-scope').textContent = `${ctx.periodText()} · ${state.appFilter ? summary.appStats[state.appFilter]?.displayName : '所有应用'} · ` + (known ? `${number(total)} 次已记录标签事件` : '按键明细未完整获取');
    el('ks-rank-summary').textContent = hasData ? `前 ${number(top.length)} 项覆盖 ${rankPercent(top.reduce((s, item) => s + item.count, 0) / total)} · 共 ${number(profile.items.length)} 种标签` : (known ? '此范围没有按键事件' : '此范围的按键明细未完整获取');
    const root = el('ks-rank-list');
    root.replaceChildren();
    el('ks-rank-axis').hidden = !hasData;
    el('ks-rank-half').textContent = hasData ? number(profile.max / 2) : '—';
    el('ks-rank-max').textContent = hasData ? number(profile.max) : '—';
    for (const item of top) {
      const entry = node('li', undefined, 'kr-entry'), button = node('button', undefined, 'kr-row');
      button.type = 'button';
      button.dataset.rankKey = item.key;
      button.dataset.rankCategory = item.category;
      button.dataset.rank = item.rank;
      button.style.setProperty('--rank-tone', tone(item.category));
      button.style.setProperty('--rank-ratio', String(item.ratio));
      const group = categories.get(item.category), name = label(item.key);
      button.setAttribute('aria-label', `第 ${item.rank} 名，${name}，${number(item.count)} 次，占已记录标签 ${rankPercent(item.share)}，${group.label}，打开详情`);
      const index = node('span', String(item.rank).padStart(2, '0'), 'kr-number');
      index.setAttribute('aria-hidden', 'true');
      const identity = node('span', undefined, 'kr-identity'), cap = node('span', name, 'kr-keycap');
      cap.title = item.key;
      identity.append(cap);
      const track = node('span', undefined, 'kr-track');
      track.setAttribute('aria-hidden', 'true');
      track.append(node('i', undefined, 'kr-stem'), node('i', undefined, 'kr-dot'));
      const value = node('span', number(item.count), 'kr-value'), share = node('span', rankPercent(item.share), 'kr-share');
      button.append(index, identity, track, value, share);
      entry.append(button);
      root.append(entry);
      button.addEventListener('click', () => ctx.openKey(item.key, 'label', state.appFilter));
      for (const evtName of ['pointerenter', 'focus']) button.addEventListener(evtName, () => highlightRank(item.category));
      button.addEventListener('keydown', (event) => moveRankFocus(event, root, '.kr-row'));
    }
    if (!hasData) root.append(node('li', known ? '所选范围暂无按键记录。' : '明细尚未获取，暂不计算排行或占比。', 'kr-empty'));
    const more = el('ks-rank-more');
    more.hidden = profile.items.length <= 10;
    more.textContent = rankLimit === 10 ? '展开前 20 项' : '收起为前 10 项';
    more.setAttribute('aria-expanded', String(rankLimit === 20));
    el('ks-rank-composition').dataset.empty = String(!hasData);
    el('ks-rank-total').textContent = known ? number(total) : '—';
    el('ks-rank-types').textContent = known ? `${number(profile.items.length)} 种事件标签` : '等待按键明细';
    const parts = profile.categories.filter((group) => group.count > 0);
    ctx.drawChart('ks-distribution-chart', 'doughnut', parts.map((group) => group.label), [{
      data: parts.map((group) => group.count),
      backgroundColor: parts.map((group) => tone(group.id)),
      borderColor: StatsTheme.color('--card'),
      borderWidth: 3
    }], {
      cutout: '80%',
      scales: {},
      interaction: { mode: 'nearest', intersect: true },
      plugins: { legend: { display: false }, tooltip: { callbacks: { label: (context) => `${parts[context.dataIndex].label}：${number(context.parsed)} 次 · ${rankPercent(parts[context.dataIndex].share)}` } } }
    });
    const legend = el('ks-rank-categories');
    legend.replaceChildren();
    for (const group of parts) {
      const row = node('li', undefined, 'kr-category');
      row.dataset.rankCategory = group.id;
      row.style.setProperty('--rank-tone', tone(group.id));
      const swatch = node('i');
      swatch.setAttribute('aria-hidden', 'true');
      const name = node('span', undefined, 'kr-category-name');
      name.append(node('span', group.label), node('small', `${number(group.keys.length)} 种标签`));
      const value = node('span', undefined, 'kr-category-value');
      value.append(node('strong', rankPercent(group.share)), node('small', `${number(group.count)} 次`));
      row.append(swatch, name, value);
      legend.append(row);
      row.addEventListener('pointerenter', () => highlightRank(group.id));
    }
    if (!parts.length) legend.append(node('li', known ? '暂无类别构成' : '明细缺失时不显示零占比', 'kr-empty'));
    const count = renderKeyTable(profile, el('ks-keys-body'), el('ks-key-search').value, el('ks-key-mode').value);
    el('ks-key-count').textContent = `显示 ${number(count)} / ${number(profile.items.length)} 种标签；占比以本范围已记录标签的次数合计为分母。`;
  }

  el('ks-app-filter').addEventListener('change', (event) => { ctx.heatState.appId = event.target.value; renderHeatmap(); });
  el('ks-rank-app-filter').addEventListener('change', (event) => { ctx.state.appFilter = event.target.value; renderKeys(); });
  document.querySelectorAll('[data-heat-mode]').forEach((button) => button.addEventListener('click', () => {
    ctx.heatState.mode = button.dataset.heatMode;
    ctx.rememberDay(ctx.heatState.mode === 'day' ? ctx.heatState.date || ctx.today : ctx.heatState.mode === 'today' ? ctx.today : null);
    renderHeatmap();
  }));
  el('ks-heat-date').addEventListener('change', (event) => {
    if (event.target.value && event.target.validity.valid) {
      ctx.heatState.date = event.target.value;
      ctx.rememberDay(ctx.heatState.date);
      renderHeatmap();
    }
  });
  for (const [id, step] of [['ks-heat-prev', -1], ['ks-heat-next', 1]]) {
    el(id).addEventListener('click', () => {
      const date = new Date(`${ctx.heatState.date || ctx.today}T12:00:00Z`);
      date.setUTCDate(date.getUTCDate() + step);
      ctx.heatState.date = date.toISOString().slice(0, 10);
      ctx.rememberDay(ctx.heatState.date);
      renderHeatmap();
    });
  }
  el('ks-rank-more').addEventListener('click', () => { rankLimit = rankLimit === 10 ? 20 : 10; renderKeys(); });
  el('ks-rank-workbench').addEventListener('pointerleave', () => highlightRank(''));
  el('ks-rank-workbench').addEventListener('focusout', (event) => {
    if (!el('ks-rank-workbench').contains(event.relatedTarget)) highlightRank('');
  });
  el('ks-key-search').addEventListener('input', renderKeys);
  el('ks-key-mode').addEventListener('change', renderKeys);

  return { renderKeyTable, renderHeatmap, renderKeys, heatPeriodText, heatAppName };
}
