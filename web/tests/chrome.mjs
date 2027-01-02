import assert from 'node:assert/strict';
import { parseArgs, promisify } from 'node:util';
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium } from 'playwright-core';
import { start } from './server.mjs';
import { build } from '../src/score/activity-score-model.js';

const {values} = parseArgs({options:{profile:{type:'string'}}});
const shell = await start(values.profile);
const {url,dir,snapshot} = shell;
const executablePath = [process.env.ProgramFiles, process.env['ProgramFiles(x86)'], process.env.LOCALAPPDATA]
  .filter(Boolean).map(root => resolve(root,'Google/Chrome/Application/chrome.exe')).find(existsSync);
const errors = [], requests = [];
let browser;

async function launch(weak) {
  const flags = weak ? ['--disable-webgl'] : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'];
  return chromium.launch({headless:true,executablePath,args:['--disable-background-networking',...flags]});
}
async function open(theme, scripts = true, intercept, init, hash = '') {
  const context = await browser.newContext({viewport:{width:1440,height:980},javaScriptEnabled:scripts,locale:'zh-CN'});
  await context.route('**/*', route => {
    const address = new URL(route.request().url());
    if (address.origin !== url) return route.abort();
    requests.push(address.pathname + address.search);
    const handler = intercept?.(address);
    if (handler) return handler(route);
    return route.continue();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.on('response', response => { if(response.status() >= 400) console.error(response.status(), new URL(response.url()).pathname); });
  page.on('pageerror', e => {errors.push(e.message);console.error(e);});
  page.on('console', msg => {
    if (msg.type() !== 'error') return;
    if (/THREE.WebGLRenderer|WebGL context/i.test(msg.text())) return;
    errors.push(msg.text());
    console.error(msg.text());
  });
  await page.addInitScript(name => localStorage.setItem('jilu.theme',name),theme);
  if (init) await page.addInitScript(init);
  await page.goto(url + '/' + hash);
  return page;
}

// Only the disposable Rust profile seeded by tests/SpaceData/chrome.py has a
// real write endpoint. Drop its first reply *after* the server commits.
async function recovery() {
  const page = await open('light', true, undefined, () => {
    const send = window.fetch.bind(window);
    const trace = window.recoveryTrace = { waits:0, posts:0, marker:false };
    const tab = 'abcde1234567';
    window.fetch = async (input, options) => {
      const path = new URL(input, location.href);
      if (path.pathname === '/api/tab/wait') {
        if (++trace.waits === 1) throw new TypeError('connection lost');
        if (trace.waits === 2) return Response.json({probe:'test', tab});
      }
      if (path.pathname === '/api/tab/ready' && path.searchParams.get('probe') === 'test') {
        trace.marker = document.title.endsWith(tab) && path.searchParams.get('tab') === tab;
        return Response.json('writing-history');
      }
      if (path.pathname === '/api/writing/day' && options?.method === 'POST') {
        if (++trace.posts === 1) {
          const response = await send(input, options);
          trace.committed = response.ok && (await response.json()).mode === 'saved';
        }
        throw new TypeError('reply lost');
      }
      return send(input, options);
    };
  });
  try {
    await page.waitForURL(url + '/#writing-history');
    await page.waitForSelector('#writing-history:visible');
    await page.waitForFunction(() => document.querySelector('#wr-entry-words').value === '200');
    assert.equal(page.context().pages().length,1);
    assert.ok(await page.evaluate(() => window.recoveryTrace.marker && !document.title.endsWith('abcde1234567')));
    await page.fill('#wr-entry-words','617');
    await page.fill('#wr-entry-minutes','17');
    await page.locator('#wr-entry-save').click();
    await page.waitForSelector('#wr-entry-status[data-tone=error]');
    assert.match(await page.locator('#wr-entry-status').textContent(), /保留/);
    assert.equal(await page.locator('#wr-entry-form').getAttribute('data-dirty'),'true');
    const draft = await page.evaluate(() => JSON.parse(sessionStorage.getItem('jilu.writingDayDraft')));
    assert.deepEqual([draft.words, draft.durationMinutes, draft.expected.words], ['617','17',200]);
    await page.locator('#refresh-data').click();
    await page.waitForFunction(() => document.querySelector('#wr-day-words').textContent === '617');
    assert.equal(await page.locator('#wr-entry-words').inputValue(),'617');
    assert.equal(await page.locator('#wr-entry-minutes').inputValue(),'17');
    const trace = await page.evaluate(() => window.recoveryTrace);
    assert.ok(trace.waits >= 2 && trace.committed);
    assert.equal(trace.posts,1);
    console.log('PASS existing tab reconnected, writing committed once, draft retained after lost reply');
  } finally {
    await page.context().close();
  }
}

async function delayedSource() {
  // The keyboard and score must complete even before the IME response. A
  // failed collection still allows navigation and recovery on the next refresh.
  const {promise, resolve} = Promise.withResolvers();
  let first = true;
  const page = await open('light', true, address => {
    if (first && address.pathname === '/api/activity/source/windinput') return async route => {
      first = false;
      await promise;
      await route.fulfill({json:{projection:'summary',source:{status:'error',error:'隔离故障',days:[]}}});
    };
  });
  try {
    await page.waitForFunction(expected => {
      const text = id => Number(document.getElementById(id)?.textContent.replaceAll(',',''));
      return text('fs-score-value') === expected.score && text('ov-keys') === expected.keys;
    }, {score:build(snapshot).score, keys:snapshot.sources.keystats.days.at(-1).keyPresses});
    resolve();
    await page.waitForSelector('#source-refresh-error:visible');
    assert.match(await page.locator('#source-refresh-error').textContent(), /隔离故障/);
    await page.locator('#refresh-data').click();
    await overview(page);
    await page.waitForSelector('#source-refresh-error', {state:'hidden'});
    console.log('PASS slow IME isolation and recovery');
  } finally {
    resolve();
    await page.context().close();
  }
}
const numberAt = async (page,id) => Number((await page.locator(id).textContent()).replaceAll(',',''));
const screenshot = (page,name) => page.screenshot({path:resolve(dir,name+'.png'),animations:'disabled'});

async function overview(page) {
  await page.waitForFunction(() => document.querySelectorAll('#ov-heatmap .kb-key').length === 108 &&
    document.querySelector('#fs-score-value') && document.querySelector('#collection-state')?.textContent !== '正在同步统计…');
  if (snapshot) {
    assert.equal(await numberAt(page,'#ov-keys'),snapshot.sources.keystats.days.at(-1).keyPresses);
    assert.equal(await numberAt(page,'#ov-combos'),5);
    assert.equal(await numberAt(page,'#fs-score-value'),build(snapshot).score);
  }
}

async function clipboard() {
  // A fresh browser window opened from the native clipboard footer has
  // neither a previously selected tab nor a running handoff listener.
  const cold = await open('light', true, undefined, undefined, '#clipboard-overview');
  await cold.waitForSelector('#panel-clipboard:not([hidden]) #clp-copy .clp-total');
  assert.equal(await cold.locator('#clp-copy .clp-total').textContent(), '22');
  assert.equal(await cold.locator('#clp-paste .clp-total').textContent(), '14');
  assert.equal(await cold.locator('#tab-clipboard').getAttribute('aria-selected'), 'true');
  await cold.goto(url + '/#activity-storage');
  const summary = cold.locator('#store-clipboard-today');
  await cold.waitForSelector('#store-clipboard[data-status="ok"]');
  assert.equal(await summary.innerText(),'今日复制 22 次 · 粘贴 14 次');
  await cold.locator('#store-clipboard').screenshot({path:resolve(dir,'clipboard-source.png')});
  await cold.locator('#store-clipboard a').click();
  await cold.waitForSelector('#panel-clipboard:not([hidden]) #clp-copy .clp-total');
  assert.equal(await cold.locator('#tab-clipboard').getAttribute('aria-selected'), 'true');
  await cold.context().close();
  // Deliver a host handoff while the clipboard tab is already visible. The
  // selected period and expanded application should survive the fresh read.
  const page = await open('light',true,undefined,()=>{
    const send=window.fetch.bind(window);
    window.fetch=async(input,options)=>{
      const path=new URL(input,location.href);
      if (path.pathname==='/api/tab/wait' && !window.repeatClip) {
        return new Promise(resolve=>{ window.repeatClip=()=>resolve(Response.json({probe:'again',tab:'clip-repeat'})); });
      }
      if (path.pathname==='/api/tab/ready' && path.searchParams.get('probe')==='again') {
        return Response.json('clipboard-overview');
      }
      return send(input,options);
    };
  });
  await page.locator('#nav-orb').click();
  await page.locator('#tab-clipboard').click();
  await page.locator('#panel-clipboard h1').click();
  await page.waitForFunction(()=>document.querySelector('#clp-copy .clp-total')?.textContent==='22');
  assert.equal(await page.locator('#clp-paste .clp-total').textContent(),'14');
  assert.equal(await page.locator('#clp-chart .clp-col').count(),24);
  assert.equal(await page.locator('#clp-sources details').count(),3);
  assert.equal(await page.locator('#clp-targets details').count(),4);
  for (const side of ['sources','targets']) {
    const host=page.locator('#clp-'+side+' details[data-app="pagedesk"] summary');
    assert.equal(await host.locator('[title="pagedesk"]').textContent(),'合成排版助手');
    assert.equal(await host.locator('b').textContent(),side==='sources'?'5':'4');
  }
  await page.locator('#clp-targets summary').first().click();
  assert.match(await page.locator('#clp-targets details[open] p').textContent(),/混合 1/);
  await page.waitForSelector('#dashboard-nav',{state:'hidden'});
  await page.mouse.move(4,50);
  await page.screenshot({path:resolve(dir,'clipboard.png'),fullPage:true});
  for (const span of ['week','month','year','all','custom']) {
    await Promise.all([page.waitForResponse(r=>r.url().includes('/api/activity/clipboard?')&&r.ok()),
      page.locator('#clp-period [data-span="'+span+'"]').click()]);
    await page.waitForSelector('#clp-chart .clp-col:only-child');
    assert.equal(await page.locator('#clp-copy .clp-total').textContent(),'22');
  }
  await page.waitForFunction(()=>typeof window.repeatClip==='function' && document.querySelector('#clp-status').hidden);
  await Promise.all([
    page.waitForResponse(r=>r.url().includes('/api/activity/clipboard?') && r.ok()),
    page.evaluate(()=>window.repeatClip()),
  ]);
  await page.waitForFunction(()=>document.querySelector('#clp-status').hidden);
  assert.equal(await page.locator('#clp-period [aria-pressed="true"]').getAttribute('data-span'),'custom');
  assert.match(await page.locator('#clp-targets details[open] p').textContent(),/混合 1/);
  await page.locator('#clp-mode [data-mode="hour"]').click();
  await page.mouse.move(4,50);
  await page.waitForSelector('#clp-chart[data-mode="hour"]');
  for (const [width,side] of [[1280,'right'],[800,'left'],[390,'right'],[320,'left'],[420,'right']]) {
    await page.setViewportSize({width,height:910});
    await page.locator('#nav-dock-'+side).evaluate(button=>button.click());
    await page.waitForFunction(side=>{
      const dock=document.querySelector('#nav-orb').getBoundingClientRect();
      const cards=Array.from(document.querySelectorAll('#panel-clipboard .clp-card'));
      return cards.every(card=>{
        const bounds=card.getBoundingClientRect();
        return side==='left'?bounds.left>=dock.right:bounds.right<=dock.left;
      });
    },side);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+2),'clipboard page overflow at '+width);
  }
  await page.waitForSelector('#dashboard-nav',{state:'hidden'});
  await page.locator('#clp-mode').evaluate(el=>Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished.catch(()=>{}))));
  assert.equal(await page.locator('#clp-mode [aria-pressed="true"]').getAttribute('data-mode'),'hour');
  await page.screenshot({path:resolve(dir,'clipboard-mobile.png'),fullPage:true});
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+2));
  await page.context().close();
  console.log('PASS clipboard totals, app type details, periods, repeated host request, hours, both docks and five widths');
}

async function forestDirectory() {
  const page = await open('forest');
  await page.waitForSelector('html[data-theme="forest"] #nav-orb');
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const orb = page.locator('#nav-orb');
  for (const side of ['right', 'left']) {
    if (side === 'left') await page.locator('#nav-dock-left').evaluate(button => button.click());
    for (const width of [1440, 1181, 1180, 1024, 801, 800, 600, 540, 390, 320]) {
      await page.setViewportSize({ width, height: 900 });
      await page.waitForFunction(side => {
        const nav = document.querySelector('#floating-nav');
        const r = nav.getBoundingClientRect();
        const inset = side === 'left' ? r.left : document.documentElement.clientWidth - r.right;
        return nav.dataset.side === side && Math.abs(inset - 12) < 1;
      }, side);
      const layout = await orb.evaluate(button => {
        const box = button.getBoundingClientRect();
        const [icon,label,dots] = ['.orb-mark .icon','.orb-label','.orb-progress'].map(s =>
          button.querySelector(s).getBoundingClientRect());
        const range = document.createRange();
        range.selectNodeContents(button.querySelector('.orb-label'));
        return {
          size: [box.width, box.height],
          horizontal: getComputedStyle(button.querySelector('.orb-label')).writingMode === 'horizontal-tb' &&
            range.getClientRects().length === 1,
          stack: icon.bottom <= label.top && label.bottom <= dots.top &&
            [icon,label,dots].every(r => r.width > 0 && r.height > 0 && r.left >= box.left &&
              r.right <= box.right && r.top >= box.top && r.bottom <= box.bottom),
          classic: getComputedStyle(button.querySelector('use')).getPropertyValue('--base-glyph').trim() === 'inline',
        };
      });
      assert.deepEqual(layout, {
        size: width <= 600 ? [46,76] : width <= 800 ? [50,80] : [56,86],
        horizontal:true, stack:true, classic:true,
      }, 'forest directory ' + side + ' ' + width);
    }
    await orb.focus();
    await page.keyboard.press('Enter');
    await page.waitForSelector('#dashboard-nav[data-open="true"]');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#dashboard-nav[hidden]',{state:'attached'});
  }
  await page.context().close();
  console.log('PASS forest directory card, icon, caption and dots at both edges and 10 widths');
}

async function gallery(theme,weak) {
  const page = await open(theme);
  const steam = theme === 'steampunk', host = steam ? '#observatory' : '#tide';
  const mode = weak ? 'fallback' : 'live';
  await page.waitForSelector(host + '[data-render="' + mode + '"]');
  if (steam) await page.waitForFunction(() => document.querySelector('#ob-plate')?.naturalWidth > 0);
  if (!steam && weak) await page.waitForFunction(() => document.querySelector('#tide-still')?.naturalWidth > 0);
  if (!steam) {
    await page.locator('#tide-label').click();
    await page.locator('#tide-card').waitFor({state:'visible'});
  }
  await screenshot(page,theme+'-'+mode);
  await page.locator(steam ? '#ob-detail' : '#tide-open').click();
  await page.waitForSelector('#panel-home:visible');
  await overview(page);
  await page.context().close();
  console.log('PASS',theme,mode,'and detail navigation');
}

try {
  if (!executablePath) throw Error('未找到 Google Chrome');
  const {stdout} = await promisify(execFile)('python', ['-X','utf8','tests/TestStatsHome.py',new URL(url).port],{windowsHide:true});
  console.log(stdout.trim());
  browser = await launch(false);
  console.log('Chrome',browser.version(),'isolated artifacts', dir);
  const saved = await open('light',false);
  await saved.waitForURL(url + '/saved');
  await saved.waitForSelector('#ov-heatmap .kb-key');
  assert.equal(await saved.locator('#ov-heatmap .kb-key').count(),108);
  if (snapshot) assert.equal(await numberAt(saved,'#fs-score-value'),build(snapshot).score);
  assert.match(await saved.locator('#store-summary').textContent(),/离线快照 · 4 类数据来源/);
  assert.equal(await saved.locator('.store-source-card').count(),4);
  assert.equal(await saved.locator('#store-inventory:visible').count(),0);
  await screenshot(saved,'saved');
  await saved.context().close();
  const page = await open('light');
  await overview(page);
  assert.equal(requests.filter(path => path.startsWith('/api/activity/keyboard/')).length,0);
  await screenshot(page,'light');
  await page.locator('#theme-toggle').click();
  await page.locator('[data-set-theme="forest"]').click();
  await page.waitForSelector('html[data-theme="forest"]');
  await screenshot(page,'forest');
  await Promise.all([
    page.waitForResponse(r => r.url().includes('/api/activity/refresh?parts=1&space=') && r.ok()),
    page.locator('#refresh-data').click()
  ]);
  await overview(page);
  if (snapshot) {
    assert.ok(requests.includes('/api/activity/source/keystats?since=1'));
    assert.ok(requests.includes('/api/activity/refresh?parts=1&space=1&writing=1'));
  }
  await page.locator('#ov-keyboard-open').click();
  await page.waitForSelector('#panel-keyboard:visible');
  await page.waitForSelector('#ks-heatmap .kb-key');
  if (snapshot) {
    const range = snapshot.today + '/' + snapshot.today;
    assert.ok(requests.includes('/api/activity/keyboard/detail/'+range));
    await page.waitForSelector('#ks-apps-body button');
    assert.equal(await page.evaluate(() => window.find('隔离测试编辑器')), true);
    await page.locator('#ks-scope').selectOption('7');
    await Promise.all([
      page.waitForResponse(r => r.url().includes('/api/activity/keyboard/app/') && r.ok()),
      page.locator('#ks-rank-app-filter').selectOption({index:1})
    ]);
    await page.waitForFunction(() => document.querySelector('#ks-rank-list li'));
    assert.ok(requests.some(p => p.includes('/api/activity/keyboard/app/') && p.endsWith('?app=JiluTest')));
  }
  await page.emulateMedia({media:'print'});
  assert.equal(await page.locator('.ks-apps-scroll').evaluate(node => getComputedStyle(node).overflow), 'visible');
  await page.emulateMedia({media:'screen'});
  await page.reload();
  await page.waitForSelector('#panel-keyboard:visible');
  await page.goBack();
  await page.waitForSelector('#panel-home:visible');
  await page.locator('.ov-metric[data-overview-open="space"]').click();
  await page.waitForSelector('#panel-space:visible');
  if (snapshot) {
    await page.waitForSelector('#detail-body kbd',{state:'attached'});
    assert.match(await page.locator('#detail-body').textContent(), /按词移动/);
  }
  await page.context().close();
  console.log('PASS static page, overview, themes, refresh, scoped details, print, history and actions');
  if (snapshot) await delayedSource();
  else if (/[\\/]run-[a-f0-9]{32}$/.test(values.profile)) await recovery();
  if (!snapshot) await clipboard();
  await forestDirectory();
  for (const theme of ['steampunk','tide']) await gallery(theme,false);
  await browser.close();
  browser = await launch(true);
  for (const theme of ['steampunk','tide']) await gallery(theme,true);
  assert.deepEqual(errors,[]);
} finally {
  await browser?.close();
  shell.close();
}
