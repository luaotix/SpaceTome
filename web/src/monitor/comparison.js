import { request } from '../core/api.ts';
import { charts } from '../core/resources.ts';
import { renderChart } from '../shared/chart.ts';
import { formatDate, shiftDate } from '../shared/dates.js';
import { node, el } from '../shared/dom.js';
import { EVENTS, on } from '../shared/events.js';
import { number } from '../shared/format.js';
import { getChartTokens } from '../shared/theme.js';
import { bytes, median } from './model.js';

const get = key => el('mon-' + key);

export function pairDays(days, inputs, today, range, x, y) {
  const byDate = new Map(days.map(r => [r.date, r]));
  const first = range ? shiftDate(today, -range) : '';
  return inputs.flatMap(r => {
    const day = byDate.get(r.date);
    if (r.date < first || r.date >= today || r[x] == null || day?.up == null || day?.down == null) return [];
    return [{ date: r.date, x: r[x], y: y === 'total' ? day.up + day.down : day[y] }];
  });
}
export function createComparison(openDay) {
  const section = el('monitor-compare'), canvas = get('scatter');
  let active = false, loaded = '', loading = null, rows = [], today = '', inputs = [], chosen = false;
  function draw() {
    if (!loaded || section.hidden || el('panel-monitor').hidden) return;
    const field = get('x').value, value = get('y').value;
    const x = get('x').selectedOptions[0].textContent, y = get('y').selectedOptions[0].textContent;
    const points = pairDays(rows, inputs, today, +get('range').value, field, value);
    const info = get('summary');
    get('match').hidden = !points.length;
    if (!points.length) {
      info.textContent = '所选范围没有同时记录流量和' + x + '的日期。可换一个指标或扩大日期范围。';
      return;
    }
    const unit = field === 'keys' ? ' 次' : ' 字';
    const split = median(points.map(p => p.x));
    const low = points.filter(p => p.x <= split), high = points.filter(p => p.x > split);
    const summary = '已匹配 ' + number(points.length) + ' 天，排除今天和缺少任一记录的日期。';
    info.textContent = low.length >= 3 && high.length >= 3 ? summary + '按' + x + '中位数 ' + number(split, 1) + unit +
      ' 分组，较高组的' + y + '中位数为 ' + bytes(median(high.map(p => p.y))) +
      '，其余日期为 ' + bytes(median(low.map(p => p.y))) + '。' : summary;
    const top = [...points].sort((a,b) => b.y - a.y || b.date.localeCompare(a.date)).slice(0,5);
    const table = get('outliers');
    const head = node('div', undefined, 'mon-rank mon-columns');
    head.append(node('span', '日期'), node('span', x), node('span', y));
    table.replaceChildren(node('h3', y + '最高的日期'), head, ...top.map(p => {
      const b = node('button', undefined, 'mon-rank');
      b.type = 'button';
      b.append(node('span',formatDate(p.date)), node('span',number(p.x)), node('b',bytes(p.y)));
      b.onclick = () => openDay(p.date);
      return b;
    }));
    canvas.parentElement.hidden = !globalThis.Chart;
    if (!globalThis.Chart) return;
    const colors = getChartTokens();
    const axis = title => ({
      beginAtZero: true,
      grid: { color: colors.grid },
      ticks: { color: colors.mutedInk, maxTicksLimit: 6, precision: 0 },
      title: { display: true, text: title, color: colors.mutedInk }
    });
    const vertical = axis(y);
    vertical.ticks.callback = n => bytes(n);
    renderChart(canvas, {
      type: 'scatter',
      data: { labels: [], datasets: [{ data: points, label: y, pointRadius: points.length > 300 ? 3 : 4,
        pointHitRadius: 5, pointHoverRadius: 6, backgroundColor: colors.primary + '88', borderWidth: 0 }] },
      options: {
        maintainAspectRatio: false, responsive: true, animation: false,
        onClick: (_, hit) => { if (hit.length) openDay(points[hit[0].index].date); },
        onHover: (_, hit) => { canvas.style.cursor = hit.length ? 'pointer' : 'default'; },
        scales: { x: axis(x), y: vertical },
        plugins: { legend: { display: false }, tooltip: { displayColors: false, callbacks: {
          title: items => formatDate(items[0].raw.date),
          label: ctx => x + ' ' + number(ctx.raw.x) + unit + '  ·  ' + y + ' ' + bytes(ctx.raw.y)
        } } }
      }
    });
  }
  async function refresh() {
    if (!today || !active || section.hidden || loading || loaded === today) return;
    const task = loading = new AbortController();
    const day = today;
    try {
      const [res] = await Promise.all([request('/api/activity/monitor/compare', {signal: task.signal}), charts()]);
      if (!res.ok) throw Error(String(res.status));
      const data = await res.json();
      if (task.signal.aborted) return;
      inputs = data;
      loaded = day;
      if (!chosen && !data.some(d => d.keys != null) && data.some(d => d.chars != null)) get('x').value = 'chars';
      draw();
    } catch (error) {
      if (!task.signal.aborted) {
        get('summary').textContent = '暂时无法读取按天对照，请刷新后重试。';
        console.warn('输入活动对照不可用', error);
      }
    } finally {
      if (task === loading) loading = null;
    }
  }
  const observer = new IntersectionObserver(([entry]) => {
    active = entry.isIntersecting;
    if (active) { draw(); refresh(); }
  }, { rootMargin: '220px' });
  observer.observe(section);
  on(EVENTS.THEME_CHANGE, draw);
  for (const id of ['x','y','range']) get(id).onchange = () => { chosen = true; draw(); };
  return {
    update(days, day) { rows = days; today = day; refresh(); },
    invalidate() { loading?.abort(); loading = null; loaded = ''; }
  };
}
