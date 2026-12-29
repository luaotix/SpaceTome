/* WindInput metric model. Definitions checked against wind-store/stats_report.rs
 * and stats.rs at 562055b15510913a6d53548f818ddf395ad62c3e. Local implementation;
 * totals, candidate selections and speed-model characters are distinct units.
 */
export const finite = (v) => typeof v === 'number' && Number.isFinite(v) && v >= 0;
const dateValue = (s) => new Date(s + 'T12:00:00Z');
const iso = (d) => d.toISOString().slice(0, 10);

export function shift(s, n) {
  const d = dateValue(s);
  d.setUTCDate(d.getUTCDate() + n);
  return iso(d);
}

export function sum(rows, key) {
  return rows.length && rows.every((r) => finite(r[key])) ? rows.reduce((s, r) => s + r[key], 0) : null;
}

export const sourceNames = Object.freeze([
  '候选词', '原始编码', '标点符号', '临时英文', '临时拼音', '快捷输入',
  '全角转换', '模式切换', '直接输入', '特殊模式', '网址', '混合模式', '邮箱'
]);

export function array(rows, key, size) {
  if (!rows.length || !rows.every((r) => Array.isArray(r[key]) && (size === undefined || r[key].length === size) && r[key].every(finite))) {
    return null;
  }
  const length = size ?? Math.max(...rows.map((r) => r[key].length));
  return Array.from({ length }, (_, i) => rows.reduce((s, r) => s + (r[key][i] ?? 0), 0));
}

export function range(days, today, scope = 'all', selected = today) {
  let start = days[0]?.date || today, end = today;
  if (scope === 'day') { start = selected; end = selected; }
  else if (scope === 'week') start = shift(today, -dateValue(today).getUTCDay());
  else if (scope === 'month') start = today.slice(0, 8) + '01';
  else if (scope !== 'all' && scope !== 'total') start = shift(today, 1 - Number(scope));
  return { start, end, rows: days.filter((r) => r.date >= start && r.date <= end) };
}

export function speedParts(row) {
  if (row?.speedV2 === true) return finite(row.speedChars) && finite(row.activeMillis) ? [row.speedChars, row.activeMillis] : null;
  return finite(row?.activeSeconds) && finite(row?.totalChars) ? [row.totalChars, row.activeSeconds * 1000] : null;
}

export function speed(chars, millis, factor) {
  if (!finite(chars) || !finite(millis) || !finite(factor) || factor === 0) return null;
  if (!chars || !millis) return 0;
  return Math.min(4294967295, Math.round(chars * 60000 * Math.fround(factor) / Math.max(5000, millis)));
}

export function aggregate(rows, factor) {
  const values = Object.fromEntries(
    ['totalChars', 'chinese', 'english', 'punct', 'other', 'commitCount', 'codeLenSum', 'codeLenCount']
      .map((key) => [key, sum(rows, key)])
  );
  const codeLenDist = array(rows, 'codeLenDist', 6);
  const candidateDist = array(rows, 'candidateDist', 5);
  const bySource = array(rows, 'bySource');
  const parts = rows.map(speedParts);
  const speedKnown = parts.length && parts.every(Boolean);
  const speedChars = speedKnown ? parts.reduce((s, p) => s + p[0], 0) : null;
  const activeMillis = speedKnown ? parts.reduce((s, p) => s + p[1], 0) : null;
  const selections = candidateDist?.reduce((a, b) => a + b, 0) ?? null;
  const schemaRows = rows.filter((r) => r.bySchema && typeof r.bySchema === 'object');
  const ids = [...new Set(schemaRows.flatMap((r) => Object.keys(r.bySchema)))];
  const schemas = ids.map((id) => {
    const records = schemaRows.flatMap((r) => (r.bySchema[id] ? [r.bySchema[id]] : []));
    const counts = array(records, 'candidateDist', 5);
    const selected = counts?.reduce((a, b) => a + b, 0);
    const codeCount = sum(records, 'codeLenCount'), codeSum = sum(records, 'codeLenSum');
    return {
      id,
      totalChars: sum(records, 'totalChars'),
      commitCount: sum(records, 'commitCount'),
      avgCodeLen: codeCount > 0 && finite(codeSum) ? codeSum / codeCount : null,
      firstRate: selected > 0 ? counts[0] / selected : null
    };
  }).sort((a, b) => (b.totalChars || 0) - (a.totalChars || 0));

  return {
    ...values,
    codeLenDist,
    candidateDist,
    bySource,
    schemas,
    schemaCoverage: schemaRows.length,
    selections,
    speedChars,
    activeMillis,
    speed: speed(speedChars, activeMillis, factor),
    avgCodeLen: values.codeLenCount > 0 && finite(values.codeLenSum) ? values.codeLenSum / values.codeLenCount : null,
    firstRate: selections > 0 ? candidateDist[0] / selections : null,
    legacySpeedDays: rows.filter((r) => r.speedV2 !== true && speedParts(r)).length
  };
}

export function overview(source, today) {
  const days = source.days || [], meta = source.meta || {}, factor = source.displaySettings?.speedFactor;
  const day = days.find((r) => r.date === today);
  const recent = days.filter((r) => r.date >= shift(today, -90) && r.date <= today);
  const recentStats = aggregate(recent, factor);
  const activeDays = days.filter((r) => r.totalChars > 0).length;
  const total = finite(meta.total_chars) ? meta.total_chars : sum(days, 'totalChars');
  const highest = recent.reduce((a, r) => (!a || r.totalChars > a.totalChars ? r : a), null);
  const latest = meta.streak_last_day;
  const current = finite(meta.streak_current) ? (latest && latest >= shift(today, -1) ? meta.streak_current : 0) : null;
  return {
    day,
    total,
    activeDays,
    recordDays: days.length,
    dailyAverage: activeDays && finite(total) ? Math.floor(total / activeDays) : null,
    week: sum(range(days, today, 'week').rows, 'totalChars'),
    month: sum(range(days, today, 'month').rows, 'totalChars'),
    highest,
    todaySpeed: day ? aggregate([day], factor).speed : null,
    overallSpeed: recentStats.speed,
    historySpeed: meta.max_speed,
    streakCurrent: current,
    streakMax: meta.streak_max,
    firstDay: meta.first_day || days[0]?.date,
    recentStats
  };
}

export function profile(days, today, { range: scope = 'all', dayType = 'all', includeToday = false } = {}) {
  const period = range(days, today, scope), end = includeToday ? today : shift(today, -1), start = period.start;
  const suitable = (date) => dayType === 'all' || (dayType === 'work' ? ![0, 6].includes(dateValue(date).getUTCDay()) : [0, 6].includes(dateValue(date).getUTCDay()));
  const selected = period.rows.filter((r) => r.date <= end && suitable(r.date));
  const observed = selected.filter((r) => Array.isArray(r.hours) && r.hours.length === 24 && r.hours.every(finite));
  const effectiveStart = start < (days[0]?.date || today) ? days[0]?.date || today : start;
  let expected = 0;
  for (let cursor = effectiveStart; cursor <= end; cursor = shift(cursor, 1)) if (suitable(cursor)) expected++;
  const total = observed.length ? Array.from({ length: 24 }, (_, i) => observed.reduce((s, r) => s + r.hours[i], 0)) : Array(24).fill(null);
  const mean = total.map((v) => (v === null ? null : v / observed.length));
  const maximum = Math.max(0, ...mean.map((v) => v || 0));
  return {
    start: effectiveStart,
    end,
    rows: observed,
    selected: selected.length,
    observed: observed.length,
    expected,
    total,
    mean,
    peak: maximum ? mean.indexOf(maximum) : null,
    dailyMean: observed.length ? total.reduce((s, v) => s + v, 0) / observed.length : null
  };
}

export function dailySeries(days, today, scope, metric, factor) {
  const bounds = range(days, today, scope), lookup = new Map(days.map((r) => [r.date, r])), rows = [];
  const start = bounds.start < (days[0]?.date || today) ? days[0]?.date || today : bounds.start;
  for (let date = start; date <= bounds.end; date = shift(date, 1)) {
    const row = lookup.get(date);
    let value = null;
    if (row) {
      const stats = aggregate([row], factor);
      value = metric === 'totalChars' ? row.totalChars
        : metric === 'firstRate' && finite(stats.firstRate) ? stats.firstRate * 100
          : stats[metric] ?? null;
    }
    rows.push({ date, value });
  }
  return rows;
}

const TextStatsModel = Object.freeze({
  finite, sum, array, range, shift, speedParts, speed, aggregate, overview, profile, dailySeries, sourceNames
});

export default TextStatsModel;
