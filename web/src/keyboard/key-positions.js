import { ordinaryKeys, defaultLayout, layouts } from '../shared/device-profile.js';
/* Event labels and relative heat intensity adapted from KeyStats (MIT), commit
 * f07ad1c8c710005aa81f15b075b717018ffa442b, KeyboardHeatmapControl.cs / StatsManager.cs.
 * The collector persists corrected primary-key counts. Legacy event labels are
 * read as main-key down events; modifier prefixes do not add another press.
 * See KeyStats-LICENSE.txt for the upstream notice.
 */
const aliases = Object.create(null);
const alias = (target, names) => names.split(' ').forEach((name) => { aliases[name] = target; });
alias('Cmd', 'CMD COMMAND WIN'); alias('LWin', 'LWIN'); alias('RWin', 'RWIN');
alias('Ctrl', 'CTRL CONTROL'); alias('LCtrl', 'LCTRL LCTL LCONTROL'); alias('RCtrl', 'RCTRL RCTL RCONTROL');
alias('Option', 'OPTION OPT ALT MENU'); alias('LAlt', 'LALT LMENU'); alias('RAlt', 'RALT RMENU');
alias('Shift', 'SHIFT'); alias('LShift', 'LSHIFT'); alias('RShift', 'RSHIFT'); alias('Fn', 'FN FUNCTION'); alias('Fn2', 'FN2');
alias('Apps', 'APPS APPLICATION CONTEXTMENU'); alias('Space', 'SPACE SPACEBAR');
alias('Esc', 'ESC ESCAPE'); alias('Return', 'ENTER RETURN'); alias('Tab', 'TAB');
alias('Backspace', 'BACKSPACE BKSP'); alias('Delete', 'DELETE DEL FORWARDDELETE');
alias('Insert', 'INSERT INS'); alias('CapsLock', 'CAPSLOCK');
alias('PageUp', 'PAGEUP PGUP PRIOR'); alias('PageDown', 'PAGEDOWN PGDN NEXT');
alias('Home', 'HOME'); alias('End', 'END');
alias('PrintScreen', 'PRINTSCREEN PRTSC PRTSCN SNAPSHOT'); alias('ScrollLock', 'SCROLLLOCK SCROLL');
alias('NumLock', 'NUMLOCK'); alias('Pause', 'PAUSE BREAK');
alias('Left', 'LEFT ARROWLEFT LEFTARROW'); alias('Right', 'RIGHT ARROWRIGHT RIGHTARROW');
alias('Up', 'UP ARROWUP UPARROW'); alias('Down', 'DOWN ARROWDOWN DOWNARROW');
alias('F13', 'KEY124 F13');
alias('VolumeUp', 'VOLUMEUP VOLUP VOLUME_UP KEY175');
alias('VolumeDown', 'VOLUMEDOWN VOLDOWN VOLUME_DOWN KEY174');
alias('VolumeMute', 'VOLUMEMUTE VOLMUTE MUTE VOLUME_MUTE KEY173');
const volumeKeys = new Set(['VolumeUp', 'VolumeDown', 'VolumeMute']);

// The collector and KeyStats used different spellings for the same volume key.
// Keep the complete modifier prefix and leave every other event label as stored.
export function volumeEventLabel(label) {
  const start = label.lastIndexOf('+') + 1;
  const main = aliases[label.slice(start).toUpperCase()];
  return volumeKeys.has(main) ? label.slice(0, start) + main : null;
}
alias('PlayPause', 'PLAYPAUSE MEDIAPLAYPAUSE MEDIA_PLAY_PAUSE KEY179');
alias('NextTrack', 'NEXTTRACK MEDIANEXTTRACK MEDIA_NEXT_TRACK KEY176');
Object.assign(aliases, { 'CAPS LOCK': 'CapsLock', 'LEFT SHIFT': 'LShift', 'RIGHT SHIFT': 'RShift' });

const arrowIcons = { Left: '←', Right: '→', Up: '↑', Down: '↓' };
export function mediaKeys() {
  const mapping = new Map(layouts.custom?.profile.media ?? []);
  return ['PlayPause','NextTrack'].map(source => {
    const direction = mapping.get(source);
    return { source, direction, chord: direction ? 'Fn2 + ' + arrowIcons[direction] : '', action: keyName(source) };
  });
}

export function mediaForKey(key) {
  if (!layouts.custom || (key !== 'PlayPause' && key !== 'NextTrack')) return undefined;
  return mediaKeys().find(item => item.source === key && item.direction);
}

export function mediaLabel(label) {
  const media = mediaForKey(eventKeys(label)[0]);
  if (!media) return eventName(label);
  const prefix = label.slice(0, label.lastIndexOf('+') + 1);
  return prefix + media.chord + ' · ' + media.action;
}

// A count with no recorded position stays unassigned on a split keyboard.
const backspaceNames = { BackspaceUpper: 'F14', BackspaceLeft: 'F15', BackspaceRightB: 'B' };
export const backspaceKeys = ['Backspace', ...Object.keys(backspaceNames)];
export function backspaceRule() {
  return layouts.custom?.allocation
    ? '历史普通退格按本机配置分摊，单独记录的键位直接计入，未标明位置的记录按本机配置处理。'
    : '只显示有位置记录的退格。没有位置的次数单列在配列外按键中。';
}
for (const key of Object.keys(backspaceNames)) alias(key, key.toUpperCase());
export const legacyBackspace = () => layouts.custom?.allocation?.unassigned ?? 'Backspace';

export function eventName(label) {
  return String(label).replace(/Backspace(Upper|Left|RightB|Unassigned)$/, key =>
    key === 'BackspaceUnassigned' && !layouts.custom?.allocation ? '退格（位置未知）' : '退格（' + backspaceNames[normalizeKey(key)] + '）');
}

// Use a separate position ID so a drill-down keeps its meaning across views:
// Space is a split board's left key, SpaceCombined is the full-size spacebar.
const combinedSpace = Object.freeze({
  sourceKeys: Object.freeze(['Space', 'F13']),
  weight: 1,
  name: '空格（左右合计）',
  estimated: false
});

export function positionInfo(key, counts, layoutId = defaultLayout()) {
  const media = layoutId === 'custom' && mediaKeys().find((item) => item.direction === key);
  if (media) {
    return {
      sourceKeys: [key, media.source],
      weight: 1,
      name: '方向键 ' + arrowIcons[key],
      estimated: false,
      note: '键帽次数 = 方向主键次数 + ' + media.chord + '（' + media.action + '）触发次数。'
    };
  }
  if (key === 'Fn2Tap' && layouts.custom?.supportedKeys.has(key)) {
    const cap = layouts.custom.keys.find(k => k.id === key);
    return { sourceKey: 'NumEnter', weight: 1, name: cap.physical || cap.label, estimated: false };
  }
  if (key === 'SpaceCombined') return ordinaryKeys() ? {sourceKeys:['Space'],weight:1,name:'空格 · Space',estimated:false} : combinedSpace;
  if (key === 'Backspace' && layoutId !== 'custom') return {sourceKeys:backspaceKeys,weight:1,name:'退格 · Backspace',estimated:false};
  if (Object.hasOwn(backspaceNames, key)) {
    const base = { sourceKey:key, weight:1, name:eventName(key), measured: counts?.[key] || 0, estimated:false };
    const rule = layoutId === 'custom' && layouts.custom?.allocation?.positions.find(p => p.key === key);
    if (!rule) return base;
    const historical = (counts?.Backspace || 0) * rule.weight;
    return { ...base, sourceKey:'Backspace', weight:rule.weight, historical,
      fraction:rule.units + '/' + rule.total, estimated: !counts || historical > 0 };
  }
  if (key === 'Backspace') return { sourceKey:key, weight:1, name:'退格（位置未知）', estimated:false };
  const sourceKey = normalizeKey(key) || String(key);
  return { sourceKey, weight: 1, name: keyName(sourceKey), estimated: false };
}

export function isUnreportedPosition(key, counts) {
  return (key === 'Fn' || key === 'Fn2') && !Object.hasOwn(counts, key);
}

export function positionAllocations(key, layoutId = defaultLayout()) {
  const media = layoutId === 'custom' && mediaForKey(key);
  if (media) return [{ key: media.direction, weight: 1 }];
  if (layoutId === 'custom' && key === 'NumEnter' && layouts.custom?.supportedKeys.has('Fn2Tap')) return [{ key: 'Fn2Tap', weight: 1 }];
  if (layoutId === 'standard108' && (ordinaryKeys() ? key === 'Space' : combinedSpace.sourceKeys.includes(key))) return [{ key: 'SpaceCombined', weight: 1 }];
  if (layoutId === 'custom' && key === 'Backspace' && layouts.custom?.allocation) {
    return layouts.custom.allocation.positions.map(({key, weight}) => ({key, weight}));
  }
  if (layoutId !== 'custom' && backspaceKeys.includes(key)) return [{ key: 'Backspace', weight: 1 }];
  return [{ key, weight: 1 }];
}

export function allocatePositions(sourceCounts, layoutId) {
  const result = Object.create(null);
  for (const [source, count] of Object.entries(sourceCounts)) {
    for (const { key, weight } of positionAllocations(source, layoutId)) {
      result[key] = safeAdd(result[key] || 0, count * weight);
    }
  }
  return result;
}

export function positionCounts(raw, layoutId = defaultLayout()) {
  return allocatePositions(primaryKeyCounts(raw), layoutId);
}

export function normalizeKey(raw) {
  if (typeof raw !== 'string') return null;
  const key = raw.trim().toUpperCase();
  if (!key) return null;
  if (key === 'BACKSPACEUNASSIGNED') return legacyBackspace();
  if (Object.hasOwn(aliases, key)) return aliases[key];
  const vk = /^KEY(\d+)$/.exec(key);
  if (vk && +vk[1] >= 112 && +vk[1] <= 135) return `F${+vk[1] - 111}`;
  if (key.length === 1 || /^F\d+$/.test(key)) return key;
  const num = /^NUM([0-9.+\-/*]|ENTER)$/.exec(key);
  if (num) return num[1] === 'ENTER' ? 'NumEnter' : `Num${num[1]}`;
  return null;
}

// Consume only modifier prefixes: the '+' in Num+ belongs to that key.
// An unfamiliar final label is kept intact instead of silently disappearing.
const modifierPrefix = /^(Ctrl|Control|LCtrl|RCtrl|LCtl|RCtl|LControl|RControl|Shift|LShift|RShift|Alt|LAlt|RAlt|Menu|LMenu|RMenu|Option|Opt|Win|LWin|RWin|Cmd|Command|Fn)\s*\+\s*/i;

export function eventKeys(raw) {
  if (typeof raw !== 'string' || !raw.trim()) return [];
  const exact = normalizeKey(raw);
  if (exact) return [exact];
  let remainder = raw.trim();
  let prefix;
  while ((prefix = modifierPrefix.exec(remainder))) {
    remainder = remainder.slice(prefix[0].length);
  }
  return remainder ? [normalizeKey(remainder) || remainder] : [];
}

const validCount = (value) => (typeof value === 'number' && Number.isFinite(value) && value >= 0
  ? Math.min(Number.MAX_SAFE_INTEGER, value)
  : 0);
const safeAdd = (left, right) => Math.min(Number.MAX_SAFE_INTEGER, left + right);

export function primaryKeyCounts(raw) {
  const counts = Object.create(null);
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return counts;
  for (const [label, value] of Object.entries(raw)) {
    const count = validCount(value);
    if (!count) continue;
    for (const key of eventKeys(label)) counts[key] = safeAdd(counts[key] || 0, count);
  }
  return counts;
}

function positionWeight(key, source, layoutId) {
  if (layoutId === 'custom' && layouts.custom?.allocation && backspaceKeys.includes(source)) {
    return positionAllocations(source, layoutId).find(p => p.key === key)?.weight ?? 0;
  }
  const info = positionInfo(key, undefined, layoutId);
  return (info.sourceKeys || [info.sourceKey]).includes(source) ? info.weight : 0;
}

export function keyBreakdown(raw, key, layoutId = defaultLayout()) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return [];
  const rows = [];
  for (const [label, value] of Object.entries(raw)) {
    const count = validCount(value) * positionWeight(key, eventKeys(label)[0], layoutId);
    if (count) rows.push({ label, count });
  }
  return rows.sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
}

export function positionTotal(raw, key, layoutId = defaultLayout()) {
  return Object.entries(primaryKeyCounts(raw)).reduce((sum, [source, n]) => safeAdd(sum, n * positionWeight(key, source, layoutId)), 0);
}

export function positionSummary(info, format) {
  if (info.historical) return '历史估算 ' + format(info.historical) + '（' + info.fraction + '）' +
    (info.measured ? ' + 键位计数 ' + format(info.measured) : '');
  return info.measured ? '键位计数 ' + format(info.measured) : '';
}

const extraNames = {
  F13: '右空格 · F13', Space: '左空格 · Space', Ctrl: 'Ctrl（未分左右）', Option: 'Alt（未分左右）',
  Cmd: 'Win（未分左右）', Shift: 'Shift（未分左右）', LShift: '左 Shift', RShift: '右 Shift',
  LCtrl: '左 Ctrl', RCtrl: '右 Ctrl', LAlt: '左 Alt', RAlt: '右 Alt', LWin: '左 Win', RWin: '右 Win',
  NextTrack: '下一曲', CapsLock: 'Caps Lock', Fn: 'Fn', Apps: '菜单键', Return: 'Enter',
  NumEnter: '小键盘 Enter', PlayPause: '播放／暂停', VolumeUp: '音量提高', VolumeDown: '音量降低', VolumeMute: '静音'
};
export const keyName = (key) => ordinaryKeys() && (key==='F13' || key==='Space') ? (key==='Space' ? '空格 · Space' : 'F13') : (Object.hasOwn(extraNames, key) ? extraNames[key] : eventName(key));

const KeyPositions = {
  mediaKeys, mediaForKey, mediaLabel, backspaceRule, backspaceKeys, eventName, positionSummary,
  primaryKeyCounts, positionCounts, positionInfo, positionAllocations, positionTotal,
  keyBreakdown, normalizeKey, eventKeys, allocatePositions, keyName
};
export default KeyPositions;
