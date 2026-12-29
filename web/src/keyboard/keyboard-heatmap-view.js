import { ordinaryKeys, mixedKeys, defaultLayout, layouts, keyboardLayout } from '../shared/device-profile.js';
/* Event labels and relative heat intensity adapted from KeyStats (MIT), commit
 * f07ad1c8c710005aa81f15b075b717018ffa442b, KeyboardHeatmapControl.cs / StatsManager.cs.
 * The collector persists corrected primary-key counts. Legacy event labels are
 * read as main-key down events; modifier prefixes do not add another press.
 * See KeyStats-LICENSE.txt for the upstream notice.
 */
import { EVENTS } from '../shared/events.js';
import * as positionsModel from './key-positions.js';
import { KEYS, createStorage } from '../shared/storage.js';
import { getTheme } from '../themes/registry.js';

const { allocatePositions, keyName, primaryKeyCounts, normalizeKey, keyBreakdown, positionSummary, positionInfo, backspaceRule } = positionsModel;

function gridKey(id, label, column, row, width = 1, rows = 1) {
  const unit = 64, gap = 8;
  return { id, label, row, rows, x: column * unit, y: (row + .25) * unit, width: width * unit - gap, height: rows * unit - gap };
}

// ANSI 104 with four media keys above the number pad. Each row advances by
// key widths in units; the keypad + and Enter span two rows, and 0 is 2u.
// Both keyboards use the same ANSI main block. The compact version fits a
// navigation column and an inverted T in 16 units, without a separate keypad.
function buildLayout(laptop) {
  const items = [], nav = 15.4, pad = 18.8;
  const caps = {
    Space: '空格', SpaceCombined: '空格', LShift: 'Shift', RShift: 'Shift', LCtrl: 'Ctrl', RCtrl: 'Ctrl', LWin: 'Win', RWin: 'Win',
    LAlt: 'Alt', RAlt: 'Alt', Apps: '菜单', Return: 'Enter', CapsLock: 'Caps Lock', PrintScreen: 'PrtSc',
    ScrollLock: 'ScrLk', PageUp: 'PgUp', PageDown: 'PgDn', Insert: 'Ins', Delete: 'Del',
    Up: '↑', Down: '↓', Left: '←', Right: '→', NumLock: 'NumLk', NumEnter: 'Enter',
    PlayPause: '播放', VolumeMute: '静音', VolumeDown: '音量−', VolumeUp: '音量+'
  };
  function group(row, start, keys) {
    let column = .4 + start;
    for (const spec of keys) {
      const [id, width = 1, rows = 1] = Array.isArray(spec) ? spec : [spec];
      const label = caps[id] ?? (id.startsWith('Num') ? id.slice(3) : id);
      items.push(gridKey(id, label, column, row, width, rows));
      column += width;
    }
  }
  if (laptop) {
    group(0, 0, ['Esc', 'F1', 'F2', 'F3', 'F4', 'F5', 'F6', 'F7', 'F8', 'F9', 'F10', 'F11', 'F12', 'PrintScreen', 'Insert', 'Delete']);
  } else {
    group(0, 0, ['Esc']);
    group(0, 2, ['F1', 'F2', 'F3', 'F4']); group(0, 6.5, ['F5', 'F6', 'F7', 'F8']); group(0, 11, ['F9', 'F10', 'F11', 'F12']);
    group(0, nav, ['PrintScreen', 'ScrollLock', 'Pause']); group(0, pad, ['PlayPause', 'VolumeMute', 'VolumeDown', 'VolumeUp']);
  }
  group(1, 0, [...'`1234567890-=', ['Backspace', 2]]);
  group(2, 0, [['Tab', 1.5], ...'QWERTYUIOP[]', ['\\', 1.5]]);
  group(3, 0, [['CapsLock', 1.75], ..."ASDFGHJKL;'", ['Return', 2.25]]);
  if (laptop) {
    group(1, 15, ['Home']);
    group(2, 15, ['PageUp']);
    group(3, 15, ['PageDown']);
    group(4, 0, [['LShift', 2.25], ...'ZXCVBNM,./', ['RShift', 1.75], 'Up', 'End']);
    group(5, 0, [['LCtrl', 1.25], ['Fn', 1.25], ['LWin', 1.25], ['LAlt', 1.25], ['Space', 6],
      'RAlt', 'RCtrl', 'Left', 'Down', 'Right']);
    return items;
  }
  group(1, nav, ['Insert', 'Home', 'PageUp']); group(1, pad, ['NumLock', 'Num/', 'Num*', 'Num-']);
  group(2, nav, ['Delete', 'End', 'PageDown']); group(2, pad, ['Num7', 'Num8', 'Num9', ['Num+', 1, 2]]);
  group(3, pad, ['Num4', 'Num5', 'Num6']);
  group(4, 0, [['LShift', 2.25], ...'ZXCVBNM,./', ['RShift', 2.75]]);
  group(4, nav + 1, ['Up']); group(4, pad, ['Num1', 'Num2', 'Num3', ['NumEnter', 1, 2]]);
  group(5, 0, [['LCtrl', 1.25], ['LWin', 1.25], ['LAlt', 1.25], ['SpaceCombined', 6.25],
    ['RAlt', 1.25], ['RWin', 1.25], ['Apps', 1.25], ['RCtrl', 1.25]]);
  group(5, nav, ['Left', 'Down', 'Right']); group(5, pad, [['Num0', 2], 'Num.']);
  return items;
}

export { layouts };
layouts.standard108 = keyboardLayout('标准 108 键', buildLayout(false));
layouts.laptop = keyboardLayout('通用 84 键', buildLayout(true));
export const layout = layouts.standard108.keys;

function accessories(pieces) {
  return Object.fromEntries(Object.entries(pieces).map(([name, [x,y,width]]) => [name, {x,y,width}]));
}

export function syncLayoutChoices(select, value) {
  const ids = Object.keys(layouts);
  if (select.length !== ids.length || ids.some((id, i) => select.options[i]?.value !== id ||
      select.options[i].textContent !== layouts[id].name)) {
    select.replaceChildren(...ids.map(id => new Option(layouts[id].name, id)));
  }
  select.value = Object.hasOwn(layouts, value) ? value : defaultLayout();
}
const mediaKeys = [
  { id: 'VolumeDown', label: '−', physical: '旋钮 · 音量降低' },
  { id: 'VolumeMute', label: '静音', physical: '旋钮 · 静音' },
  { id: 'VolumeUp', label: '+', physical: '旋钮 · 音量提高' }
];
export const supportedKeys = layouts.standard108.supportedKeys;
export const sharedKeys = new Set(layout.filter((key, i) => layout.findIndex((other) => other.id === key.id) !== i).map((key) => key.id));

const shortCount = (count) => (count > 0 && count < 1
  ? count.toLocaleString('zh-CN', { maximumSignificantDigits: 2 })
  : count < 10000
    ? count.toLocaleString('zh-CN', { maximumFractionDigits: count < 1000 ? 1 : 0 })
    : new Intl.NumberFormat('zh-CN', { notation: 'compact', maximumFractionDigits: 1 }).format(count));

// All theme ramps use the same six intensity positions.
const positions = [0, .35, .6, .78, .9, 1];
const rgb = (values) => `rgb(${values.join(',')})`;
const luminance = (values) => values.map((v) => { v /= 255; return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0);
const heatRatio = (count, max, scale) => (!count || !max ? 0 : Math.min(1, scale === 'log' ? Math.log1p(count) / Math.log1p(max) : count / max));

export function legendTicks(max, scale = 'linear') {
  if (!max) return [{ value: 0, position: 0 }];
  const candidates = scale === 'log'
    ? Array.from({ length: 10 }, (_, i) => 10 ** (Math.floor(Math.log10(max)) - 8 + i)).filter((v) => v < max)
    : [max / 4, max / 2, max * 3 / 4];
  const ticks = [{ value: 0, position: 0 }];
  for (const value of candidates) {
    const position = heatRatio(value, max, scale);
    if (position - ticks.at(-1).position >= .17 && position <= .81) ticks.push({ value, position });
  }
  ticks.push({ value: max, position: 1 });
  return ticks;
}

export function colorForCount(count, max, scale = 'linear', theme) {
  const { stops, ink: dark } = getTheme(theme).heatmap;
  const intensity = heatRatio(count, max, scale);
  const segment = Math.max(0, positions.findLastIndex((position) => position < intensity));
  const fraction = (intensity - positions[segment]) / (positions[segment + 1] - positions[segment]);
  const fill = stops[segment].map((v, i) => Math.round(v + (stops[segment + 1][i] - v) * fraction));
  const lum = luminance(fill);
  const whiteContrast = 1.05 / (lum + .05), darkContrast = (lum + .05) / (luminance(dark) + .05);
  // Keep small labels/counts readable throughout the continuous color ramp.
  const ink = whiteContrast >= 4.5 ? [255, 255, 255] : darkContrast >= 4.5 ? dark : [0, 0, 0];
  return { color: rgb(ink), background: rgb(fill), intensity };
}

const settingsByDocument = new WeakMap();

function docStorage(doc) {
  return createStorage(doc?.defaultView || globalThis);
}

function preferences(doc) {
  if (settingsByDocument.has(doc)) {
    const saved = settingsByDocument.get(doc);
    if (!Object.hasOwn(layouts, saved.layoutId)) saved.layoutId = defaultLayout();
    return saved;
  }
  const storage = docStorage(doc);
  const saved = storage.readLocalJson(KEYS.heatmapPrefs, null);
  // Retain count visibility; perspective and original-material choices are obsolete.
  const value = {
    layoutId: defaultLayout(),
    scale: ['linear', 'log'].includes(saved?.scale) ? saved.scale : 'log',
    counts: saved?.counts !== false
  };
  settingsByDocument.set(doc, value);
  return value;
}

function applyPreferences(doc) {
  const value = preferences(doc);
  for (const model of doc.querySelectorAll('.kb-model')) model.refreshHeat?.(value);
}

function changePreference(doc, key, value) {
  const state = preferences(doc);
  state[key] = value;
  if (key === 'layoutId') {
    if (doc.defaultView?.CustomEvent) doc.dispatchEvent(new doc.defaultView.CustomEvent(EVENTS.LAYOUT_CHANGE, { detail: value }));
    for (const model of doc.querySelectorAll('.kb-model')) model.redrawLayout?.();
    return;
  }
  docStorage(doc).writeLocalJson(KEYS.heatmapPrefs, { scale: state.scale, counts: state.counts });
  applyPreferences(doc);
}

export function render(container, raw = {}, options = {}) {
  if (!container?.ownerDocument) throw new TypeError('A heatmap container is required');
  const doc = container.ownerDocument, settings = preferences(doc), layoutId = settings.layoutId;
  const { name, keys: activeKeys, bounds, supportedKeys: activeSupportedKeys } = layouts[layoutId], custom = layoutId === 'custom';
  const sourceCounts = primaryKeyCounts(raw), counts = allocatePositions(sourceCounts, layoutId), known = raw !== null && typeof raw === 'object' && !Array.isArray(raw);
  const maxCount = Math.max(0, ...Object.values(counts)), selected = normalizeKey(options.selectedKey) || options.selectedKey;
  const fmt = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 2 });
  const unit = options.average ? '次/日' : '次', quantity = options.average ? '日均按下' : '按下';
  const previous = container.querySelector('.kb-model'), firstRender = !previous, sameLayout = previous?.dataset.layout === layoutId;
  const focused = container.contains(doc.activeElement) ? doc.activeElement : null;
  const focusedSlot = sameLayout ? focused?.dataset.keySlot : null;
  const focusedChoice = focused?.dataset.layoutChoice;
  const oldTabSlot = sameLayout ? container.querySelector('.kb-key[tabindex="0"]')?.dataset.keySlot || '0' : '0';
  const oldScroll = sameLayout ? container.querySelector('.ks-heatmap-scroll')?.scrollLeft || 0 : 0;
  const oldNotesOpen = container.querySelector('.kb-notes')?.open || false;
  const node = (tag, cls, text = '') => {
    const e = doc.createElement(tag);
    e.className = cls;
    if (text) e.textContent = text;
    return e;
  };
  const model = node('div', 'kb-model'), toolbar = node('div', 'kb-toolbar'), switcher = node('div', 'ks-heat-period kb-layout-switch');
  model.dataset.entering = String(firstRender);
  model.dataset.layout = layoutId;
  model.redrawLayout = () => render(container, raw, options);
  switcher.setAttribute('role', 'group');
  switcher.setAttribute('aria-label', '键盘配列');
  for (const [id, board] of Object.entries(layouts)) {
    const button = node('button', '', board.name);
    button.type = 'button';
    button.dataset.layoutChoice = id;
    button.setAttribute('aria-pressed', String(id === layoutId));
    button.addEventListener('click', () => { if (id !== layoutId) changePreference(doc, 'layoutId', id); });
    switcher.append(button);
  }
  const controls = node('div', 'kb-controls'), scaleLabel = node('label', 'kb-scale-toggle'), scaleInput = node('input', '');
  scaleInput.type = 'checkbox';
  scaleInput.dataset.kbLog = '';
  scaleInput.setAttribute('aria-label', '键盘热度：对数增强');
  scaleLabel.title = '开启后增强低频键的可见性；关闭后按次数比例显示。只改变颜色，次数不变。';
  scaleInput.addEventListener('change', () => changePreference(doc, 'scale', scaleInput.checked ? 'log' : 'linear'));
  scaleLabel.append(scaleInput, node('span', '', '对数增强'));
  const countLabel = node('label', 'kb-count-toggle'), countInput = node('input', '');
  countInput.type = 'checkbox';
  countInput.dataset.kbCounts = '';
  countInput.addEventListener('change', () => changePreference(doc, 'counts', countInput.checked));
  countLabel.append(countInput, node('span', '', '显示次数'));
  controls.append(scaleLabel, countLabel);
  toolbar.append(switcher, controls);

  const scroll = node('div', 'ks-heatmap-scroll kb-scroll');
  scroll.tabIndex = 0;
  scroll.setAttribute('aria-label', name + '热力图。窄窗口可横向滚动，方向键浏览键位，Enter 打开明细');
  const scene = node('div', 'kb-scene'), keyboard = node('div', 'ks-keyboard kb-keyboard');
  keyboard.setAttribute('role', 'group');
  keyboard.setAttribute('aria-label', name);
  keyboard.style.aspectRatio = `${bounds.width}/${bounds.height}`;
  const placeFitting = (element, position) => {
    element.style.left = `${position.x / bounds.width * 100}%`;
    element.style.top = `${position.y / bounds.height * 100}%`;
    element.style.width = `${position.width / bounds.width * 100}%`;
  };
  const readout = node('output', 'kb-readout');
  readout.setAttribute('aria-live', 'polite');
  const readoutName = node('strong', ''), readoutValue = node('span', '');
  readout.append(readoutName, readoutValue);
  function inspect(key, count, unreported = false) {
    const info = positionInfo(key.id, sourceCounts, layoutId);
    readoutName.textContent = key.physical || info.name;
    readoutValue.textContent = !known ? '此范围的按键明细未完整获取' : unreported ? '硬件功能键 · 来源未独立上报' : `${quantity} ${fmt.format(count)} ${unit}${(info.estimated || info.measured) ? ' · ' + positionSummary(info, fmt.format) : ''} · 点击查看明细`;
  }
  const peak = Object.keys(counts).find((key) => counts[key] === maxCount);
  function overview() {
    readoutName.textContent = peak ? `当前最多 · ${positionInfo(peak, sourceCounts, layoutId).name}` : '按键分布';
    readoutValue.textContent = !known ? '此范围的按键明细未完整获取' : peak ? `${quantity} ${fmt.format(maxCount)} ${unit} · 悬停或用方向键查看各键` : '此范围尚无按键记录';
  }
  overview();

  const makeKey = (key, extra = false, slot = key.id) => {
    const info = positionInfo(key.id, sourceCounts, layoutId), count = counts[key.id] || 0;
    const unreported = positionsModel.isUnreportedPosition(key.id, counts);
    const button = node('button', extra ? 'ks-heatmap-extra-key kb-extra-key' : 'ks-heatmap-key kb-key');
    button.type = 'button';
    button.dataset.key = key.id;
    button.dataset.keySlot = String(slot);
    button.dataset.count = known && !unreported ? String(count) : '';
    button.dataset.estimated = String(info.estimated);
    button.dataset.sourceKey = info.sourceKeys?.join('+') ?? info.sourceKey;
    button.dataset.weight = String(info.weight);
    button.dataset.shared = String(sharedKeys.has(key.id));
    button.dataset.unreported = String(unreported);
    button.dataset.active = String(count > 0 && known);
    button.dataset.known = String(known && !unreported);
    button.setAttribute('aria-pressed', String(selected === key.id));
    const note = info.estimated || info.measured ? ' · ' + positionSummary(info, fmt.format) : '；组合只计实际按下的主键';
    button.title = unreported ? `${key.physical || info.name} · 硬件功能键，来源未独立上报` : `${key.physical || info.name}：${known ? (options.average ? '日均 ' : '') + fmt.format(count) + ' ' + unit : '明细不可用'}${note}`;
    button.setAttribute('aria-label', button.title);
    if (unreported) button.setAttribute('aria-disabled', 'true');
    const label = node('span', 'ks-key-label kb-key-label', key.label);
    if (key.label.length > 2) label.classList.add('kb-word-label');
    if (['Left', 'Right', 'Up', 'Down'].includes(key.id)) label.classList.add('kb-arrow-label');
    const reading = known && !unreported ? shortCount(count) + (extra ? ' ' + unit : '') : '—';
    const value = node('span', 'ks-key-count kb-key-count', reading);
    // Count a full-width unit as two digits when fitting a compact number to a key.
    const digits = reading.replace(/[^\x00-\x7f]/g, '00').length;
    if (!extra && digits > 4) value.style.setProperty('--key-display-digits', String(digits));
    button.append(label, value);
    if (key.side) button.append(node('span', 'kb-key-side', key.side));
    button.addEventListener('pointerenter', () => inspect(key, count, unreported));
    button.addEventListener('focus', () => {
      inspect(key, count, unreported);
      if (!extra) for (const item of keyboard.querySelectorAll('.kb-key')) item.tabIndex = item === button ? 0 : -1;
    });
    const openDetail = () => {
      if (unreported) return;
      const rows = keyBreakdown(raw, key.id, layoutId);
      options.onSelect?.(key.id, rows.map((row) => row.label), { count, breakdown: rows, ...info });
    };
    button.addEventListener('click', openDetail);
    if (!extra) {
      button.tabIndex = String(slot) === oldTabSlot ? 0 : -1;
      button.dataset.row = String(key.row);
      button.style.left = `${key.x / bounds.width * 100}%`;
      button.style.top = `${key.y / bounds.height * 100}%`;
      button.style.width = `${key.width / bounds.width * 100}%`;
      button.style.height = `${key.height / bounds.height * 100}%`;
    }
    return button;
  };
  activeKeys.forEach((key, i) => keyboard.append(makeKey(key, false, i)));

  if (custom && layouts.custom.profile.fittings) {
    const fittings = accessories(layouts.custom.profile.fittings);
    const { brand, model } = layouts.custom.profile;
    const plate = node('div', 'kb-nameplate');
    plate.setAttribute('role', 'img');
    plate.setAttribute('aria-label', brand + ' ' + model + ' 铭牌');
    plate.append(node('span', 'kb-plate-brand', brand), node('span', 'kb-plate-model', model));
    placeFitting(plate, fittings.plate);
    keyboard.append(plate);
    const stick = node('div', 'kb-joystick');
    stick.setAttribute('role', 'img');
    stick.setAttribute('aria-label', '圆形四向按钮，暂未分配按键');
    stick.title = '四向按钮 · 暂未分配按键，不参与统计';
    placeFitting(stick, fittings.stick);
    keyboard.append(stick);
    // Keep the knob quiet. Media counts are inspectable without painting tiny
    // figures on the dial; full detail links remain in the extra-key list.
    const knob = node('div', 'kb-knob');
    knob.setAttribute('role', 'img');
    knob.tabIndex = 0;
    knob.dataset.keySlot = 'knob';
    const mediaAvailable = mediaKeys.some((key) => Object.hasOwn(sourceCounts, key.id));
    knob.dataset.reported = String(known && mediaAvailable);
    const knobReadout = !known ? '此范围的按键明细未完整获取' : mediaAvailable ? mediaKeys.map((key) => `${keyName(key.id)} ${fmt.format(sourceCounts[key.id] || 0)} ${unit}`).join(' · ') : '当前范围无音量按键记录';
    knob.setAttribute('aria-label', '音量旋钮 · ' + knobReadout);
    knob.title = '音量旋钮 · ' + knobReadout;
    const inspectKnob = () => { readoutName.textContent = '音量旋钮'; readoutValue.textContent = knobReadout; };
    knob.addEventListener('pointerenter', inspectKnob);
    knob.addEventListener('focus', inspectKnob);
    knob.addEventListener('pointerleave', () => { if (doc.activeElement !== knob) overview(); });
    knob.addEventListener('blur', () => { if (!knob.matches(':hover')) overview(); });
    placeFitting(knob, fittings.knob);
    keyboard.append(knob);
  }
  keyboard.addEventListener('pointerleave', () => { if (!keyboard.contains(doc.activeElement)) overview(); });
  keyboard.addEventListener('keydown', (event) => {
    const current = event.target.closest('.kb-key');
    if (!current) return;
    const key = activeKeys[Number(current.dataset.keySlot)], center = key.x + key.width / 2;
    let next;
    const atRow = (row) => activeKeys.filter((k) => k.row <= row && row < k.row + k.rows).sort((a, b) => a.x - b.x);
    const row = atRow(key.row);
    if (event.key === 'ArrowRight') next = row.find((k) => k.x > key.x);
    else if (event.key === 'ArrowLeft') next = row.filter((k) => k.x < key.x).at(-1);
    else if (event.key === 'Home') next = event.ctrlKey ? activeKeys[0] : row[0];
    else if (event.key === 'End') next = event.ctrlKey ? activeKeys.at(-1) : row.at(-1);
    else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      const neighbors = atRow(event.key === 'ArrowUp' ? key.row - 1 : key.row + key.rows);
      next = neighbors.sort((a, b) => Math.abs(a.x + a.width / 2 - center) - Math.abs(b.x + b.width / 2 - center))[0];
    } else return;
    event.preventDefault();
    if (next) {
      const target = keyboard.querySelector(`[data-key-slot="${activeKeys.indexOf(next)}"]`);
      target.focus({ preventScroll: true });
      target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  });
  scene.append(keyboard);
  scroll.append(scene);

  const footer = node('div', 'kb-footer'), scale = node('div', 'ks-heatmap-scale kb-heat-scale');
  const scaleHeading = node('div', 'kb-scale-heading'), scaleCaption = node('span', 'kb-scale-caption'), scaleBar = node('i', 'kb-scale-bar'), scaleMarks = node('div', 'kb-scale-marks');
  scaleHeading.append(scaleCaption, node('span', '', known ? unit : '无明细'));
  scale.append(scaleHeading, scaleBar, scaleMarks);
  footer.append(readout, scale);
  const hint = node('p', 'kb-data-hint', '0 = 无按下记录 · — = 无可用明细 · 键面简写，悬停看精确值 · 色阶随所选范围重新计算');
  const extras = node('section', 'kb-extras');
  extras.append(node('h4', '', '配列外按键'));
  const extraKeys = Object.keys(counts).filter((key) => !activeSupportedKeys.has(key))
    .sort((a, b) => counts[b] - counts[a] || a.localeCompare(b));
  if (extraKeys.length) {
    const list = node('div', 'ks-heatmap-extras kb-extra-list');
    for (const key of extraKeys) list.append(makeKey({ id: key, label: keyName(key) }, true, `extra-${key}`));
    extras.append(list);
  } else {
    const message = !known ? '所选范围缺少按键明细。' : peak ? '有记录的按键都已显示在键盘上。' : '所选范围没有按键记录。';
    extras.append(node('p', '', message));
  }
  model.append(toolbar, scroll, footer, extras);

  const explanations = node('details', 'kb-notes');
  explanations.open = oldNotesOpen;
  explanations.append(node('summary', '', '配列与计数说明'));
  if (custom) {
    for (const [heading, description] of layouts.custom.profile.notes) {
      const paragraph = node('p', '');
      paragraph.append(node('strong', '', heading), ' ' + description);
      explanations.append(paragraph);
    }
    explanations.append(node('p', '', backspaceRule()));
  } else {
    const compact = layoutId === 'laptop';
    explanations.append(node('p', '', compact ? '通用 84 键为示意图。未列键位可在“配列外按键”中查看。'
      : '标准 108 键包含独立数字区和四枚媒体键。未列键位可在“配列外按键”中查看。'));
    if (mixedKeys()) explanations.append(node('p', '', '多台设备的记录已合并，选择设备可分别查看。'));
    if (!ordinaryKeys() && !compact) model.append(node('p', 'kb-allocation-note', '空格合计左右空格，Backspace 显示全部退格次数。'));
  }
  model.append(hint, explanations);

  model.refreshHeat = (state) => {
    const theme = doc.documentElement.dataset.theme;
    const mode = state.scale;
    model.dataset.scale = mode;
    model.dataset.choice = state.scale;
    model.dataset.counts = String(state.counts);
    countInput.checked = state.counts;
    scaleInput.checked = mode === 'log';
    for (const button of model.querySelectorAll('[data-key]')) {
      const heat = colorForCount(Number(button.dataset.count) || 0, maxCount, mode, theme);
      button.style.setProperty('--heat-fill', heat.background);
      button.style.setProperty('--heat-ink', heat.color);
    }
    scaleBar.style.background = `linear-gradient(90deg,${getTheme(theme).heatmap.stops.map((color, i) => `${rgb(color)} ${positions[i] * 100}%`).join(',')})`;
    scaleMarks.replaceChildren();
    for (const tick of legendTicks(maxCount, mode)) {
      const mark = node('span', '', shortCount(tick.value));
      mark.style.left = `${tick.position * 100}%`;
      mark.dataset.value = String(tick.value);
      mark.title = `${fmt.format(tick.value)} ${unit}`;
      scaleMarks.append(mark);
    }
    scaleCaption.textContent = mode === 'log' ? '对数色阶' : '次数比例';
    scale.setAttribute('aria-label', `当前范围热度：${scaleCaption.textContent}，0 至 ${fmt.format(maxCount)} ${unit}`);
  };
  container.classList.add('ks-kb');
  container.replaceChildren(model);
  model.refreshHeat(settings);
  scroll.scrollLeft = oldScroll;
  if (focusedChoice) switcher.querySelector(`[data-layout-choice="${focusedChoice}"]`)?.focus({ preventScroll: true });
  else if (focusedSlot != null) [...container.querySelectorAll('[data-key-slot]')].find((e) => e.dataset.keySlot === focusedSlot)?.focus({ preventScroll: true });
  const report = { layoutId, counts: sourceCounts, positionCounts: counts, activeKeys: Object.keys(counts).length, maxCount, physicalKeys: activeKeys.length, known };
  options.onRender?.(report);
  return report;
}

export function selectLayout(doc, layoutId) {
  if (Object.hasOwn(layouts, layoutId) && preferences(doc).layoutId !== layoutId) changePreference(doc, 'layoutId', layoutId);
}

export const activeLayout = (doc) => preferences(doc).layoutId;

const KeyStatsHeatmap = { render, activeLayout, layouts, layout, supportedKeys, sharedKeys, colorForCount, legendTicks };
export default KeyStatsHeatmap;
