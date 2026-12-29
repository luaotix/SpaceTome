import { formatDate, shiftDate, weekStart } from '../shared/dates.js';

export const GiB = 1024 ** 3;
export const metricNames = [
  ['upload', '上传速度'], ['download', '下载速度'],
  ['cpu', 'CPU 占用'], ['gpu', '显卡占用'], ['memory', '内存占用'], ['used', '已用内存'],
  ['cpuTemp', 'CPU 温度'], ['gpuTemp', '显卡温度'], ['diskTemp', '硬盘温度'],
];

export function bytes(n) {
  if (!Number.isFinite(n)) return '—';
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  let index = 0;
  while (n >= 1024 && index < units.length - 1) { n /= 1024; index++; }
  const digits = index ? 2 : 0;
  return n.toLocaleString('zh-CN', { minimumFractionDigits: digits, maximumFractionDigits: digits }) + ' ' + units[index];
}

export function measured(kind, n) {
  if (!Number.isFinite(n)) return '—';
  if (kind === 'used') return bytes(n);
  if (kind === 'upload' || kind === 'download') return bytes(n) + '/s';
  return Number(n.toFixed(1)).toLocaleString('zh-CN') + (kind.endsWith('Temp') ? ' °C' : '%');
}

export function duration(ms) {
  if (!ms) return '—';
  const minutes = Math.floor(ms / 60000);
  if (!minutes) return Math.max(1, Math.round(ms / 1000)) + ' 秒';
  return (minutes >= 60 ? Math.floor(minutes / 60).toLocaleString('zh-CN') + ' 小时 ' : '') + minutes % 60 + ' 分';
}

export function weekday(date) {
  return '周' + '日一二三四五六'[new Date(date + 'T12:00:00Z').getUTCDay()];
}

export function combine(rows) {
  let up = 0, down = 0, count = 0;
  for (const r of rows) {
    if (r.up == null || r.down == null) continue;
    up += r.up;
    down += r.down;
    count++;
  }
  return count ? { up, down, count, total: up + down } : { up: null, down: null, count, total: null };
}

export function groupKey(date, unit) {
  if (unit === 'week') return weekStart(date);
  if (unit === 'month') return date.slice(0, 7);
  if (unit === 'year') return date.slice(0, 4);
  if (unit === 'quarter') return date.slice(0, 4) + '年第' + Math.ceil(Number(date.slice(5, 7)) / 3) + '季度';
  return date;
}

function periodLabel(key, unit) {
  if (unit === 'week') {
    const end = shiftDate(key, 6);
    return formatDate(key) + ' 至 ' + (end.slice(0, 4) === key.slice(0, 4) ? formatDate(end).slice(5) : formatDate(end));
  }
  if (unit === 'year') return key + '年';
  return formatDate(key);
}

export function groups(days, unit, sort) {
  const map = new Map();
  for (const day of days) {
    const key = groupKey(day.date, unit);
    if (!map.has(key)) map.set(key, []);
    map.get(key).push(day);
  }
  const result = Array.from(map, ([id, rows]) => ({ id, label: periodLabel(id, unit), ...combine(rows) }));
  return result.sort((a, b) => (sort === 'date' ? 0 : (b[sort] ?? -1) - (a[sort] ?? -1)) || b.id.localeCompare(a.id));
}

// One scale for the entire result, including pages that are not on screen.
export function extent(total, max, scale) {
  if (!max || !total) return 0;
  const base = Math.min(GiB, max / 100);
  return scale === 'linear' ? total / max : Math.log1p(total / base) / Math.log1p(max / base);
}
export function intensity({ total, count }) {
  if (!count) return 'none';
  const n = total / count / GiB;
  return n < 10 ? 'low' : n < 100 ? 'mid' : 'high';
}
export function calendar(month) {
  const first = month + '-01';
  const pad = (new Date(first + 'T12:00:00Z').getUTCDay() + 6) % 7;
  const dates = Array(pad).fill(null);
  for (let d = first; d.startsWith(month); d = shiftDate(d, 1)) dates.push(d);
  return dates;
}
export function adjacentMonth(month, step) {
  return shiftDate(month + '-01', step < 0 ? -1 : 32).slice(0, 7);
}
export function median(values) {
  if (!values.length) return null;
  const sorted = [...values].sort((a,b) => a-b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}
export function reference(days, date) {
  const start = shiftDate(date, -30);
  const sample = days.filter(d => d.date >= start && d.date < date && d.up != null && d.down != null)
    .map(d => d.up + d.down);
  return {
    count: sample.length,
    average: sample.length ? sample.reduce((a,b) => a+b, 0) / sample.length : null,
    median: median(sample)
  };
}
export function metric(hours, kind) {
  const bins = hours.map(h => h?.metrics?.[kind] ?? null);
  let ms = 0, sum = 0, peak = null, at = null;
  bins.forEach((m, i) => {
    if (!m?.ms) return;
    sum += m.avg * m.ms;
    ms += m.ms;
    if (peak == null || m.peak > peak) { peak = m.peak; at = i; }
  });
  return { bins, ms, avg: ms ? sum / ms : null, peak, at };
}
export function hourlySeries(hours, kind) {
  const points = hours.map(h => {
    if (kind === 'traffic') return h?.netMs ? { value: h.up + h.down, ms: h.netMs } : null;
    const m = h?.metrics?.[kind];
    return m?.ms ? { value: m.avg, ms: m.ms } : null;
  });
  let top = null, count = 0, sum = 0;
  points.forEach((p, hour) => {
    if (!p) return;
    count++;
    sum += p.value;
    if (!top || p.value > top.value) top = { ...p, hour };
  });
  return { points, top, count, sum };
}
