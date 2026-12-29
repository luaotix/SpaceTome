/* Overview reads the original source records. Counts with different units are
 * never added or divided by one another; missing dates remain unknown. */
import * as W from '../writing/writing-model.js';
import * as K from '../keyboard/keystats-model.js';

export const finite = (v) => typeof v === 'number' && Number.isFinite(v) && v >= 0;

export const validDate = (s) => (
  typeof s === 'string'
  && /^\d{4}-\d{2}-\d{2}$/.test(s)
  && Number.isFinite(new Date(s + 'T12:00:00Z').getTime())
  && new Date(s + 'T12:00:00Z').toISOString().slice(0, 10) === s
);

export function shift(date, days) {
  const d = new Date(date + 'T12:00:00Z');
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}

export function total(values) {
  return values.length && values.every(finite) ? values.reduce((s, n) => s + n, 0) : null;
}

export function reading(row, kind) {
  if (!row) return null;
  if (kind === 'keys') return finite(row.keyPresses) ? row.keyPresses : null;
  if (kind === 'chars') return finite(row.totalChars) ? row.totalChars : null;
  if (kind === 'writing') return finite(row.words) ? row.words : null;
  if (kind === 'combos') return total([row.leftCombo, row.rightCombo]);
  if (kind === 'presses') return total([row.left, row.right]);
  if (kind === 'clicks') return K.mouseClickTotal(row);
  return null;
}

export function build(space = {}, snapshot = {}, selected = '', length = 7) {
  const today = validDate(space.today) ? space.today : snapshot.today;
  const date = validDate(selected) && selected <= today ? selected : today;
  if (!validDate(date)) throw new Error('总览日期不可用');
  const keyboard = snapshot.sources?.keystats || {};
  const text = snapshot.sources?.windinput || {};
  const writingDays = W.observedDays(snapshot.sources?.writing || W.emptySource());
  const rows = {
    keys: keyboard.days || [],
    clicks: keyboard.days || [],
    chars: text.days || [],
    combos: space.days || [],
    writing: writingDays
  };
  const priorStart = shift(date, -7), priorEnd = shift(date, -1), trendStart = shift(date, 1 - length), metrics = {};
  for (const [kind, days] of Object.entries(rows)) {
    const lookup = new Map(days.map((d) => [d.date, d])), day = lookup.get(date);
    const past = days.filter((d) => d.date >= priorStart && d.date <= priorEnd && (kind !== 'writing' || d.wordSource === 'daily'))
      .map((d) => reading(d, kind)).filter(finite);
    const series = [];
    for (let cursor = trendStart; cursor <= date; cursor = shift(cursor, 1)) {
      series.push({ date: cursor, value: reading(lookup.get(cursor), kind) });
    }
    const known = series.filter((r) => finite(r.value));
    metrics[kind] = {
      value: reading(day, kind),
      average: past.length ? total(past) / past.length : null,
      samples: past.length,
      series,
      periodTotal: total(known.map((r) => r.value)),
      periodDays: known.length
    };
  }
  const dayFor = (days) => days.find((d) => d.date === date) || null;
  const spaceDay = dayFor(space.days || []), keyDay = dayFor(keyboard.days || []), textDay = dayFor(text.days || []), writingDay = dayFor(writingDays);
  const actions = Array.isArray(spaceDay?.actions)
    ? spaceDay.actions.filter((a) => finite(a.left) && finite(a.right)).map((a) => ({ ...a, total: a.left + a.right })).filter((a) => a.total > 0).sort((a, b) => b.total - a.total || a.id - b.id)
    : null;
  const keys = keyDay?.physicalKeyCounts ?? keyDay?.keyPressCounts;
  const heatmap = keys && typeof keys === 'object' && !Array.isArray(keys) && Object.values(keys).every(finite) ? keys : null;
  return { today, date, trendStart, priorStart, priorEnd, metrics, spaceDay, keyDay, textDay, writingDay, writingDays, actions, heatmap, presses: reading(spaceDay, 'presses'), keyboard, text };
}

const ActivityOverviewModel = Object.freeze({ build, reading, shift, finite, total });
export default ActivityOverviewModel;
