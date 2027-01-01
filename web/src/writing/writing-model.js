/* Writing records are an independent, explicitly imported source. */
import { number } from '../shared/format.js';
export const words = (value) => Number.isSafeInteger(value) && value >= 0;
export const minutes = (value) => typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= Number.MAX_SAFE_INTEGER;
const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);

export function validDate(value) {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const date = new Date(value + 'T12:00:00Z');
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value;
}

export function shift(date, count) {
  if (!validDate(date) || !Number.isInteger(count)) throw new Error('无效的写作日期');
  const value = new Date(date + 'T12:00:00Z');
  value.setUTCDate(value.getUTCDate() + count);
  return value.toISOString().slice(0, 10);
}

export function weekStart(date) {
  const value = new Date(date + 'T12:00:00Z');
  if (!validDate(date)) throw new Error('无效的写作日期');
  return shift(date, -((value.getUTCDay() + 6) % 7));
}

const DEFAULT_PROVIDER = '写作软件';
export const emptySource = () => ({ version: 1, status: 'empty', provider: DEFAULT_PROVIDER, days: [], summaries: [], lastSuccessAt: null });
export const template = () => ({ version: 1, source: 'manual-writing', days: [], summaries: [] });

export function dayInput(input, today) {
  const fail = (field, error) => ({ valid: false, field, error });
  if (!isObject(input) || !validDate(input.date) || !validDate(today) || input.date > today) {
    return fail('date', '请选择今天或更早的有效日期。');
  }
  const wordText = String(input.words ?? '').trim();
  const timeText = String(input.durationMinutes ?? '').trim();
  if (!/^\d+$/.test(wordText) || !words(Number(wordText))) {
    return fail('words', '请填写 0 或更大的整数字数，留空不会计作 0。');
  }
  if (timeText && (!/^(?:\d+(?:\.\d*)?|\.\d+)$/.test(timeText) || !minutes(Number(timeText)))) {
    return fail('durationMinutes', '写作时间请填写 0 或更大的分钟数，未记录时可以留空。');
  }
  return { valid: true, value: { date: input.date, words: Number(wordText), durationMinutes: timeText ? Number(timeText) : null } };
}

export function normalize(source) {
  const errors = [], days = [], summaries = [], weeklyReports = [], historySnapshots = [], evidence = [];
  const dates = new Set(), snapshots = new Set();
  const provider = typeof source?.provider === 'string' && source.provider.trim() ? source.provider.trim() : DEFAULT_PROVIDER;
  if (!isObject(source) || source.version !== 1) errors.push('需要版本为 1 的写作记录');
  if (source?.status !== undefined && !['empty', 'ok'].includes(source.status)) errors.push('写作来源状态无效');
  if (source?.days !== undefined && !Array.isArray(source.days)) errors.push('days 必须为数组');
  if (source?.summaries !== undefined && !Array.isArray(source.summaries)) errors.push('summaries 必须为数组');

  for (const [index, row] of (Array.isArray(source?.days) ? source.days : []).entries()) {
    if (!isObject(row) || !validDate(row.date) || !words(row.words) || (row.durationMinutes != null && !minutes(row.durationMinutes)) || (row.note != null && typeof row.note !== 'string')) {
      errors.push(`第 ${number(index + 1)} 条每日记录格式无效`);
      continue;
    }
    if (dates.has(row.date)) {
      errors.push(`${row.date} 有重复每日记录`);
      continue;
    }
    dates.add(row.date);
    days.push({ date: row.date, words: row.words, durationMinutes: row.durationMinutes ?? null, ...(row.note != null ? { note: row.note } : {}) });
  }

  for (const [index, row] of (Array.isArray(source?.summaries) ? source.summaries : []).entries()) {
    if (!isObject(row) || !validDate(row.asOf) || (row.totalWords != null && !words(row.totalWords)) || (row.totalMinutes != null && !minutes(row.totalMinutes)) || (row.highestDayWords != null && !words(row.highestDayWords)) || (row.highestDayDate != null && !validDate(row.highestDayDate)) || (row.note != null && typeof row.note !== 'string')) {
      errors.push(`第 ${number(index + 1)} 条累计快照格式无效`);
      continue;
    }
    if ([row.totalWords, row.totalMinutes, row.highestDayWords].every((value) => value == null) || (row.highestDayDate != null && (row.highestDayWords == null || row.highestDayDate > row.asOf)) || (row.highestDayWords != null && row.totalWords != null && row.highestDayWords > row.totalWords)) {
      errors.push(`第 ${number(index + 1)} 条累计快照指标不完整或相互矛盾`);
      continue;
    }
    if (snapshots.has(row.asOf)) {
      errors.push(`${row.asOf} 有重复累计快照`);
      continue;
    }
    snapshots.add(row.asOf);
    summaries.push({ asOf: row.asOf, totalWords: row.totalWords ?? null, totalMinutes: row.totalMinutes ?? null, highestDayWords: row.highestDayWords ?? null, highestDayDate: row.highestDayDate ?? null, ...(row.note != null ? { note: row.note } : {}) });
  }

  const weekday = (value) => Number.isInteger(value) && value >= 0 && value < 7;
  const hash = (value) => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
  for (const key of ['weeklyReports', 'historySnapshots', 'evidence']) {
    if (source?.[key] !== undefined && !Array.isArray(source[key])) errors.push(`${key} 必须为数组`);
  }
  const reportDates = new Set(), historyDates = new Set(), evidenceIds = new Set();
  for (const row of Array.isArray(source?.weeklyReports) ? source.weeklyReports : []) {
    const late = row?.latestWriting, trends = row?.trends ?? {};
    const validOrigin = row?.origin === undefined ? hash(row?.evidenceId) : row.origin === 'manual' && !('evidenceId' in row);
    if (!isObject(row) || !validDate(row.start) || !validDate(row.end) || weekStart(row.start) !== row.start || shift(row.start, 6) !== row.end || !words(row.words) || !minutes(row.durationMinutes) || (row.outperformedPercent != null && (!Number.isFinite(row.outperformedPercent) || row.outperformedPercent < 0 || row.outperformedPercent > 100)) || (late != null && (!isObject(late) || !weekday(late.weekday) || typeof late.period !== 'string' || typeof late.time !== 'string' || !/^([01]\d|2[0-3]):[0-5]\d$/.test(late.time))) || !validOrigin || !isObject(trends) || Object.entries(trends).some(([key, value]) => !['words', 'durationMinutes', 'outperformedPercent'].includes(key) || !['up', 'down'].includes(value))) {
      errors.push('周报格式无效');
      continue;
    }
    if ((row.highestDayWords != null && !words(row.highestDayWords)) || (row.highestDayWeekday != null && !weekday(row.highestDayWeekday)) || (row.longestDayMinutes != null && !words(row.longestDayMinutes)) || (row.longestDayWeekday != null && !weekday(row.longestDayWeekday)) || (row.highestDayWeekday != null && row.highestDayWords == null) || (row.longestDayWeekday != null && row.longestDayMinutes == null) || (row.highestDayWords != null && row.highestDayWords > row.words) || (row.longestDayMinutes != null && row.longestDayMinutes > row.durationMinutes) || reportDates.has(row.start)) {
      errors.push('周报峰值矛盾或日期重复');
      continue;
    }
    reportDates.add(row.start);
    weeklyReports.push({ ...row, outperformedPercent: row.outperformedPercent ?? null, highestDayWords: row.highestDayWords ?? null, highestDayWeekday: row.highestDayWeekday ?? null, longestDayMinutes: row.longestDayMinutes ?? null, longestDayWeekday: row.longestDayWeekday ?? null, latestWriting: late ? { ...late } : null, trends: { ...trends } });
  }
  for (const row of Array.isArray(source?.historySnapshots) ? source.historySnapshots : []) {
    if (!isObject(row) || !validDate(row.observedOn) || !validDate(row.joinedOn) || row.joinedOn > row.observedOn || !['writingDays', 'currentStreakDays', 'longestStreakDays'].every((k) => words(row[k])) || row.currentStreakDays > row.longestStreakDays || row.longestStreakDays > row.writingDays || !minutes(row.totalHours) || !minutes(row.longestDayHours) || row.longestDayHours > row.totalHours || !minutes(row.hoursPrecision) || row.hoursPrecision <= 0 || !hash(row.evidenceId) || historyDates.has(row.observedOn)) {
      errors.push('历史历程快照无效或日期重复');
      continue;
    }
    historyDates.add(row.observedOn);
    historySnapshots.push({ ...row });
  }
  for (const row of Array.isArray(source?.evidence) ? source.evidence : []) {
    if (!isObject(row) || !hash(row.id) || row.sha256 !== row.id || row.mime !== 'image/png' || typeof row.filename !== 'string' || typeof row.description !== 'string' || !['weekly-report', 'calendar', 'history-summary'].includes(row.kind) || typeof row.capturedAt !== 'string' || !Number.isFinite(Date.parse(row.capturedAt)) || evidenceIds.has(row.id)) {
      errors.push('写作资料格式无效或重复');
      continue;
    }
    evidenceIds.add(row.id);
    evidence.push({ ...row });
  }
  if ([...weeklyReports.filter((row) => row.origin !== 'manual'), ...historySnapshots].some((row) => !evidenceIds.has(row.evidenceId))) {
    errors.push('写作资料不完整');
  }
  const last = source?.lastSuccessAt ?? null;
  if (last !== null && (typeof last !== 'string' || !last.includes('T') || !Number.isFinite(Date.parse(last)))) {
    errors.push('最近导入时间格式无效');
  }
  if (errors.length) {
    return { valid: false, errors, provider, days: [], summaries: [], weeklyReports: [], historySnapshots: [], evidence: [], lastSuccessAt: null };
  }
  return {
    valid: true,
    errors: [],
    provider,
    days: days.sort((a, b) => a.date.localeCompare(b.date)),
    summaries: summaries.sort((a, b) => a.asOf.localeCompare(b.asOf)),
    weeklyReports: weeklyReports.sort((a, b) => a.start.localeCompare(b.start)),
    historySnapshots: historySnapshots.sort((a, b) => a.observedOn.localeCompare(b.observedOn)),
    evidence,
    lastSuccessAt: last
  };
}

function sum(values, integer = false) {
  if (!values.length) return null;
  const value = values.reduce((total, item) => total + item, 0);
  return (integer ? words(value) : minutes(value)) ? value : null;
}

export function observedDaysFromNormalized(data) {
  const map = new Map();
  if (!data.valid) return [];
  for (const row of data.days) {
    const evidence = data.evidence.filter((e) => row.note?.includes(e.filename)).map((e) => e.id);
    map.set(row.date, { ...row, wordSource: 'daily', durationSource: row.durationMinutes === null ? null : 'daily', evidenceIds: evidence, facts: ['每日记录'], conflicts: [] });
  }
  for (const report of data.weeklyReports) {
    for (const [field, weekday, target] of [['highestDayWords', 'highestDayWeekday', 'words'], ['longestDayMinutes', 'longestDayWeekday', 'durationMinutes']]) {
      if (report[field] === null || report[weekday] === null) continue;
      const date = shift(report.start, report[weekday]);
      const row = map.get(date) || { date, words: null, durationMinutes: null, note: '', wordSource: null, durationSource: null, evidenceIds: [], facts: [], conflicts: [] };
      if (row[target] !== null && row[target] !== report[field]) row.conflicts.push(`${target}：每日记录与周报峰值不同`);
      else if (row[target] === null) {
        row[target] = report[field];
        row[target === 'words' ? 'wordSource' : 'durationSource'] = 'weekly-peak';
      }
      row.facts.push(`${report.start} 周报${target === 'words' ? '单日最高字数' : '单日最长时长'}`);
      if (report.evidenceId && !row.evidenceIds.includes(report.evidenceId)) row.evidenceIds.push(report.evidenceId);
      map.set(date, row);
    }
  }
  return [...map.values()].sort((a, b) => a.date.localeCompare(b.date));
}

export function observedDays(source) {
  return observedDaysFromNormalized(normalize(source));
}

export function overview(source, date) {
  const data = normalize(source);
  const records = data.days;
  const knownTimes = records.filter((row) => row.durationMinutes !== null);
  const latest = (field) => [...data.summaries].reverse().find((row) => row[field] !== null);
  const metric = (field, fallback, extra = {}) => {
    const snapshot = latest(field);
    return snapshot
      ? { value: snapshot[field], source: 'summary', asOf: snapshot.asOf, date: field === 'highestDayWords' ? snapshot.highestDayDate : null, note: snapshot.note || '', ...extra }
      : { value: fallback, source: fallback === null ? 'missing' : 'records', asOf: null, date: null, note: '', ...extra };
  };
  const highest = records.reduce((best, row) => (!best || row.words > best.words ? row : best), null);
  const daily = validDate(date) ? observedDays(source).find((row) => row.date === date) || null : null;
  const highestMetric = metric('highestDayWords', highest?.words ?? null, { recordedDays: records.length });
  if (highestMetric.source === 'records') highestMetric.date = highest.date;
  return {
    valid: data.valid,
    errors: data.errors,
    provider: data.provider,
    recordedDays: records.length,
    daily,
    totalWords: metric('totalWords', sum(records.map((row) => row.words), true), { recordedDays: records.length }),
    totalMinutes: metric('totalMinutes', sum(knownTimes.map((row) => row.durationMinutes)), { recordedDays: records.length, knownDays: knownTimes.length }),
    highest: highestMetric,
    hasData: records.length > 0 || data.summaries.some((row) => ['totalWords', 'totalMinutes', 'highestDayWords'].some((key) => row[key] !== null))
  };
}

export function weekReport(source, today, selected = today) {
  if (!validDate(today) || !validDate(selected)) throw new Error('无效的写作日期');
  const data = normalize(source);
  const start = weekStart(selected);
  const end = shift(start, 6);
  const lookup = new Map(data.days.map((row) => [row.date, row]));
  const cells = Array.from({ length: 7 }, (_, index) => {
    const date = shift(start, index);
    const future = date > today;
    const row = future ? null : lookup.get(date) || null;
    return { date, weekday: index, future, known: row !== null, words: row?.words ?? null, durationMinutes: row?.durationMinutes ?? null, note: row?.note || '' };
  });
  const recorded = cells.filter((row) => row.known);
  const timed = recorded.filter((row) => row.durationMinutes !== null);
  const totalWords = sum(recorded.map((row) => row.words), true);
  const totalMinutes = sum(timed.map((row) => row.durationMinutes));
  const previousStart = shift(start, -7);
  const previous = Array.from({ length: 7 }, (_, index) => lookup.get(shift(previousStart, index)) || null);
  const priorWords = previous.every(Boolean) ? sum(previous.map((row) => row.words), true) : null;
  const canCompare = data.valid && end < today && recorded.length === 7 && previous.every(Boolean) && totalWords !== null && priorWords !== null;
  const maximum = Math.max(0, ...recorded.map((row) => row.words));
  return {
    valid: data.valid,
    errors: data.errors,
    start,
    end,
    previousStart,
    cells: cells.map((row) => ({ ...row, ratio: row.known ? (maximum ? row.words / maximum : 0) : null })),
    maximum,
    totalWords,
    totalMinutes,
    recordedDays: recorded.length,
    expectedDays: cells.filter((row) => !row.future).length,
    knownDurationDays: timed.length,
    activeDays: recorded.filter((row) => row.words > 0).length,
    average: recorded.length && totalWords !== null ? totalWords / recorded.length : null,
    comparison: canCompare ? { previousWords: priorWords, delta: totalWords - priorWords, ratio: priorWords ? (totalWords - priorWords) / priorWords : null } : null
  };
}

export function history(source, today, mode = '30', start = '', end = '') {
  const data = normalize(source);
  if (!validDate(today)) throw new Error('无效的写作日期');
  if (!data.valid) return { valid: false, error: data.errors.join('；'), rows: [], total: 0 };
  if (mode === '30') {
    start = shift(today, -29);
    end = today;
  } else if (mode === 'all') {
    start = '';
    end = '';
  } else if (mode !== 'custom' || !validDate(start) || !validDate(end) || start > end) {
    return { valid: false, error: '请选择有效的开始与结束日期，开始日期不能晚于结束日期。', rows: [], total: data.days.length };
  }
  return {
    valid: true,
    error: '',
    rows: data.days.filter((row) => (!start || row.date >= start) && (!end || row.date <= end)).reverse(),
    total: data.days.length,
    start,
    end
  };
}

export function reportAnalysis(source, today) {
  const data = normalize(source);
  const reports = data.weeklyReports.filter((r) => r.end < today);
  const latest = reports.at(-1) || null;
  const previous = latest ? reports.find((r) => r.start === shift(latest.start, -7)) || null : null;
  const rows = observedDays(source);
  const snapshot = data.summaries.filter((r) => r.totalWords !== null).at(-1) || null;
  const selected = reports.filter((r) => !snapshot || r.end <= snapshot.asOf);
  const outside = data.days.filter((d) => (!snapshot || d.date <= snapshot.asOf) && !selected.some((r) => d.date >= r.start && d.date <= r.end));
  const coveredWords = selected.length || outside.length ? sum([...selected.map((r) => r.words), ...outside.map((d) => d.words)], true) : null;
  return {
    valid: data.valid,
    reports,
    latest,
    previous,
    rows,
    historySnapshot: data.historySnapshots.at(-1) || null,
    weeklyWords: sum(reports.map((r) => r.words), true),
    weeklyMinutes: sum(reports.map((r) => r.durationMinutes)),
    knownWordDays: rows.filter((r) => r.words !== null).length,
    knownTimeDays: rows.filter((r) => r.durationMinutes !== null).length,
    knownDayWords: sum(rows.filter((r) => r.words !== null).map((r) => r.words), true),
    knownDayMinutes: sum(rows.filter((r) => r.durationMinutes !== null).map((r) => r.durationMinutes)),
    coverage: {
      words: coveredWords,
      totalWords: snapshot?.totalWords ?? null,
      outsideDays: outside,
      reportCount: selected.length,
      asOf: snapshot?.asOf ?? null,
      gap: snapshot && coveredWords !== null ? snapshot.totalWords - coveredWords : null,
      ratio: snapshot?.totalWords > 0 && coveredWords !== null ? coveredWords / snapshot.totalWords : null
    },
    comparison: latest && previous ? {
      wordDelta: latest.words - previous.words,
      wordRatio: previous.words ? (latest.words - previous.words) / previous.words : null,
      minuteDelta: latest.durationMinutes - previous.durationMinutes,
      minuteRatio: previous.durationMinutes ? (latest.durationMinutes - previous.durationMinutes) / previous.durationMinutes : null
    } : null
  };
}

export function monthReport(source, month, today) {
  if (!/^\d{4}-\d{2}$/.test(month) || !validDate(month + '-01')) throw new Error('无效的月份');
  const data = normalize(source);
  const first = month + '-01';
  const next = new Date(first + 'T12:00:00Z');
  next.setUTCMonth(next.getUTCMonth() + 1);
  const last = shift(next.toISOString().slice(0, 10), -1);
  const observed = observedDays(source);
  const lookup = new Map(observed.map((r) => [r.date, r]));
  const days = Array.from({ length: +last.slice(8) }, (_, i) => {
    const date = shift(first, i);
    return { date, future: date > today, row: lookup.get(date) || null };
  });
  const calendarRows = data.days.filter((r) => r.date.startsWith(month) && r.date <= today);
  const known = days.filter((d) => !d.future && d.row?.words !== null && d.row?.words !== undefined);
  const weekdays = Array.from({ length: 7 }, (_, weekday) => {
    const sample = calendarRows.filter((r) => (new Date(r.date + 'T12:00:00Z').getUTCDay() + 6) % 7 === weekday);
    return { weekday, days: sample.length, words: sample.length ? sum(sample.map((r) => r.words), true) : null, average: sample.length ? sum(sample.map((r) => r.words), true) / sample.length : null };
  });
  return {
    first,
    last,
    offset: (new Date(first + 'T12:00:00Z').getUTCDay() + 6) % 7,
    days,
    weekdays,
    calendarDays: calendarRows.length,
    knownWords: known.length,
    totalWords: sum(known.map((d) => d.row.words), true),
    maximum: Math.max(0, ...known.map((d) => d.row.words))
  };
}

export function weekEvidence(source, today, selected = today) {
  const data = normalize(source);
  const daily = weekReport(source, today, selected);
  const report = data.weeklyReports.find((r) => r.start === daily.start) || null;
  const observed = observedDays(source).filter((r) => r.date >= daily.start && r.date <= daily.end && r.date <= today);
  const knownWords = observed.filter((r) => r.words !== null);
  const knownTimes = observed.filter((r) => r.durationMinutes !== null);
  const previous = data.weeklyReports.find((r) => r.start === shift(daily.start, -7)) || null;
  return {
    daily,
    report,
    observed,
    knownWords: knownWords.length,
    knownTimes: knownTimes.length,
    observedWords: sum(knownWords.map((r) => r.words), true),
    observedMinutes: sum(knownTimes.map((r) => r.durationMinutes)),
    comparison: report && previous && report.end < today
      ? { previousWords: previous.words, delta: report.words - previous.words, ratio: previous.words ? (report.words - previous.words) / previous.words : null }
      : daily.comparison,
    reconciliation: report && daily.totalWords !== null
      ? { calendarDays: daily.recordedDays, dailyWords: daily.totalWords, sourceWords: report.words, equal: daily.totalWords === report.words }
      : null
  };
}

const WritingModel = Object.freeze({
  words,
  minutes,
  validDate,
  shift,
  weekStart,
  emptySource,
  template,
  dayInput,
  normalize,
  overview,
  weekReport,
  history,
  observedDays,
  observedDaysFromNormalized,
  reportAnalysis,
  monthReport,
  weekEvidence
});

export default WritingModel;
