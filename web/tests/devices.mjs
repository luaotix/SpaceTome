import assert from 'node:assert/strict';
import {parseArgs} from 'node:util';
import {existsSync,readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {chromium} from 'playwright-core';
import {start} from './server.mjs';
import {build} from '../src/score/activity-score-model.js';
import {intervals} from '../src/shared/source-model.js';

const {values}=parseArgs({options:{profile:{type:'string'},localOnly:{type:'boolean'},imported:{type:'boolean'}}});
const shell=await start(values.profile);
const {url,dir}=shell;
const edition='Desktop';
const expectedName='迹录';
const info=await (await fetch(url+'/api/activity/devices')).json();
const id=label=>info.devices.find(d=>d.label===label).id;
const date=info.otherThrough;
const env=[process.env.ProgramFiles,process.env['ProgramFiles(x86)'],process.env.LOCALAPPDATA].filter(Boolean);
function locate(exe) {return env.map(p=>resolve(p,exe)).find(existsSync);}
const chrome=locate('Google/Chrome/Application/chrome.exe');
const metrics={edition,dir,viewports:[],performance:[],browsers:[]};
const save=()=>writeFileSync(resolve(dir,'report.json'),JSON.stringify(metrics,null,2));
console.log('Browser artifacts',dir);
const errors=[];
const capture=(page,file)=>page.screenshot({path:resolve(dir,file+'.png'),animations:'disabled',scale:'css'});
const dump=async(page,label)=>{
  console.log('Snapshot',label,await page.evaluate(()=>[location.href,document.querySelector('#ov-keys')?.textContent,
    document.querySelector('#source-refresh-error')?.textContent,document.querySelector('#device-result')?.textContent,
    document.querySelector('#device-filter')?.value]));
  await capture(page,'failed');
};
let browser;
async function launch(executablePath,kind) {
  assert.ok(executablePath,'Browser not found');
  browser=await chromium.launch({headless:true,executablePath,args:['--disable-background-networking','--disable-webgl','--disable-extensions']});
  metrics.browsers.push(kind+' '+browser.version());
}
async function open(width,height,scale,options={}) {
  const context=await browser.newContext({javaScriptEnabled:!options.static,viewport:{width,height},deviceScaleFactor:scale,hasTouch:true,locale:'zh-CN'});
  const requests=[];
  await context.route('**/*',route=>{
    const address=new URL(route.request().url());
    if(address.origin!==url)return route.abort();
    requests.push(address.pathname+address.search);
    if(options.unavailable && (address.pathname==='/api/activity/devices' || address.pathname.endsWith('wordcloud2.js') || address.pathname.endsWith('chart.umd.min.js')))return route.abort();
    return route.continue();
  });
  const page=await context.newPage();
  page.setDefaultTimeout(16000);
  page.on('pageerror',e=>{errors.push(e.message);console.log('Page error',e.message);});
  page.on('console',m=>{
    if(m.type()!=='error') return;
    if(options.unavailable && /Failed to load resource/.test(m.text())) return;
    // Desktop attempts to use the GPU before falling back to static artwork.
    if(/^THREE\.WebGLRenderer: (A WebGL context could not be created|Error creating WebGL context)/.test(m.text())) return;
    console.log('Console error',m.text());errors.push(m.text());
  });
  const cdp=await context.newCDPSession(page);
  await cdp.send('Performance.enable');
  if(options.slow)await cdp.send('Emulation.setCPUThrottlingRate',{rate:4});
  await page.addInitScript(({theme})=>{
    if (localStorage.getItem('jilu.theme') === null) localStorage.setItem('jilu.theme',theme);
    window.counts={frames:0,longTasks:[],gl:0};
    // The first usable summary precedes the optional heatmap. Measure from
    // navigation using the selected scope and its count.
    const summary = new MutationObserver(() => {
      const select=document.getElementById('device-filter');
      const value=document.getElementById('ov-keys')?.textContent;
      if (!select?.options.length || !select.getClientRects().length || !value?.match(/\d/)) return;
      window.counts.summaryMs=Math.round(performance.now());
      summary.disconnect();
    });
    summary.observe(document,{subtree:true,childList:true,characterData:true,attributes:true,attributeFilter:['hidden']});
    const schedule=window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame=fn=>{window.counts.frames++;return schedule(fn);};
    const native=HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext=function(type,...rest) {
      if(String(type).includes('webgl')) window.counts.gl++;
      return native.call(this,type,...rest);
    };
    new PerformanceObserver(list=>{for(const entry of list.getEntries())window.counts.longTasks.push(entry.duration);}).observe({type:'longtask'});
  },{theme:options.theme||'light'});
  const path=options.static?'/saved?device='+id('新电脑'):'/';
  await page.goto(url+path);
  return {page,requests,cdp,close:()=>context.close()};
}

async function home(page,total=15000) {
  await page.waitForFunction(n=>Number(document.getElementById('ov-keys')?.textContent?.replaceAll(',',''))===n &&
    document.querySelector('#device-filter')?.getClientRects().length && document.querySelector('#fs-score-value')?.textContent &&
    document.querySelector('#collection-state')?.textContent!=='正在同步统计…',total);
  await page.waitForSelector('#ov-heatmap :is([data-key="Space"],[data-key="SpaceCombined"])',{state:'attached'});
  assert.ok((await page.title()).includes(expectedName));
  assert.equal((await page.locator('.workspace-brand').first().innerText()).trim(),expectedName);
}
async function change(page,device,expected) {
  const owner=device?id(device):'';
  await Promise.all([page.waitForURL(address=>(address.searchParams.get('device')||'')===owner),page.selectOption('#device-filter',owner)]);
  await home(page,expected);
  const data=await (await fetch(url+'/api/activity'+(owner?'?device='+owner:''))).json();
  await page.waitForFunction(score=>Number(document.querySelector('#fs-score-value').textContent)===score,build(data).score);
}
async function viewport(width,height,scale) {
  const test=await open(width,height,scale);
  const {page}=test;
  try {
    await home(page);
    const measures=await page.evaluate(()=>{
      const root=document.documentElement;
      const entries=['#theme-toggle','#refresh-data','#device-open','#device-filter','#ov-date-button'].map(s=>{
        const r=document.querySelector(s).getBoundingClientRect();
        return [s,Math.round(r.width),Math.round(r.height),Math.round(r.left),Math.round(r.right)];
      });
      return {scroll:root.scrollWidth-root.clientWidth,entries,scale:window.devicePixelRatio};
    });
    metrics.viewports.push({width,height,...measures});
    assert.ok(measures.scroll<=2,JSON.stringify(measures));
    assert.equal(measures.scale,scale);
    for(const [s,w,h,left,right] of measures.entries) {
      assert.ok(w>0 && h>0 && left>=0 && right<=width+1,JSON.stringify([s,w,h,left,right,width]));
    }
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),108);
    assert.equal(await page.locator('#ov-heatmap [data-layout-choice="custom"]').count(),0);
    await page.locator('#device-open').click();
    await page.waitForSelector('#device-contributions tbody');
    await page.locator('#device-close').click();
  } finally {await test.close();}
}
async function exercise(repeat=false) {
  const test=await open(1440,900,2,{theme:'light',slow:true});
  const {page,requests,cdp}=test;
  try {
    await home(page);
    const ready=await page.evaluate(()=>performance.now());
    assert.equal(await page.locator('[data-set-theme]').count(),4);
    assert.equal(await page.locator('html').getAttribute('data-theme'),'light');
    if(!repeat) await capture(page,edition+'-overview');
    await page.waitForTimeout(600);
    const before=await page.evaluate(()=>window.counts.frames);
    await page.waitForTimeout(1000);
    const idle=await page.evaluate(()=>window.counts.frames);
    const perf=Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map(kv=>[kv.name,kv.value]));
    const t0=await page.evaluate(()=>performance.now());
    await page.locator('#ov-keyboard-open').tap();
    await page.waitForSelector('#ks-heatmap [data-key="SpaceCombined"]');
    const t1=await page.evaluate(()=>performance.now());
    const counters=await page.evaluate(()=>window.counts);
    metrics.performance.push({slowdown:4,readyMs:Math.round(ready),switchMs:Math.round(t1-t0),
      heapMiB:Math.round(perf.JSHeapUsedSize/1048576*10)/10,framesInIdleSecond:idle-before,...counters});
    assert.ok(counters.summaryMs>0);
    save();
    if(repeat) return;
    assert.equal(await page.locator('#ks-heatmap .kb-key').count(),108);
    await page.locator('#ks-heatmap [data-layout-choice="laptop"]').tap();
    assert.equal(await page.locator('#ks-heatmap .kb-key').count(),84);
    await page.locator('#ks-heatmap [data-layout-choice="standard108"]').tap();
    assert.equal(await page.locator('#ks-heatmap .kb-key').count(),108);
    await cdp.send('Emulation.setCPUThrottlingRate',{rate:1});
    await page.goto(url+'/');
    await home(page);
    await page.locator('#device-open').tap();
    await page.waitForSelector('#device-contributions tbody');
    assert.match(await page.locator('#device-panel').innerText(),/SpaceTransfer\.exe.*待确认/);
    const rows=await page.locator('#device-contributions').innerText();
    assert.match(rows,/12,000/); assert.match(rows,/3,000/);assert.match(rows,/15,000/);
    assert.match(rows,/800/);assert.match(rows,/650/);
    assert.equal(await page.locator('#device-periods button').count(),intervals(info).length);
    await capture(page,edition+'-devices');
    await page.locator('#device-close').tap();
    await change(page,'新电脑',3000);
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),108);
    await page.emulateMedia({media:'print'});
    assert.ok(await page.locator('.device-print').isVisible());
    assert.match(await page.locator('.device-print').innerText(),/新电脑/);
    await page.emulateMedia({media:'screen'});
    await change(page,'主机',12000);
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),108);
    await change(page,'',15000);
    await page.locator('#theme-toggle').tap();
    await page.locator('[data-set-theme="forest"]').tap();
    await page.waitForSelector('html[data-theme=forest]');
    await capture(page,edition+'-forest');
    await page.reload();
    await home(page);
    assert.equal(await page.locator('html').getAttribute('data-theme'),'forest','remember the last theme across a real reload');
    await page.locator('#home-words').scrollIntoViewIfNeeded();
    // The first li may be a zero-height spacer for virtual scrolling.
    await page.waitForSelector('#home-words [data-word-role="ranking"] [data-word]');
    assert.equal(await page.locator('#home-words [data-word-role="limit"]').inputValue(),'120');
    assert.equal(requests.some(s=>s.startsWith('/api/words/refresh')), true);
    await page.locator('#home-words').scrollIntoViewIfNeeded();
    await capture(page,edition+'-words');
    // A failed segmentation with an empty snapshot must not read like a day
    // without input, even when the terms array stays empty during polling.
    const cloud=page.locator('#home-words [data-word-role="plot"]');
    let failing=true;
    await page.route(/\/api\/words\/\d{4}-\d{2}-\d{2}(\/7)?(\?|$)/,async route=>{
      const path=new URL(route.request().url()).pathname;
      if(!failing) return route.fallback();
      const [,,,day,period='day']=path.split('/');
      return route.fulfill({json:{day,period,meta:{status:'ok'},
        terms:[],failed:true,segmentationFailed:true,collecting:false}});
    });
    const refresh=async()=>{
      const posted=page.waitForRequest(r=>r.method()==='POST' && r.url().includes('/api/words/refresh'));
      await page.locator('#refresh-data:not(:disabled)').evaluate(button=>button.click());
      await posted;
    };
    await refresh();
    await page.locator('#home-words [data-word-role="status"]').filter({hasText:/分词失败.*上次词频/}).waitFor();
    assert.ok(await page.locator('#home-words [data-word-role="ranking"] [data-word]').count());
    await page.locator('#home-words [data-word-range="7"]').tap();
    await cloud.getByText(/分词失败/).waitFor();
    await page.locator('#home-words [data-word-range="day"]').tap();
    await cloud.getByText(/分词失败/).waitFor();
    assert.doesNotMatch(await page.locator('#home-words').innerText(),/还没有词频记录/);
    await capture(page,edition+'-word-error');
    failing=false;
    await refresh();
    await page.waitForSelector('#home-words [data-word-role="ranking"] [data-word]');
    let selected=[];
    await page.route(/\/api\/words\/dictionaries(\?|$)/, async route=>{
      if(route.request().method()==='POST'){
        selected=route.request().postDataJSON();
        return route.fulfill({json:{ok:true}});
      }
      const items=['河流','山川'].map((name,i)=>({id:String(i),name,checked:selected.includes(String(i))}));
      await route.fulfill({json:{items,missing:0,unavailable:false}});
    });
    let filterUnavailable=false;
    const sampleWords=target=>target.route(/\/api\/words\/\d{4}-\d{2}-\d{2}(\?|$)/, async route=>{
      const day=new URL(route.request().url()).pathname.split('/')[3];
      if(filterUnavailable) return route.fulfill({json:{day,period:'day',meta:{status:'ok'},terms:[],filterUnavailable:true}});
      await route.fulfill({json:{day,period:'day',meta:{status:'ok'},filterCount:selected.length,
        terms:[['江河',7],['高山',6],['花朵',3]].filter((_,i)=>!selected.includes(String(i))),failed:false,collecting:false}});
    });
    await sampleWords(page);
    await refresh();
    const picker=page.locator('#home-words [data-word-role="filter-dialog"]');
    const choose=page.locator('#home-words [data-word-role="dictionary"]');
    const apply=picker.getByRole('button',{name:'应用'});
    const wordRows=page.locator('#home-words [data-word-role="ranking"] [data-word]');
    await wordRows.nth(2).waitFor();

    filterUnavailable=true;
    await refresh();
    await page.locator('#home-words [data-word-role="status"]').filter({hasText:/已选词库不可用/}).waitFor();
    assert.equal(await wordRows.count(),0);
    filterUnavailable=false;
    await page.locator('#home-words [data-word-range="day"]').tap();
    await wordRows.nth(2).waitFor();
    console.log('PASS hidden words recover by retrying the current period');

    // Load the same day in another tab, then take its cloud out of view.
    // A filter change must discard even previously painted, hidden words.
    const peer=await page.context().newPage();
    peer.setDefaultTimeout(16000);
    peer.on('pageerror',e=>errors.push(e.message));
    await sampleWords(peer);
    await peer.goto(url+'/');
    const other=peer.locator('#home-words');
    const otherWords=other.locator('[data-word-role="ranking"] [data-word]');
    await other.scrollIntoViewIfNeeded();
    await other.locator('[data-word-role="plot"] [data-word="江河"]').waitFor();
    await otherWords.nth(2).waitFor();
    await other.evaluate(node=>node.style.display='none');
    await other.waitFor({state:'hidden'});
    await page.bringToFront();
    await choose.click();
    await picker.getByLabel('河流').check();
    await picker.getByLabel('山川').check();
    await capture(page,edition+'-word-groups');
    await apply.click();
    await choose.filter({hasText:'（2）'}).waitFor();
    await wordRows.filter({hasText:'花朵'}).waitFor();
    assert.equal(await wordRows.count(),1);
    await other.locator('[data-word="江河"], [data-word="高山"]').first().waitFor({state:'detached'});
    assert.doesNotMatch(await other.textContent(),/江河|高山/);
    await other.evaluate(node=>node.style.removeProperty('display'));
    await peer.bringToFront();
    await other.scrollIntoViewIfNeeded();
    await otherWords.filter({hasText:'花朵'}).waitFor();
    assert.equal(await otherWords.count(),1);
    await other.locator('[data-word-role="dictionary"]').filter({hasText:'（2）'}).waitFor();
    await page.bringToFront();
    await choose.click();
    await picker.getByLabel('山川').uncheck();
    await apply.click();
    await wordRows.nth(1).waitFor();
    assert.match(await wordRows.first().innerText(),/高山/);
    assert.equal(await wordRows.count(),2);
    await peer.bringToFront();
    await otherWords.filter({hasText:'高山'}).waitFor();
    assert.equal(await otherWords.count(),2);
    assert.doesNotMatch(await other.textContent(),/江河/);
    await peer.close();
    console.log('PASS word filters clear hidden plots and refresh an open sibling tab');
    await page.bringToFront();
    await choose.click();
    await picker.getByLabel('河流').uncheck();
    await apply.click();
    await wordRows.nth(2).waitFor();
    assert.equal(await wordRows.count(),3);
    assert.ok(requests.some(s=>s.includes('/api/activity/source/keystats?device='+id('新电脑'))));
    assert.equal(await page.evaluate(()=>document.documentElement.dataset.keyboard),'standard108');
    console.log('PASS',edition,'dual keyboard, readouts, score, print, word history, device intervals',JSON.stringify(metrics.performance));
  } catch(e) {await dump(page,'interaction');throw e;} finally {await test.close();}
}

async function localOnly() {
  assert.ok(!info.otherThrough);
  assert.ok(info.devices.some(d=>d.origin==='history'));
  const trial=await open(1200,800,1);
  const {page}=trial;
  try {
    const hidden=async()=>{
      await page.waitForFunction(()=>document.querySelector('#device-kind')?.options.length &&
        document.querySelector('#collection-state')?.textContent!=='正在同步统计…');
      assert.ok(await page.locator('#device-strip').isHidden());
      assert.ok(await page.locator('#device-panel').isHidden());
    };
    await hidden();
    await page.waitForSelector('#ov-heatmap :is([data-key="Space"],[data-key="SpaceCombined"])',{state:'attached'});
    assert.equal(await page.locator('html').getAttribute('data-keyboard'),'standard108');
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),108);
    assert.equal(await page.locator('[data-layout-choice="custom"]').count(),0);
    await capture(page,'desktop-local');
    await page.emulateMedia({media:'print'});
    assert.ok(await page.locator('#device-strip').isHidden());
    await page.emulateMedia({media:'screen'});
    await page.goto(url+'/?device='+info.local);
    await page.waitForSelector('#device-filter:visible');
    assert.equal(await page.inputValue('#device-filter'),info.local);
    await Promise.all([page.waitForURL(u=>!u.searchParams.has('device')),page.selectOption('#device-filter','')]);
    await hidden();
    await page.goto(url+'/saved');
    assert.equal(await page.locator('.device-strip').count(),0);
    assert.ok(await page.locator('#ov-heatmap .kb-key').count());
    console.log('PASS Desktop history only, print, scoped return and saved page');
  } finally { await trial.close(); }
}
async function imported() {
  const trial = await open(1200,800,1);
  const {page} = trial;
  try {
    await page.waitForSelector('#ov-heatmap :is([data-key="Space"],[data-key="SpaceCombined"])',{state:'attached'});
    assert.equal(await page.locator('html').getAttribute('data-keyboard'),'custom');
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),83);
    await page.locator('#ov-heatmap [data-layout-choice="standard108"]').click();
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),108);
    await page.locator('#ov-heatmap [data-layout-choice="custom"]').click();
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),83);
    await page.goto(url+'/saved');
    assert.equal(await page.locator('#ov-heatmap .kb-key').count(),83);
    assert.doesNotMatch(await page.content(), /synthetic-change|"keyboardAllocation"\s*:/);
    console.log('PASS explicit keyboard import and saved view');
  } finally { await trial.close(); }
}
async function nonlocal() {
  const trial=await open(1200,800,1);
  const {page,requests}=trial;
  try {
    for (const [kind,field,label,period] of [['sound','snd-status','仅限本机',10],['monitor','mon-status','仅本机记录',16]]) {
      const path='/api/activity/'+kind+'?';
      const prior=new Date(Date.parse(date+'T00:00:00Z')-86400000).toISOString().slice(0,10);
      await page.goto(url+'/?device='+id('新电脑')+'&on='+prior+'#'+kind+'-overview');
      await page.waitForFunction(([k,title])=>document.getElementById(k)?.textContent===title,[field,label]);
      await page.waitForTimeout(300);
      const hits=()=>requests.filter(q=>q.startsWith(path)).length;
      const before=hits();
      assert.ok(before>0);
      await page.waitForTimeout(period*1000+500);
      assert.equal(hits(),before,'remote '+kind+' must not poll');
      await page.selectOption('#device-filter',id('主机'));
      await page.waitForFunction(([k,title])=>document.getElementById(k)?.textContent
        && document.getElementById(k).textContent!==title,[field,label]);
      if(kind==='sound') await page.waitForFunction(day=>document.getElementById('snd-date')?.value===day,prior);
      else await page.waitForSelector('#mon-grid:not([hidden])');
      assert.ok(hits()>before);
    }
    console.log('PASS remote devices stop monitor and sound refresh until a local device is selected');
  } finally {await trial.close();}
}
async function combined() {
  await exercise(true);
  await exercise(true);
  await exercise();
  for (const [w,h,scale] of [[1280,800,1],[1152,720,1.25],[1024,720,1.5]]) {
    await viewport(w,h,scale);
  }
  await nonlocal();
  const saved=await open(1200,800,1,{static:true});
  assert.equal(await saved.page.locator('#ov-heatmap .kb-key').count(),108);
  assert.match(await saved.page.locator('.device-strip').first().textContent(),/新电脑/);
  await saved.close();
  const failed=await open(1200,800,1,{unavailable:true,theme:'light'});
  await home(failed.page);
  await failed.page.locator('#device-open').tap();
  await failed.page.waitForFunction(()=>document.querySelector('#device-result')?.textContent?.includes('暂时无法'));
  await failed.page.locator('#device-close').tap();
  await failed.page.locator('#ov-keyboard-open').tap();
  await failed.page.waitForSelector('#panel-keyboard:visible');
  await failed.close();
  console.log('PASS',edition,'unavailable services, saved page,',metrics.viewports.length,'scaled views',metrics.browsers);
}
try {
  await launch(chrome,'Chrome');
  if(values.imported) await imported();
  else if(values.localOnly) await localOnly();
  else await combined();
  assert.deepEqual(errors,[]);
} finally {
  save();
  await browser?.close();
  shell.close();
}
