'use strict';
const {chromium}=require('../../web/node_modules/playwright-core');
const {pathToFileURL,fileURLToPath}=require('node:url');
const fs=require('node:fs');
const assert=require('node:assert/strict');
const path=require('node:path');
const dir=path.resolve(__dirname, '../../.artifacts/guide');
const doc=pathToFileURL(process.argv[2] || path.join(dir, 'SpaceTome-工作原理.html')).href;
const chrome=[process.env.ProgramFiles, process.env['ProgramFiles(x86)'], process.env.LOCALAPPDATA]
  .filter(Boolean).map(base=>path.join(base,'Google/Chrome/Application/chrome.exe')).find(p=>fs.existsSync(p));
const executablePath=process.env.CHROME_PATH || chrome;
const {kind,before,after}=require('./example.json');
assert.equal(kind,'synthetic');
for (const [field,values] of Object.entries(after)) {
 const extra=['TotalMs','SpaceMonitor','BackgroundMs'].includes(field)?20:0;
 const trace=field==='backgroundKCyclesPer2s';
 assert.deepEqual(before[field],values.map((v,i)=>v+(trace&&i%15===1?30000:extra)),field);
}
const source=[before,after];
const out=name=>path.join(dir, 'screens', name);
fs.mkdirSync(out(''), {recursive:true});
const errors=[],external=[];
const snap=(page,file)=>page.screenshot({path:out(file+'.png')});
(async()=>{
const browser = await chromium.launch({executablePath, headless:true,args:['--disable-background-networking','--no-first-run','--no-default-browser-check','--disable-extensions','--disable-sync','--disable-component-update','--disable-default-apps','--disable-breakpad']});
try{
 const ctx=await browser.newContext({viewport:{width:1440,height:1000},deviceScaleFactor:1,offline:true,locale:'zh-CN',serviceWorkers:'block'});
 const page=await ctx.newPage();
 page.on('pageerror', e=>errors.push(e.message));
 page.on('request',r=>{if(!r.url().startsWith('file:')&&!r.url().startsWith('data:'))external.push(r.url())});
 page.on('console',m=>{if(m.type()==='error')errors.push(m.text())});
 await page.goto(doc); await page.evaluate(()=>document.fonts.ready);
 const loc=s=>page.locator(s);
 const click=s=>loc(s).click({timeout:3000});
 const content=s=>loc(s).textContent();
 const visible=s=>loc(s).isVisible();
 const count=s=>loc(s).count();
 await snap(page,'desk');
 await loc('#flow').screenshot({path:out('flow.png')});
 await loc('#timers .t0').screenshot({path:out('service.png')});
 assert.equal(await count('section'),9);
 assert.equal(await count('.tbl'),14);
 assert.equal(await count('nav a'),9);
 assert.equal(await count('#timers tbody tr'),29);
 assert.equal(await count('.node'),6);
 const links=await page.evaluate(()=>Array.from(document.links, a=>{
   const ref=a.getAttribute('href');
   if(ref.startsWith('#')) {
     if(!document.getElementById(ref.slice(1))) throw Error('Missing anchor '+ref);
     return null;
   }
   return a.href;
 }).filter(Boolean));
 for (const url of links) assert.ok(fs.statSync(fileURLToPath(url)).isFile(),url);
 assert.ok(links.some(url=>url.endsWith('/docs/how-spacetome-works.md')));
 console.log('PASS local links',links.length);
 for (const node of await loc('.node').all()) {
   await node.click();
   assert.equal(await content('#node-note b'),await node.locator('b').textContent());
   assert.equal(await count('.node[aria-pressed=true]'),1);
   assert.equal((await loc('.route span').allTextContents()).join('|'),await node.getAttribute('data-route'));
 }
 await click('[data-kind="db"]');
 assert.match(await content('#node-note span'),/不用等本机网页/);
 await click('[data-kind="host"]');
 for(let i=0;i<4;i++){
   await click('[data-scene="'+i+'"]');
   assert.equal(await visible('.pop'),i===1);
   assert.equal(await visible('.full'),i===2);
   assert.equal(await visible('.win'),i!==3);
 }
 await click('[data-scene="1"]');
 await loc('.scene').screenshot({path:out('scene.png')});
 assert.deepEqual(await page.locator('#idle .bar i').evaluateAll(items=>items.map(e=>parseFloat(e.style.width))),[100,37.5,25,7.5,7.5,2.5,0]);
 assert.match(await content('.trace summary'),/合成示例/);
 assert.match(await content('.usage summary'),/合成示例/);
 await click('.trace summary');
 const traceData=source.map(sample=>sample.backgroundKCyclesPer2s);
 const bars=await loc('.trace-bars').evaluateAll(ns=>ns.map(n=>Array.from(n.getAttribute('d').matchAll(/M(\d+) 100V([\d.]+)/g),m=>[Number(m[1]),Math.round((100-Number(m[2]))*500)])));
 assert.equal(bars.length,2);
 for(let j=0;j<2;j++){
   assert.equal(bars[j].length,300);
   assert.deepEqual(bars[j],traceData[j].map((v,i)=>[2*i+1,v]));
 }
 assert.ok(await visible('.trace-view:first-of-type'));
 await loc('.trace').screenshot({path:out('trace-full.png')});
 console.log('PASS 600 simulated two-second intervals');
 await click('.usage summary');
 for (const i of [1,2,3,4,5,6,7,8,9,10,11,0]) {
   await click('[data-usage="'+i+'"]');
   assert.equal(await count('.usage-view:visible'),1);
   assert.equal(await count('.usage-view:visible li'),10);
   assert.equal(await count('.usage-line:visible b'),20);
   assert.ok(await visible('[data-metric="'+i+'"]'));
   const field=['TotalMs','SpaceTome','SpaceData','SpaceMonitor','BackgroundMs','MainMs','SamplerMs','Cursor','InputMs','ButtonProbes','Scans','FrameSubmissions'][i];
   const rounded=Array.from({length:10},(_,minute)=>source.map(s=>s[field][minute]/(i===7||i>=9?1:1000))).flat();
   const chart=await loc('.usage-line:visible b').allTextContents();
   assert.ok(rounded.every((n,m)=>Math.abs(n-Number(chart[m].replaceAll(',','')))<0.000501));
   const widths=await loc('.usage-line:visible i i').evaluateAll(nodes=>nodes.map(e=>parseFloat(e.style.width)));
   assert.ok(widths.every((x,m)=>Math.abs(x-100*rounded[m]/(Math.max(...rounded)||1))<0.0006));
 }
 await click('[data-usage="4"]');
 await loc('.usage').screenshot({path:out('chart-glass.png')});
 await click('[data-usage="0"]');
 await loc('.usage').screenshot({path:out('chart.png')});
 const counter=async()=>count('#timers tbody tr:not([hidden])');
 for(const id of [1,2,3,4,0]){
   await click('[data-filter="'+id+'"]');
   const n=await counter();
   console.log('filter',id,n);
   assert.equal(n,[29,20,6,11,16][id]);
   assert.equal(await count('#timers .cadence:visible'),id===4?16:0);
   assert.equal(await visible('#shortNote'),id===4);
   if(id===4)await loc('#timers .filters').screenshot({path:out('filters.png')});
 }
 await loc('#query').fill('剪藏自动清理');
 assert.equal(await counter(),1);
 assert.equal(await loc('#timers tbody tr:visible').getAttribute('data-bg'),'0');
 assert.match(await content('#timers tbody tr:visible'),/写入/);
 await loc('#query').fill('TranslucentTB');
 assert.equal(await counter(),1);
 assert.ok((await content('#timers tbody tr:visible')).includes('暂停改色'));
 await loc('#query').fill('月报');
 assert.equal(await counter(),1);
 await loc('#query').fill('统计写入检查');
 assert.equal(await counter(),1);
 assert.match(await content('#timers tbody tr:visible'),/300 毫秒/);
 await loc('#query').fill('网页恢复');
 assert.equal(await counter(),1);
 assert.match(await content('#timers tbody tr:visible'),/8 秒/);
 await loc('#query').fill('没有符合的词');
 assert.equal(await counter(),0);assert.ok(await visible('#empty'));
 await loc('#query').fill('');
 await click('#rec');assert.match(await content('#keyout'),/仍在运行|在运行/);
 await click('#act');assert.match(await content('#keyout'),/监听已停止/);
 await click('#rec');assert.match(await content('#keyout'),/只记录/);
 await click('#act');assert.match(await content('#keyout'),/都在工作/);
 for(const mask of [...Array(16).keys(),5]){
   const btns=loc('.sensor-demo button');
   for(let i=0;i<4;i++)if((await btns.nth(i).getAttribute('aria-pressed')==='true')!==Boolean(mask&(1<<i)))await btns.nth(i).click();
   const both=!!(mask&9)||(mask&6)===6;
   const title=both?'读取显卡占用和温度':mask&2?'只读取显卡占用':mask&4?'只读取显卡温度':'停止查询，释放显卡接口';
   assert.equal(await content('#sensorout b'),title);
   assert.equal((await content('#sensorout span')).includes('计入今后'),Boolean(mask&1));
   if(mask===4) await loc('.sensor-demo').screenshot({path:out('demand.png')});
 }
 console.log('All 16 GPU demand combinations passed');
 await click('[data-filter="2"]');
 await page.emulateMedia({media:'print'});
 assert.equal(await count('#timers tbody tr:visible'),29);
 await page.emulateMedia({media:'screen'});
 assert.equal(await counter(),6);
 await click('[data-filter="0"]');
 await page.evaluate(()=>window.scrollTo(0,0));

 for (const w of [1600,1280,1050,971,970,800,681,680,430,390,360,320]) {
   await page.setViewportSize({width:w,height:w<500?844:960});
   await page.evaluate(()=>window.scrollTo(0,0));
   const overflow=await page.evaluate(()=>[document.documentElement.scrollWidth-innerWidth,...[...document.querySelectorAll('main *:not(svg *)')].filter(e=>e.getBoundingClientRect().right>innerWidth+1||e.children.length===0&&e.clientWidth>0&&e.scrollWidth-e.clientWidth>4&&!/^(INPUT|SVG|I)$/.test(e.tagName)).slice(0,3).map(e=>[e.tagName,e.className,e.scrollWidth-e.clientWidth,e.textContent.slice(0,20)])]);
   assert.ok(await loc('.trace-box span').evaluateAll(ns=>ns.length===8&&ns.every((n,i)=>{
      const b=n.getBoundingClientRect(),v=n.parentElement.getBoundingClientRect();
      return b.height<16&&b.left>=0&&b.right<=v.left&&b.width>3;
   })),'trace axis labels '+w);
   if(overflow[0]>0||overflow.length>1)console.log('overflow',w,overflow);
   if([1280,971,681,390].includes(w))await snap(page,'w'+w);
   assert.deepEqual(overflow,[0]);
 }
 await page.setViewportSize({width:390,height:844});
 await loc('.trace').screenshot({path:out('trace-mobile.png')});
 await loc('.usage').screenshot({path:out('chart-mobile.png')});
 await click('.menubtn');assert.ok(await visible('#nav'));await click('nav a[href="#timers"]');
 assert.ok(!(await visible('#nav')));
 await page.waitForFunction(()=>location.hash==='#timers');
 await snap(page,'mobile-filter');
 await click('[data-filter="1"]');
 assert.ok((await counter())>6);
 await click('.menubtn');await page.keyboard.press('Escape');
 assert.ok(!(await visible('#nav')));
 const nojs=await browser.newPage({javaScriptEnabled:false,offline:true,viewport:{width:390,height:844}});
 await nojs.goto(doc);
 assert.equal(await nojs.locator('#timers tbody tr:visible').count(),29);
 assert.ok(await nojs.locator('.base-tree').isVisible());
 assert.equal(await nojs.locator('section:visible').count(),9);
 await nojs.close();
 console.log('errors',errors,'external',external);assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 console.log('OK');
}finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
