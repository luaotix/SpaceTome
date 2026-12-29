import { chromium } from 'playwright-core';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import assert from 'node:assert/strict';
import { start } from './server.mjs';
import { bytes, duration } from '../src/monitor/model.js';

assert.equal(bytes(1023), '1,023 B');
assert.equal(bytes(1023 * 1024), '1,023.00 KB');
assert.equal(bytes(1024 ** 2), '1.00 MB');
assert.equal(duration(3600000000), '1,000 小时 0 分');

const { url, dir } = await start(process.argv[2]);
console.log('Monitor browser snapshots', dir);
const executablePath = [process.env.ProgramFiles, process.env['ProgramFiles(x86)'], process.env.LOCALAPPDATA]
  .filter(Boolean).map(root => resolve(root, 'Google/Chrome/Application/chrome.exe')).find(existsSync);
const browser = await chromium.launch({ headless:true, executablePath, args:['--disable-background-networking', '--disable-webgl'] });
const errors = [];
async function observe(theme) {
  const page = await browser.newPage({ viewport:{width:1500,height:1080}, locale:'zh-CN', reducedMotion:'reduce' });
  await page.route('**/*', r => new URL(r.request().url()).origin === url ? r.continue() : r.abort());
  page.setDefaultTimeout(9000);
  page.on('pageerror', err => { errors.push(err.message); console.error(err); });
  page.on('console', msg => {
    if (['error', 'warning'].includes(msg.type()) && !/WebGL|GPU/i.test(msg.text())) console.log('browser', msg.text().slice(0,220));
  });
  await page.addInitScript(t => localStorage.setItem('jilu.theme', t), theme);
  if (theme === 'tide') await page.addInitScript(() => {
    // A single callback can include leave + reenter when a panel resizes.
    window.IntersectionObserver = class extends window.IntersectionObserver {
      constructor(callback, options) {
        super((entries, self) => {
          const latest = entries.at(-1);
          if (latest.target.id === 'monitor-apps' && latest.isIntersecting) {
            entries = [{target: latest.target, isIntersecting: false}, ...entries];
          }
          callback(entries, self);
        }, options);
      }
    };
  });
  await page.goto(url + '/#monitor-overview');
  await page.waitForSelector('#mon-rows .mon-data');
  await page.locator('#monitor-compare').scrollIntoViewIfNeeded();
  await page.waitForSelector('#mon-outliers button');
  await page.evaluate(() => window.scrollTo({top:0,behavior:'instant'}));
  const $ = selector => page.locator(selector);
  const capture = async name => {
    await page.waitForTimeout(340);
    const overflow = await page.evaluate(() => [...document.querySelectorAll('#panel-monitor, .mon-grid, .mon-card, .mon-row, .mon-cell, .mon-sensor')]
      .filter(e => e.clientWidth && e.scrollWidth - e.clientWidth > 2).map(e => [e.className, e.scrollWidth, e.clientWidth]));
    await page.screenshot({ path:resolve(dir, theme + '-' + name + '.png'), fullPage:true });
    assert.deepEqual(overflow, []);
  };
  assert.equal(await $('.mon-data').count(), 12);
  assert.equal(await $('.mon-hour').count(), 24);
  assert.equal(await $('.mon-sensor[data-available=false]').count(), 1);
  assert.equal(await $('#mon-settings').count(), 0);
  await capture('day');
  const apps = $('#monitor-apps');
  await apps.scrollIntoViewIfNeeded();
  await $('#net-rows .net-row').first().waitFor();
  assert.equal(await $('#net-rows .net-row').count(), 6);
  assert.equal(await $('#net-plot .net-bar').count(), 24);
  assert.equal(await $('#net-plot .net-bar:disabled').count(), 8);
  assert.equal(await $('#net-app').textContent(), '流光浏览器');
  const total = () => $('#net-total > span').allTextContents();
  const whole = ['总计　15.90 GB','14.83 GB','1.07 GB'];
  assert.deepEqual(await total(), whole);
  await $('#net-total').click();
  assert.equal(await $('#net-app').textContent(), '全部应用');
  assert.match(await $('#net-plot .net-bar').nth(10).getAttribute('aria-label'), /1\.48 GB.*49\.41 MB/);
  await apps.screenshot({path:resolve(dir,theme + '-apps.png')});
  await $('#net-rows .net-row').nth(1).click();
  assert.equal(await $('#net-app').textContent(), '云笔记');
  await $('#net-plot .net-bar').nth(10).click();
  assert.equal(await $('#net-scope').textContent(), '10 时');
  assert.deepEqual(await total(), ['总计　1.53 GB','1.48 GB','49.41 MB']);
  await $('#net-clear').click();
  assert.deepEqual(await total(),whole);
  await $('#net-relay').click();
  assert.equal(await $('#net-rows .net-row').count(), 1);
  assert.equal(await $('#net-app').textContent(), '示例代理');
  assert.deepEqual(await total(),['总计　7.58 GB','7.23 GB','363.59 MB']);
  await $('#net-normal').click();
  await $('#net-sort').selectOption('up');
  assert.equal(await $('#net-app').textContent(), '游戏中心');
  assert.deepEqual(await total(),whole);
  await $('#net-sort').selectOption('down');
  for (const [period, n] of [['week',7], ['quarter',3], ['year',12], ['day',24]]) {
    await $('#net-period').selectOption(period);
    await page.waitForFunction(n => document.querySelectorAll('#net-plot .net-bar').length === n, n).catch(async error => {
      console.error('Period', period, await apps.evaluate(section => ({
        position:section.getBoundingClientRect().top, height:section.clientHeight,
        bars: section.querySelectorAll('.net-bar').length, state:section.querySelector('#net-status').textContent
      })));
      throw error;
    });
    assert.deepEqual(await total(),whole);
  }
  await page.evaluate(() => window.scrollTo({top:0,behavior:'instant'}));
  assert.match(await $('#mon-focus p').textContent(), /日均.*中位数/);
  assert.doesNotMatch(await $('#mon-focus p').textContent(), /较日均/);
  await $('#mon-measure').selectOption('gpuTemp');
  assert.match(await $('.mon-readout').textContent(), /显卡温度.*52 °C/);
  assert.match(await $('#mon-caption').textContent(), /均值/);
  await $('#mon-measure').selectOption('cpuTemp');
  assert.match(await $('#mon-caption').textContent(), /没有.*CPU 温度/);
  await $('#mon-measure').selectOption('traffic');
  await $('#mon-range').selectOption('30');
  await page.waitForFunction(() => document.getElementById('mon-summary').textContent.includes('30 天'));
  await $('#mon-x').selectOption('chars');
  assert.equal(await $('#mon-match').isVisible(), false);
  await $('#mon-x').selectOption('keys');
  await $('#mon-range').selectOption('0');
  await $('#mon-outliers button').first().click();
  await page.waitForSelector('#mon-hardware .mon-empty');
  await $('#mon-today').click();
  await page.waitForSelector('.mon-sensor');
  await $('[data-mode=calendar]').click();
  assert.ok(await $('.mon-cell').count() >= 28);
  await $('#mon-before').click();
  await capture('calendar');
  await $('.mon-cell:enabled').first().click();
  await page.waitForSelector('#mon-hardware .mon-empty');
  assert.equal(await $('.mon-sensor').count(), 0);
  await $('#mon-today').click();
  await page.waitForSelector('.mon-sensor');
  await $('[data-mode=list]').click();
  for (const unit of ['week', 'month', 'quarter', 'year']) {
    await $('#mon-period').selectOption(unit);
    assert.ok(await $('.mon-data').count() > 1);
  }
  await $('.mon-data').first().click();
  assert.equal(await $('#mon-period').inputValue(), 'day');
  await $('#mon-reset').click();
  await $('#mon-period').selectOption('day');
  await $('#mon-sort').selectOption('total');
  await $('#mon-scale').selectOption('linear');
  await $('#mon-last').click();
  assert.equal(await $('#mon-next').isDisabled(), true);
  await $('#mon-first').click();
  await $('#mon-sort').selectOption('date');
  await $('#mon-scale').selectOption('log');
  await $('#mon-series').selectOption('chars');
  assert.ok((await $('#mon-caption').textContent()).includes('打字'));
  await $('#mon-series').selectOption('keys');
  await $('#mon-detail-link').click();
  await page.waitForURL(/#monitor-hardware$/);
  await $('#mon-return').click();
  await page.waitForURL(/#monitor-overview$/);
  if (theme === 'light') {
    for (const width of [1220, 1060, 900, 390]) {
      await page.setViewportSize({ width, height:910 });
      await capture(width + '-list');
      if (width === 390) {
        await apps.screenshot({path:resolve(dir,theme + '-apps-narrow.png')});
        await page.waitForSelector('#net-rows .net-row');
        assert.ok(await page.evaluate(() => {
          const orb = document.querySelector('#nav-orb').getBoundingClientRect();
          const right = document.querySelector('#floating-nav').dataset.side === 'right';
          const targets = right ? '.net-row span:last-child' : '.net-row span:first-child';
          return [...document.querySelectorAll('#net-rows ' + targets)].every(el => {
            const r = el.getBoundingClientRect();
            return right ? r.right <= orb.left : r.left >= orb.right;
          });
        }), 'The floating directory should not cover an app name or upload amount');
      }
      await $('[data-mode=calendar]').click();
      await capture(width + '-calendar');
      await $('[data-mode=list]').click();
    }
  }
  await page.setViewportSize({width:1450,height:920});
  await $('[data-jump="keyboard-overview"]').click();
  await page.waitForSelector('#panel-keyboard:not([hidden])');
  await page.goBack();
  await page.waitForSelector('#panel-monitor:not([hidden])');
  await page.evaluate(() => { location.hash = '#home-overview'; });
  await page.waitForSelector('#panel-home:not([hidden])');
  await $('#activity-storage').scrollIntoViewIfNeeded();
  await page.waitForSelector('.inv-breakdown[open]');
  await page.waitForSelector('#store-monitor[data-status]');
  await page.waitForSelector('#store-monitor:not([hidden])');
  assert.match(await $('#store-monitor-history').textContent(), /TrafficMonitor.*天/);
  assert.match(await $('#store-monitor-updated').textContent(), /最近保存/);
  assert.equal(await $('#store-source-cards .store-source-card:visible').count(), 6);
  await $('#activity-storage').screenshot({path:resolve(dir,theme + '-storage.png')});
  await $('#store-monitor a').click();
  await page.waitForSelector('#panel-monitor:not([hidden])');
  if (theme === 'light') {
    await page.route('**/api/activity/monitor?*', async route => {
      const response = await route.fetch();
      const body = await response.json();
      body.hours = body.hours.map((v, i) => i === 10 ? v : null);
      await route.fulfill({ response, json: body });
    });
    await $('#mon-today').click();
    await page.waitForFunction(() => document.querySelector('#mon-caption').textContent.includes('仅在 10 时'));
    assert.doesNotMatch(await $('#mon-caption').textContent(), /100%/);
  }
  if (theme === 'tide' || theme === 'steampunk') {
    await page.evaluate(() => { location.hash = '#home-exhibit'; });
    await page.waitForFunction(() => document.documentElement.dataset.exhibitView === 'art');
    await page.evaluate(() => { location.hash = '#monitor-overview'; });
    await page.waitForFunction(() => document.documentElement.dataset.exhibitView === 'detail');
    assert.ok(await $('#panel-monitor').isVisible());
  }
  // Open the same hash the native popup uses, with no previous page state.
  await page.evaluate(() => history.replaceState(null, '', '#monitor-apps'));
  await page.reload();
  await page.waitForSelector('#net-rows .net-row');
  await page.waitForFunction(() => {
    const r = document.querySelector('#net-title').getBoundingClientRect();
    return r.top >= 0 && r.bottom <= innerHeight;
  });
  assert.equal(await $('#net-app').textContent(), '流光浏览器');
  await $('#net-period').selectOption('month');
  await page.waitForFunction(() => document.querySelectorAll('#net-plot .net-bar').length >= 28);
  await $('#net-today').click();
  await page.waitForFunction(() => document.querySelectorAll('#net-plot .net-bar').length === 24);
  await page.close();
  console.log('PASS', theme);
}
try {
  for (const theme of ['light','forest','tide','steampunk']) await observe(theme);
  assert.deepEqual(errors, []);
} finally { await browser.close(); }
