// Run against a standalone offline build. Never read or write the desktop clipboard.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { chromium } from 'playwright-core';

const executablePath = ['Google/Chrome/Application/chrome.exe','Microsoft/Edge/Application/msedge.exe']
  .flatMap(file => [process.env.ProgramFiles,process.env['ProgramFiles(x86)'],process.env.LOCALAPPDATA]
    .filter(Boolean).map(root => resolve(root,file))).find(existsSync);
const target = resolve(process.argv[2] || 'dist/'+(process.env.SPACE_EDITION || 'Desktop')+'/color/index.html');
import { testOutput } from './output.mjs';
const folder = resolve(testOutput(), 'screens');
mkdirSync(folder,{recursive:true});
const errors = [];
const browser = await chromium.launch({executablePath,headless:true,args:['--disable-background-networking']});
try {
  const p = await browser.newPage({viewport:{width:1140,height:730}});
  p.setDefaultTimeout(3000);
  p.on('pageerror', e => errors.push(e.message));
  p.on('request', r => { if (!r.url().startsWith('file:')) errors.push(r.url()); });
  await p.addInitScript(() => {
    Object.defineProperty(navigator,'clipboard',{value:{writeText:async text => {window.copied = text;}}});
    document.addEventListener('copy', event => {
      event.preventDefault();
      window.selectionCopy = getSelection().toString();
    });
    const bridge = new EventTarget();
    window.baseStyle = {ui:'文渊黑体 VF',digits:'Segoe UI',body:21,secondary:17,numbers:18,bold:false};
    window.setFonts = style => bridge.dispatchEvent(new MessageEvent('message',{data:'fonts:'+JSON.stringify(style)}));
    let saved = [];
    bridge.postMessage = message => {
      if (message === 'ready') window.setFonts(window.baseStyle);
      if (message === 'ready' || message.startsWith('toggle:')) {
        if (message !== 'ready') {
          const hex = message.slice(7);
          saved = saved.includes(hex) ? saved.filter(h => h !== hex) : [hex,...saved];
        }
        bridge.dispatchEvent(new MessageEvent('message',{data:'favorites:'+saved.join(',')}));
      }
      if (message === 'close') window.closedByEsc = true;
      if (message === 'pick') bridge.dispatchEvent(new MessageEvent('message', {data:'#024acf'}));
    };
    window.chrome ??= {};
    window.chrome.webview = bridge;
  });
  await p.goto(pathToFileURL(target).href + '#BE5279');
  assert.equal(await p.evaluate(() => {
    const before = document.documentElement.style.cssText;
    for (const data of ['theme:{', 'theme:null', 'theme:{"colors":[]}', 'fonts:bad', 'fonts:[]',
      'fonts:{"ui":"bad"}', 'favorites:#123456,purple', 'favorites:#fff']) {
      window.chrome.webview.dispatchEvent(new MessageEvent('message',{data}));
    }
    return before === document.documentElement.style.cssText && document.querySelector('#notice').textContent.includes('无效');
  }),true);
  assert.equal(await p.locator('#hex').inputValue(),'#BE5279');
  await p.goto(pathToFileURL(target).href + '#00F2B1');
  await p.reload();
  const field = id => p.locator('#'+id);
  const hex = () => field('hex').inputValue();
  const input = async (id,value) => {
    await field(id).fill(value);
    await field(id).press('Enter');
  };
  const photo = name => p.screenshot({path:resolve(folder,name+'.png'),fullPage:true});
  assert.deepEqual(errors,[]);
  assert.equal(await hex(),'#00F2B1');
  assert.equal(await field('rgb').inputValue(),'0, 242, 177');
  assert.equal(await p.locator('.IroSlider').count(),2);
  await photo('studio');
  const nav = page => p.locator('[data-page="'+page+'"]').click();
  await field('favorite').click();
  await nav('saved');
  assert.equal(await p.locator('.chip small').textContent(),'#00F2B1');
  await field('favorite').click();
  assert(await field('empty').isVisible());
  await nav('heritage');
  assert.equal(await p.locator('nav #brand, .save, .tile svg').count(),0);
  const count = () => p.locator('.tile').count();
  const book = id => p.locator('[data-book="'+id+'"]').click();
  const tag = name => p.locator('[data-name="'+name+'"]').click();
  const group = name => p.locator('[data-group="'+name+'"]').click();
  assert.equal(await count(),384);
  assert.equal(await p.locator('.band').count(),24);
  assert.equal(await p.locator('#filters button').count(),10);
  await p.mouse.move(1,1);
  await photo('palace');
  const styles = selector => p.locator(selector).first().evaluate(el => {
    const s = getComputedStyle(el);
    return [s.fontFamily.split(',')[0].replaceAll('"',''),s.fontWeight,s.fontSize];
  });
  assert.deepEqual(await styles('.name'),['文渊黑体 VF','400','18.5px']);
  assert.deepEqual(await styles('.chip small'),['Segoe UI','400','13.5px']);
  await p.evaluate(()=>window.setFonts({ui:'Microsoft YaHei UI',digits:'Consolas',body:22,secondary:19,numbers:32,bold:true}));
  for (const selector of ['.name','#query','#books button','nav button','.row label'])
    assert.deepEqual((await styles(selector)).slice(0,2),['Microsoft YaHei UI','700'],selector);
  for (const selector of ['#current','.chip small','.row input','.caption output'])
    assert.deepEqual(await styles(selector),['Consolas','700','17px'],selector);
  for (const selector of ['#sample','#books','#current','.name'])
    assert(await p.locator(selector).first().evaluate(el=>el.scrollWidth<=el.clientWidth+1),selector);
  await p.evaluate(()=>window.setFonts({...window.baseStyle,body:30,secondary:26,numbers:32,bold:true}));
  assert.equal((await styles('#query'))[2],'20px');
  for (const selector of ['#sample','#books','#current','.name','#query'])
    assert(await p.locator(selector).first().evaluate(el=>el.scrollWidth<=el.clientWidth+1 && el.scrollHeight<=el.clientHeight+1),selector);
  assert.equal(await hex(),'#00F2B1');
  assert.deepEqual(await p.locator('.tile:has(.name)').evaluateAll(tiles=>tiles.flatMap(tile=>{
    const r = tile.getBoundingClientRect();
    const name = tile.querySelector('.name').getBoundingClientRect();
    const number = tile.querySelector('small').getBoundingClientRect();
    return name.bottom <= number.top && name.right < r.right && number.bottom <= r.bottom ? [] : [tile.textContent];
  })),[]);
  console.log('PASS large typography at 30/26 preserves color, search and library');
  await p.evaluate(()=>window.setFonts(window.baseStyle));
  assert.deepEqual(await styles('#query'),['文渊黑体 VF','400','16.5px']);
  assert.equal(await hex(),'#00F2B1');
  await tag('黄');
  assert(await count()>0 && await count()<384);
  await tag('黄');
  assert.equal(await count(),384);
  for (const el of await p.locator('.blocks').all()) {
    assert.equal(await el.locator('.tile').count(),16);
    assert(await el.evaluate(node=>node.scrollHeight===node.clientHeight && node.scrollWidth===node.clientWidth));
  }
  const name = p.locator('.name').first();
  const r = await name.boundingBox();
  await p.mouse.move(r.x+1,r.y+r.height/2);
  await p.mouse.down();
  await p.mouse.move(r.x+r.width-1,r.y+r.height/2,{steps:10});
  await p.mouse.up();
  assert.equal(await p.evaluate(()=>getSelection().toString()),'黄白游');
  await p.keyboard.press('Control+c');
  assert.equal(await p.evaluate(()=>window.selectionCopy),'黄白游');
  await name.dblclick();
  assert.equal(await p.evaluate(()=>getSelection().toString()),'黄白游');
  await p.waitForTimeout(550);
  assert.equal(await p.evaluate(()=>window.copied),undefined);
  assert(await field('library').isVisible());
  await name.click({button:'right'});
  assert.equal(await p.evaluate(()=>window.copied),'黄白游');
  await book('classic');
  await p.mouse.move(1,1);
  await photo('traditional');
  await group('红');
  assert.equal(await count(),28);
  await group('红');
  assert.equal(await count(),161);
  await book('palace');
  await group('立春');
  assert.equal(await count(),16);
  assert(await p.locator('#list').evaluate(el=>el.scrollHeight<=el.clientHeight+1));
  await photo('spring');
  const chip = p.locator('.chip').first();
  await chip.click();
  await p.waitForFunction(()=>window.copied==='#FFF799');
  assert.equal(await count(),16);
  assert.equal(await hex(),'#00F2B1');
  await p.locator('.chip').nth(1).dblclick();
  await p.waitForTimeout(550);
  assert.equal(await p.evaluate(()=>window.copied),'#FFF799');
  assert.equal(await hex(),'#FFEE6F');
  const cdp = await p.context().newCDPSession(p);
  async function side(button) {
    const buttons = button==='back' ? 8 : 16;
    for(const type of ['mousePressed','mouseReleased']){
      await cdp.send('Input.dispatchMouseEvent',{type,x:420,y:340,button,buttons:type==='mousePressed'?buttons:0,clickCount:1});
    }
    await p.waitForTimeout(160);
  }
  await side('back');
  assert.equal(await hex(),'#FFEE6F');
  assert(await field('library').isVisible());
  assert.equal(await count(),16);
  await side('forward');
  assert(await field('edit').isVisible());
  await field('back').click();
  assert.equal(await hex(),'#00F2B1');
  await side('back');
  await group('立春');
  assert.equal(await count(),384);
  await book('japan');
  assert.equal(await count(),250);
  await p.mouse.move(1,1);
  await photo('nippon');
  assert(await p.locator('.name').evaluateAll(labels=>labels.every(label=>{
    const r=label.getBoundingClientRect();
    const tile=label.parentElement.getBoundingClientRect();
    return r.right<=tile.right && r.bottom<=label.previousElementSibling.querySelector('small').getBoundingClientRect().bottom-12;
  })));
  assert(await p.locator('.chip').evaluateAll(cards=>cards.every(c=>c.scrollWidth<=c.clientWidth+1)));
  await tag('蓝');
  const blues = await count();
  assert(blues>0 && blues<250);
  await tag('蓝');
  assert.equal(await count(),250);
  await field('list').evaluate(el=>{el.scrollTop = 800;});
  const scroll = await field('list').evaluate(el=>el.scrollTop);
  await nav('saved');
  await side('back');
  assert(scroll>0 && Math.abs(await field('list').evaluate(el=>el.scrollTop)-scroll)<1);
  await field('query').fill('TOKI');
  assert.equal(await chip.locator('small').textContent(),'#EEA9A9');
  await side('back');
  assert.equal(await count(),384);
  await side('forward');
  assert.equal(await field('query').inputValue(),'TOKI');
  await field('query').press('Escape');
  assert(await p.evaluate(()=>window.closedByEsc));
  await p.evaluate(()=>{window.closedByEsc=false;});
  await book('classic');
  await field('query').fill('粉红');
  await p.locator('.chip').dblclick();
  await field('favorite').click();
  await nav('saved');
  await p.locator('.chip').click();
  assert.equal(await hex(),'#FFB3A7');
  assert.equal(await field('color-name').textContent(),'粉红');
  await field('back').click();
  assert.equal(await hex(),'#00F2B1');
  await nav('heritage');
  await field('sample').click();
  assert(await field('edit').isVisible());
  await field('back').click();
  for (const [w,h] of [[1140,730],[1095,701],[912,584],[911,583],[820,525],[760,487],[1030,660],[640,410]]) {
    await p.setViewportSize({width:w,height:h});
    await p.waitForTimeout(70);
    const [x,y] = await p.evaluate(()=>[document.documentElement.scrollWidth,document.documentElement.scrollHeight]);
    console.log('viewport',w,h,'content',x,y);
    assert(x <= w+1 && y <= h+1);
    const clipped = await p.evaluate(()=>[...document.querySelectorAll('button,input,.caption,.IroWheel,.IroSlider,.values,.adjust')].filter(el=>{
      const r = el.getBoundingClientRect();
      return r.bottom>innerHeight+1 || r.right>innerWidth+1 || (el.matches('.row input') && el.scrollWidth>el.clientWidth+1);
    }).map(el=>el.id||el.className));
    assert.deepEqual(clipped,[]);
    const bar = p.locator('.IroSlider').last();
    const r = await bar.boundingBox();
    await p.mouse.click(r.x+r.width-1,r.y+r.height/2);
    assert.equal(await field('brightness').textContent(),'100%');
    await field('back').click();
  }
  await p.setViewportSize({width:1140,height:730});
  for (const [id,text,expected] of [
    ['hex','#F00','#FF0000'],['rgb','rgb( 0, 255, 0 )','#00FF00'],
    ['hsv','HSB( 0°, 100%, 100% )','#FF0000'],
    ['hsv','240,100%,100%','#0000FF'],['hsl','60°, 100%, 50%','#FFFF00'],
    ['cmyk','0,100,0,0','#FF00FF'],['hsi','0,100%,33.33%','#FF0000'],
    ['lab','100,0,0','#FFFFFF'],['hex','000','#000000'],
  ]) {
    await input(id,text);
    console.log(id, await hex());
    assert.equal(await hex(),expected);
    assert(!await p.locator('.row input').evaluateAll(nodes => nodes.some(i=>/NaN|undefined|Infinity/.test(i.value))));
  }
  await input('rgb','999,0,0');
  assert.equal(await field('rgb').getAttribute('aria-invalid'),'true');
  await field('rgb').press('Escape');
  assert.equal(await p.evaluate(()=>window.closedByEsc),false);
  assert.equal(await field('rgb').inputValue(),'0, 0, 0');
  await field('original').click();
  assert.equal(await hex(),'#00F2B1');
  await p.locator('.IroSlider').first().press('ArrowLeft');
  assert.notEqual(await hex(), '#00F2B1');
  await p.keyboard.press('Control+z');
  assert.equal(await hex(),'#00F2B1');
  await field('prefix').uncheck();
  await nav('heritage');
  await book('classic');
  await p.locator('.chip').first().click();
  await p.waitForFunction(()=>window.copied==='FFB3A7');
  await nav('edit');
  assert.equal(await hex(),'00F2B1');
  for (const row of await p.locator('.row').all()) {
    await row.locator('button').click();
    assert.equal(await p.evaluate(()=>window.copied), await row.locator('input').inputValue());
  }
  await field('prefix').check();
  await p.locator('.chips button').first().click();
  assert.notEqual(await hex(),'#00F2B1');
  await field('back').click();
  assert.equal(await hex(),'#00F2B1');
  await field('next').click();
  await field('sample').click();
  assert.equal(await hex(),'#024ACF');
  for (const widget of await p.locator('.IroWheel,.IroSlider').all()) {
    const before = await hex();
    const r = await widget.boundingBox();
    await p.mouse.move(r.x+r.width*.5,r.y+r.height*.5);
    await p.mouse.down();
    await p.mouse.move(r.x+r.width*.72,r.y+r.height*.5,{steps:7});
    await p.mouse.up();
    assert.notEqual(await hex(),before);
    await field('back').click();
    assert.equal(await hex(),before);
  }
  await photo('studio-edited');
  // Change the frame while the user is in the middle of entering a colour.
  const current = await hex();
  const beforeFrame = await field('current').evaluate(el => el.style.backgroundColor);
  await field('hex').fill('#32');
  for (const [continuous, light, mist, ice] of [[true,true,false,false],[true,false,true,false],[true,false,false,true],[true,false,false,false],[false,false,false,false]]) {
    const state = await p.evaluate(([continuous, light, mist, ice]) => {
      const frame = {dark:light,frosted:!continuous,continuous,mist,ice,motion:1,
        edge:light ? document.createElement('canvas').toDataURL().split(',')[1] : undefined,
        colors:{card:'#dce5ef',paper:'#eff8f1',bar:'#f8f8f2',even:'#e4f4eb',blue:'#12609a',
          shallows:'#c4eada',deep:'#93dacc',accent:'#006a52'}};
      window.chrome.webview.dispatchEvent(new MessageEvent('message',{data:'theme:'+JSON.stringify(frame)}));
      return [document.documentElement.hasAttribute('data-continuous'),
        getComputedStyle(document.querySelector('#mist')).display==='none',
        getComputedStyle(document.querySelector('main')).backgroundImage.includes('rgb(147, 218, 204)'),
        getComputedStyle(document.querySelector('main')).backgroundImage.includes('data:image/png;base64,'),
        document.activeElement.id,document.querySelector('#current').style.backgroundColor];
    }, [continuous, light, mist, ice]);
    assert.deepEqual(state,[continuous, continuous, continuous, light, 'hex',beforeFrame]);
    assert.equal(await hex(),'#32');
    const edgeState = () => p.evaluate(() => {
      const el = document.documentElement;
      const css = getComputedStyle(document.querySelector('main'),'::before');
      return [el.dataset.motion || '',css.animationName,css.animationPlayState,css.pointerEvents];
    });
    if (light) {
      await p.emulateMedia({reducedMotion:'no-preference', forcedColors:'none'});
      assert.deepEqual(await edgeState(),['1','edge-arrive, edge-light','paused','none']);
      const lightAt = await p.evaluate(() => {
        const main = document.querySelector('main');
        const effects = main.getAnimations({subtree:true}).filter(a => a.animationName?.startsWith('edge-'));
        if (effects.length !== 4) throw new Error('Missing edge animation layers');
        return [0, 430, 720, 1900].map(time => {
          for (const a of effects) a.currentTime = time;
          return ['::before','::after'].map(layer => Number(getComputedStyle(main,layer).opacity));
        });
      });
      console.log("EDGE opacity",JSON.stringify(lightAt));
      assert.deepEqual(lightAt[0],[0,0]);
      assert.ok(lightAt[1][0] > .48 && lightAt[1][1] < .2);
      assert.ok(lightAt[2][1] > .48 && lightAt[2][0] < lightAt[2][1]);
      assert.ok(lightAt[3].every(value => value > 0 && value < .2));
      assert.equal(await field('hex').evaluate(e=>document.activeElement === e),true);
      console.log('PASS two fixed edge highlights arrive in order and settle with input intact');
      await p.emulateMedia({reducedMotion:'reduce'});
      assert.equal((await edgeState())[1],'none');
      await p.emulateMedia({reducedMotion:'no-preference'});
      for (const mode of [0,2,1]) {
        await p.evaluate(value=>window.chrome.webview.dispatchEvent(new MessageEvent('message',{data:'motion:'+value})),mode);
        const [level,name] = await edgeState();
        assert.equal(level,mode ? String(mode) : '');
        assert.equal(name,mode ? 'edge-arrive, edge-light' : 'none');
        assert.equal(await hex(),'#32');
      }
      console.log('PASS edge motion, reduced motion, hidden, input pause and restored draft');
    } else if (mist || ice) {
      const name = ice ? 'ice-light' : 'lake-drift';
      assert.deepEqual(await edgeState(),['1',name,'paused','none']);
      const drift = await p.evaluate(name => {
        const main = document.querySelector('main');
        const layers = main.getAnimations({subtree:true}).filter(a => a.animationName === name);
        if (layers.length !== 2) throw new Error('Missing haze or reflection');
        return [0, 640, 1520].map(t => {
          for (const a of layers) a.currentTime = t;
          return ['::before','::after'].map(part => getComputedStyle(main,part)[name === 'ice-light' ? 'opacity' : 'transform']);
        });
      },name);
      for (let i=0;i<2;i++) assert.equal(new Set(drift.map(frame => frame[i])).size,3);
      for (const media of [{reducedMotion:'reduce'},{reducedMotion:'no-preference',forcedColors:'active'}]) {
        await p.emulateMedia(media);
        assert.equal((await edgeState())[1],'none');
      }
      await p.emulateMedia({reducedMotion:'no-preference',forcedColors:'none'});
      for (const mode of [0,2,1]) {
        await p.evaluate(value=>window.chrome.webview.dispatchEvent(new MessageEvent('message',{data:'motion:'+value})),mode);
        assert.equal((await edgeState())[1],mode ? name : 'none');
        assert.equal(await hex(),'#32');
        assert.equal(await field('current').evaluate(el=>el.style.backgroundColor),beforeFrame);
        assert.equal(await field('hex').evaluate(el=>document.activeElement===el),true);
      }
      console.log('PASS',name,'layers, pause, reduced motion, forced colors, hidden, swatch and draft');
    } else assert.equal((await edgeState())[1],'none');
  }
  await field('hex').press('Escape');
  assert.equal(await hex(),current);
  await input('hsv','314, 0%, 0%');
  assert.equal(await hex(),'#000000');
  await input('hsv','314, 100%, 100%');
  assert.equal(await hex(),'#FF00C3');
  await p.locator('#rgb').fill('0, 242, 177');
  await p.locator('#lab').focus();
  assert.equal(await hex(),'#00F2B1');
  await p.locator('#lab').fill('oops');
  await p.locator('#lab').press('Escape');
  assert.equal(await p.evaluate(()=>window.closedByEsc),false);
  await p.keyboard.press('Escape');
  assert.equal(await p.evaluate(()=>window.closedByEsc),true);
  assert.equal(await hex(),'#00F2B1');
  for (const deviceScaleFactor of [1.25,1.5,1.75,2]) {
    const w = Math.min(1140, Math.floor(1366/deviceScaleFactor)-12);
    const h = Math.min(730, Math.floor(720/deviceScaleFactor)-40);
    const dpi = await browser.newPage({deviceScaleFactor,viewport:{width:w,height:h}});
    await dpi.goto(pathToFileURL(target).href+'#236A8E');
    const bounds = await dpi.evaluate(()=>[...document.querySelectorAll('.adjust,.values,.harmony,#sample,.IroSlider,.row input')].map(el=>{
      const r=el.getBoundingClientRect();
      return r.left>=0 && r.top>=0 && r.bottom<=innerHeight+1 && r.right<=innerWidth+1 && (!el.matches('input')||el.scrollWidth<=el.clientWidth+1);
    }));
    assert.equal(bounds.length,13);
    assert(bounds.every(Boolean));
    const r = await dpi.locator('.IroWheel').boundingBox();
    // Mouse events expose integer client coordinates. Hit the nearest pixel.
    await dpi.mouse.click(Math.round(r.x+r.width/2),Math.round(r.y+r.height/2));
    assert(parseFloat(await dpi.locator('#saturation').textContent())<2);
    await dpi.close();
    console.log('PASS scale',deviceScaleFactor,w,h);
  }
  assert.deepEqual(errors,[]);
  console.log('PASS offline editor, seven formats, input validation, clipboard payloads, history, wheel, sliders and palette');
} finally {
  await browser.close();
}
