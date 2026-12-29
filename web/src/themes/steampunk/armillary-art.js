import { formatDate } from '../../shared/dates.js';

const tau = 2 * Math.PI;
export const armillary = Object.freeze({
  viewY: -.30, minHalfHeight: 2.39, minHalfWidth: 2.92, restY: -.04,
  ringY: .18, ringRadius: 1.38, floorY: -1.68, floorRadius: 2.70, floorTilt: .196,
  faceY: -1.32, faceZ: 1.105, faceWidth: 2.10, faceHeight: .451
});
export const guide = { x: .73, y: .34 };
export const guideHeading = Math.atan2(guide.y, guide.x);
export const spokeBearings = [guideHeading, 2.60, 4.52];
export const faceCorners = [[.045,0],[.955,0],[1,.24],[1,.76],[.955,1],[.045,1],[0,.76],[0,.24]];

// In a narrow view the ring can occupy more of the deck while the compass still fits edge to edge.
function framing(width) {
  return Math.max(0, Math.min(1, (width - 340) / 220));
}
function halfWidth(width) {
  return 2.14 + (armillary.minHalfWidth - 2.14) * framing(width);
}
export function armillaryScale(width, height) {
  const halfHeight = 2.16 + (armillary.minHalfHeight - 2.16) * framing(width);
  return Math.min(width / (2 * halfWidth(width)), height / (2 * halfHeight));
}
export function armillaryFloorRadius(width = 560) {
  return armillary.floorRadius * halfWidth(width) / armillary.minHalfWidth;
}
export function ringPosition(width, height, x, y) {
  const scale = armillaryScale(width, height);
  const dx = (x - width / 2) / scale, dy = (y - height / 2) / scale - (armillary.viewY - armillary.restY - armillary.ringY);
  return { bearing: Math.atan2(dy, dx), radius: Math.hypot(dx, dy) / armillary.ringRadius };
}
function artwork(width, height = width) {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  return canvas;
}
function outline(ctx, points, close = false) {
  ctx.beginPath();
  points.forEach(([x,y], i) => i ? ctx.lineTo(x,y) : ctx.moveTo(x,y));
  if (close) ctx.closePath();
}
function circle(ctx, x, y, r, fill, stroke, width = .004) {
  ctx.beginPath();
  ctx.arc(x, y, r, 0, tau);
  if (fill) { ctx.fillStyle = fill; ctx.fill(); }
  if (stroke) { ctx.strokeStyle = stroke; ctx.lineWidth = width; ctx.stroke(); }
}
function glow(ctx, x, y, rx, ry, angle, rgb, opacity) {
  ctx.save();
  ctx.translate(x, y); ctx.rotate(angle); ctx.scale(rx, ry);
  const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
  const ink = a => 'rgba(' + rgb + ',' + a + ')';
  g.addColorStop(0, ink(opacity)); g.addColorStop(.34, ink(opacity * .58));
  g.addColorStop(.75, ink(opacity * .13)); g.addColorStop(1, ink(0));
  ctx.fillStyle = g; ctx.fillRect(-1,-1,2,2);
  ctx.restore();
}
function star(ctx, x, y, r, fill) {
  const points = Array.from({length: 16}, (_, i) => {
    const a = i * tau / 16, size = (i % 2 ? .15 : i % 4 ? .42 : 1) * r;
    return [x + Math.cos(a) * size, y + Math.sin(a) * size];
  });
  outline(ctx, points, true);
  ctx.fillStyle = fill; ctx.fill();
}
function chartSurface() {
  const canvas = artwork(1024), ctx = canvas.getContext('2d');
  ctx.translate(512, 512); ctx.scale(512, 512);
  ctx.lineCap = 'round'; ctx.lineJoin = 'round';
  return { canvas, ctx };
}

function fixedScale() {
  const {canvas, ctx} = chartSurface();
  glow(ctx,0,0,.99,.98,0,'2,16,32',.34);
  glow(ctx,.015,.09,.56,.53,-.12,'1,8,16',.82);
  glow(ctx,0,.055,.43,.33,0,'3,14,20',.71);
  circle(ctx,0,0,.968,null,'#e5be8294',.0054);
  circle(ctx,0,0,.918,null,'#a8cfca65',.0035);
  for (let i = 0; i < 72; i++) {
    const a=i*tau/72, r=i%6 ? .945 : .914;
    outline(ctx, [[r*Math.cos(a),r*Math.sin(a)],[.967*Math.cos(a),.967*Math.sin(a)]]);
    ctx.strokeStyle = i%6 ? '#a3b4aa72' : '#efd29cdb';
    ctx.lineWidth = i%6 ? .0024 : .005; ctx.stroke();
  }
  for (let i = 0; i < 4; i++) {
    ctx.save(); ctx.rotate(i * tau/4);
    outline(ctx, [[0,.900],[-.025,.965],[0,.953],[.025,.965]],true);
    ctx.fillStyle = i ? '#d8b77ec4' : '#fff0bce8'; ctx.fill(); ctx.restore();
  }
  return canvas;
}

// Patches of unequal coloured glass leave portions of the wet floor exposed.
function glassPane(ctx, angle, reach, spread, rgb) {
  ctx.save(); ctx.rotate(angle); ctx.scale(reach, spread);
  // Veils taper away from the glass. Broken caustics catch the polished stone between them.
  glow(ctx,.62,0,.46,.42,0,rgb,.63);
  glow(ctx,.80,-.09,.25,.22,-.17,rgb,.57);
  ctx.beginPath();
  ctx.moveTo(.10,.005);
  ctx.bezierCurveTo(.38,-.035,.64,-.30,.88,-.23);
  ctx.bezierCurveTo(.98,-.13,.93,.14,.78,.19);
  ctx.bezierCurveTo(.52,.20,.39,.035,.10,.005);
  const pane=ctx.createLinearGradient(.17,-.15,.94,.17);
  pane.addColorStop(0,'rgba('+rgb+',0)');
  pane.addColorStop(.54,'rgba('+rgb+',.07)');
  pane.addColorStop(.85,'rgba('+rgb+',.15)');
  pane.addColorStop(1,'rgba('+rgb+',0)');
  ctx.fillStyle=pane; ctx.fill();
  ctx.clip();
  for (let i=0; i<9; i++) {
    const t=i/8-.5, start=.17+(i%3)*.06;
    ctx.beginPath(); ctx.moveTo(start,t*.073);
    ctx.bezierCurveTo(.43,t*.14+.045,.64,t*.45-.032,.96,t*.55+.025);
    const edge=ctx.createLinearGradient(.25,0,.99,0);
    edge.addColorStop(0,'rgba('+rgb+',0)'); edge.addColorStop(.61,'rgba('+rgb+',.10)');
    edge.addColorStop(.84,'rgba('+rgb+','+(i%3 ? .14 : .32)+')'); edge.addColorStop(1,'rgba('+rgb+',0)');
    ctx.strokeStyle=edge; ctx.lineWidth=i%3 ? .003 : .008; ctx.stroke();
  }
  ctx.restore();
}
function constellation(ctx, points, links, rgb) {
  for (const [a,b] of links) {
    outline(ctx, [points[a],points[b]]);
    ctx.strokeStyle='rgba('+rgb+',.31)'; ctx.lineWidth=.024; ctx.stroke();
    ctx.strokeStyle='rgba('+rgb+',.98)'; ctx.lineWidth=.0088; ctx.stroke();
  }
  for (const [x,y,r] of points) {
    glow(ctx,x,y,r*3.5,r*3.5,0,rgb,.78);
    circle(ctx,x,y,r*.62,'#fff1ca',null);
    star(ctx,x,y,r*1.4,'#fff0c7');
  }
}
function rotatingChart() {
  const {canvas,ctx}=chartSurface();
  ctx.save(); ctx.beginPath();ctx.arc(0,0,.919,0,tau); ctx.clip();
  glassPane(ctx,.38,.96,1.48,'246,169,80');
  glassPane(ctx,2.89,.98,1.72,'61,213,184');
  glassPane(ctx,-2.18,.90,.79,'111,161,229');
  glassPane(ctx,-.91,.76,1.12,'105,193,202');
  glow(ctx,guide.x,guide.y,.26,.34,-.52,'255,185,70',.79);
  glow(ctx,-.67,-.19,.29,.38,.65,'67,239,204',.74);

  // The same three brass supports on the driven ring leave dark tapered shadows in the coloured wash.
  ctx.globalCompositeOperation='destination-out';
  for (const a of spokeBearings) {
    ctx.save(); ctx.rotate(a);
    outline(ctx,[[.12,-.004],[.94,-.021],[.94,.006],[.12,.002]],true);
    ctx.fillStyle='rgba(0,0,0,.84)'; ctx.fill(); ctx.restore();
  }
  ctx.globalCompositeOperation='source-over';
  for (let i=0;i<68;i++) {
    const a=i*2.399963, r=.28+.60*((i*43%71)/71), x=Math.cos(a)*r, y=Math.sin(a)*r;
    circle(ctx,x,y,i%7 ? .0024 : .0049,i%3 ? '#d4eded88' : '#ffe6acb5',null);
  }
  // An amber dipper and a jade zigzag can be followed even after a full half-turn.
  constellation(ctx, [[-.22,-.24,.013],[.03,-.16,.015],[.20,-.28,.019],[.43,-.13,.019],
    [.70,-.21,.018],[guide.x,guide.y,.030],[.41,.24,.022]], [[0,1],[1,2],[2,3],[3,4],[4,5],[5,6],[6,3]], '255,213,137');
  constellation(ctx,[[-.78,.22,.023],[-.69,-.13,.024],[-.46,.04,.020],[-.45,-.35,.022],[-.24,-.49,.014]],
    [[0,1],[1,2],[2,3],[3,4]],'134,253,222');
  constellation(ctx,[[.08,.69,.011],[-.14,.77,.017],[-.29,.55,.010]],[[0,1],[1,2]],'178,202,251');
  circle(ctx,guide.x,guide.y,.052,null,'#ffdf94ee',.0058);
  circle(ctx,guide.x,guide.y,.075,null,'#ffda917c',.0034);
  star(ctx,guide.x,guide.y,.086,'#fff0aa');
  ctx.restore();

  // A narrow index catches the fixed rim even when the star passes behind the bronze foot.
  ctx.save(); ctx.rotate(guideHeading);
  ctx.beginPath(); ctx.arc(0,0,.927,-.15,.15);
  ctx.lineWidth=.024; ctx.strokeStyle='#f6ad4c48'; ctx.stroke();
  ctx.lineWidth=.007; ctx.strokeStyle='#ffe3a2'; ctx.stroke();
  outline(ctx,[[.837,0],[.897,0]]); ctx.lineWidth=.005; ctx.strokeStyle='#ffe5b2'; ctx.stroke();
  outline(ctx,[[.893,0],[.925,-.020],[.967,0],[.925,.020]],true);
  ctx.fillStyle='#ffd684'; ctx.fill();
  outline(ctx,[[.917,0],[.925,-.010],[.945,0],[.925,.010]],true); ctx.fillStyle='#fffae0'; ctx.fill();
  ctx.restore();
  return canvas;
}
let floorArt;
export function floorArtwork() {
  if (!floorArt) {
    const glint = artwork(128), ctx = glint.getContext('2d');
    ctx.translate(64,64); ctx.scale(64,64);
    glow(ctx,0,0,.96,.89,0,'255,171,48',.86);
    glow(ctx,0,0,.36,.46,0,'255,222,123',.97);
    star(ctx,0,0,.85,'#ffe9a5'); circle(ctx,0,0,.115,'#fffef1',null);
    floorArt = { rim:fixedScale(), chart:rotatingChart(), glint };
  }
  return floorArt;
}

const number = new Intl.NumberFormat('zh-CN', {maximumFractionDigits: 2});
function fitLettering(ctx, text, x, y, maxWidth, size, family, colour, weight = 500) {
  const font = px => weight + ' ' + px + 'px ' + family;
  ctx.font = font(size);
  size *= Math.min(1, maxWidth / Math.max(1, ctx.measureText(text).width));
  ctx.font = font(size);
  const m = ctx.measureText(text);
  ctx.fillStyle=colour; ctx.textAlign='center'; ctx.textBaseline='alphabetic';
  ctx.fillText(text,x,y+(m.actualBoundingBoxAscent-m.actualBoundingBoxDescent)/2);
}
let dialArt;
export function pedestalFace(date, score) {
  if (dialArt?.date === date && dialArt.score === score) return dialArt.canvas;
  const canvas = dialArt?.canvas || artwork(1024,212), ctx = canvas.getContext('2d');
  ctx.clearRect(0,0,1024,212); ctx.save();
  function bezel(inset, fill) {
    outline(ctx,faceCorners.map(([u,v])=>[inset+u*(1024-2*inset),inset+v*(212-2*inset)]),true);
    ctx.fillStyle=fill;ctx.fill();
  }
  const gilding=ctx.createLinearGradient(0,0,35,212);
  gilding.addColorStop(0,'#fcdfa0'); gilding.addColorStop(.18,'#ac814c');
  gilding.addColorStop(.68,'#705338'); gilding.addColorStop(1,'#dfb67a');
  bezel(0,gilding); bezel(8,'#293a36'); bezel(13,'#a48d64');
  const enamel=ctx.createLinearGradient(0,20,75,195);
  enamel.addColorStop(0,'#264650'); enamel.addColorStop(.51,'#102c38'); enamel.addColorStop(1,'#0c222e');
  bezel(17,enamel);
  // Gilt inlay runs above and below the date, with unbroken dark space around the type.
  for (const y of [38,174]) {
    const line = ctx.createLinearGradient(108,0,605,0);
    line.addColorStop(0,'#bb985500'); line.addColorStop(.24,'#c6a47290');
    line.addColorStop(.76,'#c6a47290'); line.addColorStop(1,'#bb985500');
    outline(ctx,[[106,y],[604,y]]);ctx.strokeStyle=line;ctx.lineWidth=2;ctx.stroke();
    outline(ctx,[[350,y-3.3],[357,y],[350,y+3.3],[343,y]],true);ctx.fillStyle='#ba9763';ctx.fill();
  }
  for (const x of [44,980]) {
    circle(ctx,x,106,8,'#a98c59','#edcd90',1.8);
    outline(ctx,[[x-3,108],[x+3,104]]); ctx.lineWidth=1.8;ctx.strokeStyle='#54452e';ctx.stroke();
  }
  const centre=805;
  ctx.beginPath();ctx.ellipse(centre,106,140,80,0,0,tau);
  ctx.fillStyle=gilding;ctx.fill();
  const well=ctx.createLinearGradient(0,28,0,184);
  well.addColorStop(0,'#0a222c');well.addColorStop(1,'#24464d');
  ctx.beginPath();ctx.ellipse(centre,106,134,74,0,0,tau);ctx.fillStyle=well;ctx.fill();
  ctx.beginPath(); ctx.ellipse(centre,106,128,69,0,Math.PI*1.09,Math.PI*1.78);
  ctx.strokeStyle='#ceb78566'; ctx.lineWidth=1.8; ctx.stroke();
  fitLettering(ctx,formatDate(date),350,106,540,74,'"Microsoft YaHei UI","Microsoft YaHei",sans-serif','#f2e6c9');
  fitLettering(ctx,score == null ? '—' : number.format(score),centre,106,220,117,'Georgia,"SimSun",serif','#ffdf95',600);
  ctx.restore();
  dialArt={canvas,date,score};
  return canvas;
}
