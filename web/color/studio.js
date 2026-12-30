/* global iro, chroma, traditional, solarTerms, nippon */
'use strict';

const $ = selector => document.querySelector(selector);
const initial = /^#[\da-f]{6}$/i.test(location.hash) ? location.hash : '#00F2B1';
const icon = name => '<svg aria-hidden="true"><use href="#' + name + '"/></svg>';
let timeout;
function notify(text) {
  clearTimeout(timeout);
  $('#notice').textContent = text;
  timeout = setTimeout(() => { $('#notice').textContent = ''; }, 1800);
}

async function copy(text, button) {
  try {
    await navigator.clipboard.writeText(text);
    const shape = button?.querySelector('use');
    if (shape) {
      shape.setAttribute('href', '#tick');
      setTimeout(() => shape.setAttribute('href', '#copy'), 1000);
    }
    notify('已复制 ' + text);
  } catch {
    button?.parentElement.querySelector('input')?.select();
    notify('剪贴板不可用，请选中色值后按 Ctrl + C');
  }
}

// iro uses client coordinates for pointer deltas. Lay the wheel out at
// physical CSS size rather than scaling its hit targets with the page.
function fit() {
  const scale = Math.min(innerWidth / 912, innerHeight / 584) || 1;
  $('main').style.zoom = scale;
  $('#picker').style.zoom = 1 / scale;
  return {width:Math.round(256*scale),sliderMargin:30*scale,sliderSize:18*scale,handleRadius:9*scale};
}

const picker = new iro.ColorPicker('#picker', {
  ...fit(), color: initial, wheelAngle: 270, wheelDirection: 'clockwise',
  borderWidth: 1, borderColor: '#00000012',
  layout: [
    { component: iro.ui.Wheel },
    { component: iro.ui.Slider, options: {sliderType: 'saturation'} },
    { component: iro.ui.Slider, options: {sliderType: 'value'} },
  ],
});
const color = picker.color;
const past = [color.hsv];
let cursor = 0;
function remember() {
  const {h,s,v} = past[cursor];
  if (h === color.hue && s === color.saturation && v === color.value) return;
  past.splice(cursor + 1, Infinity, color.hsv);
  if (past.length > 100) past.shift();
  cursor = past.length - 1;
  historyButtons();
}
function historyButtons() {
  $('#back').disabled = cursor === 0;
  $('#next').disabled = cursor === past.length - 1;
}
function step(delta) {
  if (!past[cursor + delta]) return;
  cursor += delta;
  color.hsv = past[cursor];
  reportSample();
  historyButtons();
}
function select(hex) {
  color.hexString = hex;
  remember();
}
$('#back').onclick = () => step(-1);
$('#next').onclick = () => step(1);
$('#original').onclick = () => select(initial);
// The local page has no browser fallback. Sampling belongs to SpaceTome's
// native pixel grid. A cancelled selection leaves the page and history intact.
const host = window.chrome?.webview;
// The native host resolves missing families and sends only saved settings.
// Quote the exact family as one CSS string, including commas or quotes.
function applyFonts({ui,digits,body,secondary,numbers,bold}) {
  const root = document.documentElement.style;
  const family = value => JSON.stringify(value);
  root.setProperty('--ui',family(ui)+', system-ui, sans-serif');
  root.setProperty('--digits',family(digits)+', var(--ui)');
  // Preserve the fixed editor geometry. Host defaults 20/17/20 correspond
  // to 14/13/14 CSS pixels in this view, before its own window scaling.
  const size = (n,lo,hi) => Math.max(lo,Math.min(hi,n))+'px';
  root.setProperty('--body',size(body <= 22 ? 14+(body-20)*0.5 : 15+(body-22)*0.375,11,18));
  root.setProperty('--small',size(secondary <= 19 ? 13+(secondary-17)*0.5 : 14+(secondary-19)*0.375,10,17));
  root.setProperty('--number',size(14+(numbers-20)*0.25,13,17));
  root.setProperty('--regular',bold ? '700' : '400');
  root.setProperty('--emphasis',bold ? '700' : '600');
}
// Theme messages change only the frame. Preserve sample, color history,
// current library filter, scroll position and unfinished numeric input.
function setMotion(level) {
  const el = document.documentElement;
  if ((level === 1 || level === 2) && (el.hasAttribute('data-mist') || el.hasAttribute('data-ice') || el.style.getPropertyValue('--suite-edge')))
    el.dataset.motion = String(level);
  else
    delete el.dataset.motion;
  host?.postMessage('motion-probe:'+(el.dataset.motion || '0'));
}
function applyTheme({dark, frosted, continuous = false, colors, edge, mist = false, ice = false, motion = 0}) {
  const el = document.documentElement;
  for (const [key,value] of Object.entries(colors)) {
    if (/^[a-z-]+$/.test(key) && /^#[0-9a-f]{6}$/i.test(value))
      el.style.setProperty('--suite-'+key, value);
  }
  el.style.colorScheme = dark ? 'dark' : 'light';
  el.toggleAttribute('data-appearance', true);
  el.toggleAttribute('data-frosted', frosted);
  el.toggleAttribute('data-continuous', continuous);
  el.toggleAttribute('data-mist', continuous && mist === true);
  el.toggleAttribute('data-ice', continuous && ice === true);
  if (continuous && typeof edge === 'string' && /^iVBORw0KGgo[A-Za-z0-9+/]*={0,2}$/.test(edge))
    el.style.setProperty('--suite-edge', 'url("data:image/png;base64,'+edge+'")');
  else
    el.style.removeProperty('--suite-edge');
  setMotion(motion);
  const channels = getComputedStyle(el).backgroundColor.match(/\d+/g);
  if (channels?.length === 3)
    host?.postMessage('theme-probe:'+channels.map(n=>Number(n).toString(16).padStart(2,'0')).join(''));
}
function reportSample() {
  host?.postMessage('rendered:' + color.hexString.slice(1));
}
$('#sample').disabled = !host;
$('#sample').onclick = () => host?.postMessage('pick');
function readObject(text) {
  try {
    const obj = JSON.parse(text);
    if (obj && typeof obj === 'object' && !Array.isArray(obj)) return obj;
  } catch { /* Keep the last valid appearance. */ }
}
host?.addEventListener('message', event => {
  if (typeof event.data === 'string' && /^#[0-9a-f]{6}$/i.test(event.data)) {
    showPage('edit');
    select(event.data);
    reportSample();
  } else if (typeof event.data === 'string' && event.data.startsWith('favorites:')) {
    const list = event.data.length === 10 ? [] : event.data.slice(10).split(',');
    if (list.some(hex => !/^#[0-9a-f]{6}$/i.test(hex))) {
      pending = false;
      notify('收藏色值无效，已保留原列表');
      return;
    }
    favorites = [...new Set(list.map(hex => hex.toUpperCase()))];
    pending = false;
    paintStar($('#favorite'),color.hexString.toUpperCase());
    library();
  } else if (typeof event.data === 'string' && event.data.startsWith('theme:')) {
    const frame = readObject(event.data.slice(6));
    if (frame?.colors && typeof frame.colors === 'object' && !Array.isArray(frame.colors)
      && typeof frame.dark === 'boolean' && typeof frame.frosted === 'boolean'
      && Object.values(frame.colors).every(value => typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value))) applyTheme(frame);
  } else if (typeof event.data === 'string' && /^motion:[012]$/.test(event.data)) {
    setMotion(Number(event.data.slice(-1)));
  } else if (typeof event.data === 'string' && event.data.startsWith('fonts:')) {
    const fonts = readObject(event.data.slice(6));
    if (typeof fonts?.ui === 'string' && typeof fonts.digits === 'string' && typeof fonts.bold === 'boolean'
      && [fonts.body,fonts.secondary,fonts.numbers].every(Number.isFinite)) applyFonts(fonts);
  } else if (event.data === 'back' || event.data === 'forward') {
    travel(event.data === 'back' ? -1 : 1);
  } else if (typeof event.data === 'string' && event.data.startsWith('interval:')) {
    interval = Number(event.data.slice(9)) || 500;
  } else if (event.data === 'favorites-error') {
    pending = false;
    notify('无法读写收藏，已保留原文件');
  }
});
document.addEventListener('keydown', event => {
  if (event.target.tagName === 'INPUT' || !event.ctrlKey || event.altKey) return;
  if (['KeyZ','KeyY'].includes(event.code)) {
    event.preventDefault();
    step(event.code === 'KeyY' || event.shiftKey ? 1 : -1);
  }
});

const modes = [
  ['hex','HEX','支持三位、六位十六进制颜色'],
  ['rgb','RGB','红、绿、蓝，各 0–255'],
  ['hsv','HSV/HSB','色相 0–360°，饱和度、明度 0–100%'],
  ['hsl','HSL','色相 0–360°，饱和度、亮度 0–100%'],
  ['cmyk','CMYK','青、品红、黄、黑，各 0–100%，仅供屏幕换算参考'],
  ['hsi','HSI','色相 0–360°，饱和度、强度 0–100%'],
  ['lab','CIE Lab','D65 白点，L 0–100，a 和 b −128 至 127'],
];
const fields = new Map();
const round = n => Number(n.toFixed(2));
const percent = n => round(n * 100) + '%';
function display(mode, c) {
  if (mode === 'hex') return c.hex().slice($('#prefix').checked ? 0 : 1).toUpperCase();
  if (mode === 'rgb') return c.rgb().join(', ');
  if (mode === 'lab') return c.lab().map(round).join(', ');
  if (mode === 'cmyk') return c.cmyk().map(percent).join(', ');
  const [h,s,v] = mode === 'hsv'
    ? [color.hue, color.saturation / 100, color.value / 100]
    : c[mode]();
  return [round(Number.isFinite(h) ? h : color.hue) + '°', percent(s || 0), percent(v)].join(', ');
}
function applyField(mode, source) {
  if (mode === 'hex') {
    if (!/^#?(?:[\da-f]{3}|[\da-f]{6})$/i.test(source)) return false;
    select(chroma(source).hex());
    return true;
  }
  const raw = source.replace(/^([a-z]+)\((.*)\)$/i, (_, name, values) =>
    name.toLowerCase().replace(/^hsb$/, 'hsv') === mode ? values.trim() : source);
  const parts = raw.split(/\s*[,，]\s*|\s+/);
  if (parts.length !== (mode === 'cmyk' ? 4 : 3)) return false;
  const ranges = mode === 'lab' ? [[0,100],[-128,127],[-128,127]] :
    mode === 'rgb' ? Array(3).fill([0,255]) : mode === 'cmyk' ? Array(4).fill([0,100]) :
    [[0,360],[0,100],[0,100]];
  const values = [];
  for (let i=0; i<parts.length; i++) {
    const [lo,hi] = ranges[i];
    const match = /^([+-]?(?:\d+\.?\d*|\.\d+))([%°]?)$/.exec(parts[i]);
    if (!match || (match[2] && match[2] !== (hi === 360 ? '°' : hi === 100 ? '%' : ''))) return false;
    const n = Number(match[1]);
    if (n < lo || n > hi) return false;
    values.push(hi === 100 && mode !== 'lab' ? n/100 : n);
  }
  const [h,s,v] = values;
  if (mode === 'hsv') color.hsv = {h:h%360,s:s*100,v:v*100};
  else if (mode === 'hsl') color.hsl = {h:h%360,s:s*100,l:v*100};
  else {
    const result = chroma[mode](...values);
    if (result.clipped()) notify('超出 sRGB 范围，已取可显示的颜色');
    color.hexString = result.hex();
  }
  remember();
  return true;
}
for (const [mode, label, hint] of modes) {
  const row = document.createElement('div');
  row.className = 'row';
  row.innerHTML = '<label for="'+mode+'">'+label+'</label><input id="'+mode+'" autocomplete="off" spellcheck="false"><button aria-label="复制 '+label+'">'+icon('copy')+'</button>';
  $('#fields').append(row);
  const field = row.querySelector('input');
  const button = row.querySelector('button');
  field.title = hint;
  row.querySelector('label').title = hint;
  button.title = '复制 ' + label;
  fields.set(mode, field);
  field.onfocus = () => field.select();
  field.oninput = () => field.removeAttribute('aria-invalid');
  field.onkeydown = e => {
    if (e.isComposing) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      field.value = field.defaultValue;
      field.blur();
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      if (!applyField(mode, field.value.trim())) {
        field.setAttribute('aria-invalid','true');
        notify(hint);
        return;
      }
      field.blur();
    }
  };
  field.onblur = () => {
    if (field.value !== field.defaultValue && !applyField(mode, field.value.trim())) notify(hint);
    field.removeAttribute('aria-invalid');
    render();
  };
  button.onclick = () => copy(field.defaultValue,button);
}

const palettes = [
  ['互补色', [180]], ['类似色', [-30,30]],
  ['三角色', [-120,120]], ['四角色', [90,180,270]],
].map(([name, angles]) => {
  const group = document.createElement('div');
  group.className = 'group';
  group.innerHTML = '<h2>'+name+'</h2><div class="chips"></div>';
  $('.harmony').append(group);
  return angles.map(angle => {
    const button = document.createElement('button');
    button.onclick = () => select(button.dataset.hex);
    group.lastElementChild.append(button);
    return {button,angle};
  });
}).flat();

const sliders = [...document.querySelectorAll('.IroSlider')];
const wheel = $('.IroWheel');
for (const [el,name,key] of [[wheel,'色相','h'],[sliders[0],'饱和度','s'],[sliders[1],'明度','v']]) {
  el.tabIndex = 0;
  el.role = 'slider';
  el.setAttribute('aria-label',name);
  el.setAttribute('aria-valuemax',key === 'h' ? 360 : 100);
  el.onkeydown = e => {
    if (!['ArrowUp','ArrowRight','ArrowDown','ArrowLeft'].includes(e.key)) return;
    e.preventDefault();
    const d = (e.shiftKey ? 10 : 1) * (['ArrowUp','ArrowRight'].includes(e.key) ? 1 : -1);
    const n = color.hsv[key] + d;
    color.hsv = {...color.hsv,[key]:key === 'h' ? (n+360)%360 : Math.min(100,Math.max(0,n))};
    remember();
  };
}

const tones = {
  红:'#d60038', 橙:'#ef7700', 黄:'#ffd500', 绿:'#39b373', 青:'#009ddd',
  蓝:'#145c82', 紫:'#8e489c', 白:'#ececec', 灰:'#bfc0cc', 黑:'#303030',
};
function family(hex) {
  const [h,s,v] = chroma(hex).hsv();
  if (v < 0.19) return '黑';
  if (s < 0.12) return v > 0.9 ? '白' : v < 0.32 ? '黑' : '灰';
  if (h < 15 || h >= 330) return '红';
  if (h < 42) return '橙';
  if (h < 68) return '黄';
  if (h < 160) return '绿';
  if (h < 198) return '青';
  if (h < 252) return '蓝';
  return '紫';
}
function ink(hex) {
  return chroma(hex).luminance() > 0.18 ? '#080b0e' : '#fff';
}
function entry(name,hex,group,reading) {
  const hue = family(hex);
  return {name,hex,group:group || hue,reading,hue,ink:ink(hex)};
}
function catalog(groups) {
  return groups.flatMap(([group,entries]) => entries.map(([name,hex]) => entry(name,hex,group)));
}
const books = {
  classic:catalog(traditional),
  palace:catalog(solarTerms),
  japan:nippon.map(([name,hex,reading])=>entry(name,hex,null,reading)),
};
// Favorites store only HEX. Prefer the first name in tab order.
const swatches = new Map();
for (const rows of [books.palace,books.classic,books.japan]) {
  for (const c of rows) if (!swatches.has(c.hex)) swatches.set(c.hex,c);
}
let favorites = null;
let pending = false;
let page = 'edit';
let book = 'palace';
let focusGroup = '';
let category = '';
let interval = 500;
let copyTimer;
function cardClick(event, hex) {
  // A second click should open the editor without replacing the clipboard.
  clearTimeout(copyTimer);
  if (event.detail > 1) return;
  const value = $('#prefix').checked ? hex : hex.slice(1);
  copyTimer = setTimeout(()=>copy(value),event.detail === 0 ? 0 : interval);
}
function paintStar(button, hex) {
  const saved = favorites?.includes(hex) || false;
  button.disabled = !favorites || pending;
  button.title = saved ? '取消收藏 ' + hex : '收藏 ' + hex;
  button.setAttribute('aria-label',button.title);
  button.setAttribute('aria-pressed',String(saved));
}
function toggle(hex) {
  if (pending || !favorites) return;
  pending = true;
  host.postMessage('toggle:' + hex);
}
$('#favorite').onclick = () => toggle(color.hexString.toUpperCase());

// Record pages independently of the color undo stack. Each visit remembers
// the collection, filter, query and scroll position of that visit.
function snapshot() {
  return {page,book,category,focusGroup,query:$('#query').value,y:$('#list').scrollTop};
}
function rememberPage() {
  history.replaceState(snapshot(),'');
}
function showPage(target, collection = book) {
  if (page === target && book === collection) return;
  rememberPage();
  const state = {page:target,book:collection,category:'',focusGroup:'',query:'',y:0};
  history.pushState(state,'');
  restore(state);
}
function restore(state) {
  clearTimeout(copyTimer);
  page = state.page;
  book = state.book;
  category = state.category;
  focusGroup = state.focusGroup;
  const heritage = page === 'heritage';
  for (const button of document.querySelectorAll('nav button')) {
    button.setAttribute('aria-pressed',String(button.dataset.page === page));
  }
  $('#edit').hidden = page !== 'edit';
  $('#library').hidden = page === 'edit';
  $('#query').value = state.query;
  $('article').classList.toggle('browsing',page !== 'edit');
  $('#books').hidden = !heritage;
  $('#saved-title').hidden = page !== 'saved';
  $('#count').hidden = page === 'edit';
  for (const button of document.querySelectorAll('#books button')) {
    button.setAttribute('aria-pressed',String(button.dataset.book === book));
  }
  $('#list').className = heritage ? book : 'saved';
  library();
  $('#list').scrollTop = state.y;
  host?.postMessage('page:'+page);
}
history.scrollRestoration = 'manual';
rememberPage();
window.addEventListener('popstate', e => { if (e.state) restore(e.state); });
function travel(delta) {
  rememberPage();
  history.go(delta);
}
// iro treats every mousedown as a drag. Keep navigation buttons out of
// the color input path even when the pointer is over the wheel or sliders.
document.addEventListener('mousedown', e => {
  if (e.button === 3 || e.button === 4) {
    e.preventDefault();
    e.stopPropagation();
  }
},true);
document.addEventListener('mouseup', e => {
  if (e.button !== 3 && e.button !== 4) return;
  e.preventDefault();
  travel(e.button === 3 ? -1 : 1);
},true);
document.addEventListener('keydown', e => {
  if (e.isComposing) return;
  if (e.key === 'Escape') {
    clearTimeout(copyTimer);
    e.preventDefault();
    if (!e.repeat) host?.postMessage('close');
  } else if (e.key === 'BrowserBack' || e.key === 'BrowserForward' ||
             (e.altKey && ['ArrowLeft','ArrowRight'].includes(e.key))) {
    e.preventDefault();
    travel(e.key === 'BrowserBack' || e.key === 'ArrowLeft' ? -1 : 1);
  }
});
for (const b of document.querySelectorAll('nav button')) b.onclick = () => showPage(b.dataset.page);
for (const b of document.querySelectorAll('#books button')) b.onclick = () => showPage('heritage',b.dataset.book);
function filters() {
  const bar = $('#filters');
  for (const [name,hex] of Object.entries(tones)) {
    const button = document.createElement('button');
    button.dataset.name = name;
    button.title = name + '色系';
    button.setAttribute('aria-label',button.title);
    button.style.setProperty('--tone',hex);
    button.style.color = ink(hex);
    button.onclick = () => {
      category = category === name ? '' : name;
      $('#list').scrollTop = 0;
      library();
    };
    bar.append(button);
  }
}
filters();
$('#query').oninput = () => {
  $('#list').scrollTop = 0;
  library();
};
function nameLabel(name, japanese) {
  // Keep text outside the hit target. Dragging or double-clicking the name
  // must never fire a pending HEX copy or edit the swatch.
  const label = document.createElement('span');
  label.className = 'name';
  label.textContent = name;
  if (japanese) label.lang = 'ja';
  label.title = '拖选文字，或右键复制色名';
  label.onmousedown = () => clearTimeout(copyTimer);
  label.ondblclick = () => window.getSelection().selectAllChildren(label);
  label.oncontextmenu = e => {
    e.preventDefault();
    copy(name);
  };
  return label;
}
function tile({name,hex,group,reading,ink},heritage) {
  const card = document.createElement('div');
  card.className = 'tile';
  card.style.setProperty('--swatch',hex);
  card.style.setProperty('--ink',ink);
  const chip = document.createElement('button');
  chip.className = 'chip';
  const code = document.createElement('small');
  code.textContent = hex;
  chip.append(code);
  const title = [heritage && book === 'palace' && group, name, reading, hex].filter(Boolean).join(' ');
  chip.setAttribute('aria-label',title);
  chip.title = title + (heritage ? ' · 单击复制，双击调色' : ' · 点击调色');
  const edit = () => { clearTimeout(copyTimer); select(hex); showPage('edit'); };
  if (heritage) {
    chip.onclick = event => cardClick(event,hex);
    chip.ondblclick = edit;
  } else {
    chip.onclick = edit;
  }
  card.append(chip);
  if (name) card.append(nameLabel(name,!!reading));
  return card;
}
function band(group, entries) {
  const section = document.createElement('section');
  section.className = 'band';
  if (group) {
    const heading = document.createElement('h2');
    const title = document.createElement('button');
    title.textContent = group;
    title.dataset.group = group;
    title.setAttribute('aria-pressed',String(group === focusGroup));
    title.title = group === focusGroup ? '显示所有分组' : '只看' + group;
    title.onclick = () => {
      focusGroup = focusGroup === group ? '' : group;
      $('#list').scrollTop = 0;
      library();
    };
    heading.append(title);
    section.append(heading);
  }
  const grid = document.createElement('div');
  grid.className = 'blocks';
  for (const color of entries) grid.append(tile(color,!!group));
  section.append(grid);
  return section;
}
function library() {
  if (page === 'edit') return;
  const heritage = page === 'heritage';
  const search = $('#query').value.trim().toUpperCase();
  for (const b of document.querySelectorAll('#filters button')) {
    b.setAttribute('aria-pressed',String(category === b.dataset.name));
  }
  const rows = heritage ? books[book] : (favorites || []).map(hex => swatches.get(hex) || entry('',hex));
  const list = $('#list');
  const cards = document.createDocumentFragment();
  const groups = new Map();
  let count = 0;
  for (const color of rows) {
    const {name,hex,group,reading,hue} = color;
    if ((category && hue !== category) || (focusGroup && group !== focusGroup)) continue;
    if (search && ![name,hex,reading,group].some(s=>s?.toUpperCase().includes(search))) continue;
    const key = heritage ? group : '';
    if (!groups.has(key)) groups.set(key,[]);
    groups.get(key).push(color);
    count++;
  }
  for (const [group,entries] of groups) cards.append(band(group,entries));
  $('#count').textContent = count + ' 色';
  $('#empty').hidden = count > 0;
  if (!count) {
    $('#empty').innerHTML = search || heritage
      ? icon('search')+'<strong>没有匹配的颜色</strong>试试其他色名或色系'
      : icon('star')+(favorites ? '<strong>还没有收藏</strong>在调色页点击当前颜色旁的星标即可收藏' : '收藏暂不可用');
  }
  if (!count && (category || focusGroup || search)) {
    const reset = document.createElement('button');
    reset.textContent = '清除筛选';
    reset.onclick = () => {
      category = focusGroup = $('#query').value = '';
      library();
    };
    $('#empty').append(reset);
  }
  const y = list.scrollTop;
  list.replaceChildren(cards);
  list.scrollTop = y;
}
function swatch(button, c) {
  button.style.backgroundColor = c.hex();
  button.style.color = chroma.contrast(c,'#10212b') > chroma.contrast(c,'white') ? '#10212b' : 'white';
}
swatch($('#original'),chroma(initial));
$('#current').onclick = () => copy(fields.get('hex').defaultValue,$('#current'));
function render() {
  const c = chroma(color.hexString);
  swatch($('#current'), c);
  $('#color-name').textContent = swatches.get(c.hex().toUpperCase())?.name || '';
  paintStar($('#favorite'),c.hex().toUpperCase());
  for (const [mode, field] of fields) {
    const text = display(mode, c);
    field.removeAttribute('aria-invalid');
    field.defaultValue = text;
    field.value = text;
  }
  $('#current').innerHTML = fields.get('hex').value + icon('copy');
  const {h,s,v} = color.hsv;
  $('#saturation').textContent = round(s)+'%';
  $('#brightness').textContent = round(v)+'%';
  for (const [el, n, unit] of [[wheel,h,'°'],[sliders[0],s,'%'],[sliders[1],v,'%']]) {
    el.setAttribute('aria-valuenow', Math.round(n));
    el.setAttribute('aria-valuetext', Math.round(n)+unit);
  }
  for (const {button,angle} of palettes) {
    const hex = chroma.hsv((h+angle+360)%360,s/100,v/100).hex().toUpperCase();
    button.dataset.hex = hex;
    button.style.backgroundColor = hex;
    button.title = '使用 ' + hex;
    button.setAttribute('aria-label',button.title);
  }
}
picker.on('color:change', () => { $('#notice').textContent = ''; render(); });
picker.on('input:end', remember);
$('#prefix').onchange = render;
window.addEventListener('resize', () => picker.setOptions(fit()));
historyButtons();
render();
host?.postMessage('ready');
host?.postMessage('page:'+page);
reportSample();
