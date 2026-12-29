import { formatDate, shiftDate, weekStart } from '../shared/dates.js';
import { adjacentMonth } from './model.js';

const pad = n => String(n).padStart(2, '0');
export function appRange(day, unit) {
  if (unit === 'day') return { start: day, end: day, label: formatDate(day) };
  if (unit === 'week') {
    const start = weekStart(day), end = shiftDate(start, 6);
    return { start, end, label: formatDate(start) + ' 至 ' + formatDate(end) };
  }
  const yr = day.slice(0, 4);
  if (unit === 'year') return { start: yr + '-01-01', end: yr + '-12-31', label: yr + '年' };
  const q = Math.floor((Number(day.slice(5, 7)) - 1) / 3);
  const quarter = unit === 'quarter';
  const first = quarter ? yr + '-' + pad(q * 3 + 1) : day.slice(0, 7);
  const last = quarter ? yr + '-' + pad(q * 3 + 3) : first;
  return { start: first + '-01', end: shiftDate(adjacentMonth(last, 1) + '-01', -1),
    label: quarter ? yr + '年第' + (q + 1) + '季度' : formatDate(first) };
}

// Hours for a single day, days for a week/month and calendar months for
// quarters/years. Keep missing coverage distinct from an observed zero.
export function series(result, unit) {
  const hours = unit === 'day';
  const months = unit === 'quarter' || unit === 'year';
  const key = k => months ? k.slice(0, 7) : k;
  const buckets = new Map();
  const add = id => buckets.set(id, { id, ms: 0, apps: new Map(),
    label: hours ? Number(id) + ' 时' : formatDate(id),
    tick: hours ? id : months ? Number(id.slice(-2)) + '月' : Number(id.slice(-2)) + '日' });
  if (hours) for (let i = 0; i < 24; i++) add(pad(i));
  else for (let d = result.start; d <= result.end; d = shiftDate(d, 1)) {
    if (!buckets.has(key(d))) add(key(d));
  }
  for (const [k, ms] of result.coverage) buckets.get(key(k)).ms += ms;
  const totals = new Map();
  for (const row of result.items) {
    for (const group of [buckets.get(key(row.bucket)).apps, totals]) {
      if (!group.has(row.id)) group.set(row.id, { name: row.name, id: row.id, relay: row.relay, up: 0, down: 0, total: 0 });
      const app = group.get(row.id);
      app.up += row.up;
      app.down += row.down;
      app.total += row.up + row.down;
    }
  }
  return { buckets, totals };
}
export function rank(rows, relay, sort) {
  return [...rows.values()].filter(r => r.relay === relay)
    .sort((a,b) => b[sort] - a[sort] || b.total - a.total || a.name.localeCompare(b.name, 'zh-CN') || a.id.localeCompare(b.id));
}
