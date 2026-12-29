import { ordinaryKeys, layouts } from '../shared/device-profile.js';
/* Daily keyboard and mouse records from the native collector and corrected KeyStats history.
 * Historical schema and unit formulas: debugtheworldbot/keyStats, f07ad1c8c710005aa81f15b075b717018ffa442b.
 * AppStats has no mouse travel or peak-rate fields; these remain unavailable.
 */
import { volumeEventLabel, legacyBackspace } from './key-positions.js';

export const mouseButtons = Object.freeze({
  leftClicks: '左键',
  rightClicks: '右键',
  middleClicks: '中键',
  sideBackClicks: '后退侧键',
  sideForwardClicks: '前进侧键'
});
const buttons = Object.keys(mouseButtons);
const additive = ['keyPresses', ...buttons, 'mouseDistance', 'scrollDistance'];
const peaks = ['peakKPS', 'peakCPS'];
const numeric = [...additive, ...peaks, 'mouseClicks'];
const appFields = ['keyPresses', ...buttons, 'scrollDistance'];

const validNumber = (value) => typeof value === 'number' && Number.isFinite(value) && value >= 0;
const number = (value) => (validNumber(value) ? value : null);
const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
export const appID = (value) => String(value || '').trim().toLowerCase();
const total = (values) => (values.length && values.every(validNumber) ? values.reduce((sum, value) => sum + value, 0) : null);
export const mouseClickTotal = (row) => total(buttons.map((field) => row?.[field]));
const maximum = (values) => (values.length && values.every(validNumber) ? Math.max(...values) : null);

const isoDate = (value) => {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return null;
  const parsed = new Date(`${value}T12:00:00Z`);
  return Number.isFinite(parsed.getTime()) && parsed.toISOString().slice(0, 10) === value ? value : null;
};

const addDays = (value, difference) => {
  const parsed = new Date(`${value}T12:00:00Z`);
  parsed.setUTCDate(parsed.getUTCDate() + difference);
  return parsed.toISOString().slice(0, 10);
};

const currentDay = () => {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
};

function sortedDays(days) {
  // The collector already rejects duplicate dates. A caller must not silently
  // sum two copies of a date (e.g. daily_stats + history).
  const result = [], seen = new Set();
  for (const day of Array.isArray(days) ? days : []) {
    if (!isObject(day) || !isoDate(day.date)) continue;
    if (seen.has(day.date)) throw new Error(`键鼠统计日期重复：${day.date}`);
    seen.add(day.date);
    result.push(day);
  }
  return result.sort((a, b) => a.date.localeCompare(b.date));
}

export function bounds(days, mode = 'all', today = currentDay(), selectedDate = today) {
  if (!isoDate(today)) throw new Error('无效的统计日期');
  const rows = sortedDays(days).filter((day) => day.date <= today);
  let start = today, end = today;
  switch (String(mode)) {
    case 'today': break;
    case 'yesterday': start = end = addDays(today, -1); break;
    case '7': case 'week': start = addDays(today, -6); break;
    case '30': case 'month': start = addDays(today, -29); break;
    case 'all': start = rows[0]?.date || today; break;
    case 'day':
      if (!isoDate(selectedDate)) throw new Error('无效的所选日期');
      start = end = selectedDate;
      break;
    default: throw new Error(`不支持的日期范围：${mode}`);
  }
  return { start, end };
}

export function range(days, mode = 'all', today = currentDay(), selectedDate = today) {
  const period = bounds(days, mode, today, selectedDate);
  return sortedDays(days).filter((day) => day.date >= period.start && day.date <= period.end && day.date <= today);
}

function keyCounts(value) {
  if (!isObject(value)) return null;
  const result = Object.create(null);
  for (const [key, count] of Object.entries(value)) {
    if (!validNumber(count)) return null;
    // Earlier snapshots stored these presses separately. Preserve modifier prefixes.
    const label = key.replace(/(^|\+)BackspaceUnassigned$/, (_, prefix) => prefix + legacyBackspace());
    result[label] = (result[label] ?? 0) + count;
  }
  return result;
}

const rankingGroups = [
  ['character', '字符键'], ['editing', '空格与编辑'], ['navigation', '方向与导航'],
  ['modifier', '修饰键'], ['function', '功能与系统'], ['other', '其他标签']
];
const rankingEditing = new Set(['F13', 'Key124', 'Space', 'Return', 'Tab', 'Backspace', 'BackspaceUpper', 'BackspaceLeft', 'BackspaceRightB', 'Delete', 'NumEnter']);
const rankingNavigation = new Set(['Left', 'Right', 'Up', 'Down', 'Home', 'End', 'PageUp', 'PageDown', '←', '→', '↑', '↓']);
const rankingModifiers = new Set(['Ctrl', 'LCtrl', 'RCtrl', 'Shift', 'LShift', 'RShift', 'Alt', 'LAlt', 'RAlt', 'Win', 'LWin', 'RWin', 'Option', 'Cmd', 'Fn', 'Fn2']);
const rankingFunctions = new Set(['Esc', 'CapsLock', 'NumLock', 'ScrollLock', 'PrintScreen', 'Pause', 'Apps', 'Insert', 'VolumeUp', 'VolumeDown', 'VolumeMute']);
const rankingSymbols = new Set(Array.from('~!@#$%^&*()_+{}|:"<>?`-=[]\\;\',./'));

function rankingCategory(mainKey) {
  // Only an imported split layout treats F13 as a space key.
  if (ordinaryKeys() && ['F13','Key124'].includes(mainKey)) return 'function';
  if (rankingEditing.has(mainKey)) return 'editing';
  if (rankingNavigation.has(mainKey)) return 'navigation';
  if (rankingModifiers.has(mainKey)) return 'modifier';
  if (rankingFunctions.has(mainKey) || /^F(?:[1-9]|1\d|2[0-4])$/.test(mainKey)) return 'function';
  if (/^[A-Z0-9]$/i.test(mainKey) || /^Num[0-9.+*/-]$/i.test(mainKey)
    || rankingSymbols.has(mainKey) || /^\p{P}$/u.test(mainKey)) return 'character';
  return 'other';
}

export function keyRanking(counts, positions) {
  const unavailable = () => ({
    known: false,
    total: null,
    max: null,
    items: [],
    categories: rankingGroups.map(([id, label]) => ({ id, label, count: null, share: null, keys: [] }))
  });
  // A malformed member invalidates the whole profile; a partial denominator
  // would make both the ranking shares and the category composition untrue.
  const checked = isObject(counts) && Object.prototype.toString.call(counts) === '[object Object]' ? keyCounts(counts) : null;
  if (checked === null) return unavailable();
  if (typeof positions?.eventKeys !== 'function') throw new Error('按键标签解析器不可用');
  const labels = new Map();
  for (const [label, count] of Object.entries(checked)) {
    if (!count) continue;
    const key = volumeEventLabel(label) || label;
    if (!labels.has(key)) labels.set(key, { key, count: 0, sourceLabels: [] });
    const row = labels.get(key);
    row.count += count;
    row.sourceLabels.push(label);
  }
  const rows = [...labels.values()].sort((a, b) => b.count - a.count || a.key.localeCompare(b.key));
  const categories = rankingGroups.map(([id, label]) => ({ id, label, count: 0, share: null, keys: [] }));
  const groups = new Map(categories.map((group) => [group.id, group]));
  const max = rows[0]?.count || 0;
  const items = rows.map(({ key, count, sourceLabels }, index) => {
    const primary = positions.eventKeys(key)[0];
    const media = positions.mediaForKey(primary);
    const category = rankingCategory(media?.direction || primary);
    const group = groups.get(category);
    group.count += count;
    group.keys.push(key);
    return { key, count, sourceLabels, rank: index + 1, category, share: null, ratio: count / max };
  });
  const totalCount = categories.reduce((sum, group) => sum + group.count, 0);
  if (!validNumber(totalCount)) return unavailable();
  for (const item of items) item.share = item.count / totalCount;
  for (const group of categories) group.share = totalCount ? group.count / totalCount : null;
  return { known: true, total: totalCount, max, items, categories };
}

function mergeKeyCounts(values) {
  if (!values.length || values.some((value) => !isObject(value))) return null;
  const result = Object.create(null);
  for (const value of values) {
    for (const [key, count] of Object.entries(value)) {
      if (!validNumber(count)) return null;
      result[key] = (result[key] || 0) + count;
    }
  }
  return result;
}

function normalizedDay(day) {
  const row = { date: day.date };
  for (const field of [...additive, ...peaks]) row[field] = number(day[field]);
  row.mouseClicks = mouseClickTotal(row);
  row.keyPressCounts = keyCounts(day.keyPressCounts);
  // Historical wire name; physical layout positions are computed in key-positions.js.
  row.primaryKeyCounts = keyCounts(day.physicalKeyCounts);
  return row;
}

function sourceApp(day, id) {
  if (!isObject(day.appStats)) return null;
  const wanted = appID(id);
  return Object.entries(day.appStats).filter(([key]) => appID(key) === wanted).map(([, app]) => app);
}

function appField(records, field) {
  if (records === null) return null;
  if (!records.length) return 0;
  const sourceField = field.charAt(0).toUpperCase() + field.slice(1);
  return total(records.map(app => app?.[sourceField]));
}

function appKeyCounts(records, field) {
  if (records === null) return null;
  if (!records.length) return Object.create(null);
  if (records.length === 1) return keyCounts(records[0]?.[field]);
  return mergeKeyCounts(records.map(app => keyCounts(app?.[field])));
}

function physicalCountsForApp(records) {
  return appKeyCounts(records, 'PhysicalKeyCounts') ?? appKeyCounts(records, 'KeyPressCounts');
}

export function appKeyTotals(days, id) {
  const records = days.map(day => sourceApp(day, id));
  return {
    keyPressCounts: mergeKeyCounts(records.map(app => appKeyCounts(app, 'KeyPressCounts'))),
    primaryKeyCounts: mergeKeyCounts(records.map(app => appKeyCounts(app, 'PhysicalKeyCounts')))
  };
}

function normalizedAppDay(day, appList) {
  const row = { date: day.date, mouseDistance: null, peakKPS: null, peakCPS: null };
  for (const field of appFields) row[field] = appField(appList, field);
  row.mouseClicks = mouseClickTotal(row);
  row.keyPressCounts = appKeyCounts(appList, 'KeyPressCounts');
  row.primaryKeyCounts = appKeyCounts(appList, 'PhysicalKeyCounts');
  return row;
}

function aggregate(rows) {
  const summary = { coverage: { days: rows.length, startDate: rows[0]?.date || null, endDate: rows.at(-1)?.date || null, metrics: {} } };
  for (const field of numeric) {
    const values = rows.map((row) => row[field]);
    summary[field] = peaks.includes(field) ? maximum(values) : total(values);
    summary.coverage.metrics[field] = values.filter(validNumber).length;
  }
  summary.keyPressCounts = mergeKeyCounts(rows.map((row) => row.keyPressCounts));
  summary.primaryKeyCounts = mergeKeyCounts(rows.map((row) => row.primaryKeyCounts));
  summary.coverage.metrics.keyPressCounts = rows.filter((row) => isObject(row.keyPressCounts)).length;
  summary.activity = total([summary.keyPresses, summary.mouseClicks, summary.scrollDistance]);
  return summary;
}

const recordedName = (value, fallback) => typeof value === 'string' && value.trim() || fallback;

function preferredName(id, name, previous) {
  // A bare process ID may contribute its original casing, e.g. uTools.
  if (previous && appID(name) === id && (name === id || appID(previous) !== id)) return previous;
  return name;
}

// Source refreshes replace the days array. Date changes reuse its names without
// reading key maps or adding applications outside the selected period.
const namesBySource = new WeakMap();
function namesFromHistory(days) {
  if (!Array.isArray(days)) return null;
  if (namesBySource.has(days)) return namesBySource.get(days);
  const names = new Map();
  for (const day of sortedDays(days)) {
    for (const [key, app] of Object.entries(day.appStats || {})) {
      if (!isObject(app)) continue;
      const id = appID(key), name = recordedName(app.DisplayName, recordedName(app.AppName, key));
      names.set(id, preferredName(id, name, names.get(id)));
    }
  }
  namesBySource.set(days, names);
  return names;
}

// Group once by case-insensitive id. Some older days stored two spellings of one app.
function applicationsByDay(rows, history) {
  const names = namesFromHistory(history);
  const applications = new Map();
  for (const day of rows) {
    if (!isObject(day.appStats)) continue;
    for (const [key, app] of Object.entries(day.appStats)) {
      const id = appID(key);
      if (!applications.has(id)) applications.set(id, { identity: null, records: new Map() });
      const group = applications.get(id);
      if (!group.records.has(day)) group.records.set(day, []);
      group.records.get(day).push(app);
      if (!isObject(app)) continue;
      const appName = recordedName(app.AppName, key);
      const displayName = names?.get(id) ?? preferredName(id, recordedName(app.DisplayName, appName), group.identity?.displayName);
      group.identity = { id, appName, displayName };
    }
  }
  return Array.from(applications.values()).filter(group => group.identity);
}

export function summarize(days, history) {
  const rows = sortedDays(days), summary = aggregate(rows.map(normalizedDay));
  summary.appStats = Object.create(null);
  for (const { identity, records } of applicationsByDay(rows, history)) {
    summary.appStats[identity.id] = {
      ...aggregate(rows.map(day => normalizedAppDay(day, records.get(day) ?? (isObject(day.appStats) ? [] : null)))),
      ...identity
    };
  }
  summary.coverage.metrics.appStats = rows.filter((row) => isObject(row.appStats)).length;
  return summary;
}

export function rankedApplications(days, metric = 'keyPresses', history) {
  const rows = sortedDays(days), complete = rows.every(day => isObject(day.appStats));
  const result = applicationsByDay(rows, history).map(({ identity, records }) => ({
    ...identity,
    [metric]: complete ? total(Array.from(records.values(), entries => appReading(entries, metric))) : null
  }));
  return sortApps(result, metric);
}

export function apps(summary, sort = 'activity', query = '') {
  const aliases = { keys: 'keyPresses', clicks: 'mouseClicks', scroll: 'scrollDistance', name: 'displayName' };
  const metric = aliases[sort] || sort, search = String(query).trim().toLocaleLowerCase();
  const rows = Object.values(summary?.appStats || {}).filter((app) => !search || `${app.appName}\n${app.displayName}`.toLocaleLowerCase().includes(search));
  return sortApps(rows, metric);
}

function sortApps(rows, metric) {
  return rows.sort((a, b) => {
    if (metric !== 'displayName') {
      const left = validNumber(a[metric]) ? a[metric] : -Infinity;
      const right = validNumber(b[metric]) ? b[metric] : -Infinity;
      if (left !== right) return right - left;
    }
    return a.displayName.localeCompare(b.displayName, 'zh-CN') || a.id.localeCompare(b.id);
  });
}

function appReading(records, metric) {
  const read = field => appField(records, field);
  if (metric === 'mouseClicks') return total(buttons.map(read));
  if (metric === 'activity') return total([read('keyPresses'), total(buttons.map(read)), read('scrollDistance')]);
  return appFields.includes(metric) ? read(metric) : null;
}

export function dayMetric(day, metric, appId) {
  if (!day) return null;
  if (appId) return appReading(sourceApp(day, appId), metric);
  if (metric === 'mouseClicks') return mouseClickTotal(day);
  if (metric === 'activity') return total([day.keyPresses, mouseClickTotal(day), day.scrollDistance]);
  return numeric.includes(metric) ? number(day[metric]) : null;
}

function seriesWindow(days, options) {
  const rows = sortedDays(days);
  const start = options.start || rows[0]?.date, end = options.end || rows.at(-1)?.date;
  if (!start || !end) return { rows, start: null, end: null };
  if (!isoDate(start) || !isoDate(end)) throw new Error('无效的趋势日期');
  return { rows, start, end };
}

export function dailySeries(days, metric = 'keyPresses', options = {}) {
  const { rows, start, end } = seriesWindow(days, options);
  if (!start || start > end) return [];
  const lookup = new Map(rows.map((row) => [row.date, row])), result = [];
  for (let date = start; date <= end; date = addDays(date, 1)) {
    const value = dayMetric(lookup.get(date), metric, options.appId);
    result.push({ date, value, known: value !== null });
  }
  return result;
}

export function eventLabelParts(counts, key) {
  if (!counts) return [];
  const volume = volumeEventLabel(key);
  if (!volume) return counts[key] > 0 ? [{ label: key, count: counts[key] }] : [];
  return Object.entries(counts).filter(([label, count]) => count > 0 && volumeEventLabel(label) === volume)
    .map(([label, count]) => ({ label, count }));
}

export function keyHistory(days, key, options = {}) {
  const { rows, start, end } = seriesWindow(days, options);
  if (!start || start > end) return [];
  const lookup = new Map(rows.map((row) => [row.date, row])), result = [];
  for (let date = start; date <= end; date = addDays(date, 1)) {
    const day = lookup.get(date);
    const counts = !day ? null : options.appId
      ? appKeyCounts(sourceApp(day, options.appId), 'KeyPressCounts') : keyCounts(day.keyPressCounts);
    const value = counts ? eventLabelParts(counts, key).reduce((sum, part) => sum + part.count, 0) : null;
    result.push({ date, value, known: value !== null });
  }
  return result;
}

export function keyPositionHistory(days, key, options = {}, positions) {
  if (!positions?.positionTotal) throw new Error('按键配列解析器不可用');
  const { rows, start, end } = seriesWindow(days, options);
  if (!start || start > end) return [];
  const lookup = new Map(rows.map((row) => [row.date, row])), result = [];
  for (let date = start; date <= end; date = addDays(date, 1)) {
    const day = lookup.get(date);
    // Use the same persisted main-key counts as the key face. Event labels are
    // only a fallback for old records, never a second set of presses to add.
    const counts = !day ? null : options.appId
      ? physicalCountsForApp(sourceApp(day, options.appId)) : keyCounts(day.physicalKeyCounts) ?? keyCounts(day.keyPressCounts);
    const value = counts === null ? null : positions.positionTotal(counts, key, options.layoutId);
    result.push({ date, value, known: value !== null });
  }
  return result;
}

export function fn2MediaDays(days, positions) {
  return days.map((day) => {
    const events = keyCounts(day.keyPressCounts);
    const counts = events === null ? null : positions.primaryKeyCounts(events);
    return { date: day.date, counts: counts && positions.mediaKeys().map((item) => counts[item.source] || 0) };
  });
}

export function keyTrendWindow(days, period) {
  if (!isoDate(period.start) || !isoDate(period.end)) throw new Error('无效的按键详情日期');
  if (period.start !== period.end) return { ...period };
  const earliest = sortedDays(days).find((day) => day.date <= period.end)?.date;
  // A single-day heatmap still needs recent context. Retain internal gaps,
  // but do not invent history before the source's first saved date.
  const recent = addDays(period.end, -6);
  return { start: earliest ? (earliest > recent ? earliest : recent) : period.end, end: period.end };
}

export function heatmapProfile(days, { mode = 'today', today = currentDay(), date = today, appId: application = '' } = {}) {
  if (!['today', 'all', 'average', 'day'].includes(mode)) throw new Error('无效的热力图日期模式');
  const period = bounds(days, mode === 'average' ? 'all' : mode, today, date);
  if (mode === 'average') period.end = addDays(today, -1);
  if (period.end > today) throw new Error('热力图日期不能晚于今天');
  const selected = sortedDays(days).filter((day) => day.date >= period.start && day.date <= period.end);
  const records = selected.map((day) => {
    if (!application) {
      const events = keyCounts(day.keyPressCounts);
      return { day, events, keys: keyCounts(day.physicalKeyCounts) ?? events };
    }
    const app = sourceApp(day, application), events = appKeyCounts(app, 'KeyPressCounts');
    return { day, events, keys: appKeyCounts(app, 'PhysicalKeyCounts') ?? events };
  });
  const known = records.filter((row) => row.keys !== null && row.events !== null);
  // A daily mean uses the same completed, known days for every key. An absent
  // app in a known dictionary is a zero day; a missing dictionary is not.
  const included = mode === 'average' ? known : records, divisor = mode === 'average' ? known.length : 1;
  const totals = mergeKeyCounts(included.map((row) => row.keys)), eventTotals = mergeKeyCounts(included.map((row) => row.events));
  const divide = (counts) => {
    if (counts === null || !divisor) return null;
    const result = Object.create(null);
    for (const [key, count] of Object.entries(counts)) result[key] = count / divisor;
    return result;
  };
  const counts = divide(totals), events = divide(eventTotals);
  return {
    mode,
    period,
    days: included.map((row) => row.day),
    counts,
    events,
    totals,
    eventTotals,
    sampleDays: known.length,
    missingDays: records.length - known.length,
    total: counts === null ? null : Object.values(counts).reduce((sum, n) => sum + n, 0),
    includesToday: included.some((row) => row.day.date === today),
    appId: appID(application)
  };
}

export function formatDistance(value, settings = {}) {
  if (!validNumber(value)) return '—';
  const ratio = number(settings.mouseMetersPerPixel), mode = settings.mouseDistanceUnit;
  if (mode !== 'auto' || ratio === null || ratio <= 0) return `${value.toLocaleString('zh-CN', { maximumFractionDigits: 0 })} px`;
  const meters = value * ratio;
  if (meters >= 1000) return `${(meters / 1000).toLocaleString('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 2 })} km`;
  if (meters >= 1) return `${meters.toLocaleString('zh-CN', { minimumFractionDigits: 1, maximumFractionDigits: 1 })} m`;
  return `${(meters * 100).toLocaleString('zh-CN', { minimumFractionDigits: 1, maximumFractionDigits: 1 })} cm`;
}

// QWERTY touch-typing columns, with separate assignments for split keyboards.
// BBC Skillswise: https://teach.files.bbci.co.uk/skillswise/en09typi-l1-f-computer-typing.pdf
// Function/navigation keys are explicit project conventions, not a universal
// touch-typing standard. Unspecified modifier sides are never guessed.
export const fingers = Object.freeze([
  { id: 'LP', side: 'left', name: '小指', keys: ['`', '1', 'Q', 'A', 'Z', 'Tab', 'Esc', 'LShift', 'LCtrl', 'CapsLock', 'LWin'], extra: ['F1'] },
  { id: 'LR', side: 'left', name: '无名指', keys: ['2', 'W', 'S', 'X'], extra: ['F2'] },
  { id: 'LM', side: 'left', name: '中指', keys: ['3', 'E', 'D', 'C'], extra: ['F3'] },
  { id: 'LI', side: 'left', name: '食指', keys: ['4', '5', 'R', 'T', 'F', 'G', 'V', 'B'], extra: ['F4', 'F5', 'F6'] },
  { id: 'LT', side: 'left', name: '拇指', keys: ['Space', 'LAlt'], extra: [] },
  { id: 'RT', side: 'right', name: '拇指', keys: ['RAlt'], extra: ['Num0'] },
  { id: 'RI', side: 'right', name: '食指', keys: ['6', '7', 'Y', 'U', 'H', 'J', 'N', 'M'], extra: ['F7', 'Left', 'Num1', 'Num4', 'Num7', 'NumLock'] },
  { id: 'RM', side: 'right', name: '中指', keys: ['8', 'I', 'K', ','], extra: ['F8', 'Up', 'Down', 'Num2', 'Num5', 'Num8', 'Num/'] },
  { id: 'RR', side: 'right', name: '无名指', keys: ['9', 'O', 'L', '.'], extra: ['F9', 'Right', 'Num3', 'Num6', 'Num9', 'Num*', 'Num.'] },
  { id: 'RP', side: 'right', name: '小指', keys: ['0', 'P', ';', '/', '-', '=', '[', ']', '\\', "'", 'Return', 'Backspace', 'RShift', 'RCtrl', 'RWin'], extra: ['F10', 'F11', 'F12', 'Delete', 'Home', 'End', 'PageUp', 'PageDown', 'Insert', 'Apps', 'NumEnter', 'Num+', 'Num-'] }
].map((f) => Object.freeze({ ...f, keys: Object.freeze(f.keys), extra: Object.freeze(f.extra) })));

const shiftedKeys = Object.fromEntries([...'~!@#$%^&*()_+{}|:"<>?'].map((s, i) => [s, [...'`1234567890-=[]\\;\',./'][i]]));

export function handProfile(days, { today = currentDay(), start, end, appId: application = '', includeToday = false, extended = true } = {}, positions) {
  const overrides = new Map((layouts.custom?.keys ?? []).filter(k => k.finger).map(k => [k.id,k.finger]));
  const supported = k => layouts.custom.supportedKeys.has(k) || layouts.custom.allocation?.former.has(k);
  const mapping = ordinaryKeys() ? fingers : fingers.map(f => ({
    ...f,
    keys: [...f.keys.filter(k => k !== 'Backspace' && supported(k) && !overrides.has(k)),
           ...[...overrides].filter(([,id]) => id === f.id).map(([key]) => key)],
    extra: f.extra.filter(k => supported(k) && !overrides.has(k))
  }));
  if (!positions?.eventKeys || !positions?.positionAllocations) throw new Error('按键配列解析器不可用');
  const rows = sortedDays(days).filter((d) => d.date <= today && (!start || d.date >= start) && (!end || d.date <= end));
  const ownership = new Map();
  for (const f of mapping) for (const k of [...f.keys, ...(extended ? f.extra : [])]) ownership.set(k, f.id);
  // An independently reported layer-key event belongs to the same thumb,
  // but stays separate from the NumEnter taps in the per-key breakdown.
  if (!ordinaryKeys()) ownership.set('Fn2', ownership.get('Fn2Tap'));
  const extraSet = new Set(mapping.flatMap((f) => f.extra)), generic = new Set(['Ctrl', 'Shift', 'Option', 'Cmd']);
  const totals = Object.fromEntries(mapping.map((f) => [f.id, 0])), averages = { ...totals }, byKey = Object.fromEntries(mapping.map((f) => [f.id, new Map()])), unknown = new Map();
  let recorded = 0, averageDays = 0, participations = 0, averageParticipations = 0, rawEvents = 0, unassigned = 0, averageUnassigned = 0;
  const daily = [];
  for (const day of rows) {
    const counts = application ? physicalCountsForApp(sourceApp(day, application)) : keyCounts(day.physicalKeyCounts ?? day.keyPressCounts);
    if (counts === null) {
      daily.push({ date: day.date, known: false });
      continue;
    }
    recorded++;
    const inAverage = includeToday || day.date < today;
    if (inAverage) averageDays++;
    const one = { date: day.date, known: true, counts: Object.fromEntries(mapping.map((f) => [f.id, 0])), unassigned: 0, total: 0 };
    for (const [label, value] of Object.entries(counts)) {
      rawEvents += value;
      if (!value) continue;
      // The collector stores main-key presses; a held modifier is not another press.
      const keys = [...new Set(positions.eventKeys(label).map((k) => shiftedKeys[k] || k))];
      for (const sourceKey of keys) {
        // Count each event once before applying any local allocation.
        participations += value;
        one.total += value;
        if (inAverage) averageParticipations += value;
        for (const { key, weight } of ordinaryKeys() ? [{key:sourceKey,weight:1}] : positions.positionAllocations(sourceKey)) {
          const assigned = value * weight, id = ownership.get(key);
          if (id) {
            totals[id] += assigned;
            one.counts[id] += assigned;
            if (inAverage) averages[id] += assigned;
            byKey[id].set(key, (byKey[id].get(key) || 0) + assigned);
          } else {
            unassigned += assigned;
            one.unassigned += assigned;
            if (inAverage) averageUnassigned += assigned;
            const reason = generic.has(key) ? '来源未区分左右' : !extended && extraSet.has(key) ? '当前未纳入扩展键' : '没有固定指法映射';
            const prior = unknown.get(key) || { key, count: 0, reason };
            prior.count += assigned;
            unknown.set(key, prior);
          }
        }
      }
    }
    daily.push(one);
  }
  const known = recorded > 0;
  const result = mapping.map((f) => ({
    ...f,
    count: known ? totals[f.id] : null,
    average: averageDays ? averages[f.id] / averageDays : null,
    share: participations ? totals[f.id] / participations : null,
    breakdown: [...byKey[f.id]].map(([key, count]) => ({ key, count })).sort((a, b) => b.count - a.count)
  }));
  const hands = Object.fromEntries(['left', 'right'].map((side) => {
    const ownFingers = result.filter((f) => f.side === side);
    return [side, {
      count: known ? ownFingers.reduce((s, f) => s + f.count, 0) : null,
      average: averageDays ? ownFingers.reduce((s, f) => s + f.average, 0) : null,
      share: participations ? ownFingers.reduce((s, f) => s + f.count, 0) / participations : null
    }];
  }));
  return {
    fingers: result,
    hands,
    recorded,
    available: rows.length,
    missing: rows.length - recorded,
    averageDays,
    includeToday,
    extended,
    daily,
    participations: known ? participations : null,
    averageParticipations: averageDays ? averageParticipations / averageDays : null,
    rawEvents: known ? rawEvents : null,
    unassigned: known ? unassigned : null,
    averageUnassigned: averageDays ? averageUnassigned / averageDays : null,
    unknown: [...unknown.values()].sort((a, b) => b.count - a.count),
    assigned: known ? participations - unassigned : null
  };
}

export const numericFields = Object.freeze([...numeric]);

const KeyStatsModel = Object.freeze({
  summarize, range, bounds, dailySeries, dayMetric, apps, rankedApplications, keyHistory, fn2MediaDays, keyPositionHistory,
  keyTrendWindow, heatmapProfile, keyRanking, formatDistance, appID, handProfile, mouseButtons,
  mouseClickTotal, fingers, numericFields
});

export default KeyStatsModel;
