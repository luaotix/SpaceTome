/* Decorative mechanical workshop style renderer for keyboard hand views. */
import { node } from '../shared/dom.js';
import { registerMechanicalHandRenderer } from '../keyboard/hands-view.js';

function renderMechanicalHand({
  side,
  maximum,
  handReport,
  handState,
  handShare,
  fingerValue,
  handNode,
  bindFingerControl,
  shareText
}) {
  const n = handNode, right = side === 'right', prefix = `kh-rig-${side}`, mirror = right ? 'translate(460 0) scale(-1 1)' : '';
  const unit = node('article', undefined, 'kh-rig-unit'), head = node('div', undefined, 'kh-rig-unit-head');
  head.append(node('b', right ? 'R / 右手' : 'L / 左手'), node('span', 'FINGER ASSEMBLY'));
  const svg = n('svg', { viewBox: '0 0 460 470', class: 'kh-hand kh-rig-hand', role: 'group', 'aria-label': (right ? '右手' : '左手') + '机械手指统计', 'data-style': 'rig' });
  const defs = n('defs');
  for (const [name, stops] of [['steel', ['#9aa9b2', '#4d606e', '#263743']], ['edge', ['#cad3d8', '#81929e', '#3d5262']], ['dark', ['#405360', '#1e303b', '#111d26']]]) {
    const gradient = n('linearGradient', { id: `${prefix}-${name}`, x1: '0%', y1: '0%', x2: '100%', y2: '80%' });
    stops.forEach((color, i) => gradient.append(n('stop', { offset: `${i * 50}%`, 'stop-color': `var(--rig-${name}-${i}, ${color})` })));
    defs.append(gradient);
  }
  svg.append(defs);
  const paint = (name) => `url(#${prefix}-${name})`;
  const body = n('g', { transform: mirror, class: 'kh-rig-body', 'aria-hidden': true });
  // Structural parts are separate from the ten statistical targets; gradients
  // describe metal only. Amber inserts and readout bars carry the same linear count.
  body.append(n('path', { d: 'M75 428 H365 M80 423 V433 M360 423 V433 M207 24 V456', class: 'kh-rig-guide' }));
  for (const [x, y] of [[100, 255], [144, 248], [194, 244], [243, 253]]) {
    body.append(n('path', { d: `M${x} ${y - 12} L${x + 9} 297`, stroke: '#091218', 'stroke-width': 24, 'stroke-linecap': 'round' }));
    body.append(n('path', { d: `M${x - 5} ${y - 13} L${x + 4} 292`, stroke: '#a1afb7', 'stroke-width': 5 }));
    body.append(n('path', { d: `M${x + 5} ${y - 10} L${x + 14} 292`, stroke: '#526b7a', 'stroke-width': 4 }));
  }
  const shell = 'M97 277 L113 253 L258 253 L291 282 L301 348 L277 391 L157 399 L119 356 Z';
  body.append(n('path', { d: shell, transform: 'translate(4 7)', fill: '#060c11', opacity: .7 }));
  body.append(n('path', { d: shell, fill: paint('dark'), stroke: '#8799a3', 'stroke-width': 1.5 }));
  body.append(n('path', { d: 'M117 279 L143 266 L250 266 L276 290 L284 347 L262 378 L168 383 L137 349 Z', fill: paint('steel'), stroke: '#afbcc3', 'stroke-width': 1.1 }));
  body.append(n('path', { d: 'M118 280 L144 278 L155 307 L132 335 Z M251 277 L275 294 L280 333 L262 320 Z', fill: paint('dark'), stroke: '#182b36', 'stroke-width': 1 }));
  for (let i = 0; i < 5; i++) body.append(n('path', { d: `M${163 + i * 18} 386 l5 -10`, stroke: '#0e1b24', 'stroke-width': 6 }));
  body.append(n('rect', { x: 160, y: 396, width: 112, height: 35, rx: 4, fill: paint('edge'), stroke: '#0c1820', 'stroke-width': 2 }));
  body.append(n('rect', { x: 171, y: 402, width: 90, height: 23, rx: 2, fill: paint('dark'), stroke: '#8596a0' }));
  body.append(n('rect', { x: 169, y: 432, width: 93, height: 13, rx: 2, fill: '#0e1a23', stroke: '#647984' }));
  for (let i = 0; i < 8; i++) body.append(n('path', { d: `M${176 + i * 11} 433 v11`, stroke: '#657e8d', 'stroke-width': 3 }));
  for (const [cx, cy] of [[127, 274], [264, 285], [141, 349], [269, 359], [165, 412], [267, 412]]) {
    body.append(n('circle', { cx, cy, r: 4.5, fill: 'var(--rig-bearing, #14232c)', stroke: '#9dacb4', 'stroke-width': 1 }));
    body.append(n('path', { d: `M${cx - 2} ${cy} h4`, stroke: '#b7c1c7', 'stroke-width': 1 }));
  }
  const cx = 207, cy = 326;
  body.append(n('circle', { cx, cy, r: 53, fill: 'var(--rig-collar, #152731)', stroke: '#101a22', 'stroke-width': 4 }));
  body.append(n('circle', { cx, cy, r: 48, fill: 'var(--rig-face, #0d1b24)', stroke: '#9caeb8', 'stroke-width': 1.5 }));
  for (let i = 0; i < 32; i++) {
    const a = i * Math.PI / 16, r = i % 4 === 0 ? 40 : 43;
    body.append(n('path', { d: `M${cx + Math.cos(a) * r} ${cy + Math.sin(a) * r} L${cx + Math.cos(a) * 46} ${cy + Math.sin(a) * 46}`, stroke: i % 4 === 0 ? '#9aaeb9' : '#4d6573', 'stroke-width': 1 }));
  }
  svg.append(body);
  const poses = { P: { x: 100, y: 255, length: 119, width: 31, angle: -16 }, R: { x: 144, y: 248, length: 158, width: 35, angle: -5 }, M: { x: 194, y: 244, length: 190, width: 37, angle: 1.5 }, I: { x: 243, y: 253, length: 152, width: 36, angle: 9 }, T: { x: 292, y: 330, length: 111, width: 39, angle: 48 } };
  const rail = node('div', undefined, 'kh-rig-channels');
  rail.setAttribute('role', 'group');
  rail.setAttribute('aria-label', (right ? '右手' : '左手') + '五指读数');
  const fingers = handReport.fingers.filter((f) => f.side === side);
  for (const finger of fingers) {
    const pose = poses[finger.id[1]], value = finger[handState.value];
    const ratio = Number.isFinite(value) && maximum > 0 ? Math.max(0, Math.min(1, value / maximum)) : 0;
    const heat = `rgb(${[58, 76, 88].map((v, i) => Math.round(v + ([245, 184, 88][i] - v) * ratio)).join(',')})`;
    const group = n('g', { class: 'kh-finger kh-rig-finger', role: 'button', tabindex: 0 });
    bindFingerControl(group, finger);
    const assembly = n('g', { transform: `${mirror} translate(${pose.x} ${pose.y}) rotate(${pose.angle})` });
    const { length: l, width: w } = pose;
    assembly.append(n('rect', { x: -w / 2 - 5, y: -l - 4, width: w + 10, height: l + 16, rx: w / 2, fill: 'transparent', class: 'kh-rig-hit' }));
    assembly.append(n('path', { d: `M${-w / 2 + 4} -6 V${-l + 15} M${w / 2 - 4} -6 V${-l + 15}`, stroke: '#0a141b', 'stroke-width': 8 }));
    assembly.append(n('path', { d: `M${-w / 2 + 4} -6 V${-l + 15} M${w / 2 - 4} -6 V${-l + 15}`, stroke: '#bdc7cc', 'stroke-width': 3 }));
    const joints = [0, -l * .36, -l * .7];
    for (const jy of joints) {
      assembly.append(n('rect', { x: -w / 2 - 4, y: jy - 6, width: w + 8, height: 12, rx: 4, fill: paint('dark'), stroke: '#0b151d', 'stroke-width': 1.5 }));
      for (const x of [-w / 2, w / 2]) {
        assembly.append(n('circle', { cx: x, cy: jy, r: 5, fill: `var(--rig-bearing, ${paint('edge')})`, stroke: '#0c1820', 'stroke-width': 1 }));
        assembly.append(n('circle', { cx: x, cy: jy, r: 1.5, fill: '#0c1820' }));
      }
    }
    for (const [top, bottom] of [[-l, -l * .7 - 8], [-l * .7 + 8, -l * .36 - 8], [-l * .36 + 8, -9]]) {
      const plate = `M${-w / 2 + 6} ${top} H${w / 2 - 6} L${w / 2} ${top + 6} V${bottom - 5} L${w / 2 - 5} ${bottom} H${-w / 2 + 5} L${-w / 2} ${bottom - 5} V${top + 6} Z`;
      assembly.append(n('path', { d: plate, fill: paint('edge'), stroke: '#1a2c37', 'stroke-width': 1.5, class: 'kh-rig-plate' }));
      assembly.append(n('path', { d: `M${-w / 2 + 5} ${top + 9} H${w / 2 - 5} V${bottom - 6} H${-w / 2 + 5} Z`, fill: paint('steel'), stroke: '#a6b5bf', 'stroke-width': .6 }));
      assembly.append(n('path', { d: `M${-w / 2 + 7} ${top + 10} V${bottom - 8}`, stroke: '#d3dce1', 'stroke-width': 1, opacity: .7 }));
      assembly.append(n('rect', { x: -w / 2 + 10, y: bottom - 12, width: w - 20, height: 4, rx: 1, fill: heat, class: 'kh-rig-load' }));
    }
    assembly.append(n('rect', { x: -w / 2 + 7, y: -l + 7, width: w - 14, height: 20, rx: 2, fill: 'var(--rig-face, #172833)', stroke: '#67808f', 'stroke-width': .7 }));
    assembly.append(n('text', { x: 0, y: -l + 21, transform: right ? 'scale(-1 1)' : '', class: 'kh-rig-etch' }, String('PRMIT'.indexOf(finger.id[1]) + 1).padStart(2, '0')));
    group.append(assembly);
    svg.append(group);
    const channel = node('button', undefined, 'kh-rig-channel');
    channel.type = 'button';
    bindFingerControl(channel, finger);
    channel.append(node('span', finger.name, 'kh-finger-label'), node('strong', fingerValue(value), 'kh-finger-value'));
    const track = node('span', undefined, 'kh-rig-track'), bar = node('i');
    bar.style.width = ratio * 100 + '%';
    track.setAttribute('aria-hidden', 'true');
    track.append(bar);
    channel.append(track);
    rail.append(channel);
  }
  const gaugeX = right ? 460 - cx : cx, share = handShare(side), circumference = 2 * Math.PI * 34;
  const gauge = n('g', { 'aria-hidden': true, class: 'kh-rig-gauge' });
  gauge.append(n('circle', { cx: gaugeX, cy, r: 34, class: 'kh-rig-gauge-track' }));
  if (Number.isFinite(share)) gauge.append(n('circle', { cx: gaugeX, cy, r: 34, class: 'kh-rig-gauge-value', 'stroke-dasharray': `${share * circumference} ${circumference}`, transform: `rotate(-90 ${gaugeX} ${cy})` }));
  gauge.append(n('text', { x: gaugeX, y: cy + 5, class: 'kh-rig-share' }, shareText(share)));
  gauge.append(n('text', { x: gaugeX, y: cy + 20, class: 'kh-rig-gauge-caption' }, '按键占比'));
  svg.append(gauge);
  const foot = node('p', handState.value === 'average' ? '各指日均 / 次' : '各指总次数 / 次', 'kh-rig-unit-foot');
  unit.append(head, svg, rail, foot);
  return unit;
}

export function initMechanicalHand() {
  registerMechanicalHandRenderer(renderMechanicalHand);
}
