import { ordinaryKeys, layouts } from '../shared/device-profile.js';
/* Hand/finger load distribution and style switcher with optional decoration extension hook. */
import { el, node } from '../shared/dom.js';
import { formatDate as dateText, setDateInput } from '../shared/dates.js';
import { StatsTheme } from '../shared/theme.js';
import { CountScale } from '../shared/scale.js';
import { KEYS, readLocal, writeLocal } from '../shared/storage.js';
import * as M from './keystats-model.js';
import * as H from './keyboard-heatmap-view.js';
import * as positions from './key-positions.js';
import { number } from './keyboard-state.js';

let mechanicalRenderer = null;
let activeRerender = null;

export function registerMechanicalHandRenderer(fn) {
  mechanicalRenderer = typeof fn === 'function' ? fn : null;
  activeRerender?.();
}

export function createHandsView(ctx) {
  const handKeyName = (key) => ({
    Space: ordinaryKeys() ? '空格' : '左空格', F13: ordinaryKeys() ? 'F13' : '右空格 F13', Return: 'Enter', LShift: '左 Shift', RShift: '右 Shift',
    LCtrl: layouts.custom?.keys.find(key => key.id === 'LCtrl')?.physical || '左 Ctrl', RCtrl: '右 Ctrl', LAlt: '左 Alt', RAlt: '右 Alt',
    LWin: '左 Win', RWin: '右 Win', Option: 'Alt', Cmd: 'Win', Left: '←', Right: '→', Up: '↑', Down: '↓'
  }[key] || positions.positionInfo(key).name);
  const handName = (finger) => (finger.side === 'left' ? '左手' : '右手') + ' · ' + finger.name;
  const shareText = (value) => (!Number.isFinite(value) ? '—' : value > 0 && value < .001 ? '<0.1%' : (value * 100).toFixed(1) + '%');
  const fingerValue = (value) => (!Number.isFinite(value) ? '—' : value >= 100000 ? (value / 10000).toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + '万' : value.toLocaleString('zh-CN', { maximumFractionDigits: 0 }));

  function handColor(value, max, side) {
    if (!Number.isFinite(value)) return { fill: StatsTheme.color('--control'), ink: StatsTheme.color('--secondary') };
    // Both hands share one count scale; side identity comes from position and labels.
    if (StatsTheme.isLight) {
      const color = H.colorForCount(value, max, 'linear', StatsTheme.name);
      return { fill: color.background, ink: color.color };
    }
    const [low, high] = side === 'left' ? [[240, 240, 255], [87, 81, 203]] : [[255, 241, 247], [155, 67, 113]];
    const level = CountScale.ratio(value, max, 'linear'), rgb = low.map((v, i) => Math.round(v + (high[i] - v) * level));
    const luminance = (color) => color.map((v) => { v /= 255; return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0);
    const lum = luminance(rgb), ink = 1.05 / (lum + .05) >= 4.5 ? '#ffffff' : (lum + .05) / (luminance([36, 38, 56]) + .05) >= 4.5 ? '#242638' : '#000000';
    return { fill: `rgb(${rgb.join(',')})`, ink };
  }

  const handOutline = 'M67 281 L67 175 Q67 147 95 147 Q123 147 123 175 L123 238 Q123 244 127 244 L127 112 Q127 81 155 81 Q183 81 183 112 L183 225 Q183 232 190 232 L190 80 Q190 47 220 47 Q250 47 250 80 L250 229 Q250 235 257 235 L257 120 Q257 88 286 88 Q315 88 315 120 L315 278 Q315 298 327 289 L362 248 Q379 224 400 239 Q420 255 403 279 L355 344 Q338 371 310 390 L302 429 L125 429 L120 398 Q67 363 67 312 Z';
  const handShapes = {
    P: { path: 'M71 276 L71 175 Q71 151 95 151 Q119 151 119 175 L119 276 Q119 296 95 296 Q71 296 71 276 Z', x: 95, y: 218 },
    R: { path: 'M131 265 L131 112 Q131 85 155 85 Q179 85 179 112 L179 265 Q179 286 155 286 Q131 286 131 265 Z', x: 155, y: 167 },
    M: { path: 'M194 258 L194 80 Q194 51 220 51 Q246 51 246 80 L246 258 Q246 280 220 280 Q194 280 194 258 Z', x: 220, y: 140 },
    I: { path: 'M261 277 L261 120 Q261 92 286 92 Q311 92 311 120 L311 277 Q311 299 286 299 Q261 299 261 277 Z', x: 286, y: 174 },
    T: { path: 'M315 307 L365 251 Q379 232 396 244 Q412 256 398 275 L349 340 Q336 355 321 340 Q306 326 315 307 Z', x: 357, y: 282 }
  };

  // Original vector geometry: both hands share coordinates; only paths are mirrored,
  // so labels remain upright and every style uses the same statistical hit targets.
  const naturalOutline = 'M98 296 L70 197 C59 164 97 153 107 180 L132 251 L107 119 C100 83 139 75 149 108 L175 239 L167 77 C165 41 207 39 212 73 L232 236 L248 110 C252 77 293 82 290 116 L279 268 C279 293 295 299 308 282 L349 236 C373 207 408 230 390 256 L340 332 C322 357 315 380 302 397 L296 429 L154 429 L148 397 C121 372 108 340 98 296 Z';
  const naturalShapes = {
    P: { path: 'M102 291 L75 196 C67 171 94 162 102 183 L129 259 C139 286 115 308 102 291 Z', x: 102, y: 223, tip: [88, 188], base: [119, 276], joints: [[100, 207], [112, 258]] },
    R: { path: 'M137 262 L112 118 C107 90 137 84 144 110 L171 242 C177 273 144 284 137 262 Z', x: 143, y: 173, tip: [128, 113], base: [153, 257], joints: [[136, 157], [146, 212]] },
    M: { path: 'M180 253 L172 77 C171 48 203 47 207 74 L227 240 C231 271 183 281 180 253 Z', x: 198, y: 148, tip: [190, 78], base: [202, 250], joints: [[194, 128], [198, 195]] },
    I: { path: 'M236 259 L253 111 C256 85 287 90 285 116 L274 266 C272 291 233 286 236 259 Z', x: 261, y: 179, tip: [269, 112], base: [255, 265], joints: [[265, 160], [260, 217]] },
    T: { path: 'M307 290 L353 239 C373 216 400 234 386 253 L337 325 C320 346 293 315 307 290 Z', x: 349, y: 264, tip: [370, 245], base: [322, 313], joints: [[347, 280]] }
  };
  const handStyleNames = { soft: '柔和掌形', rig: '机械工坊', classic: '经典分区' };
  const savedStyle = readLocal(KEYS.handStyle);
  const migratedStyle = savedStyle === 'mechanical' ? 'rig' : savedStyle;
  if (Object.hasOwn(handStyleNames, migratedStyle)) {
    ctx.handState.style = migratedStyle;
    if (savedStyle === 'mechanical') writeLocal(KEYS.handStyle, 'rig');
  }

  function handNode(tag, attributes = {}, text) {
    const item = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [key, value] of Object.entries(attributes)) item.setAttribute(key, String(value));
    if (text !== undefined) item.textContent = text;
    return item;
  }

  function dominantFinger() {
    return ctx.handReport?.fingers.reduce((a, b) => ((b[ctx.handState.value] || 0) > (a[ctx.handState.value] || 0) ? b : a))?.id || 'LI';
  }

  function showFinger(id) {
    const { handReport, handState } = ctx;
    const finger = handReport?.fingers.find((f) => f.id === id);
    if (!finger) return;
    el('kh-finger-name').textContent = handName(finger);
    el('kh-finger-pin').textContent = handState.selected ? '已固定 · 再点一次取消' : '悬停查看 · 点击固定';
    el('kh-finger-metrics').replaceChildren();
    for (const [title, value] of [['总按下', number(finger.count) + ' 次'], ['日均', number(finger.average) + ' 次'], ['占全部按下', shareText(finger.share)]]) {
      const item = node('div');
      item.append(node('span', title), node('strong', value));
      el('kh-finger-metrics').append(item);
    }
    const keys = [...finger.keys, ...(handState.extended ? finger.extra : [])];
    el('kh-finger-rule').textContent = '分配键位：' + keys.map(handKeyName).join(' · ') + (!ordinaryKeys() && keys.some((key) => positions.positionInfo(key).estimated) ? '。' + positions.backspaceRule() : '');
    const box = el('kh-finger-keys');
    box.replaceChildren();
    for (const key of finger.breakdown) {
      const chip = node('span', undefined, 'kh-key-chip');
      chip.append(node('b', handKeyName(key.key)), node('span', number(key.count)));
      box.append(chip);
    }
    if (!finger.breakdown.length) box.append(node('span', handReport.recorded ? '这些键位在当前范围没有按下记录。' : '当前范围没有可用按键明细。', 'kh-empty'));
    el('kh-hands').querySelectorAll('[data-finger]').forEach((mark) => {
      mark.classList.toggle('is-inspected', mark.dataset.finger === id);
      mark.setAttribute('aria-pressed', String(handState.selected === mark.dataset.finger));
    });
  }

  function bindFingerControl(mark, finger) {
    const { handState } = ctx;
    mark.dataset.finger = finger.id;
    mark.setAttribute('aria-pressed', String(handState.selected === finger.id));
    mark.setAttribute('aria-label', `${handName(finger)}，${number(finger.count)} 次，日均 ${number(finger.average)} 次，占 ${shareText(finger.share)}`);
    mark.addEventListener('pointerenter', () => showFinger(finger.id));
    mark.addEventListener('focus', () => showFinger(finger.id));
    mark.addEventListener('pointerleave', () => showFinger(handState.selected || dominantFinger()));
    const pin = () => {
      handState.selected = handState.selected === finger.id ? null : finger.id;
      showFinger(handState.selected || dominantFinger());
    };
    mark.addEventListener('click', pin);
    mark.addEventListener('keydown', (event) => {
      const ids = M.fingers.map((f) => f.id), index = ids.indexOf(finger.id);
      let next;
      if (event.key === 'ArrowRight' || event.key === 'ArrowDown') next = (index + 1) % ids.length;
      else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') next = (index + ids.length - 1) % ids.length;
      else if (event.key === 'Home') next = 0;
      else if (event.key === 'End') next = ids.length - 1;
      else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); pin(); return; }
      else if (event.key === 'Escape') { handState.selected = null; showFinger(dominantFinger()); return; }
      if (next !== undefined) {
        event.preventDefault();
        const selector = mark.classList.contains('kh-rig-channel') ? '.kh-rig-channel' : '.kh-finger';
        el('kh-hands').querySelector(`${selector}[data-finger="${ids[next]}"]`)?.focus({ preventScroll: true });
      }
    });
  }

  function handShare(side) {
    const { handState, handReport } = ctx;
    return handState.value === 'average'
      ? (handReport.averageParticipations > 0 ? handReport.hands[side].average / handReport.averageParticipations : null)
      : handReport.hands[side].share;
  }

  function handSVG(side, maximum) {
    const { handState, handReport } = ctx;
    if (handState.style === 'rig' && mechanicalRenderer) {
      return mechanicalRenderer({
        side,
        maximum,
        handReport,
        handState,
        handShare,
        fingerValue,
        handNode,
        bindFingerControl,
        shareText
      });
    }
    const style = handState.style === 'classic' ? 'classic' : 'soft';
    const classic = style === 'classic', shapes = classic ? handShapes : naturalShapes;
    const svg = handNode('svg', { viewBox: '35 30 410 420', class: 'kh-hand', role: 'group', 'aria-label': (side === 'left' ? '左手' : '右手') + '五指统计' });
    const mirror = side === 'right' ? 'translate(480 0) scale(-1 1)' : '';
    svg.dataset.style = style;
    svg.append(handNode('title', {}, `${side === 'left' ? '左手' : '右手'} · ${handStyleNames[style]}`));
    svg.append(handNode('path', { d: classic ? handOutline : naturalOutline, transform: mirror, class: 'kh-palm' }));
    if (!classic) svg.append(handNode('path', { d: 'M130 306 C169 287 214 289 251 303 M282 310 C263 330 260 357 271 382 M167 414 Q225 421 284 412', transform: mirror, class: 'kh-hand-crease', 'aria-hidden': true }));
    if (!classic) svg.append(handNode('path', { d: 'M120 320 Q133 309 167 306 M141 342 Q130 332 116 331 M290 308 C276 321 267 346 283 374 M288 345 Q294 334 307 332 M198 422 Q223 426 246 422', transform: mirror, class: 'kh-palm-engraving', display: 'none', 'aria-hidden': true }));
    for (const finger of handReport.fingers.filter((f) => f.side === side)) {
      const shape = shapes[finger.id[1]], callout = !classic && finger.id[1] === 'T';
      const labelX = callout ? 387 : shape.x, labelY = callout ? 333 : shape.y;
      const x = side === 'right' ? 480 - labelX : labelX, color = handColor(finger[handState.value], maximum, side);
      const group = handNode('g', { class: 'kh-finger', role: 'button', tabindex: 0 });
      bindFingerControl(group, finger);
      group.append(handNode('path', { d: shape.path, transform: mirror, fill: color.fill, class: 'kh-finger-shape' }));
      if (!classic) {
        const detail = handNode('g', { transform: mirror, class: 'kh-finger-decoration', 'aria-hidden': true });
        for (const [cx, cy] of shape.joints) detail.append(handNode('path', { d: `M${cx - 10} ${cy} Q${cx} ${cy + 4} ${cx + 10} ${cy}`, stroke: color.ink, class: 'kh-finger-crease' }));
        detail.append(handNode('path', { d: shape.joints.map(([cx, cy]) => `M${cx - 6} ${cy + 4} q6 3 12 -.5`).join(' '), stroke: color.ink, class: 'kh-finger-engraving', display: 'none' }));
        if (callout) detail.append(handNode('path', { d: 'M347 297 L387 310 V318', class: 'kh-thumb-leader' }));
        group.append(detail);
      }
      const textInk = callout ? StatsTheme.color('--ink') : color.ink;
      group.append(handNode('text', { x, y: labelY, fill: textInk, class: 'kh-finger-label' }, finger.name));
      group.append(handNode('text', { x, y: labelY + 23, fill: textInk, class: 'kh-finger-value' }, fingerValue(finger[handState.value])));
      svg.append(group);
    }
    const palmX = classic ? 213 : 219, center = side === 'right' ? 480 - palmX : palmX;
    svg.append(handNode('text', { x: center, y: 338, class: 'kh-palm-label' }, side === 'left' ? '左手 / LEFT' : '右手 / RIGHT'));
    svg.append(handNode('text', { x: center, y: 376, class: 'kh-palm-share' }, shareText(handShare(side))));
    svg.append(handNode('text', { x: center, y: 398, class: 'kh-palm-caption' }, handState.value === 'average' ? '占日均按键次数' : '占总按键次数'));
    return svg;
  }

  function renderHands() {
    if (!ctx.visible) return;
    const { source, today, handState } = ctx;
    const span = M.bounds(source.days, handState.range, today, handState.date || today);
    const filter = el('kh-app');
    filter.replaceChildren(new Option('所有应用', ''));
    for (const app of ctx.applications) filter.add(new Option(app.displayName, app.id));
    const selectedApp = ctx.applications.find(app => app.id === handState.appId);
    if (!selectedApp) handState.appId = '';
    filter.value = handState.appId;
    const days = ctx.keyRows(span, handState.appId, 'kh-period', renderHands);
    const handReport = M.handProfile(days, { ...span, today, appId: handState.appId, includeToday: handState.includeToday, extended: handState.extended }, positions);
    ctx.handReport = handReport;
    el('kh-date').hidden = handState.range !== 'day';
    setDateInput(el('kh-date'), handState.date || today);
    el('kh-date').min = source.days[0]?.date || today;
    el('kh-date').max = today;
    el('kh-period').textContent = `${dateText(span.start)}${span.end === span.start ? '' : ' — ' + dateText(span.end)} · ${handState.appId ? selectedApp.displayName : '所有应用'} · ${number(handReport.recorded)} 天有按键明细${handReport.missing ? '，' + number(handReport.missing) + ' 天明细缺失' : ''}${span.end === today ? ' · 合计包含今天' : ''}`;
    for (const side of ['left', 'right']) {
      const hand = handReport.hands[side];
      el(`kh-${side}-total`).textContent = number(hand.count);
      el(`kh-${side}-average`).textContent = `日均 ${number(hand.average)} 次 · ${number(handReport.averageDays)} 个样本日`;
      el(`kh-${side}-share`).textContent = shareText(hand.share);
      el(`kh-balance-${side}`).style.width = (hand.share || 0) * 100 + '%';
    }
    const unknownShare = handReport.participations ? handReport.unassigned / handReport.participations : 0;
    el('kh-balance-unknown').style.width = unknownShare * 100 + '%';
    el('kh-balance-label').textContent = '左右手分布';
    el('kh-coverage').textContent = `总按下 ${number(handReport.participations)} 次`;
    el('kh-show-unknown').textContent = `未分配 ${number(handReport.unassigned)} 次${unknownShare ? ' · ' + shareText(unknownShare) : ''} ↗`;
    el('kh-average-note').textContent = (handReport.averageDays ? `日均按 ${number(handReport.averageDays)} 个${handState.includeToday ? '有记录日期' : '已结束且有记录日期'}计算${handState.includeToday ? '，包含今天' : '，不含今天'}；有记录的零值参与平均，缺失明细不按零处理。总次数按上方完整范围累加。` : handReport.recorded ? '当前范围没有可用于日均的已结束日期；可扩大日期范围，或勾选“日均包含今天”。' : '当前范围没有可用的按键明细，合计与日均保持未知。') + ' 手形图显示取整数值，超过十万使用“万”，精确数值见下方明细。';
    document.querySelectorAll('[data-hand-value]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.handValue === handState.value)));
    const focused = el('kh-hands').contains(document.activeElement) ? document.activeElement.dataset.finger : null;
    const effectiveStyle = handState.style === 'rig' && !mechanicalRenderer ? 'soft' : handState.style;
    el('kh-style').value = handState.style;
    el('keyboard-hands').dataset.handStyle = effectiveStyle;
    el('kh-heat-caption').textContent = effectiveStyle === 'rig' ? '琥珀嵌条越亮，承担次数越多' : '颜色越深，承担次数越多';
    const maximum = Math.max(0, ...handReport.fingers.map((f) => f[handState.value] || 0));
    el('kh-hands').replaceChildren(handSVG('left', maximum), handSVG('right', maximum));
    showFinger(handState.selected || dominantFinger());
    if (focused) el('kh-hands').querySelector(`[data-finger="${focused}"]`)?.focus({ preventScroll: true });
    const body = el('kh-table-body');
    body.replaceChildren();
    for (const f of handReport.fingers) {
      const row = body.insertRow();
      for (const value of [handName(f), number(f.count), number(f.average), shareText(f.share), [...f.keys, ...(handState.extended ? f.extra : [])].map(handKeyName).join(' · ')]) {
        row.insertCell().textContent = value;
      }
    }
    const unknown = el('kh-unknown');
    unknown.replaceChildren();
    for (const entry of handReport.unknown) {
      const item = node('div');
      item.append(node('b', handKeyName(entry.key)), node('span', number(entry.count) + ' 次'), node('small', entry.reason));
      unknown.append(item);
    }
    el('kh-unknown-note').textContent = handReport.recorded ? `合计 ${number(handReport.unassigned)} 次；左右手合计 + 未分配 = ${number(handReport.participations)} 次。${handReport.unknown.length ? '' : '当前范围全部可分配。'}` : '尚无可用的按键明细，计数保持未知。';
    window.handReportState = { state: { ...handState }, period: span, report: handReport };
  }

  activeRerender = () => {
    if (ctx.visible && ctx.handState.style === 'rig') renderHands();
  };

  for (const [id, key] of [['kh-range', 'range'], ['kh-date', 'date'], ['kh-app', 'appId'], ['kh-extended', 'extended'], ['kh-today', 'includeToday']]) {
    el(id).addEventListener('change', (event) => {
      if (!event.target.validity.valid) return;
      ctx.handState[key] = event.target.type === 'checkbox' ? event.target.checked : event.target.value;
      renderHands();
    });
  }
  document.querySelectorAll('[data-hand-value]').forEach((button) => button.addEventListener('click', () => {
    ctx.handState.value = button.dataset.handValue;
    renderHands();
  }));
  el('kh-style').addEventListener('change', (event) => {
    if (!Object.hasOwn(handStyleNames, event.target.value)) return;
    ctx.handState.style = event.target.value;
    writeLocal(KEYS.handStyle, ctx.handState.style);
    renderHands();
  });
  el('kh-show-unknown').addEventListener('click', () => {
    el('kh-rules').open = true;
    el('kh-unknown-note').scrollIntoView({ block: 'center', behavior: 'smooth' });
  });

  return { renderHands };
}
