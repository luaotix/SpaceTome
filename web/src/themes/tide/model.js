/* Both the gallery and the accessible catalogue read the same daily snapshot.
 * Geometry only encodes a magnitude. Labels always use the unscaled reading. */
import { build, finite, shift } from '../../overview/overview-model.js';
import { scoreForDisplay } from '../../score/activity-score-model.js';
import { layouts } from '../../keyboard/keyboard-heatmap-view.js';
import { allocatePositions, isUnreportedPosition, primaryKeyCounts, positionInfo } from '../../keyboard/key-positions.js';
import { hourlyActivity, hourRange } from '../../shared/hourly-activity.js';
import { formatDate, todayLocal, validDate } from '../../shared/dates.js';
import { duration, number } from '../../shared/format.js';

const measure = (n, unit = '次') => finite(n) ? number(n, 2) + ' ' + unit : '—';

function reef(heatmap, layoutId) {
  const { keys, bounds } = layouts[layoutId];
  const primary = heatmap && primaryKeyCounts(heatmap);
  const positions = primary && allocatePositions(primary, layoutId);
  return keys.map(key => {
    const info = positionInfo(key.id, primary, layoutId);
    const unreported = Boolean(positions && isUnreportedPosition(key.id, positions));
    return {
      id: key.id, name: key.physical || info.name || key.label, legend: key.label,
      x: (key.x + key.width / 2) / bounds.width, y: (key.y + key.height / 2) / bounds.height,
      width: key.width / bounds.width, height: key.height / bounds.height,
      value: positions && !unreported ? positions[key.id] || 0 : null,
      unreported, estimated: Boolean(positions && info.estimated)
    };
  });
}

export function exhibition(snapshot, selected, layoutId = 'standard108') {
  if (!Object.hasOwn(layouts, layoutId)) layoutId = 'standard108';
  const today = validDate(snapshot?.today) ? snapshot.today : todayLocal();
  const date = validDate(selected) && selected <= today ? selected : today;
  const report = snapshot?.sources ? snapshot : { today, sources: {}, version: 2 };
  const { sources } = report;
  const info = build(sources.space, report, date);
  const rhythm = hourlyActivity(info.textDay, info.keyDay, today, info.text, info.keyboard);
  const hours = Array.from({ length: 24 }, (_, hour) => ({
    name: hourRange(hour), peak: rhythm.chars?.peaks.includes(hour), value: rhythm.chars?.values[hour] ?? null,
    keys: rhythm.keys?.values[hour] ?? null, clicks: rhythm.clicks?.values[hour] ?? null,
    shares: [rhythm.chars, rhythm.keys, rhythm.clicks].map(series => series?.shares[hour] ?? null)
  }));
  const records = new Map(info.writingDays.map(day => [day.date, day]));
  const week = Array.from({ length: 7 }, (_, i) => {
    const day = shift(date, i - 6), row = records.get(day);
    return { date: day, name: formatDate(day), value: row?.words ?? null, minutes: row?.durationMinutes ?? null,
      source: row?.wordSource, timeSource: row?.durationSource };
  });
  const actions = (info.actions || []).map(item => {
    const meta = report.actionLabels?.[item.id];
    return { ...item, name: meta?.label || '功能 ' + item.id, key: meta?.key, value: item.total };
  });
  const sides = [info.spaceDay?.leftCombo, info.spaceDay?.rightCombo].map(n => finite(n) ? n : null);
  // A summary can exist without the individual action breakdown.
  if (!actions.length) actions.push({
    name: '空格组合', value: info.metrics.combos.value, left: sides[0], right: sides[1], summary: true
  });
  const status = {};
  for (const name of ['keystats', 'space', 'windinput', 'writing']) {
    const source = sources[name];
    status[name] = !snapshot || (report.liveSources && !source) ? '等候同步'
      : source?.status === 'error' || source?.status === 'stale' ? '来源未更新' : '';
  }
  return { date, layoutId, status, keys: reef(info.heatmap, layoutId), sides, actions, hours, week,
    metrics: info.metrics, peak: rhythm.hour, limited: rhythm.limited, score: scoreForDisplay(report, date) };
}

export function label(model, page, index = 0) {
  const { date, status, score, metrics } = model;
  const list = { keyboard: model.keys, space: model.actions, text: model.hours, writing: model.week }[page];
  const item = list?.[index] || list?.[0];
  const day = item?.date || date;
  const tag = (title, value, note, rows) => ({ title, value, note, rows, day, count: list?.length || 1 });
  const missing = '当日暂无记录';
  switch (page) {
    case 'keyboard':
      return tag(item.name, measure(item.value),
        item.unreported ? '硬件功能键，来源未独立上报' : status.keystats || (item.value === null ? missing
          : '礁石越高，该键使用越多'),
        [['配列', layouts[model.layoutId].name], ['当日键击', measure(metrics.keys.value)]]);
    case 'space':
      return tag(item.name, measure(item.value), status.space || (item.summary
        ? item.value === null ? missing : item.value === 0 ? '当天没有组合触发' : '仅有当日汇总'
        : item.key ? '空格 ＋ ' + item.key : '左右空格合计'),
        [['左空格', measure(item.left)], ['右空格', measure(item.right)], ['当日组合', measure(metrics.combos.value)]]);
    case 'text':
      return tag(item.name, measure(item.value, '字符'), model.limited || status.windinput || status.keystats
        || (item.value === null && item.keys === null && item.clicks === null ? '该时段暂无记录' : item.peak ? '输入字符高峰时段' : '三道光纹分别按各自全天占比起伏'),
        [['实体键击', measure(item.keys)], ['鼠标点击', measure(item.clicks)]]);
    case 'writing':
      return tag(item.name, measure(item.value, '字'), status.writing || (item.source === 'weekly-peak' ? '周报峰值'
        : item.value === null ? '未记录字数，只留帆架' : item.value === 0 ? '已记录零字，帆面留白' : '每日记录'),
        [['写作时长' + (item.timeSource === 'weekly-peak' ? '（周报）' : ''), duration(item.minutes)],
          ['七日有字数记录', number(metrics.writing.periodDays) + ' 天']]);
    default:
      return tag('综合评分', measure(score.score, '分'), status.keystats || status.space
        || (score.score === null ? missing : score.grade ? '评级 ' + score.grade : '当日未评级'),
        [['键击', measure(metrics.keys.value)], ['组合', measure(metrics.combos.value)],
          ['输入', measure(metrics.chars.value, '字符')], ['写作', measure(metrics.writing.value, '字')]]);
  }
}
