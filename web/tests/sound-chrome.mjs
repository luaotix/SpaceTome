import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium } from 'playwright-core';
import { start } from './server.mjs';

assert(process.argv[2]);
const {url,dir}=await start(process.argv[2]);
const executablePath=[process.env.ProgramFiles,process.env['ProgramFiles(x86)'],process.env.LOCALAPPDATA]
  .filter(Boolean).map(root=>resolve(root,'Google/Chrome/Application/chrome.exe')).find(existsSync);
const browser=await chromium.launch({headless:true,executablePath,args:['--disable-background-networking']});
try {
  const errors=[];
  let count=0;
  const page=await browser.newPage({viewport:{width:1440,height:1100},locale:'zh-CN'});
  page.setDefaultTimeout(8000);
  await page.route('**/*',route=>{
    const address=new URL(route.request().url());
    if(address.origin!==url)return route.abort();
    if(address.pathname==='/api/activity/sound')count++;
    return route.continue();
  });
  page.on('pageerror',e=>{errors.push(e.message); console.error(e);});
  await page.goto(url+'/?on=2025-02-31#sound-overview');
  await page.waitForSelector('#snd-tracks .snd-row');
  assert.equal(await page.locator('#snd-tracks .snd-row').count(),5);
  assert.equal(await page.locator('#snd-form').isVisible(),false);
  assert(await page.isVisible('#snd-policy'));
  assert.match(await page.innerText('#snd-policy'),/每 10 秒采样一次.*不足 10 秒不记录.*同一应用.*不超过 30 秒.*合并/);
  const started=await page.innerText('#snd-start');
  assert.match(started,/^记录始于 \d{4}年\d+月\d+日 00:54:38$/);
  await page.selectOption('#snd-measure','chars');
  await page.fill('#snd-hour','9');
  assert.match(await page.textContent('#snd-detail'),/打字 140/);
  await page.waitForTimeout(450);
  assert.match(await page.textContent('#panel-sound .jilu-date-trigger'),/年.*月.*日/);
  assert(!(await page.textContent('body')).includes('来源日期重复'));
  console.log(dir);
  await page.screenshot({path:dir+'/sound.png',fullPage:true});
  await page.click('[data-app=chrome]');
  await page.click('.snd-record button:first-of-type');
  await page.waitForFunction(()=>document.querySelectorAll('#snd-tracks .snd-row').length===2);
  assert.equal(await page.innerText('#snd-start'),started);
  const chosen = await page.inputValue('#snd-date');
  assert.ok(chosen);
  await page.goto(url+'/?on='+chosen+'#sound-overview');
  await page.waitForFunction(day=>document.querySelector('#snd-date')?.value===day
    && document.querySelectorAll('#snd-tracks .snd-row').length===2,chosen);
  assert.equal(await page.evaluate(()=>history.state?.observationDay),chosen);
  await page.click('#snd-today');
  await page.waitForFunction(()=>document.querySelectorAll('#snd-tracks .snd-row').length===5);
  assert.equal(await page.innerText('#snd-start'),started);
  await page.click('#snd-edit');
  await page.uncheck('#snd-enabled');
  await page.fill('#snd-ignore','TestApp.exe，testapp');
  await page.click('#snd-form button[type=submit]');
  await page.waitForSelector('#snd-form',{state:'hidden'});
  await page.setViewportSize({width:390,height:850});
  await page.waitForTimeout(300);
  await page.screenshot({path:dir+'/mobile.png',fullPage:true});
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.evaluate(()=>document.querySelector('#tab-home').click());
  await page.waitForSelector('#panel-sound',{state:'hidden'});
  const before=count;
  await page.waitForTimeout(10500);
  assert.equal(count,before);
  assert.deepEqual(errors,[]);
  console.log('PASS sound navigation, hourly comparison, settings, narrow viewport and background polling');
} finally { await browser.close(); }
