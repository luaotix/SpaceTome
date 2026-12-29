/* Ranking semantics use synthetic in-memory events, never personal statistics. */
'use strict';
const assert = require('node:assert/strict');
const model = require('../src/keyboard/keystats-model.js');
const keyPositions = require('../src/keyboard/key-positions.js');
const profile = counts => model.keyRanking(counts,keyPositions);
const group = (result,id) => result.categories.find(category => category.id === id);
let checks = 0;
function check(name, action) { action(); checks++; console.log(`PASS ${name}`); }

check('category order stays fixed and includes empty groups', () => {
  const result = profile({A:1});
  assert.deepEqual(result.categories.map(({id,label}) => [id,label]), [
    ['character','字符键'],['editing','空格与编辑'],['navigation','方向与导航'],
    ['modifier','修饰键'],['function','功能与系统'],['other','其他标签']
  ]);
  assert.equal(group(result,'modifier').count,0);
  assert.equal(group(result,'modifier').share,0);
});
check('chords classify their main key once and retain independent raw labels', () => {
  const result = profile({'Ctrl+A':7,'Ctrl+Shift+A':3,A:5,LCtrl:2,'Alt+Left':4});
  assert.equal(result.total,21);
  assert.equal(group(result,'character').count,15);
  assert.deepEqual(group(result,'character').keys,['Ctrl+A','A','Ctrl+Shift+A']);
  assert.equal(group(result,'modifier').count,2);
  assert.equal(group(result,'navigation').count,4);
  assert.equal(result.items.find(item => item.key === 'Ctrl+A').share,7/21);
});
check('numpad operators remain characters and NumEnter remains editing', () => {
  const result = profile({'Num+':3,'Ctrl+Num+':4,'Ctrl+Shift+Num+':2,'Num-':1,'Num*':1,'Num/':1,'Num.':1,Num9:1,'Alt+NumEnter':5});
  assert.equal(group(result,'character').count,14);
  assert.equal(group(result,'editing').count,5);
  assert.equal(result.items.length,9);
  assert.equal(group(result,'other').count,0);
});
check('F13 and aliases stay function keys on the standard keyboard', () => {
  const result = profile({F13:9,Key124:7,'Ctrl+Key124':2,Space:4,F1:3,F24:5,Key133:6});
  assert.equal(group(result,'editing').count,4);
  assert.equal(group(result,'function').count,32);
  assert.equal(result.items.find(item => item.key === 'Key124').key,'Key124');
  assert.equal(result.items.find(item => item.key === 'Key133').category,'function');
});
check('editing aliases keep full event counts without physical Backspace splits', () => {
  const result = profile({Backspace:9,'Ctrl+Backspace':6,Enter:3,Return:2,Tab:1,Del:4,NumEnter:5});
  assert.equal(group(result,'editing').count,30);
  assert.equal(result.items.find(item => item.key === 'Backspace').count,9);
  assert.equal(result.items.find(item => item.key === 'Ctrl+Backspace').count,6);
  assert.equal(result.items.length,7);
});
check('navigation, sided modifiers and explicit system names use stable groups', () => {
  const result = profile(Object.fromEntries([
    'ArrowLeft','Right','Up','Down','Home','End','PgUp','PageDown',
    'Ctrl','LCtrl','RCtrl','Shift','LShift','RShift','Alt','LAlt','RAlt','Win','LWin','RWin','Option','Cmd','Fn',
    'Escape','CapsLock','NumLock','ScrollLock','PrintScreen','Pause','Apps','Insert','VolUp','VolumeDown','Mute'
  ].map(key => [key,1])));
  assert.equal(group(result,'navigation').count,8);
  assert.equal(group(result,'modifier').count,15);
  assert.equal(group(result,'function').count,11);
  assert.equal(group(result,'other').count,0);
});
check('single punctuation is a character but unfamiliar labels are not guessed', () => {
  const result = profile({'!':1,'+':2,'。':3,'Ctrl+;':4,'Custom+Key':5,BrowserBack:6,F25:7,Key250:8,'汉':9,'Ctrl+Mystery':10});
  assert.equal(group(result,'character').count,10);
  assert.equal(group(result,'other').count,45);
  assert.deepEqual(group(result,'other').keys,['Ctrl+Mystery','汉','Key250','F25','BrowserBack','Custom+Key']);
});
check('missing data remains distinct from a known empty or zero period', () => {
  for (const bad of [null,undefined]) {
    const result = profile(bad);
    assert.equal(result.known,false);assert.equal(result.total,null);assert.equal(result.max,null);
    assert.deepEqual(result.items,[]);
    assert(result.categories.every(item => item.count === null && item.share === null && item.keys.length === 0));
  }
  for (const counts of [{},{A:0,Space:0}]) {
    const result = profile(counts);
    assert.equal(result.known,true);assert.equal(result.total,0);assert.equal(result.max,0);
    assert.deepEqual(result.items,[]);
    assert(result.categories.every(item => item.count === 0 && item.share === null && item.keys.length === 0));
  }
});
check('one bad value or a bad container invalidates the complete denominator', () => {
  for (const counts of [{A:4,B:-1},{A:4,B:NaN},{A:4,B:Infinity},{A:4,B:'2'},{A:4,B:null},[],4,'A',new Date(),new Map([['A',4]])]) {
    const result = profile(counts);
    assert.equal(result.known,false);assert.equal(result.total,null);assert.deepEqual(result.items,[]);
  }
  assert.equal(profile({A:Number.MAX_VALUE,B:Number.MAX_VALUE}).known,false);
});
check('a dominant head and long tail retain exact linear ratios', () => {
  const result = profile({A:1000000,B:10,C:1});
  assert.deepEqual(result.items.map(item => item.ratio),[1,.00001,.000001]);
  assert.equal(result.items[2].share,1/1000011);
  assert.equal(result.max,1000000);
});
check('ties use the existing raw-key locale order and sequential ranks', () => {
  const counts = {Z:3,a:3,A:3,'Ctrl+A':3,B:4};
  const expected = Object.entries(counts).sort((a,b) => b[1]-a[1] || a[0].localeCompare(b[0]));
  const result = profile(counts);
  assert.deepEqual(result.items.map(item => item.key),expected.map(([key]) => key));
  assert.deepEqual(result.items.map(item => item.rank),[1,2,3,4,5]);
});
check('category composition includes labels beyond the first twenty', () => {
  const counts = Object.fromEntries(Array.from({length:26},(_,i) => [String.fromCharCode(65+i),26-i]));
  Object.assign(counts,{Space:1,Unknown:1});
  const result = profile(counts);
  assert.equal(result.items.length,28);
  assert.equal(result.total,353);
  assert.equal(group(result,'editing').share,1/353);
  assert.equal(group(result,'other').share,1/353);
  assert.equal(result.categories.reduce((sum,category) => sum+category.count,0),result.total);
});
check('null-prototype dictionaries and frozen input are never modified', () => {
  const counts = Object.assign(Object.create(null),{A:3,'Ctrl+A':2,Backspace:9});
  Object.freeze(counts);
  const result = profile(counts);
  result.items[0].count=999;group(result,'character').keys.push('invented');
  assert.equal(counts.Backspace,9);assert.deepEqual(Object.keys(counts),['A','Ctrl+A','Backspace']);
  const fresh = profile(counts);
  assert.equal(fresh.items[0].count,9);assert(!group(fresh,'character').keys.includes('invented'));
});
check('shares use the event-label total rather than the separate keyPresses metric', () => {
  const summary = model.summarize([{date:'2026-11-10',keyPresses:999999,keyPressCounts:{A:3,'Ctrl+A':2,Space:5},appStats:{}}]);
  const result = profile(summary.keyPressCounts);
  assert.equal(summary.keyPresses,999999);
  assert.equal(result.total,10);assert.equal(group(result,'character').share,.5);
  assert.equal(result.items.find(item => item.key === 'Ctrl+A').share,.2);
});
check('missing parser is reported instead of silently inventing categories', () => {
  assert.throws(() => model.keyRanking({A:1},{}),/按键标签解析器不可用/);
});
console.log(`${checks} key-ranking checks passed.`);
