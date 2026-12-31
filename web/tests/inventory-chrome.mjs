import { chromium } from 'playwright-core';
import { existsSync,readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import assert from 'node:assert/strict';
import { start } from './server.mjs';

assert(process.argv[2]);
const {url,dir}=await start(process.argv[2]);
console.log(dir);
const executablePath=[process.env.ProgramFiles,process.env['ProgramFiles(x86)'],process.env.LOCALAPPDATA]
  .filter(Boolean).map(root=>resolve(root,'Google/Chrome/Application/chrome.exe')).find(existsSync);
const browser=await chromium.launch({headless:true,executablePath,args:['--disable-background-networking','--disable-webgl']});
try{
  const page=await browser.newPage({viewport:{width:1440,height:1080},locale:'zh-CN',reducedMotion:'reduce'});
  const errors=[];
  let count=0, clipReads=0;
  page.on('pageerror',e=>{errors.push(e.message);console.log(e.message)});
  page.setDefaultTimeout(10000);
  await page.route('**/*',handler=>{
    const r=new URL(handler.request().url());
    if(r.origin!==url)return handler.abort();
    if(r.pathname==='/api/activity/clipboard'){
      assert.equal(r.searchParams.get('start'),r.searchParams.get('end'));
      clipReads++;
    }
    if(r.pathname==='/api/activity/inventory' && !r.searchParams.has('section'))count++;
    return handler.continue();
  });
  await page.goto(url+'/');
  await page.waitForSelector('#store-monitor',{state:'attached'});
  await page.waitForTimeout(450);
  assert.equal(count,0);
  assert.equal(clipReads,0);
  await page.click('#nav-toggle');
  await page.click('[data-nav-section="activity-storage"]');
  await page.waitForSelector('.inv-breakdown[open]');
  await page.waitForSelector('#store-sound[data-status]');
  assert.equal(await page.locator('#current-section').innerText(),'数据展示');
  assert.equal(await page.locator('.store-source-card:visible').count(),7);
  assert.equal(await page.locator('.store-source-card a').count(),7);
  assert.match(await page.locator('#store-summary').innerText(),/7 类数据来源 · 6 类自动采集或同步 · 1 类手动录入/);
  assert.match(await page.locator('#store-sound').innerText(),/已保存 8 段发声/);
  assert.match(await page.locator('#store-sound-rule').innerText(),/10 秒.*30 秒/);
  await page.waitForSelector('#store-clipboard[data-status=empty], #store-clipboard[data-status=ok]');
  assert.match(await page.locator('#store-clipboard-today').innerText(),/今日复制 [0-9,]+ 次 · 粘贴 [0-9,]+ 次/);
  assert.equal(await page.locator('#store-clipboard a').getAttribute('href'),'#clipboard-overview');
  const sources=await page.locator('.store-source-card a').allTextContents();
  assert.deepEqual(sources.map(s=>s.replace(/ ↗$/, '')),[
    '键迹 · SpaceInput','键控 · SpaceKeys','清风输入法','混音 · SpaceSound','机况 · SpaceMonitor','写作软件','剪藏 · SpaceClip'
  ]);
  for (const [id, name] of Object.entries({keyboard:'SpaceInput',space:'SpaceKeys',monitor:'SpaceMonitor',sound:'SpaceSound'})) {
    assert((await page.locator('#panel-'+id+' .page-identity').first().textContent()).includes(name));
  }
  assert.equal((await page.locator('#panel-space .source-label').textContent()).trim(),'键控 · SpaceKeys');
  const storage=await page.locator('#store-inventory').innerText();
  assert(storage.includes('剪藏历史（含固定位置） 0 版'));
  assert(!storage.includes('独立位置 0 版'));
  for (const label of ['数据管理 · SpaceData','SpaceData.db','SpaceData.Words.db','剪藏 · 含文匣','便笺 · 1 篇','17 B','个人设置','个人版本库']) assert(storage.includes(label));
  assert.equal(count,1);
  await page.waitForTimeout(350);
  await page.screenshot({path:resolve(dir,'source-view.png')});
  const heading = await page.locator('#store-heading').boundingBox();
  assert(heading.y >= 42 && heading.y < 185, JSON.stringify(heading));
  await page.click('.inv-row[data-group=sound]');
  const inv=page.locator('#store-inventory');
  await page.waitForSelector('.inv-detail tbody');
  assert.equal(await inv.locator('tbody tr').count(),5);
  assert.match(await inv.innerText(),/写作截图保留 0 张/);
  await page.click('.inv-growth > summary');
  assert.match(await inv.innerText(),/暂无快照/);
  await inv.screenshot({path:resolve(dir,'wide.png')});
  for(const ext of ['CSV','JSON']){
    const [file]=await Promise.all([page.waitForEvent('download'),page.getByText('导出 '+ext,{exact:true}).click()]);
    const data=readFileSync(await file.path(),'utf8');
    if(ext==='CSV')assert.match(data,/"'=2\+2"/);
    else assert.equal(JSON.parse(data).length,8);
  }
  await page.click('.inv-row[data-group=writing]');
  await page.waitForSelector('.inv-detail table[aria-label="写作记录预览"]');
  assert(!(await inv.innerText()).includes('PRIVATE_TEST_NOTE'));
  await page.setViewportSize({width:390,height:850});
  await inv.screenshot({path:resolve(dir,'mobile.png')});
  assert(await inv.evaluate(n=>n.scrollWidth<=n.clientWidth+1));
  assert(await page.locator('#activity-storage').evaluate(n=>n.scrollWidth<=n.clientWidth+1));
  await page.locator('#activity-storage').evaluate(n=>n.scrollIntoView());
  await page.screenshot({path:resolve(dir,'source-mobile.png')});
  assert.equal(count,1);
  assert.equal(clipReads,1);
  await page.click('#store-sound a');
  await page.waitForSelector('#panel-sound:not([hidden])');
  await page.route('**/api/activity/sound?archive=0',handler=>handler.fulfill({json:{
    local:true,info:{status:'paused'},sampleSeconds:10,mergeSeconds:30}}));
  await page.goBack();
  await page.waitForFunction(()=>document.getElementById('store-sound-state').textContent==='已暂停');
  assert.equal(await page.locator('.store-source-card:visible').count(),7);
  await page.route('**/api/activity/{sound,monitor,inventory}*',h=>h.fulfill({json:{local:false}}));
  await page.reload();
  await page.waitForFunction(()=>document.querySelector('#store-summary').textContent.includes('5 类数据来源'));
  assert.equal(await page.locator('.store-source-card:visible').count(),5);
  assert.equal(await page.locator('#store-inventory:visible').count(),0);
  await page.locator('.store-source-card[data-source=writing] a').click();
  await page.waitForSelector('#wr-lifetime:visible');
  assert.match(await page.locator('#wr-lifetime').innerText(),/加入写作平台/);
  for(const id of ['wr-total-words-note','wr-highest-note']){
    assert.match(await page.locator('#'+id).innerText(),/历史汇总/);
  }
  await page.setViewportSize({width:1440,height:1080});
  await page.locator('#writing-overview').scrollIntoViewIfNeeded();
  await page.locator('#writing-overview').screenshot({path:resolve(dir,'writing-source.png')});
  assert.deepEqual(errors,[]);
  console.log('PASS sources, lazy load, preview, trend, CSV, JSON, mobile');
}finally{await browser.close()}
