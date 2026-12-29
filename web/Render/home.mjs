/* The observer starts this local renderer after a saved snapshot changes.
 * Web views supply the markup, calculations and keyboard layout used in Chrome. */
import * as std from 'qjs:std';
import { parseHTML } from './linkedom.mjs';
import { scopeName, showDeviceSources } from '../src/shared/source-model.js';
import { useDeviceProfile } from '../src/shared/device-profile.js';
import { PRODUCT_NAME } from '../src/shared/edition.js';
import { forLiveDay, formatDate } from '../src/shared/dates.js';

// QuickJS has no ICU. The views use decimal grouping and Chinese compact units.
class ChineseNumberFormat {
  constructor(_locale, options = {}) {
    this.options = options;
    this.format = this.format.bind(this);
  }
  format(value) {
    const places = this.options.maximumFractionDigits ?? 3;
    let unitPower = 0, suffix = '';
    if (this.options.notation === 'compact') {
      if (Math.abs(value) >= 1e12) { unitPower = 12; suffix = '万亿'; }
      else if (Math.abs(value) >= 1e8) { unitPower = 8; suffix = '亿'; }
      else if (Math.abs(value) >= 1e4) { unitPower = 4; suffix = '万'; }
    }
    // Round the shortest decimal representation. Scaling a Number by 10^20
    // first can add a fractional tail even to an exact integer scroll count.
    const [base, exponent = '0'] = String(Math.abs(value)).split('e');
    const [whole, fraction = ''] = base.split('.');
    const scale = fraction.length - Number(exponent) + unitPower;
    let digits = whole + fraction, decimals = '';
    if (scale > 0) {
      digits = digits.padStart(scale + 1, '0');
      const keep = Math.min(scale, places);
      const end = digits.length - scale + keep;
      const prefix = digits.slice(0, end);
      digits = digits[end] >= '5' ? String(BigInt(prefix) + 1n).padStart(end, '0') : prefix;
      if (keep) {
        decimals = digits.slice(-keep).replace(/0+$/, '');
        digits = digits.slice(0, -keep);
      }
    } else digits += '0'.repeat(-scale);
    return (value < 0 ? '-' : '') + digits.replace(/\B(?=(\d{3})+(?!\d))/g, ',') +
      (decimals ? '.' + decimals : '') + suffix;
  }
}
if (!globalThis.Intl) {
  globalThis.Intl = { NumberFormat: ChineseNumberFormat };
  Number.prototype.toLocaleString = function (locale, options) {
    return new ChineseNumberFormat(locale, options).format(Number(this));
  };
}

const template = std.loadFile('index.html')
  .replace(' data-live-sources', '')
  .replace(/<noscript>[\s\S]*?<\/noscript>/g, '')
  .replace(/<script(?! id="shortcut-actions")[^>]*>[\s\S]*?<\/script>/g, '');
const snapshot = forLiveDay(JSON.parse(std.in.readAsString()), scriptArgs[1]);
const { document, window } = parseHTML(template);
globalThis.document = document;
globalThis.window = window;
globalThis.location = { hash: '' };
globalThis.getComputedStyle = () => ({ display: 'inline-flex' });
globalThis.IntersectionObserver = class { observe() {} };
window.matchMedia = () => ({ matches: false, addEventListener() {} });
window.setInterval = () => 0;
window.clearTimeout = () => {};
const byId = id => document.getElementById(id);
useDeviceProfile(snapshot,document);
const info=document.createElement('p');
info.className='device-strip';
info.textContent=PRODUCT_NAME+'  ·  数据来源  '+scopeName(snapshot.devices)+'  ·  '+formatDate(snapshot.today);
if (snapshot.devices?.otherThrough) info.textContent+='  ·  其他电脑截至 '+formatDate(snapshot.devices.otherThrough);


// A single broken region must not discard the other saved regions.
async function renderRegion(name, render) {
  try { await render(); }
  catch (error) { std.err.puts(name + ': ' + error + '\n' + error.stack + '\n'); }
}

let overviewReport;
await renderRegion('overview', async () => {
  const { createOverviewView } = await import('../src/overview/overview-view.js');
  overviewReport = createOverviewView({
    getSpaceSnapshot: () => snapshot.sources.space || {},
    getActionLabels: () => snapshot.actionLabels,
    renderHeatmapOnUpdate: false
  }).update(snapshot, true);
});
await renderRegion('sources', async () => {
  const { renderSources } = await import('../src/overview/sources.js');
  renderSources(snapshot);
});
await renderRegion('score', async () => {
  const { createScoreCardView } = await import('../src/score/score-card-view.js');
  createScoreCardView().update(snapshot, snapshot.today, true);
});
await renderRegion('telemetry', async () => {
  const { createHeaderTelemetry } = await import('../src/shared/header-telemetry.js');
  createHeaderTelemetry().update(snapshot, false);
});
await renderRegion('heatmap', async () => {
  const { render } = await import('../src/keyboard/keyboard-heatmap-view.js');
  if (overviewReport) {
    const { showOverviewHeatmap } = await import('../src/overview/overview-view.js');
    showOverviewHeatmap(render, overviewReport);
  } else {
    const day = snapshot.sources.keystats?.days?.find(row => row.date === snapshot.today);
    render(byId('ov-heatmap'), day?.physicalKeyCounts ?? day?.keyPressCounts ?? null);
  }
  byId('ov-heatmap').firstElementChild.dataset.entering = 'false';
  for (const input of byId('ov-heatmap').querySelectorAll('input[type=checkbox]')) {
    input.toggleAttribute('checked', Boolean(input.checked));
  }

});

// A saved page contains only the server-selected calendar day.
const now = new Date();
byId('header-clock-date').textContent = formatDate(snapshot.today);
byId('header-clock-time').textContent = now.toTimeString().slice(0, 8);
byId('header-clock').setAttribute('datetime', now.toISOString());
byId('ov-date').setAttribute('value', snapshot.today || '');
byId('ov-date-label').textContent = formatDate(snapshot.today);
const wrap = byId('header-clock').parentElement;
const telemetry = [];
for (const child of wrap.children) {
  telemetry.push(child.outerHTML);
  if (child.id === 'workspace-date') break;
}
const panel = byId('panel-home');
const home = Array.from(panel.children, section => section.outerHTML).join('\n');
const page = template.replace(/<script id="shortcut-actions"[\s\S]*?<\/script>/g, '').replace('<html ', '<html data-home-ready ').replace(/<!--home-telemetry-->[\s\S]*?<!--\/home-telemetry-->/, () => telemetry.join(''))
  .replace(/<!--device-summary-->[\s\S]*?<!--\/device-summary-->/, () => showDeviceSources(snapshot.devices) ? info.outerHTML : '')
  .replace(/<!--home-content-->[\s\S]*?<!--\/home-content-->/, () => home);
std.out.puts(page);
std.out.flush();
