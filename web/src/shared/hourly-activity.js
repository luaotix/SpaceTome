import { number, shareFraction } from './format.js';

export const hourLabel = hour => String(hour).padStart(2, '0') + ':00';
export const hourRange = hour => hourLabel(hour) + ' — ' + hourLabel(hour + 1);

function series(label, unit, hours, date, today, source) {
  if (!Array.isArray(hours) || hours.length !== 24 || !hours.every(n => Number.isSafeInteger(n) && n >= 0)) return null;
  let end = 23;
  const stamp = source?.sourceUpdatedAt || source?.lastSuccessAt || '';
  const savedTime = stamp.slice(0, 10) === date ? stamp.slice(11, 16) : '';
  if (date === today) {
    const savedHour = savedTime ? Number(savedTime.slice(0, 2)) : -1;
    // Keep every recorded event, including one after a clock change. Leave the unobserved tail empty.
    end = Math.max(hours.reduce((last, n, h) => n > 0 ? h : last, -1),
      Number.isInteger(savedHour) && savedHour < 24 ? savedHour : -1);
  }
  const values = hours.map((n, h) => h <= end ? n : null);
  const total = hours.reduce((sum, n) => sum + n, 0);
  const shares = values.map(n => total > 0 && n !== null ? n / total : null);
  const max = Math.max(...hours);
  const peaks = max ? hours.flatMap((n, h) => n === max ? [h] : []) : [];
  return { label, unit, values, total, shares, peaks, end, savedTime };
}

// Each share has its own unit and denominator. Daily totals alone cannot reconstruct a curve.
export function hourlyActivity(textDay, keyDay, today, textSource, keySource) {
  const date = textDay?.date || keyDay?.date;
  const chars = series('清风字符', '字符', textDay?.hours, date, today, textSource);
  const keys = series('实体键击', '次', keyDay?.hourlyKeyPresses, date, today, keySource);
  const clicks = series('鼠标点击', '次', keyDay?.hourlyClicks, date, today, keySource);
  const lines = [chars, keys, clicks].filter(Boolean);
  const primary = lines.find(s => s.total > 0) || lines[0];
  const peers = lines.filter(s => s !== primary && s.total > 0);
  let limited = '';
  if (chars?.total > 0 && (keys?.total > 0 || clicks?.total > 0) && date === today) {
    if ([textSource?.status, keySource?.status].some(s => s === 'stale' || s === 'error')) {
      limited = '有来源沿用上次保存值，跨来源高峰暂缓比较。';
    } else if (chars.end !== (keys || clicks).end) {
      limited = '两边最后保存的小时不同，跨来源高峰暂缓比较。';
    }
  }
  const hour = primary?.peaks[0];
  const tie = primary?.peaks.length > 1 ? `，共 ${number(primary.peaks.length)} 个时段并列` : '';
  let peakNote = '', gapNote = '';
  if (hour !== undefined && !limited && peers.length) {
    peakNote = `${hourLabel(hour)} 这一小时集中了当天${[primary, ...peers].map(s => s.label + '的 ' + shareFraction(s.shares[hour])).join('、')}。`;
    const groups = new Map();
    for (const peer of peers) {
      const h = peer.peaks.includes(hour) ? hour : peer.peaks[0];
      if (!groups.has(h)) groups.set(h, []);
      groups.get(h).push(peer.label);
    }
    for (const [h, labels] of groups) {
      peakNote += h === hour ? [primary.label, ...labels].join('与') + '在此同达高峰。'
        : labels.join('与') + '在 ' + hourLabel(h) + ' 达峰。';
    }
    let gap = 0, other, at;
    for (const peer of peers) {
      for (let i = 0; i < 24; i++) {
        if (peer.shares[i] === null || primary.shares[i] === null) continue;
        const difference = peer.shares[i] - primary.shares[i];
        if (difference > gap) { gap = difference; other = peer; at = i; }
      }
    }
    if (gap >= 0.01) {
      gapNote = `${other.label}相对${primary.label}最集中的时段是 ${hourLabel(at)}，分别占各自当天总数的 ${shareFraction(other.shares[at])} 和 ${shareFraction(primary.shares[at])}，相差 ${number(gap * 100, 1)} 个百分点。`;
    }
  }
  return { chars, keys, clicks, lines, primary, hour, tie, peakNote, gapNote, limited };
}
