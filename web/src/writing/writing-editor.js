import { request } from '../core/api.ts';
/* Daily writing record editor and weekly report sheet editor. */
import { el, setText as set, node } from '../shared/dom.js';
import { number, duration } from '../shared/format.js';
import { formatDate as dateText, weekdayName as weekday, setDateInput } from '../shared/dates.js';
import { KEYS, writingWeekDraftKey, readSession, writeSession, readSessionJson, writeSessionJson, removeSession } from '../shared/storage.js';
import * as M from './writing-model.js';

const clone = (value) => (value == null ? null : JSON.parse(JSON.stringify(value)));

export function entryFactsText(row) {
  return [
    row?.words != null ? number(row.words) + ' 字' : null,
    row?.durationMinutes != null ? duration(row.durationMinutes) : null
  ].filter(Boolean).join(' · ');
}

export function trendMark(kind) {
  if (!kind) return node('span', '', 'wr-source-arrow');
  const mark = node('span', ({ up: '↑', down: '↓', flat: '→' })[kind] || '', 'wr-source-arrow');
  mark.title = '周报标注：' + ({ up: '上升', down: '下降', flat: '持平' })[kind];
  return mark;
}

export function weekFigures(report) {
  const late = report?.latestWriting;
  const dayText = (day) => (day == null ? '' : weekday(day));
  return [
    { value: report?.durationMinutes, unit: '分钟', trend: report?.trends.durationMinutes },
    { value: report?.words, unit: '字', trend: report?.trends.words },
    { value: report?.outperformedPercent, unit: '%', trend: report?.trends.outperformedPercent },
    { value: late?.time, detail: late ? [weekday(late.weekday), late.period].filter(Boolean).join(' ') : '' },
    { value: report?.highestDayWords, unit: '字', detail: dayText(report?.highestDayWeekday) },
    { value: report?.longestDayMinutes, unit: '分钟', detail: dayText(report?.longestDayWeekday) }
  ];
}

const figureText = (value) => (value == null ? '—' : typeof value === 'number' ? number(value, 20) : value);

export function figureCaption({ value, unit, detail }) {
  const suffix = value != null && unit ? (unit === '%' ? '' : ' ') + unit : '';
  return (detail ? detail + ' ' : '') + figureText(value) + suffix;
}

export function createWritingEditor({ getContext, acceptWriting, onDaySaved, onSelectWeek }) {
  // A draft owns its original row until saved or explicitly replaced, even when the dashboard refreshes.
  const entry = { date: '', words: '', durationMinutes: '', expected: null, baseline: '', dirty: false, busy: false, status: '', tone: '', conflict: null };
  let entryRestored = false;
  const entryValues = () => ({ date: entry.date, words: entry.words, durationMinutes: entry.durationMinutes });

  function rememberEntry() {
    if (entry.dirty) writeSessionJson(KEYS.writingDayDraft, { ...entryValues(), expected: entry.expected, baseline: entry.baseline });
    else removeSession(KEYS.writingDayDraft);
  }

  function entryMessage(text, tone = '') {
    entry.status = text;
    entry.tone = tone;
    renderEntry();
  }

  function renderEntry() {
    const { today } = getContext();
    const date = el('wr-entry-date');
    setDateInput(date, entry.date);
    date.disabled = entry.busy;
    for (const [id, key] of [['wr-entry-words', 'words'], ['wr-entry-minutes', 'durationMinutes']]) {
      const input = el(id);
      if (input.value !== entry[key]) input.value = entry[key];
      input.disabled = entry.busy;
    }
    date.max = today;
    el('wr-entry-form').setAttribute('aria-busy', String(entry.busy));
    el('wr-entry-form').dataset.dirty = String(entry.dirty);
    el('wr-entry-save').disabled = entry.busy || Boolean(entry.conflict);
    set('wr-entry-save', entry.busy ? '正在保存…' : '保存这一天');
    set('wr-entry-status', entry.status || (entry.dirty ? '有未保存的输入。' : entry.expected ? '已载入这一天的记录，修改后可直接保存。' : '填写当天字数后保存。'));
    el('wr-entry-status').dataset.tone = entry.tone;
    const box = el('wr-entry-conflict');
    box.hidden = !entry.conflict;
    if (entry.conflict) {
      set('wr-entry-current', entry.conflict.current ? `${dateText(entry.date)} · 已保存 ${entryFactsText(entry.conflict.current)}` : `${dateText(entry.date)} · 当前没有已保存的每日记录`);
      el('wr-entry-load').disabled = entry.busy;
      el('wr-entry-overwrite').disabled = entry.busy;
    }
  }

  function prepareEntry(date, current = undefined) {
    const { today, source, rowAt } = getContext();
    if (!M.validDate(date) || date > today) return;
    const row = current === undefined ? rowAt(date) : current;
    const observed = current === undefined ? M.observedDays(source).find((item) => item.date === date) : null;
    entry.date = date;
    entry.words = String(row?.words ?? observed?.words ?? '');
    entry.durationMinutes = String(row?.durationMinutes ?? '');
    entry.expected = clone(row);
    entry.baseline = JSON.stringify(entryValues());
    entry.dirty = false;
    entry.conflict = null;
    entry.status = '';
    entry.tone = '';
    rememberEntry();
    renderEntry();
  }

  function restoreEntry() {
    if (entryRestored) return;
    entryRestored = true;
    const { today } = getContext();
    const saved = readSessionJson(KEYS.writingDayDraft, null);
    if (saved && M.validDate(saved.date) && saved.date <= today && typeof saved.words === 'string' && typeof saved.durationMinutes === 'string' && typeof saved.baseline === 'string' && (saved.expected === null || (typeof saved.expected === 'object' && saved.expected.date === saved.date))) {
      Object.assign(entry, { date: saved.date, words: saved.words, durationMinutes: saved.durationMinutes, expected: clone(saved.expected), baseline: saved.baseline, dirty: true, status: '已保留上次未保存的输入。' });
      return;
    }
    prepareEntry(today);
  }

  function syncEntryWithSource(rowAt) {
    if (!entry.dirty && !entry.busy) {
      const current = JSON.stringify(rowAt(entry.date));
      if (current !== JSON.stringify(entry.expected)) prepareEntry(entry.date);
    }
  }

  function selectEntryDay(date) {
    if (entry.busy) return;
    if (entry.dirty) {
      if (entry.date !== date) entryMessage(`已保留 ${dateText(entry.date)} 尚未保存的输入；当前查看 ${dateText(date)}。`);
      return;
    }
    prepareEntry(date);
  }

  function editEntry(event) {
    if (entry.busy) return;
    const { today, rowAt } = getContext();
    const key = event.target.id === 'wr-entry-date' ? 'date' : event.target.id === 'wr-entry-words' ? 'words' : 'durationMinutes';
    const value = event.target.value;
    if (key === 'date' && value !== entry.date) {
      if (!entry.dirty && M.validDate(value) && value <= today) {
        prepareEntry(value);
        return;
      }
      entry.expected = clone(rowAt(value));
      entry.conflict = null;
    }
    entry[key] = value;
    entry.dirty = JSON.stringify(entryValues()) !== entry.baseline;
    entry.status = '';
    entry.tone = '';
    rememberEntry();
    renderEntry();
  }

  async function writingRequest(url, signal, options = {}) {
    const response = await request(url, { cache: 'no-store', signal, ...options });
    const body = await response.json().catch(() => { throw new Error('保存结果无法读取'); });
    return { response, body };
  }

  async function syncConflict(collection, key, id, current, signal) {
    const { rawWriting } = getContext();
    let latest = null;
    try {
      const result = await writingRequest('/api/activity?icons=0', signal);
      if (result.response.ok && M.normalize(result.body.sources?.writing).valid) latest = result.body.sources.writing;
    } catch {}
    if (!latest) {
      latest = clone(rawWriting || M.emptySource());
      latest[collection] = (latest[collection] || []).filter((row) => row[key] !== id);
      if (current) {
        latest[collection].push(clone(current));
        latest.status = 'ok';
      }
      latest[collection].sort((a, b) => a[key].localeCompare(b[key]));
    }
    acceptWriting?.(latest);
    return clone(latest[collection]?.find((row) => row[key] === id));
  }

  async function postWriting(payload, signal) {
    // The existing loopback writer accepts daily records and explicitly typed weekly records.
    let result = await writingRequest('/api/writing/day', signal, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(payload) });
    if (result.response.status !== 202) return result;
    const job = typeof result.body.job === 'string' ? result.body.job : result.body.job?.id;
    if (typeof job !== 'string' || !job) throw new Error('保存任务没有返回有效编号');
    for (let attempt = 0; attempt < 60; attempt++) {
      await new Promise((resolve) => setTimeout(resolve, 250));
      result = await writingRequest('/api/writing/jobs/' + encodeURIComponent(job), signal);
      if (result.response.status !== 202) return result;
    }
    throw new Error('保存尚未完成，请稍后刷新核对后重试');
  }

  async function saveEntry(replaceConflict = false) {
    const { today } = getContext();
    if (entry.busy || (!replaceConflict && entry.conflict)) return;
    const parsed = M.dayInput(entryValues(), today);
    if (!parsed.valid) {
      entryMessage(parsed.error, 'error');
      el(parsed.field === 'date' ? 'wr-entry-date' : parsed.field === 'words' ? 'wr-entry-words' : 'wr-entry-minutes').focus();
      return;
    }
    if (location.protocol !== 'http:' || location.hostname !== '127.0.0.1') {
      entryMessage('请从正在运行的迹录页面保存；输入已保留。', 'error');
      return;
    }
    const expected = clone(replaceConflict ? entry.conflict.current : entry.expected);
    const payload = { version: 1, ...parsed.value, expected };
    entry.dirty = true;
    rememberEntry();
    entry.busy = true;
    entry.status = '正在保存这一天的记录…';
    entry.tone = '';
    renderEntry();
    const controller = new AbortController(), timer = setTimeout(() => controller.abort(), 20000);
    try {
      const result = await postWriting(payload, controller.signal);
      if (result.response.status === 409) {
        if (!Object.prototype.hasOwnProperty.call(result.body, 'current')) throw new Error(result.body.error || '记录已发生变化，请刷新后重试');
        const current = result.body.current;
        if (current !== null && (!current || current.date !== payload.date || !M.words(current.words) || (current.durationMinutes != null && !M.minutes(current.durationMinutes)))) {
          throw new Error('当前保存值无法读取，输入已保留');
        }
        entry.conflict = { current: clone(current) };
        entry.conflict.current = await syncConflict('days', 'date', payload.date, current, controller.signal);
        entryMessage('这一天的记录已被更新，请选择要保留的内容。', 'error');
        return;
      }
      if (!result.response.ok || result.body.ok !== true) throw new Error(result.body.error || `保存未完成（${result.response.status}）`);
      if (!['saved', 'unchanged'].includes(result.body.mode) || result.body.date !== payload.date || !M.normalize(result.body.writing).valid) {
        throw new Error('保存结果格式不完整，请稍后刷新核对');
      }
      const saved = result.body.writing.days.find((row) => row.date === payload.date);
      if (!saved || saved.words !== payload.words || (saved.durationMinutes ?? null) !== payload.durationMinutes) {
        throw new Error('保存结果与输入不同，请刷新后核对');
      }
      onDaySaved?.(payload.date);
      if (!acceptWriting?.(result.body.writing)) throw new Error('记录已保存，页面更新未完成，请刷新查看');
      prepareEntry(payload.date, saved);
      entryMessage(result.body.mode === 'unchanged' ? '记录已一致，无需重复保存。' : `${dateText(payload.date)}已保存 · ${entryFactsText(saved)}`, 'success');
    } catch (error) {
      entryMessage((error.name === 'AbortError' ? '保存等待超时，请稍后刷新核对。' : error.message) + ' 输入已保留。', 'error');
    } finally {
      clearTimeout(timer);
      entry.busy = false;
      renderEntry();
    }
  }

  for (const id of ['wr-entry-date', 'wr-entry-words', 'wr-entry-minutes']) el(id).addEventListener('input', editEntry);
  el('wr-entry-form').addEventListener('submit', (event) => { event.preventDefault(); saveEntry(); });
  el('wr-entry-load').addEventListener('click', () => {
    if (!entry.busy && entry.conflict) {
      prepareEntry(entry.date, entry.conflict.current);
      entryMessage('已载入当前保存值。');
    }
  });
  el('wr-entry-overwrite').addEventListener('click', () => { if (entry.conflict) saveEntry(true); });

  const weekForm = el('wr-week-form');
  const weekSheet = el('wr-week-editor');
  const weekFields = weekForm ? [...weekForm.querySelectorAll('[name]')] : [];
  const weekEditor = { start: '', expected: null, dirty: false, busy: false, editing: false, conflict: null, message: '', tone: '' };
  const weekRow = (start) => getContext().rawWriting?.weeklyReports?.find((row) => row.start === start) || null;

  function renderSheetFigures(report) {
    const cells = weekSheet.querySelectorAll('.wr-sheet-reading');
    weekFigures(report).forEach(({ value, unit, trend, detail }, index) => {
      const cell = cells[index], line = node('p');
      line.append(node('strong', figureText(value), value == null ? 'is-missing' : ''));
      if (value != null && unit) line.append(node('span', unit));
      if (trend) line.append(trendMark(trend));
      cell.replaceChildren(line);
      if (detail) cell.append(node('small', detail));
    });
  }

  function weekFieldsFrom(row) {
    const values = {
      ...row,
      latestWeekday: row?.latestWriting?.weekday,
      latestPeriod: row?.latestWriting?.period,
      latestTime: row?.latestWriting?.time,
      wordsTrend: row?.trends?.words,
      durationTrend: row?.trends?.durationMinutes,
      rankTrend: row?.trends?.outperformedPercent
    };
    return Object.fromEntries(weekFields.map((field) => [field.name, String(values[field.name] ?? '')]));
  }
  const readWeekFields = () => Object.fromEntries(weekFields.map((field) => [field.name, field.value]));

  function rememberWeek() {
    const key = writingWeekDraftKey(weekEditor.start);
    writeSession(KEYS.writingWeekSelection, weekEditor.start);
    if (weekEditor.dirty) writeSessionJson(key, { expected: weekEditor.expected, values: readWeekFields() });
    else removeSession(key);
  }

  function restoreWeekSelection() {
    const { today } = getContext();
    const start = readSession(KEYS.writingWeekSelection);
    if (weekForm && M.validDate(start) && M.weekStart(start) === start && start <= today) return start;
    return '';
  }

  function loadWeekFields(start, row, restoreDraft) {
    if (weekEditor.start !== start) weekEditor.editing = !row;
    Object.assign(weekEditor, { start, expected: clone(row), dirty: false, conflict: null, message: '', tone: '' });
    let values = weekFieldsFrom(row);
    if (restoreDraft) {
      const draft = readSessionJson(writingWeekDraftKey(start), null);
      if (draft && (draft.expected === null || draft.expected?.start === start) && weekFields.every((f) => typeof draft.values?.[f.name] === 'string')) {
        values = draft.values;
        weekEditor.expected = draft.expected;
        weekEditor.dirty = true;
        weekEditor.editing = true;
        weekEditor.message = '已保留这份周报尚未保存的输入。';
      }
    }
    for (const field of weekFields) field.value = values[field.name];
  }

  function renderWeekEditor() {
    const { state, today } = getContext();
    const current = weekRow(state.week);
    if (!weekEditor.busy && (weekEditor.start !== state.week || (!weekEditor.dirty && !weekEditor.conflict && JSON.stringify(weekEditor.expected) !== JSON.stringify(current)))) {
      loadWeekFields(state.week, current, true);
    }
    const date = el('wr-week-date');
    date.max = today;
    date.disabled = weekEditor.busy;
    setDateInput(date, weekEditor.start);
    weekForm.setAttribute('aria-busy', String(weekEditor.busy));
    weekForm.dataset.dirty = String(weekEditor.dirty);
    for (const field of weekFields) field.disabled = weekEditor.busy;
    el('wr-week-save').disabled = weekEditor.busy || Boolean(weekEditor.conflict);
    set('wr-week-save', weekEditor.busy ? '正在保存…' : '保存周报');
    let hint = weekEditor.dirty ? '本周有未保存的输入。' : '';
    weekSheet.dataset.mode = weekEditor.editing ? 'edit' : 'read';
    const edit = el('wr-week-edit');
    edit.querySelector('span').textContent = weekEditor.dirty ? '继续填写' : current ? '编辑周报' : '填写周报';
    edit.setAttribute('aria-expanded', String(weekEditor.editing));
    edit.disabled = weekEditor.busy;
    el('wr-week-close').disabled = weekEditor.busy;
    for (const button of weekForm.querySelectorAll('[data-direction]')) {
      button.disabled = weekEditor.busy;
      button.setAttribute('aria-pressed', String(button.parentElement.querySelector('input').value === button.dataset.direction));
    }
    if (!hint && weekEditor.editing) hint = '可粘贴带单位的数值，按 Enter 跳到下一项。';
    set('wr-week-status', weekEditor.message || hint);
    el('wr-week-status').dataset.tone = weekEditor.tone;
    el('wr-week-conflict').hidden = !weekEditor.conflict;
    if (weekEditor.conflict) {
      const row = weekEditor.conflict.current;
      let savedValues = row ? `当前已保存 ${number(row.words)} 字，${duration(row.durationMinutes)}。` : '当前没有已保存的周报。';
      if (row) {
        const previous = weekFigures(weekEditor.expected), labels = weekSheet.querySelectorAll('.wr-sheet-cell h4');
        const changed = weekFigures(row).flatMap((figure, i) => {
          const before = previous[i];
          if (before.value === figure.value && before.trend === figure.trend && before.detail === figure.detail) return [];
          const arrow = figure.trend === 'up' ? ' ↑' : figure.trend === 'down' ? ' ↓' : '';
          return [labels[i].textContent + ' ' + figureCaption(figure) + arrow];
        });
        if (changed.length) savedValues = '最新保存值为' + changed.join('、') + '。';
      }
      set('wr-week-current', savedValues);
      el('wr-week-load').disabled = weekEditor.busy;
      el('wr-week-overwrite').disabled = weekEditor.busy;
    }
  }

  function weekMessage(message, tone = '') {
    weekEditor.message = message;
    weekEditor.tone = tone;
    renderWeekEditor();
  }

  function readWeekReport() {
    const values = readWeekFields(), optional = (name) => (values[name] === '' ? null : Number(values[name]));
    const report = {
      start: weekEditor.start,
      end: M.shift(weekEditor.start, 6),
      words: Number(values.words),
      durationMinutes: Number(values.durationMinutes),
      outperformedPercent: optional('outperformedPercent'),
      highestDayWords: optional('highestDayWords'),
      highestDayWeekday: optional('highestDayWeekday'),
      longestDayMinutes: optional('longestDayMinutes'),
      longestDayWeekday: optional('longestDayWeekday'),
      latestWriting: null,
      trends: {}
    };
    function invalid(field, message) {
      weekMessage(message, 'error');
      field.focus();
      return null;
    }
    for (const field of weekFields) {
      if (!field.validity.valid) {
        const label = field.closest('.wr-sheet-cell')?.querySelector('h4').textContent || field.labels[0].textContent.trim();
        return invalid(field, field.validity.valueMissing ? '请填写' + label + '。' : label + '的填写有误，请检查。');
      }
    }
    if (values.latestTime || values.latestWeekday !== '' || values.latestPeriod.trim()) {
      if (!values.latestTime || values.latestWeekday === '') {
        return invalid(weekForm.elements.namedItem(!values.latestTime ? 'latestTime' : 'latestWeekday'), '最晚码字请同时填写星期和时刻。');
      }
      report.latestWriting = { weekday: optional('latestWeekday'), time: values.latestTime, period: values.latestPeriod.trim() };
    }
    for (const [peak, day, total, label] of [['highestDayWords', 'highestDayWeekday', 'words', '单日最高码字'], ['longestDayMinutes', 'longestDayWeekday', 'durationMinutes', '单日最长码字']]) {
      if (report[day] !== null && report[peak] === null) return invalid(weekForm.elements[peak], '请填写' + label + '的数值，或清空对应星期。');
      if (report[peak] !== null && report[peak] > report[total]) return invalid(weekForm.elements[peak], label + '不能超过本周合计。');
    }
    for (const [key, field] of [['words', 'wordsTrend'], ['durationMinutes', 'durationTrend'], ['outperformedPercent', 'rankTrend']]) {
      if (values[field]) report.trends[key] = values[field];
    }
    return report;
  }

  async function saveWeek(replaceConflict = false) {
    if (weekEditor.busy || (weekEditor.conflict && !replaceConflict)) return;
    const report = readWeekReport();
    if (!report) return;
    if (location.protocol !== 'http:' || location.hostname !== '127.0.0.1') {
      weekMessage('请从正在运行的迹录页面保存，填写内容已保留。', 'error');
      return;
    }
    const expected = replaceConflict ? weekEditor.conflict.current : weekEditor.expected;
    const payload = { version: 1, kind: 'week', report, expected };
    weekEditor.dirty = true;
    rememberWeek();
    weekEditor.busy = true;
    weekMessage('正在保存这份周报…');
    const controller = new AbortController(), timer = setTimeout(() => controller.abort(), 20000);
    try {
      const { response, body } = await postWriting(payload, controller.signal);
      if (response.status === 409) {
        if (!('current' in body) || (body.current !== null && body.current?.start !== report.start)) {
          throw new Error('当前周报无法读取，请刷新后重试。');
        }
        weekEditor.conflict = { current: body.current };
        weekEditor.conflict.current = await syncConflict('weeklyReports', 'start', report.start, body.current, controller.signal);
        weekMessage('这份周报已在别处修改，请选择要保留的版本。', 'error');
        return;
      }
      if (!response.ok || body.ok !== true) throw new Error(body.error || '周报保存失败，请稍后重试。');
      const saved = body.writing?.weeklyReports?.find((row) => row.start === report.start);
      if (!['saved', 'unchanged'].includes(body.mode) || body.start !== report.start || !saved || JSON.stringify(weekFieldsFrom(saved)) !== JSON.stringify(weekFieldsFrom(report)) || !acceptWriting?.(body.writing)) {
        throw new Error('保存结果尚未确认，请刷新核对。');
      }
      const returnFocus = weekSheet?.contains(document.activeElement);
      loadWeekFields(report.start, saved, false);
      rememberWeek();
      weekEditor.editing = false;
      weekMessage(body.mode === 'unchanged' ? '这份周报已保存，内容一致。' : `已保存 ${dateText(report.start)}至${dateText(report.end)}的周报。`, 'success');
      if (returnFocus) requestAnimationFrame(() => el('wr-week-edit').focus({ preventScroll: true }));
    } catch (error) {
      weekMessage(error.name === 'AbortError' ? '保存等待超时，输入已保留，可以重试。' : error.message, 'error');
    } finally {
      clearTimeout(timer);
      weekEditor.busy = false;
      renderWeekEditor();
    }
  }

  function pasteWeekFigure(event) {
    const field = event.target;
    if (!field.hasAttribute('data-report-primary') || weekEditor.busy) return;
    const raw = event.clipboardData.getData('text/plain'), text = raw.normalize('NFKC').trim();
    const cell = field.closest('.wr-sheet-cell'), day = cell.querySelector('[data-wr-weekday]');
    let weekdayChar, period, direction, value;
    if (field.type === 'time') {
      const match = text.match(/^(?:(?:周|星期)([一二三四五六日天])\s*)?([\u3400-\u9fff]{1,20})?\s*((?:[01]?\d|2[0-3]):[0-5]\d)$/u);
      if (!match) return;
      [, weekdayChar, period, value] = match;
      value = value.padStart(5, '0');
    } else {
      const match = text.match(/^(?:(?:周|星期)([一二三四五六日天])\s*)?((?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)\s*(分钟|字|%)?\s*([↑↓])?$/u);
      if (!match) return;
      const [, reportDay, numeral, unit, arrow] = match;
      if ((unit && unit !== cell.querySelector('.wr-sheet-value span').textContent) || (reportDay && !day) || (arrow && !cell.querySelector('.wr-sheet-trend'))) return;
      if (raw === numeral && !numeral.includes(',')) return;
      value = numeral.replaceAll(',', '');
      weekdayChar = reportDay;
      direction = arrow;
    }
    event.preventDefault();
    field.value = value;
    if (weekdayChar) day.value = String('一二三四五六日'.indexOf(weekdayChar === '天' ? '日' : weekdayChar));
    if (period) weekForm.elements.latestPeriod.value = period;
    if (direction) cell.querySelector('.wr-sheet-trend input').value = direction === '↑' ? 'up' : 'down';
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }

  if (weekForm) {
    const edit = el('wr-week-edit'), fields = [...weekForm.querySelectorAll('[data-report-primary]')];
    edit.addEventListener('click', () => {
      weekEditor.editing = true;
      weekMessage('');
      fields[0].focus({ preventScroll: true });
    });
    el('wr-week-close').addEventListener('click', () => {
      weekEditor.editing = false;
      weekMessage(weekEditor.dirty ? '已保留草稿。' : '');
      edit.focus({ preventScroll: true });
    });
    weekForm.addEventListener('click', (event) => {
      const button = event.target.closest('button[data-direction]');
      if (!button || weekEditor.busy) return;
      const field = button.closest('.wr-sheet-trend').querySelector('input');
      field.value = field.value === button.dataset.direction ? '' : button.dataset.direction;
      field.dispatchEvent(new Event('input', { bubbles: true }));
    });
    weekForm.addEventListener('paste', pasteWeekFigure);
    weekForm.addEventListener('keydown', (event) => {
      if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229 || !event.target.hasAttribute('data-report-primary')) return;
      event.preventDefault();
      (fields[fields.indexOf(event.target) + 1] || el('wr-week-save')).focus();
    });
    for (const select of weekForm.querySelectorAll('[data-wr-weekday]')) {
      select.add(new Option('星期', ''));
      for (let day = 0; day < 7; day++) select.add(new Option(weekday(day), String(day)));
    }
    el('wr-week-date').addEventListener('change', (event) => {
      const { today } = getContext();
      if (!weekEditor.busy && M.validDate(event.target.value) && event.target.value <= today) {
        onSelectWeek?.(event.target.value);
        rememberWeek();
      }
    });
    weekForm.addEventListener('input', (event) => {
      if (!event.target.name || weekEditor.busy) return;
      weekEditor.dirty = JSON.stringify(readWeekFields()) !== JSON.stringify(weekFieldsFrom(weekEditor.expected));
      rememberWeek();
      weekMessage('');
    });
    weekForm.addEventListener('submit', (event) => { event.preventDefault(); saveWeek(); });
    el('wr-week-load').addEventListener('click', () => {
      if (!weekEditor.busy && weekEditor.conflict) {
        loadWeekFields(weekEditor.start, weekEditor.conflict.current, false);
        rememberWeek();
        weekMessage('已载入当前保存值。');
      }
    });
    el('wr-week-overwrite').addEventListener('click', () => { if (weekEditor.conflict) saveWeek(true); });
  }

  return {
    get weekBusy() { return weekEditor.busy; },
    hasWeekForm: Boolean(weekForm),
    selectEntryDay,
    prepareEntry,
    restoreEntry,
    syncEntryWithSource,
    renderEntry,
    restoreWeekSelection,
    renderWeekEditor,
    renderSheetFigures,
  };
}
