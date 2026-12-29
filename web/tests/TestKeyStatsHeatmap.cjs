'use strict';
const deviceProfile = require('../src/shared/device-profile.js');
const keyboardProfile = require('../../docs/examples/alice.json');
const assert = require('node:assert/strict');
const heatmap = require('../src/keyboard/keyboard-heatmap-view.js');
const keyPositions = require('../src/keyboard/key-positions.js');
const obj = value => ({...value});
const checks = [];
function check(name, action) { action(); checks.push(name); }
check('desktop defaults to 108 keys and accepts only an explicitly imported split layout', () => {
  deviceProfile.useDeviceProfile({});
  assert.equal(deviceProfile.defaultLayout(),'standard108');
  assert.equal(heatmap.layouts.custom,undefined);
  assert.equal(keyPositions.mediaForKey('PlayPause'),undefined);
  assert.equal(keyPositions.mediaLabel('Shift+NextTrack'),'Shift+NextTrack');
  assert.deepEqual(obj(keyPositions.positionCounts({PlayPause:3,NextTrack:7,NumEnter:4})),{PlayPause:3,NextTrack:7,NumEnter:4});
  assert.ok(keyPositions.mediaKeys().every(item => !item.chord));
  assert.deepEqual(obj(keyPositions.positionCounts({F13:2,F14:3,Space:7,Backspace:5})), {F13:2,F14:3,SpaceCombined:7,Backspace:5});
  for (const invalid of [{media:[['PlayPause','Right'],['PlayPause','Left']]}, {fittings:{}},
        {keys:keyboardProfile.keys.map(k=>({...k,finger:'unknown'}))}]) {
    deviceProfile.useDeviceProfile({keyboardProfile:{...keyboardProfile,...invalid}});
    assert.equal(deviceProfile.defaultLayout(),'standard108');
  }
  const custom = {...keyboardProfile,media:[['PlayPause','Up']], fittings:null};
  deviceProfile.useDeviceProfile({keyboardProfile:custom});
  assert.deepEqual(obj(keyPositions.positionCounts({PlayPause:3,NextTrack:7})),{Up:3,NextTrack:7});
  deviceProfile.useDeviceProfile({keyboardProfile: {...keyboardProfile,keys:[]}});
  assert.equal(deviceProfile.defaultLayout(),'standard108');
  deviceProfile.useDeviceProfile({keyboardProfile, devices:{local:'here',scope:'other',devices:[{id:'other',edition:'Desktop'}]}});
  assert.equal(deviceProfile.defaultLayout(),'standard108');
  deviceProfile.useDeviceProfile({keyboardProfile, devices:{local:'here',otherThrough:'2025-02-20'}});
  assert.equal(deviceProfile.defaultLayout(),'standard108');
  assert.equal(deviceProfile.mixedKeys(),true);
  assert.equal(heatmap.layouts.custom,undefined);
  assert.equal(keyPositions.mediaForKey('PlayPause'),undefined);
  assert.equal(keyPositions.mediaLabel('Shift+NextTrack'),'Shift+NextTrack');
  assert.deepEqual(obj(keyPositions.positionCounts({PlayPause:3,NextTrack:7,NumEnter:4})),{PlayPause:3,NextTrack:7,NumEnter:4});
  assert.ok(keyPositions.mediaKeys().every(item => !item.chord));
  deviceProfile.useDeviceProfile({keyboardProfile});
  assert.equal(deviceProfile.defaultLayout(),'custom');
  const { document } = require('../Render/linkedom.mjs').parseHTML('<html><body><main></main></body></html>');
  const report = heatmap.render(document.querySelector('main'), {Backspace:12, F13:1, Space:3});
  assert.equal(report.physicalKeys,83);
  assert.equal(document.querySelector('.kb-plate-model').textContent,keyboardProfile.model);
  assert.equal(document.querySelector('[data-key="Backspace"]').dataset.count,'12');
});
check('exhibit selectors follow explicit layouts and drop removed profiles', () => {
  const original = globalThis.Option;
  globalThis.Option = class {
    constructor(label, id) { this.textContent=label; this.value=id; }
  };
  const select = {
    options:[], get length(){return this.options.length;},
    replaceChildren(...items){ this.options=items; },
    set value(id){this.picked=this.options.find(option=>option.value===id);}
  };
  try {
    heatmap.syncLayoutChoices(select,'custom');
    assert.equal(select.picked.textContent,keyboardProfile.name);
    heatmap.syncLayoutChoices(select,'laptop');
    assert.equal(select.picked.value,'laptop');
    deviceProfile.useDeviceProfile({});
    heatmap.syncLayoutChoices(select,'custom');
    assert.equal(select.picked.value,'standard108');
    assert.equal(select.length,2);
    assert.ok(!select.options.some(option=>option.textContent===keyboardProfile.name));
  } finally {
    deviceProfile.useDeviceProfile({keyboardProfile});
    if (original===undefined) delete globalThis.Option;
    else globalThis.Option=original;
  }
});
check('a chord counts its main key without inventing another modifier press', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({LCtrl: 2, 'Ctrl+C': 3, C: 1})), {LCtrl: 2, C: 4});
});
check('numpad plus is not split into an unknown Num key', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({'Num+': 3, 'Ctrl+Num+': 4, 'Ctrl+Shift+Num+': 2})), {'Num+': 9});
});
check('F13 extension remains separate from Space', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({Key124: 11, F13: 2, Space: 8, 'Ctrl+Key124': 3})), {F13: 16, Space: 8});
});
check('left and right Shift keep their own down counts', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({LShift: 2, RShift: 3, 'Shift+A': 4})), {LShift: 2, RShift: 3, A: 4});
});
check('Windows labels with spaces use their existing keycaps and keep their original detail rows', () => {
  const raw={'Caps Lock':2,CapsLock:3,'Left Shift':1,'Right Shift':4,RShift:2};
  for(const id of ['custom','standard108']){
    const counts=keyPositions.positionCounts(raw,id);
    assert.deepEqual(obj(counts),{CapsLock:5,LShift:1,RShift:6});
    const extras=Object.keys(counts).filter(key=>!heatmap.layouts[id].supportedKeys.has(key));
    assert.deepEqual(extras,id==='custom'?['CapsLock']:[]);
  }
  assert.deepEqual(keyPositions.keyBreakdown(raw,'RShift'),[{label:'Right Shift',count:4},{label:'RShift',count:2}]);
});
check('breakdown distinguishes a held modifier from its own down event', () => {
  const raw={Shift: 1, LShift: 2, RShift: 3, 'Shift+A': 4, B: 5};
  assert.deepEqual(keyPositions.keyBreakdown(raw, 'Shift'), [{label: 'Shift', count: 1}]);
  assert.deepEqual(keyPositions.keyBreakdown(raw, 'LShift'), [{label: 'LShift', count: 2}]);
  assert.deepEqual(keyPositions.keyBreakdown(raw, 'A'), [{label: 'Shift+A', count: 4}]);
});
check('unknown event labels are retained including browser and media keys', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({'Ctrl+VolUp': 2, BrowserBack: 3, 'Custom+Key': 4})), {VolumeUp: 2, BrowserBack: 3, 'Custom+Key': 4});
});
check('numpad and main Enter remain distinct', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({Enter: 7, Return: 3, NumEnter: 2, 'Alt+NumEnter': 4})), {Return: 10, NumEnter: 6});
});
check('extended function virtual keys resolve to their Windows names', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({Key133: 2, F22: 3, 'Ctrl+Key135': 4})), {F22: 5, F24: 4});
});
check('unsafe and nonnumeric counts cannot poison intensity or totals', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({A: -2, B: NaN, C: Infinity, D: '5', E: null, F: 0, G: 2})), {G: 2});
  assert.equal(keyPositions.primaryKeyCounts({A: Number.MAX_SAFE_INTEGER, 'Ctrl+A': Number.MAX_SAFE_INTEGER}).A, Number.MAX_SAFE_INTEGER);
});
check('prototype-shaped labels remain ordinary keys', () => {
  const raw=JSON.parse('{"__proto__":4,"constructor":2}');
  assert.equal(keyPositions.primaryKeyCounts(raw).__proto__,4);
  assert.equal(keyPositions.primaryKeyCounts(raw).constructor,2);
});
check('Imported remaps preserve physical positions, split spaces and navigation', () => {
  assert.equal(heatmap.layouts.custom.keys.filter(key=>key.id==='Space').length,1);
  assert.equal(heatmap.layouts.custom.keys.filter(key=>key.id==='F13').length,1);
  assert.equal(heatmap.layouts.custom.keys.filter(key=>key.id==='B').length,1);
  assert.equal(heatmap.layouts.custom.keys.filter(key=>key.id==='LShift').length,1);
  assert.equal(heatmap.layouts.custom.keys.filter(key=>key.id==='RShift').length,1);
  assert.deepEqual([...heatmap.sharedKeys],[]);
  const key=id=>heatmap.layouts.custom.keys.find(k=>k.id===id);
  assert.equal(key('LCtrl').row,3);assert.equal(key('BackspaceLeft').row,5);
  assert.equal(key('BackspaceUpper').row,2);assert.equal(key('\\').row,1);
  const rightB=key('BackspaceRightB');
  assert.ok(rightB.x>key('B').x);
  assert.equal(rightB.label,'B');assert.equal(rightB.side,'⌫ tap');
  for(const [id,corner] of [['BackspaceLeft','F15'],['BackspaceUpper','F14']]){
    assert.equal(key(id).label,'Backspace');assert.equal(key(id).side,corner);
  }
  assert.equal(key('Space').label,'左空格');assert.equal(key('Space').side,'');
  assert.equal(key('F13').label,'右空格');assert.equal(key('F13').side,'F13');
  assert.equal(heatmap.layouts.custom.keys.some(k=>k.id==='CapsLock'||k.id==='Backspace'),false);
  for(const id of ['Home','PageUp','PageDown','Left','Right','Up','Down']) assert.ok(heatmap.layouts.custom.supportedKeys.has(id));
  assert.equal(heatmap.layouts.custom.keys.some(key=>key.id.startsWith('Num')),false);
  assert.ok(heatmap.layouts.custom.keys.every(key=>Number.isFinite(key.x)&&Number.isFinite(key.y)&&key.width>0&&key.height>0));
});
check('Escape and backtick follow the Alice swap and the standard 108 rows', () => {
  const grave='`',events={Esc:7,[grave]:2,['Ctrl+'+grave]:1};
  for(const [layoutId,top,lower] of [['custom',grave,'Esc'],['standard108','Esc',grave]]){
    const {keys}=heatmap.layouts[layoutId],a=keys.find(k=>k.id===top),b=keys.find(k=>k.id===lower);
    assert.equal(a.row,0);assert.equal(b.row,1);assert.equal(a.x,b.x);
    const counts=keyPositions.positionCounts(events,layoutId);
    assert.equal(counts[grave],3);assert.equal(counts.Esc,7);
    assert.equal(keyPositions.positionTotal(events,a.id),top==='Esc'?7:3);
  }
});
check('Alice counts keypad Enter taps at the Fn2 position and keeps both Enter events distinct', () => {
  const bottom=heatmap.layouts.custom.keys.filter(key=>key.row===5).map(key=>key.id);
  const rightSpace=bottom.indexOf('F13');
  assert.deepEqual(bottom.slice(rightSpace,rightSpace+4),['F13','Fn2Tap','Fn','RCtrl']);
  const fn2=heatmap.layouts.custom.keys.find(key=>key.id==='Fn2Tap');
  assert.equal(fn2.label,'Fn2');
  assert.equal(fn2.side,'Num ↵ tap');
  assert.equal(heatmap.layouts.custom.supportedKeys.has('RAlt'),false);
  const events={RMenu:4,Fn:2,FN2:1,'Fn+A':7,Enter:118,'Shift+Enter':40,'Alt+Enter':2,NumEnter:3,'Ctrl+NumEnter':1};
  const alice=keyPositions.positionCounts(events),standard=keyPositions.positionCounts(events,'standard108');
  assert.deepEqual(obj(alice),{RAlt:4,Fn:2,Fn2:1,A:7,Return:160,Fn2Tap:4});
  assert.equal(standard.NumEnter,4);assert.equal(standard.Fn2Tap,undefined);
  assert.deepEqual(keyPositions.keyBreakdown(events,'Fn2Tap'),[{label:'NumEnter',count:3},{label:'Ctrl+NumEnter',count:1}]);
  assert.equal(keyPositions.positionTotal(events,'Fn2Tap'),keyPositions.positionTotal(events,'NumEnter'));
  assert.equal(keyPositions.positionTotal({Fn2:2,Enter:9},'Fn2Tap'),0);
});
check('ANSI full size has 108 separate keycaps, a navigation block and a complete number pad', () => {
  const {keys,bounds,supportedKeys}=heatmap.layouts.standard108;
  assert.equal(keys.length,108);assert.equal(supportedKeys.size,108);
  const key=id=>keys.find(k=>k.id===id);
  for(const id of ['SpaceCombined','Backspace','CapsLock','RAlt','RWin','Apps','Insert','End',
    'PrintScreen','ScrollLock','Pause','PlayPause','VolumeMute','VolumeDown','VolumeUp'])assert.ok(key(id),id);
  for(const id of ['F13','Space','Fn','Fn2','BackspaceRightB'])assert.ok(!key(id),id);
  const keypad=keys.filter(k=>k.id.startsWith('Num'));
  assert.equal(keypad.length,17);assert.equal(key('NumEnter').rows,2);assert.equal(key('Num+').rows,2);
  assert.ok(key('Num0').width>key('Num1').width);assert.ok(key('Num1').x>key('PageDown').x);
  for(const [i,a] of keys.entries()){
    assert.ok(a.x>=0&&a.y>=0&&a.x+a.width<=bounds.width&&a.y+a.height<=bounds.height);
    for(const b of keys.slice(i+1))assert.ok(a.x+a.width<=b.x||b.x+b.width<=a.x||a.y+a.height<=b.y||b.y+b.height<=a.y,`${a.id} overlaps ${b.id}`);
  }
});
check('standard space and Backspace conserve event counts, fractions and the original labels', () => {
  const raw=Object.freeze({Space:7,'Shift+Space':1.5,F13:.25,'Ctrl+Key124':2,Backspace:16,'Alt+Backspace':2,
    '1':5,Num1:8,Enter:6,NumEnter:4,'Ctrl+Num+':1,Fn2:2,VolUp:3,Other:1});
  const alice=keyPositions.positionCounts(raw),standard=keyPositions.positionCounts(raw,'standard108');
  const total=counts=>Object.values(counts).reduce((a,b)=>a+b,0);
  assert.equal(alice.Space,8.5);assert.equal(alice.F13,2.25);
  assert.deepEqual(obj(standard),{SpaceCombined:10.75,Backspace:18,'1':5,Num1:8,Return:6,NumEnter:4,'Num+':1,Fn2:2,VolumeUp:3,Other:1});
  assert.equal(standard.Backspace,alice.Backspace);
  assert.equal(total(standard),total(alice));assert.equal(total(standard),total(raw));
  assert.deepEqual(keyPositions.keyBreakdown(raw,'SpaceCombined'),[
    {label:'Space',count:7},{label:'Ctrl+Key124',count:2},{label:'Shift+Space',count:1.5},{label:'F13',count:.25}
  ]);
  for(const [key,count] of Object.entries(standard))assert.equal(keyPositions.positionTotal(raw,key),count);
  assert.equal(keyPositions.positionTotal({Space:Number.MAX_SAFE_INTEGER,F13:1},'SpaceCombined'),Number.MAX_SAFE_INTEGER);
  assert.deepEqual(obj(keyPositions.positionCounts(null,'standard108')),{});
});
check('heat strength is monotonic and remains finite at zero', () => {
  assert.equal(heatmap.colorForCount(0,0).intensity,0);
  assert.ok(heatmap.colorForCount(2,100).intensity<heatmap.colorForCount(50,100).intensity);
  assert.equal(heatmap.colorForCount(100,100).intensity,1);
});
check('daily mean values retain fractions throughout the heatmap and breakdown', () => {
  assert.deepEqual(obj(keyPositions.primaryKeyCounts({A:.125,'Ctrl+A':.25,Space:1.5})),{A:.375,Space:1.5});
  assert.deepEqual(keyPositions.keyBreakdown({A:.125,'Ctrl+A':.25},'A'),[{label:'Ctrl+A',count:.25},{label:'A',count:.125}]);
});
check('hundreds and thousands have a visibly different log color in both themes', () => {
  const rgb=css=>css.match(/[\d.]+/g).map(Number);
  const luminance=values=>values.map(v=>{v/=255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4}).reduce((s,v,i)=>s+v*[.2126,.7152,.0722][i],0);
  for(const theme of ['light','forest']){
    const low=heatmap.colorForCount(300,6300,'log',theme),high=heatmap.colorForCount(3000,6300,'log',theme);
    assert.ok(luminance(rgb(low.background))-luminance(rgb(high.background))>.2,theme);
    for(const mode of ['linear','log'])for(const count of [0,.125,1,10,100,300,1000,3000,6300]){
      const color=heatmap.colorForCount(count,6300,mode,theme),a=luminance(rgb(color.background)),b=luminance(rgb(color.color));
      assert.ok((Math.max(a,b)+.05)/(Math.min(a,b)+.05)>=4.5,`${theme} ${mode} ${count}`);
    }
  }
});
check('legend ticks share the actual color scale, preserve endpoints and avoid collisions', () => {
  for(const max of [.125,5,6300,75000])for(const mode of ['linear','log']){
    const ticks=heatmap.legendTicks(max,mode);
    assert.deepEqual(ticks[0],{value:0,position:0});assert.deepEqual(ticks.at(-1),{value:max,position:1});
    for(let i=1;i<ticks.length;i++){
      assert.ok(ticks[i].value>ticks[i-1].value);
      assert.ok(ticks[i].position-ticks[i-1].position>=.16);
      assert.equal(ticks[i].position,heatmap.colorForCount(ticks[i].value,max,mode).intensity);
    }
  }
});
check('unknown Backspace positions stay separate even for fractional daily means', () => {
  for (const count of [0,.125,1,108,1000001]) {
    const raw = {Backspace:count,BackspaceUpper:7};
    const split = keyPositions.positionCounts(raw);
    assert.equal(split.Backspace || 0,count);
    assert.equal(split.BackspaceUpper,7);
    assert.equal(keyPositions.positionTotal(raw,'BackspaceUpper'),7);
    assert.equal(keyPositions.positionTotal(raw,'Backspace','standard108'),count+7);
    assert.equal(keyPositions.positionInfo('BackspaceUpper').estimated,false);
  }
  assert.deepEqual(keyPositions.keyBreakdown(null,'BackspaceLeft'),[]);
});
check('knob aliases unify real media records without merging their three functions', () => {
  assert.deepEqual(obj(keyPositions.positionCounts({Key175:2,VolUp:3,VolumeUp:4,Key174:5,VolDown:6,Key173:1,Mute:2})),{VolumeUp:9,VolumeDown:11,VolumeMute:3});
  assert.deepEqual(keyPositions.keyBreakdown({'Ctrl+VolUp':2,Key175:1},'VolumeUp'),[{label:'Ctrl+VolUp',count:2},{label:'Key175',count:1}]);
});
check('explicit positions, unknown keys and rankings reconcile without inference', () => {
  const raw={Backspace:9,BackspaceUpper:3,'Ctrl+BackspaceLeft':4,BackspaceRightB:5,BackspaceUnassigned:2};
  const counts=keyPositions.positionCounts(raw);
  assert.deepEqual(obj(counts),{Backspace:11,BackspaceLeft:4,BackspaceRightB:5,BackspaceUpper:3});
  assert.deepEqual(obj(keyPositions.positionCounts(raw,'standard108')),{Backspace:23});
  for(const [key,n] of Object.entries(counts))assert.equal(keyPositions.positionTotal(raw,key),n);
  assert.deepEqual(keyPositions.keyBreakdown(raw,'BackspaceUpper'),[{label:'BackspaceUpper',count:3}]);
  const model=require('../src/keyboard/keystats-model.js'), yesterday='2024-01-01',today='2024-01-02';
  const days=[{date:yesterday,keyPressCounts:{Backspace:9}},{date:today,keyPressCounts:{BackspaceUpper:3,BackspaceRightB:5,BackspaceLeft:4,BackspaceUnassigned:2}}];
  const hands=model.handProfile(days,{today,includeToday:true},keyPositions);
  for(const [id,count] of [['LP',4],['RI',5],['RP',3]])assert.equal(hands.fingers.find(f=>f.id===id).count,count);
  assert.equal(hands.unassigned,11);
  assert.deepEqual(model.keyPositionHistory(days,'BackspaceUpper',{start:yesterday,end:today},keyPositions).map(r=>r.value),[0,3]);
  const ranking=model.keyRanking(days[1].keyPressCounts,keyPositions);
  assert.equal(ranking.total,14);
  assert.equal(ranking.items.find(item=>item.key==='BackspaceLeft').count,4);
  assert.equal(ranking.items.find(item=>item.key==='Backspace').count,2);
});
check('local history policy conserves counts and never follows a device switch', () => {
  const keyboardAllocation={weights:[['BackspaceUpper',2],['BackspaceRightB',3]],unassigned:'BackspaceRightB',formerKeys:['Apps']};
  deviceProfile.useDeviceProfile({keyboardProfile,keyboardAllocation});
  const raw={Backspace:10,BackspaceUpper:3,'Ctrl+BackspaceLeft':4,BackspaceRightB:5,BackspaceUnassigned:2};
  const counts=keyPositions.positionCounts(raw);
  assert.deepEqual(obj(counts),{BackspaceUpper:7,BackspaceLeft:4,BackspaceRightB:13});
  assert.deepEqual(obj(keyPositions.positionCounts(raw,'standard108')),{Backspace:24});
  for(const [key,n] of Object.entries(counts)) assert.equal(keyPositions.positionTotal(raw,key),n);
  const model=require('../src/keyboard/keystats-model.js'), start='2024-01-01',end='2024-01-02';
  const days=[{date:start,keyPressCounts:raw,appStats:{test:{KeyPressCounts:{Backspace:1}}}},
              {date:end,keyPressCounts:{Backspace:8},physicalKeyCounts:{Backspace:5}}];
  const hands=model.handProfile(days.slice(0,1),{today:start,includeToday:true},keyPositions);
  for(const [id,count] of [['LP',4],['RI',13],['RP',7]])assert.equal(hands.fingers.find(f=>f.id===id).count,count);
  assert.equal(hands.unassigned,0);
  assert.deepEqual(model.keyPositionHistory(days,'BackspaceUpper',{start,end},keyPositions).map(r=>r.value),[7,2]);
  assert.equal(model.keyPositionHistory(days,'BackspaceUpper',{start,end,appId:'test'},keyPositions)[0].value,0.4);
  for (const devices of [{otherThrough:end},{scope:'remote',local:'local'}]) {
    deviceProfile.useDeviceProfile({keyboardProfile,keyboardAllocation,devices});
    assert.deepEqual(obj(keyPositions.positionCounts(raw)),{Backspace:24});
  }
  for(const policy of [undefined,{...keyboardAllocation,weights:[['BackspaceUpper',0]]}]) {
    deviceProfile.useDeviceProfile({keyboardProfile,keyboardAllocation:policy});
    assert.equal(keyPositions.positionCounts(raw).Backspace,12);
  }
});
console.log(JSON.stringify({passed:checks.length,checks},null,2));
