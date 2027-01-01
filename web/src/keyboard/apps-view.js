/* Application scatter chart, ranking table and cached app icon collection trigger. */
import { el, node } from '../shared/dom.js';
import { createAppIcon } from '../shared/icons.js';
import { CountScale, mountAppComparisonScale } from '../shared/scale.js';
import { scatter } from '../shared/charts.js';
import * as M from './keystats-model.js';
import { number } from './keyboard-state.js';

export function createAppsView(ctx, { refreshIcons } = {}) {
  function markSelection() {
    const selected = ctx.state.selectedApp;
    for (const item of document.querySelectorAll('#ks-app-map .lf-mark, #ks-apps-body tr')) {
      item.classList.toggle('is-current-app', !!selected && item.dataset.appId === selected);
    }
  }

  function renderApps() {
    const { summary, state, source } = ctx;
    const apps = M.apps(summary, state.appSort, el('ks-app-search').value);
    const all = M.apps(summary, state.appSort);
    const complete = apps.filter((a) => Number.isFinite(a.keyPresses) && Number.isFinite(a.mouseClicks));
    const points = complete.slice(0, 20).map((a) => ({ id: a.id, name: a.displayName, x: a.keyPresses, y: a.mouseClicks, scroll: a.scrollDistance }));
    el('ks-app-map-caption').textContent = `按键击与点击比较应用 · ${ctx.periodText()} · ${number(points.length)} / ${number(apps.length)} 个应用${complete.length > 20 ? ' · 按当前排序显示前 20 个' : ''}${complete.length < apps.length ? ' · 未绘制缺少键击或点击明细的应用' : ''}`;
    const appScale = mountAppComparisonScale(el('ks-app-map').parentElement, renderApps);
    scatter(el('ks-app-map'), points, {
      scale: appScale,
      inspect: (point) => {
        el('ks-app-map-readout').textContent = point ? `${point.name}　键击 ${number(point.x)} 次 · 点击 ${number(point.y)} 次 · 滚轮 ${number(point.scroll)} 刻度` : '横向看键盘、纵向看鼠标；悬停或用方向键查看，点击打开应用详情。';
        [...el('ks-apps-body').rows].forEach((row) => row.classList.toggle('chart-selected', !!point && row.dataset.appId === point.id));
      },
      pick: (point) => { if (point) ctx.openApp(point.id); }
    });
    el('ks-app-map').querySelectorAll('.lf-mark').forEach((mark, index) => { mark.dataset.appId = points[index].id; });
    const cached = Object.values(source.appIcons || {}).filter((item) => item?.status === 'ready').length;
    if (!el('ks-icons-add').disabled) el('ks-icon-cache-note').textContent = `已缓存 ${number(cached)} 个应用图标 · 手动从 Sources/Icons 补充未缓存图标`;
    const max = Object.fromEntries(['keyPresses', 'mouseClicks', 'scrollDistance'].map((k) => [k, Math.max(0, ...all.map((a) => a[k] || 0))]));
    const body = el('ks-apps-body');
    body.replaceChildren();
    for (const app of apps) {
      const row = body.insertRow();
      row.dataset.appId = app.id;
      const name = node('button', undefined, 'ks-app-link');
      name.append(createAppIcon(app), node('span', app.displayName, 'ks-app-label'));
      name.type = 'button';
      name.title = app.displayName + ' · ' + app.appName;
      name.addEventListener('click', () => ctx.openApp(app.id));
      row.insertCell().append(name);
      for (const key of ['keyPresses', 'mouseClicks', 'scrollDistance']) {
        const cell = row.insertCell(), value = node('span', number(app[key]), 'ks-cell-value'), bar = node('span', undefined, 'ks-cell-bar');
        const ratio = CountScale.ratio(app[key], max[key], appScale) || 0;
        bar.style.width = `${ratio * 100}%`;
        bar.style.setProperty('--bar-ratio', String(ratio));
        bar.setAttribute('aria-hidden', 'true');
        cell.append(bar, value);
      }
      const open = node('button', '详情', 'quiet-button');
      open.type = 'button';
      open.addEventListener('click', () => ctx.openApp(app.id));
      row.insertCell().append(open);
    }
    if (!apps.length) {
      const cell = body.insertRow().insertCell();
      cell.colSpan = 5;
      cell.className = 'ks-empty';
      cell.textContent = el('ks-app-search').value ? '没有匹配的应用。' : '所选范围没有应用记录。';
    }
    markSelection();
    const appTotal = (field) => (all.length && all.every((app) => Number.isFinite(app[field])) ? all.reduce((total, app) => total + app[field], 0) : null);
    el('ks-app-count').textContent = `${ctx.periodText()} · ${number(apps.length)} / ${number(all.length)} 个应用 · 应用合计 ${number(appTotal('keyPresses'))} 次键击 / ${number(appTotal('mouseClicks'))} 次点击 / ${number(appTotal('scrollDistance'))} 刻度；退格已按应用去重，数量条${appScale === 'log' ? '按对数增强，' : '按原值比例，'}各列分别比较。`;
    document.querySelectorAll('[data-ks-sort]').forEach((button) => { button.setAttribute('aria-pressed', String(button.dataset.ksSort === state.appSort)); });
  }

  el('ks-icons-add').addEventListener('click', async () => {
    const button = el('ks-icons-add'), note = el('ks-icon-cache-note');
    if (button.disabled) return;
    if (location.protocol !== 'http:') {
      note.textContent = '请在本地在线统计页补充图标。';
      return;
    }
    const before = Object.values(ctx.source.appIcons || {}).filter((item) => item?.status === 'ready').length;
    button.disabled = true;
    button.setAttribute('aria-busy', 'true');
    button.textContent = '正在收录…';
    note.textContent = '正在收录未缓存的应用，已有图标保持不变。';
    try {
      await refreshIcons?.();
      const after = Object.values(ctx.source.appIcons || {}).filter((item) => item?.status === 'ready').length;
      note.textContent = `本次新增 ${number(Math.max(0, after - before))} 个图标，共 ${number(after)} 个 · 未找到的应用保留名称缩写`;
    } catch {
      note.textContent = '本次未能完成，已有图标已保留。';
    } finally {
      button.disabled = false;
      button.removeAttribute('aria-busy');
      button.textContent = '补充新应用图标';
    }
  });
  el('ks-app-search').addEventListener('input', renderApps);
  el('ks-app-sort').addEventListener('change', (event) => { ctx.state.appSort = event.target.value; renderApps(); });
  document.querySelectorAll('[data-ks-sort]').forEach((button) => button.addEventListener('click', () => {
    ctx.state.appSort = button.dataset.ksSort;
    el('ks-app-sort').value = ctx.state.appSort;
    renderApps();
  }));

  return { renderApps, markSelection };
}
