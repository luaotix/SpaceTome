/* Engraving shared by the optical plates, their hit targets and the still instruments. */
import { armillary as dims, armillaryScale, armillaryFloorRadius, guide, guideHeading, spokeBearings, floorArtwork, pedestalFace } from './armillary-art.js';
import { slit, incidentSlope, field, fieldWidth, fieldHeight, glassSectionAt, createSpectrumLight, stillOpticsScale } from './spectral-light.js';

const tau = Math.PI * 2;
const brass = '#deb77a', ivory = '#ffedb1', teal = '#55c9b6';
const TA = 1024, TB = 544;
export const surfaceSize = [TA, TB];
function path(ctx, points, color, width = 1, close = false) {
  ctx.beginPath();
  points.forEach(([x, y], i) => i ? ctx.lineTo(x, y) : ctx.moveTo(x, y));
  if (close)
    ctx.closePath();
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.stroke();
}

function oval(ctx, x, y, rx, ry, stroke, width = 1, rotation = 0, fill = null) {
  ctx.beginPath();
  ctx.ellipse(x, y, Math.max(.1, rx), Math.max(.1, ry), rotation, 0, tau);
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = width;
    ctx.stroke();
  }
}

function spark(ctx, x, y, size, hollow = false) {
  ctx.beginPath();
  for (let i = 0; i < 8; i++) {
    const a = i * Math.PI / 4, r = i % 2 ? size * .31 : size;
    const px = x + Math.cos(a) * r, py = y + Math.sin(a) * r;
    if (i)
      ctx.lineTo(px, py);
    else
      ctx.moveTo(px, py);
  }
  ctx.closePath();
  ctx.strokeStyle = ivory;
  ctx.lineWidth = 1.8;
  if (!hollow) {
    ctx.fillStyle = ivory;
    ctx.fill();
  }
  else
    ctx.stroke();
}

export function locationOnPlate(data, i) {
  if (data.page === 'keyboard') {
    const key = data.keys[i];
    return [.07 + key.x * .86, .1 + key.y * .79];
  }
  const day = data.week[i], max = Math.max(1, ...data.week.map(d => d.value || 0));
  return [.115 + i * .77 / 6, .735 - (day.value || 0) / max * .45];
}

export function nearestKey(data, u, v) {
  let index = 0, distance = Infinity;
  data.keys.forEach((_, i) => {
    const [x, y] = locationOnPlate(data, i), d = ((x - u) * TA / TB) ** 2 + (y - v) ** 2;
    if (d < distance) {
      distance = d;
      index = i;
    }
  });
  return index;
}

function frame(ctx, writing) {
  const bg = ctx.createLinearGradient(0, 0, TA, TB);
  bg.addColorStop(0, writing ? '#234668' : '#234d58');
  bg.addColorStop(.55, '#102638');
  bg.addColorStop(1, '#071726');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, TA, TB);
  // Deterministic crosshatching keeps a stationary plate still between readings.
  for (let i = 0; i < 170; i++) {
    const y = i * 3.3;
    path(ctx, [[0, y], [TA, y - 12]], i % 5 ? '#d5bd8710' : '#13202d45', .6);
  }
  for (const inset of [12, 17, 26]) {
    ctx.lineWidth = inset === 17 ? 2 : 1;
    ctx.strokeStyle = inset === 26 ? '#bf9d555c' : brass;
    ctx.strokeRect(inset, inset, TA - 2 * inset, TB - 2 * inset);
  }
  for (let x = 48; x < TA - 46; x += 12) {
    const h = x % 60 === 0 ? 11 : 5;
    path(ctx, [[x, 27], [x, 27 + h]], '#d6bb83aa');
    path(ctx, [[x, TB - 27], [x, TB - 27 - h]], '#d6bb83aa');
  }
  for (const x of [34, TA - 34])
    for (const y of [35, TB - 35])
      oval(ctx, x, y, 4, 4, brass, 1.4, 0, '#3e484d');
}

export function paintFace(canvas, data, index, progress = 1) {
  if (canvas.width !== TA) {
    canvas.width = TA;
    canvas.height = TB;
  }
  const ctx = canvas.getContext('2d');
  ctx.clearRect(0, 0, TA, TB);
  if (data.page !== 'writing')
    frame(ctx, false);
  if (data.page === 'keyboard') {
    const max = Math.max(1, ...data.keys.map(key => key.value || 0));
    data.keys.forEach((key, i) => {
      const [u, v] = locationOnPlate(data, i), x = u * TA, y = v * TB;
      const glow = Math.log1p(key.value || 0) / Math.log1p(max);
      oval(ctx, x, y, 6.1, 6.1, '#b99c65', 1.3, 0, '#071825');
      if (glow > 0) {
        ctx.shadowColor = '#99edda';
        ctx.shadowBlur = 4 + 14 * glow;
        oval(ctx, x, y, 1.5 + 4.6 * glow, 1.5 + 4.6 * glow, null, 0, 0, 'rgba(178,247,218,' + (.3 + .7 * glow) + ')');
        ctx.shadowBlur = 0;
        if (glow > .78)
          spark(ctx, x, y, 8.5);
      }
      if (i === index) {
        oval(ctx, x, y, 16, 16, ivory, 2.2);
        path(ctx, [[x - 24, y], [x - 13, y]], brass, 2);
        path(ctx, [[x + 13, y], [x + 24, y]], brass, 2);
      }
    });
  }
  else {
    // The thin meridian arcs are engraved on the paper. Only measured days get gold stars and ink.
    ctx.save();
    ctx.beginPath();
    ctx.rect(TA * .062, TB * .085, TA * .875, TB * .73);
    ctx.clip();
    for (const radius of [.28, .40, .52]) {
      oval(ctx, TA * .49, TB * .90, TA * radius, TB * radius * 1.66, '#9db6be37', 1.3, -.18);
    }
    ctx.restore();
    for (let i = 0; i <= 6; i++) {
      const x = locationOnPlate(data, i)[0] * TA;
      path(ctx, [[x, TB * .20], [x, TB * .79]], '#7da9ac38', 1);
      ctx.fillStyle = '#dfc99e';
      ctx.font = '19px Georgia';
      ctx.textAlign = 'center';
      ctx.fillText(String(Number(data.week[i].date.slice(8))), x, TB * .87);
    }
    const position = progress * 6;
    data.week.forEach((day, i) => {
      if (day.value == null || i > Math.ceil(position))
        return;
      const [u, v] = locationOnPlate(data, i), x = u * TA, y = v * TB;
      if (i > 0 && data.week[i - 1].value != null) {
        const [a, b] = locationOnPlate(data, i - 1), f = Math.min(1, position - i + 1);
        ctx.shadowColor = '#ecb55d99';
        ctx.shadowBlur = 5;
        path(ctx, [[a * TA, b * TB], [(a + (u - a) * f) * TA, (b + (v - b) * f) * TB]], brass, 4.3);
        ctx.shadowBlur = 0;
      }
      if (i <= position) {
        const glow = ctx.createRadialGradient(x, y, 0, x, y, 24);
        glow.addColorStop(0, day.value ? '#f5c777a6' : '#72c7c438');
        glow.addColorStop(1, 'transparent');
        ctx.fillStyle = glow;
        ctx.fillRect(x - 24, y - 24, 48, 48);
        spark(ctx, x, y, day.value ? 14 : 11, !day.value);
      }
    });
    const [u, v] = locationOnPlate(data, index);
    if (data.week[index].value != null && index <= position)
      oval(ctx, u * TA, v * TB, 16, 16, teal, 1.6);
  }
}

function ticks(ctx, x, y, radius, n, ratio = 1) {
  for (let i = 0; i < n; i++) {
    const a = i * tau / n, inner = radius - (i % 5 ? 3 : 8);
    path(ctx, [[x + Math.cos(a) * inner, y + Math.sin(a) * inner * ratio],
      [x + Math.cos(a) * radius, y + Math.sin(a) * radius * ratio]], brass, i % 5 ? .7 : 1.3);
  }
}
let stillSpectrum;
function paintSpectrograph(ctx, hours, index) {
  stillSpectrum ??= createSpectrumLight();
  stillSpectrum.update(hours, index);
  ctx.save();
  ctx.translate(0, 4);
  ctx.scale(stillOpticsScale, -stillOpticsScale);
  const front = glassSectionAt(.55), back = glassSectionAt(-.23);
  function panel(points, fill, stroke) {
    ctx.beginPath();
    points.forEach((p, i) => i ? ctx.lineTo(p.x, p.y) : ctx.moveTo(p.x, p.y));
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
    if (stroke) {
      ctx.strokeStyle = stroke;
      ctx.lineWidth = .009;
      ctx.stroke();
    }
  }
  function foot(x, radius) {
    const g = ctx.createLinearGradient(x - radius, 0, x + radius, 0);
    g.addColorStop(0, '#493226');
    g.addColorStop(.27, '#a97849');
    g.addColorStop(.52, '#5c4b39');
    g.addColorStop(1, '#302728');
    panel([{x:x-radius,y:-1.04},{x:x-radius*.86,y:-.98},{x:x-.11,y:-.90},
      {x:x+.11,y:-.90},{x:x+radius*.86,y:-.98},{x:x+radius,y:-1.04}], g, '#b594625c');
  }
  ctx.fillStyle = '#665443';
  ctx.fillRect(-2.48, -1.14, 2.31, .046);
  ctx.fillStyle = '#ae946c';
  ctx.fillRect(-2.48, -1.103, 2.31, .008);
  ctx.fillStyle = '#414846';
  ctx.fillRect(slit.x - .79, -1.102, .32, .064);
  foot(-.46, .64);
  foot(slit.x - .64, .32);
  ctx.fillStyle = '#90734c';
  ctx.fillRect(slit.x - .675, -.93, .07, .55);
  ctx.fillRect(-.63, -.92, .34, .30);
  ctx.save();
  ctx.translate(slit.x, slit.y);
  ctx.rotate(Math.atan(incidentSlope));
  const enamel = ctx.createLinearGradient(0, -.17, 0, .17);
  enamel.addColorStop(0, '#102b38');
  enamel.addColorStop(.32, '#24515a');
  enamel.addColorStop(.75, '#15343e');
  enamel.addColorStop(1, '#54716c');
  ctx.fillStyle = enamel;
  ctx.fillRect(-1.08, -.16, 1.04, .32);
  const brassRim = ctx.createLinearGradient(0, -.20, 0, .20);
  brassRim.addColorStop(0, '#564532');
  brassRim.addColorStop(.40, '#b19564');
  brassRim.addColorStop(.78, '#7e694b');
  brassRim.addColorStop(1, '#dac294');
  ctx.fillStyle = brassRim;
  for (const x of [-1.08, -.99, -.72, -.68, -.42, -.38, -.17]) ctx.fillRect(x, -.18, .026, .36);
  for (const [radius, colour] of [[.198, brassRim], [.151,'#14262c'], [.119,'#45626a']]) {
    ctx.fillStyle = colour;
    ctx.beginPath();
    ctx.ellipse(-.014, 0, radius * .25, radius, 0, 0, tau);
    ctx.fill();
  }
  ctx.fillStyle = '#fff1ce';
  ctx.fillRect(-.006, -.041, .010, .082);
  ctx.restore();
  panel(back, '#29576e2e', '#78949d5e');
  ['#68999c34', '#467e8c36', '#95775340'].forEach((colour, i) => {
    const j = (i + 1) % 3;
    panel([back[i], back[j], front[j], front[i]], colour);
  });
  ctx.save();
  ctx.scale(1, -1);
  ctx.drawImage(stillSpectrum.canvas, field.left, -field.top, fieldWidth, fieldHeight);
  ctx.restore();
  panel(front, '#9abdbb13', '#aecdc4b5');
  ctx.restore();
}

function paintArmillary(ctx, data, index, width) {
  const angle = index * Math.PI / 180, art = floorArtwork(), r = armillaryFloorRadius(width);
  ctx.save();
  ctx.translate(0, -dims.floorY);
  ctx.scale(1, dims.floorTilt);
  ctx.drawImage(art.rim, -r, -r, 2*r, 2*r);
  ctx.rotate(angle);
  ctx.drawImage(art.chart, -r, -r, 2*r, 2*r);
  ctx.restore();
  const sx = r * (guide.x * Math.cos(angle) - guide.y * Math.sin(angle));
  const sy = -dims.floorY + r * dims.floorTilt * (guide.x * Math.sin(angle) + guide.y * Math.cos(angle));
  const glintScale = r / dims.floorRadius;
  ctx.drawImage(art.glint, sx - .18*glintScale, sy - .135*glintScale, .36*glintScale, .27*glintScale);

  ctx.save();
  ctx.scale(.01, .01);
  const metal = ctx.createLinearGradient(-125,-90,110,126);
  for (const [stop, colour] of [[0,'#946940'],[.26,'#f4d497'],[.45,'#a17a4c'],[.67,'#775437'],[.83,'#dfc58d'],[1,'#98683e']])
    metal.addColorStop(stop,colour);
  path(ctx,[[-134,-7],[-113,65],[-74,111],[-28,131],[28,131],[74,111],[113,65],[134,-7]],metal,7);
  path(ctx,[[-108,164],[-92,155],[-58,140],[-20,127],[-12,100],[12,100],[20,127],[58,140],[92,155],[108,164]],metal,8);
  oval(ctx,0,162,117,6,brass,2,0,'#5e4231');
  oval(ctx,0,158,108,4,metal,3,0,'#795938');
  ctx.save();
  ctx.translate(0,-100 * dims.ringY);
  path(ctx,[[0,-152],[0,145]],metal,5);
  oval(ctx,0,-152,6,6,brass,1,0,'#c0ddca');
  oval(ctx,0,0,105,123,metal,5,.14);
  oval(ctx,0,0,102,123,teal,1.5,.14);
  oval(ctx,0,0,108,49,metal,7,-.28-.42*Math.sin(angle));
  const gem = ctx.createRadialGradient(-15,-23,3,0,0,48);
  gem.addColorStop(0,'#b3e2d5'); gem.addColorStop(.34,'#42818a'); gem.addColorStop(1,'#112f44');
  oval(ctx,0,0,48,48,metal,2,0,gem);
  oval(ctx,0,0,45,11,brass,1.4,-.31);
  oval(ctx,0,0,15,47,brass,1.4,-.31);
  oval(ctx,0,0,88,52,metal,6,.61);
  oval(ctx,0,0,85,49,ivory,1.2,.61);
  ctx.save();
  ctx.scale(.978,.990);
  ctx.rotate(angle);
  for (const a of spokeBearings)
    path(ctx,[[63*Math.cos(a),63*Math.sin(a)],[132*Math.cos(a),132*Math.sin(a)]],metal,2.6);
  const radius = 100 * dims.ringRadius;
  oval(ctx,0,0,radius-5,radius-5,metal,10);
  oval(ctx,0,0,radius,radius,ivory,2);
  oval(ctx,0,0,radius-10,radius-10,teal,2);
  ticks(ctx,0,0,radius-2,144);
  const px = 132 * Math.cos(guideHeading), py = 132 * Math.sin(guideHeading);
  oval(ctx,px,py,8.5,8.5,ivory,2,0,'#d89439');
  oval(ctx,px-1,py-2,4,4,null,0,0,'#ffdb91');
  ctx.restore();
  ctx.restore();
  const w = 100*dims.faceWidth, h = 100*dims.faceHeight;
  ctx.drawImage(pedestalFace(data.date,data.score),-w/2,-100*dims.faceY-h/2,w,h);
  ctx.restore();
}

// A complete, data-bearing still can be drawn without a WebGL context.
export function paintStill(canvas, data, index) {
  const ctx = canvas.getContext('2d'), w = canvas.clientWidth, h = canvas.clientHeight;
  if (!w || !h)
    return;
  const density = Math.min(devicePixelRatio || 1, 1.6);
  canvas.width = Math.round(w * density);
  canvas.height = Math.round(h * density);
  if (data.page === 'home') {
    const s = armillaryScale(w,h);
    ctx.setTransform(density*s,0,0,density*s,w*density/2,density*(h/2 + (dims.viewY-dims.restY)*s));
    paintArmillary(ctx,data,index,w);
    return;
  }
  const s = Math.min(w / 600, h / 420);
  ctx.setTransform(density * s, 0, 0, density * s, w * density / 2, h * density / 2);
  if (data.page === 'text') {
    paintSpectrograph(ctx, data.hours, index);
    return;
  }
  if (data.page === 'keyboard' || data.page === 'writing') {
    const face = document.createElement('canvas');
    paintFace(face, data, index);
    ctx.shadowColor = '#07111ce8';
    ctx.shadowBlur = 18;
    if (data.page === 'writing') {
      ctx.fillStyle = '#153451a8';
      ctx.fillRect(-259, -138, 518, 276);
    }
    ctx.drawImage(face, -259, -138, 518, 276);
    ctx.shadowBlur = 0;
    if (data.page === 'writing') {
      const [u, v] = locationOnPlate(data, index);
      path(ctx, [[239, -143], [52, -135], [-259 + 518 * u, -138 + 276 * v]], brass, 5);
      oval(ctx, 52, -135, 6, 6, ivory, 1.2, 0, '#395756');
    }
    return;
  }
  const metal = ctx.createLinearGradient(-140, -100, 135, 125);
  metal.addColorStop(0, '#8c6844');
  metal.addColorStop(.28, '#fff0a6');
  metal.addColorStop(.56, '#915d37');
  metal.addColorStop(.8, '#e8c585');
  metal.addColorStop(1, '#775333');
  if (data.page === 'space') {
    for (let side = 0; side < 2; side++) {
      const x = side ? 110 : -110;
      oval(ctx, x, 0, 94, 94, metal, 9, 0, '#16313a');
      oval(ctx, x, 0, 78, 78, brass, 2);
      ticks(ctx, x, 0, 86, 80);
      for (let i = 0; i < 8; i++) {
        const a = i * tau / 8;
        path(ctx, [[x + 20 * Math.cos(a), 20 * Math.sin(a)], [x + 68 * Math.cos(a), 68 * Math.sin(a)]], metal, 5);
      }
      const a = -2.5 + 2 * Math.PI / 3 * (data.sides[side] || 0) / Math.max(1, ...data.sides);
      path(ctx, [[x, 0], [x + 76 * Math.cos(a), 76 * Math.sin(a)]], side === index ? ivory : teal, 4);
      oval(ctx, x, 0, 15, 15, brass, 2, 0, '#23616d');
    }
  }
}
