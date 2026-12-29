// The slit, glass, light texture and pointer all use this optical section of the instrument.
export const slit = { x: -1.42, y: -.17 };
export const incidentSlope = .245;
export const glass = [{ x: -1.08, y: -.64 }, { x: -.46, y: .92 }, { x: .17, y: -.64 }];
export const field = { left: -1.52, right: 2.83, top: 1.04, bottom: -1.37 };
export const fieldWidth = field.right - field.left, fieldHeight = field.top - field.bottom;
export const beamDepth = x => .10 + .19 * (Math.min(x, .18) - slit.x) - .26 * Math.max(0, x - .18);
export function glassSectionAt(z) {
  return glass.map(({ x, y }) => ({ x: x + .33 * (z - beamDepth(x)), y: y - .055 * (z - beamDepth(x)), z }));
}
export const stillOpticsScale = 103;
const clamp = t => Math.max(0, Math.min(1, t));
const mix = (a, b, t) => a + (b - a) * t;
const gaussian = t => Math.exp(-t * t);
const smooth = (a, b, t) => { const v = clamp((t - a) / (b - a)); return v * v * (3 - 2 * v); };

function meetFace(origin, slope, base) {
  const sideSlope = (glass[1].x - base.x) / (glass[1].y - base.y);
  const dx = (base.x + sideSlope * (origin.y - base.y) - origin.x) / (1 - slope * sideSlope);
  return { x: origin.x + dx, y: origin.y + slope * dx };
}
export const entry = meetFace(slit, incidentSlope, glass[0]);
const normal = -Math.atan2(glass[1].x - glass[0].x, glass[1].y - glass[0].y);
const incidence = Math.atan(incidentSlope) - normal;

function trace(s) {
  const glassSlope = Math.tan(normal + Math.asin(Math.sin(incidence) / mix(1.47, 1.62, s)));
  const exit = meetFace(entry, glassSlope, glass[2]);
  // The observing scale spreads the emergent colours across the dark wall.
  const wallX = 2.47 + .10 * Math.sin(Math.PI * s) - .065 * s;
  const wallY = mix(.69, -1.09, s);
  return { exit, glassSlope, wallX, wallY, outgoing: (wallY - exit.y) / (wallX - exit.x) };
}
const warm = trace(0), violet = trace(1);
function height(ray, x) {
  if (x < entry.x) return slit.y + (x - slit.x) * incidentSlope;
  if (x < ray.exit.x) return entry.y + (x - entry.x) * ray.glassSlope;
  return ray.exit.y + (x - ray.exit.x) * ray.outgoing;
}

export function hourAtLight(x, y) {
  if (x < warm.exit.x + .23 || x > field.right) return null;
  const top = height(warm, x), bottom = height(violet, x);
  if (y > top + .06 || y < bottom - .06) return null;
  return Math.round(23 * clamp((top - y) / (top - bottom)));
}

// Paint in display space. The milk-white centre becomes amber, jade and violet only as the rays separate.
const pigments = [
  [0, 243, 125, 113], [.15, 253, 174, 108], [.32, 245, 216, 150], [.46, 166, 223, 161],
  [.58, 87, 219, 195], [.69, 89, 195, 225], [.82, 124, 156, 232], [1, 187, 142, 224]
];
function pigment(s) {
  const i = pigments.findIndex(p => p[0] >= s);
  if (i <= 0) return pigments[0].slice(1);
  const a = pigments[i - 1], b = pigments[i], t = (s - a[0]) / (b[0] - a[0]);
  return a.slice(1).map((v, c) => mix(v, b[c + 1], t));
}
const colours = Array.from({ length: 256 }, (_, i) => pigment(i / 255));
const pearl = [248, 243, 219];

function spectrumBase(canvas, hours) {
  const ctx = canvas.getContext('2d');
  const w = canvas.width, h = canvas.height, dx = fieldWidth / w, dy = fieldHeight / h;
  const image = ctx.createImageData(w, h), pixels = image.data;
  const max = Math.max(1, ...hours.filter(Number.isFinite));
  const strengths = hours.map(value => Number.isFinite(value) ? Math.sqrt(value / max) : 0);
  const exitX = (warm.exit.x + violet.exit.x) / 2;
  for (let col = 0; col < w; col++) {
    const x = field.left + (col + .5) * dx;
    if (x < slit.x - dx) continue;
    const upper = height(warm, x), lower = height(violet, x);
    const span = Math.max(0, upper - lower), centre = (upper + lower) * .5;
    const u = clamp((x - exitX) / (warm.wallX - exitX));
    const fogWidth = .028 + .038 * u;
    const from = Math.max(0, Math.floor((field.top - upper - 3 * fogWidth) / dy));
    const to = Math.min(h - 1, Math.ceil((field.top - lower + 3 * fogWidth) / dy));
    const split = smooth(exitX - .035, exitX + .51, x);
    const inside = smooth(entry.x - .012, entry.x + .012, x);
    const glassSpread = smooth(entry.x, exitX, x);
    for (let row = from; row <= to; row++) {
      const y = field.top - (row + .5) * dy;
      const s = clamp((upper + .004 - y) / (span + .008));
      const rgb = colours[Math.round(s * 255)];
      const distance = Math.max(lower - y, y - upper, 0);
      const hour = s * 23, index = Math.round(hour);
      const band = gaussian((hour - index) / (.24 + .18 * (1 - u)));
      const endX = mix(warm.wallX, violet.wallX, s) + .10 * Math.sin(Math.PI * s);
      const wall = gaussian((x - endX) / .075);
      const tail = 1 - smooth(endX - .05, endX + .20, x);
      const edge = gaussian(distance / (.012 + .027 * u));
      const envelope = .81 + .19 * Math.sin(Math.PI * s);
      const light = hours[index] == null ? .10 : .18 + .30 * strengths[index];
      const fan = edge * (.17 + light * (.37 + .63 * band) + .24 * wall) * envelope * tail;
      const shaft = Math.abs(y - centre);
      const core = gaussian(shaft / (.009 + inside * .010)) * (.81 - inside * .18);
      const air = gaussian(shaft / fogWidth) * (.20 + inside * .03);
      const fringe = gaussian(distance / .006) * .12 * glassSpread;
      const alpha = mix(core + air + fringe, fan, split);
      const chroma = split * .96 + inside * (1 - split) * (.12 + .60 * glassSpread);
      const offset = 4 * (row * w + col);
      for (let c = 0; c < 3; c++) pixels[offset + c] = mix(pearl[c], rgb[c], chroma);
      pixels[offset + 3] = 255 * clamp(alpha);
    }
  }
  ctx.putImageData(image, 0, 0);
}

function inField(ctx) {
  const sx = ctx.canvas.width / fieldWidth, sy = ctx.canvas.height / fieldHeight;
  ctx.setTransform(sx, 0, 0, -sy, -field.left * sx, field.top * sy);
}
function gleam(ctx, x, y, rx, ry, angle, rgb, opacity) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(angle);
  ctx.scale(rx, ry);
  const glow = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
  const ink = a => 'rgba(' + rgb + ',' + a + ')';
  glow.addColorStop(0, ink(opacity));
  glow.addColorStop(.16, ink(opacity * .58));
  glow.addColorStop(.50, ink(opacity * .19));
  glow.addColorStop(1, ink(0));
  ctx.fillStyle = glow;
  ctx.fillRect(-1, -1, 2, 2);
  ctx.restore();
}

function glassGlints(ctx) {
  const front = glassSectionAt(.55), rear = glassSectionAt(-.23);
  for (const [base, hit, hue] of [[0, entry, '127,222,217'], [2, warm.exit, '245,205,139']]) {
    ctx.save();
    const points = [front[base], front[1], rear[1], rear[base]];
    ctx.beginPath();
    points.forEach((p, i) => i ? ctx.lineTo(p.x, p.y) : ctx.moveTo(p.x, p.y));
    ctx.closePath();
    ctx.clip();
    const angle = Math.atan2(glass[1].y - glass[base].y, glass[1].x - glass[base].x);
    gleam(ctx, hit.x, hit.y, .29, .10, angle, hue, .38);
    // Light grazes the thickness of the cut before reaching the nearer bevel.
    gleam(ctx, hit.x + .037, hit.y - .008, .16, .024, -.15, hue, .38);
    ctx.restore();
  }
}

function focusedRay(ctx, ray, rgb, strength) {
  const start = ray.exit, end = { x: ray.wallX + .13, y: height(ray, ray.wallX + .13) };
  const len = Math.hypot(end.x - start.x, end.y - start.y);
  ctx.save();
  ctx.translate(start.x, start.y);
  ctx.rotate(Math.atan(ray.outgoing));
  const rgbText = rgb.map(Math.round).join(',');
  const silk = rgb.map((v, i) => Math.round(mix(v, pearl[i], .42))).join(',');
  for (const [width, colour, power] of [[.071, rgbText, .09], [.042, rgbText, .14], [.023, rgbText, .24], [.010, silk, .50]]) {
    const g = ctx.createLinearGradient(0, 0, len, 0);
    const ink = alpha => 'rgba(' + colour + ',' + (alpha * power * strength) + ')';
    g.addColorStop(0, ink(0));
    g.addColorStop(.13, ink(.20));
    g.addColorStop(.62, ink(.78));
    g.addColorStop(.94, ink(1));
    g.addColorStop(1, ink(0));
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(len, -width);
    ctx.lineTo(len, width);
    ctx.closePath();
    ctx.fill();
  }
  ctx.restore();
  gleam(ctx, ray.wallX, ray.wallY, .095, .040, Math.atan(ray.outgoing), rgbText, .43 * strength);
}

export function createSpectrumLight() {
  const canvas = document.createElement('canvas'), base = document.createElement('canvas');
  canvas.width = base.width = 1088;
  canvas.height = base.height = Math.round(canvas.width * fieldHeight / fieldWidth);
  const baseCtx = base.getContext('2d'), ctx = canvas.getContext('2d');
  let lastHours = [], lastFocus = -1;
  function update(hours, focus) {
    const stop = Math.round(focus * 32) / 32;
    const changed = hours.length !== lastHours.length || hours.some((v, i) => v !== lastHours[i]);
    if (!changed && stop === lastFocus) return false;
    if (changed) {
      spectrumBase(base, hours);
      inField(baseCtx);
      glassGlints(baseCtx);
      gleam(baseCtx, slit.x, slit.y, .105, .047, Math.atan(incidentSlope), '255,229,184', .64);
      gleam(baseCtx, entry.x, entry.y, .105, .032, 1.19, '190,238,232', .80);
      gleam(baseCtx, warm.exit.x, warm.exit.y, .075, .038, -.95, '244,224,175', .66);
      lastHours = hours.slice();
    }
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(base, 0, 0);
    inField(ctx);
    const fraction = clamp(stop / 23);
    focusedRay(ctx, trace(fraction), pigment(fraction), hours[Math.round(stop)] == null ? .60 : 1);
    lastFocus = stop;
    return true;
  }
  return { canvas, update };
}
