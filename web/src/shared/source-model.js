import { formatDate, shiftDate, validDate } from './dates.js';

export const columns = {
  keystats: ['键鼠', ['keys','键击'],['clicks','点击'],['peak','峰值键速']],
  clipboard: ['剪贴板活动', ['copies','复制'],['pastes','粘贴']],
  space: ['空格', ['spaces','空格'],['actions','快捷键']],
  windinput: ['清风月报', ['chars','字符'],['commits','上屏'],['activeMillis','活跃毫秒']],
  words: ['词频', ['terms','不同词语'],['hits','词次']],
  days: ['写作日记录', ['words','字数'],['minutes','分钟']],
  weeklyReports: ['写作周报', ['words','周字数'],['minutes','周分钟']],
  summaries: ['写作累计', ['words','累计字数'],['minutes','累计分钟']],
  historySnapshots: ['历史报告', ['writingDays','写作天数'],['totalHours','累计小时']]
};

export function labelMap({devices}) {
  const names = new Map();
  for (const d of devices) {
    const suffix = devices.some(x => x.id !== d.id && x.label === d.label) ? ' · ' + d.id.slice(0,6) : '';
    names.set(d.id,d.label + suffix);
  }
  return names;
}

export function describe(sources, names, kind = '') {
  const records = kind ? [sources?.[kind]].filter(Boolean) : Object.values(sources || {});
  const ids = [...new Set(records.flatMap(row => row.used || []))].sort();
  const labels = ids.map(id => names.get(id) || '既有资料');
  if (records.some(row => row.shared)) labels.push('共同来源');
  if (records.some(row => row.pending)) {
    const pending = new Set();
    for (const row of records.filter(r => r.pending)) {
      for (const id of Object.keys(row.parts || {})) if (!row.used?.includes(id)) pending.add(id);
      for (const item of row.held || []) pending.add(item.owner);
    }
    const who = [...pending].sort().map(id=>names.get(id) || '既有资料');
    labels.push(who.length ? '待确认（' + who.join('、') + '）' : '待确认');
  }
  if (records.some(row => row.manual)) labels.push('手动确认');
  if (records.some(row => row.unknownPeak)) labels.push('历史峰值未知');
  return labels.join('、') || '无记录';
}

export function intervals(info, kind='') {
  const out = [], names = labelMap(info);
  for (const date of Object.keys(info.days).sort()) {
    const sources = info.days[date];
    if (!validDate(date) || !sources || (kind && !sources[kind])) continue;
    const label = describe(sources,names,kind);
    const previous = out[out.length-1];
    if (previous?.label === label && shiftDate(previous.to,1) === date) previous.to = date;
    else out.push({from:date,to:date,label});
  }
  return out;
}

// 本机已有记录与公共历史分开记账。有其他设备数据时再显示来源栏。
// 旧书签若已限定单个设备，仍需提供返回全部设备的入口。
export function showDeviceSources(info) {
  return Boolean(info?.scope || info?.otherThrough);
}

export function scopeName(info) {
  return info?.scope ? labelMap(info).get(info.scope) || '既有资料' : '全部设备';
}
export const rangeName = range => formatDate(range.from) + (range.from === range.to ? '' : ' 至 ' + formatDate(range.to));
