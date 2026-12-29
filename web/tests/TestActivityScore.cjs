/* In-memory scoring checks. No production statistics or settings are needed. */
'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const modelPath=require.resolve('../src/score/activity-score-model.js');
const model=require(modelPath);
const Writing=require('../src/writing/writing-model.js');
const today='2026-11-10';
const typicalHistory=[20000,40000,30000,50000,10000];
let checks=0;

function check(name,action){
  action();
  checks++;
  console.log('PASS '+name);
}
function snapshot(keys=null,words=null,history=typicalHistory){
  const days=history.map((keyPresses,index)=>({date:Writing.shift(today,-index-1),keyPresses}));
  if(keys!==null)days.push({date:today,keyPresses:keys});
  const writing={...Writing.emptySource(),status:'ok'};
  if(words!==null)writing.days.push({date:today,words});
  return {version:2,today,sources:{keystats:{status:'ok',days},writing}};
}
const score=(keys,words,history)=>model.build(snapshot(keys,words,history));
function scoreEvents(counts,actions=[]){
  const keys=Object.values(counts).reduce((total,n)=>total+n,0);
  const d=snapshot(keys,null,[]);
  Object.assign(d.sources.keystats.days[0],{keyPressCounts:counts,keyCleaning:{spaceSource:'ahk'}});
  d.actionLabels={7:{key:'L'},13:{key:'D+L'},22:{key:'C'}};
  const leftCombo=actions.reduce((total,a)=>total+a.left,0);
  d.sources.space={days:[{date:today,actions,leftCombo,rightCombo:0}]};
  return model.build(d);
}
const part=(report,id)=>report.components.find(item=>item.id===id);
const weight=4.382631517049714,scale=13.718406305421695;
// These neutral-input fixtures intentionally exercise writing and scroll at a 90-point keyboard base.
const keysAtA=101877;
function behaviorPoints(keys,mix){
  const remainder=keys%2000/2000+weight*(Math.log1p(keys/scale)+Math.log1p(mix/scale));
  return Math.floor(keys/2000)+Math.floor(remainder+1e-9);
}

// Evaluate the specified rational curve as a single fraction. This also works
// where squaring a perfectly valid raw score would lose integer precision.
function displayed(raw){
  const {threshold,limit,width}=model.rules.compression;
  const x=BigInt(Math.max(0,raw-threshold)),denominator=x*x+BigInt(width)**2n;
  return Number((BigInt(raw)*denominator-BigInt(limit)*x*x)/denominator);
}

function peak(data,words){
  const hash='0'.repeat(64);
  data.sources.writing.evidence=[{id:hash,sha256:hash,filename:'synthetic.png',mime:'image/png',
    capturedAt:'2026-11-10T12:00:00+08:00',kind:'weekly-report',description:'in-memory fixture'}];
  data.sources.writing.weeklyReports=[{start:'2026-11-09',end:'2026-11-15',words:words*2,
    durationMinutes:60,highestDayWords:words,highestDayWeekday:1,evidenceId:hash}];
}
function freeze(value){
  if(value&&typeof value==='object'){
    Object.values(value).forEach(freeze);
    Object.freeze(value);
  }
  return value;
}

check('shared rules and every nested point are immutable',()=>{
  const {rules}=model;
  assert.deepEqual([rules.keyWeight,rules.keyScale],[weight,scale]);
  assert(!Object.hasOwn(rules,'keyAnchors'));
  assert(!Object.hasOwn(rules,'keyEntryPresses'));
  assert.deepEqual(rules.writingAnchors,[[0,0],[4800,30],[6000,60],[10000,100]]);
  assert.deepEqual(rules.gradeWords,{S:2667,SS:4800,SSS:6000,SSSS:10000});
  assert.deepEqual([rules.keyTailStep,rules.writingTailStep,rules.scrollStep],[2000,100,5000]);
  assert.deepEqual([rules.compression.threshold,rules.compression.limit,rules.comboMaxBoost],[120,60,.1]);
  assert(rules.comboScale>0 && rules.comboTau>0 && rules.compression.width>0);
  for(const item of [rules,rules.gradeFloors,rules.writingAnchors,rules.gradeWords,rules.compression,
    ...rules.writingAnchors]){
    assert(Object.isFrozen(item));
  }
});
check('all nine grade boundaries use the displayed points',()=>{
  const boundaries=[[0,'E'],[30,'D'],[50,'C'],[65,'B'],[90,'A'],[100,'S'],[120,'SS'],[150,'SSS'],[190,'SSSS']];
  for(const [i,[edge,grade]] of boundaries.entries()){
    assert.equal(model.grade(edge,10000),grade);
    if(i>0)assert.equal(model.grade(edge-1,10000),boundaries[i-1][1]);
  }
  assert.equal(model.grade(191,10000),'SSSS');
  assert.equal(model.grade(1000000),'A');
  assert.equal(model.grade(null),null);
  for(const value of [-1,.5,NaN,Infinity,'100'])assert.throws(()=>model.grade(value));
});
check('one fixed calibration applies on first use and to every historical day',()=>{
  for(const history of [[],[0],[1,2,3,4,5],typicalHistory,[...typicalHistory,8000000]]){
    const report=score(1424,null,history);
    assert.equal(report.grade,'E');
    assert.equal(report.baseScore,21);
    assert.equal(score(0,null,history).grade,null);
    assert.deepEqual([report.equation.keyboard.weight,report.equation.keyboard.scale],[weight,scale]);
  }
  const d=snapshot(1424,null,[1424,1424]);
  const earlier=model.build(d,'2026-11-09');
  d.sources.keystats.days.push({date:'2026-11-11',keyPresses:9999999},{date:'2020-01-01',keyPresses:700000});
  assert.deepEqual(model.build(d,'2026-11-09').equation,earlier.equation);
});
check('count-only activity follows the log and tail terms through every keyboard grade',()=>{
  const cases=[[0,0,null],[1,0,'E'],[200,12,'E'],[300,13,'E'],[1423,21,'E'],[1424,21,'E'],[1425,21,'E'],
    [6280,29,'E'],[6281,30,'D'],[32018,49,'D'],[32019,50,'C'],[56969,64,'C'],[56970,65,'B'],
    [101876,89,'B'],[101877,90,'A'],[125000,102,'A'],[173224,128,'A']];
  for(const [keys,points,grade] of cases){
    const r=score(keys,null);
    assert.deepEqual([r.baseScore,r.rawScore,r.score,r.grade,r.bonusPoints],
      [points,points,displayed(points),grade,0]);
  }
});
check('the same number of presses rewards typing with revision and navigation',()=>{
  const repeated=scoreEvents({A:1424});
  const mixed=scoreEvents({A:400,B:300,C:200,L:160,'Ctrl+C':89,Backspace:64,'Ctrl+Delete':1,Home:1,F7:209},
    [{id:7,left:108,right:0}]);
  assert.deepEqual([repeated.equation.keyboard.mix,repeated.baseScore,repeated.grade],[0,21,'E']);
  assert.deepEqual([part(mixed,'keys').value,part(repeated,'keys').value],[1424,1424]);
  const kb=mixed.equation.keyboard;
  const letters=[400,300,200,52],total=letters.reduce((a,b)=>a+b),squares=letters.reduce((a,b)=>a+b*b,0);
  assert.deepEqual([kb.letterTotal,kb.letterSquares,kb.edits,kb.navigation,kb.navCombos],
    [total,squares,65,109,108]);
  near(kb.mix,Math.sqrt((total-squares/total)*175));
  assert.equal(mixed.baseScore,behaviorPoints(kb.value,kb.mix));
  assert.equal(mixed.grade,'D');
  assert.equal(scoreEvents({A:340,B:260,C:180,Backspace:70,Left:50}).grade,'D');
  for(const keys of [200,300,1425,3000])assert.equal(scoreEvents({A:keys}).grade,'E');
});
check('a single letter family, modifier chords and command trigger overlap cannot invent letter variety',()=>{
  const keyboard=(counts,actions)=>scoreEvents(counts,actions).equation.keyboard;
  const one=keyboard({A:25,'Ctrl+B':1000,'Alt+Shift+C':20,Backspace:70});
  assert.deepEqual([one.letterTotal,one.letterSquares,one.edits,one.mix],[25,625,70,0]);
  const justLetters=keyboard({A:3,B:2});
  near(justLetters.mix,Math.sqrt(5-13/5));
  const allCommands=keyboard({C:3,D:2,L:4},[{id:22,left:9,right:0},{id:13,left:4,right:0}]);
  assert.deepEqual([allCommands.letterTotal,allCommands.mix,allCommands.navigation],[0,0,4]);
});
check('unverified command triggers cannot turn event detail into text evidence',()=>{
  const data=snapshot(1424,null,[]);
  const row=data.sources.keystats.days.at(-1);
  Object.assign(row,{keyPressCounts:{A:600,B:600,Backspace:100,Left:124},keyCleaning:{spaceSource:'ahk'}});
  const empty=model.build(data);
  assert.equal(empty.equation.keyboard.mix,null);
  assert.equal(empty.baseScore,behaviorPoints(empty.heat.effectiveKeys,0));
  data.sources.space={days:[{date:today,leftCombo:1,rightCombo:0,actions:[{id:999,left:1,right:0}]}]};
  const future=model.build(data);
  assert.equal(future.equation.keyboard.mix,null);
  assert.equal(future.baseScore,behaviorPoints(future.heat.effectiveKeys,0));
  data.sources.space.days[0]={date:today,leftCombo:0,rightCombo:0,actions:[]};
  const confirmed=model.build(data);
  assert.equal(confirmed.equation.keyboard.partial,false);
  assert(confirmed.baseScore>empty.baseScore);
});
check('older navigation and partial event rows use only the evidenced contribution',()=>{
  const data=snapshot(300,null,[]),row=data.sources.keystats.days[0];
  data.actionLabels={7:{key:'L'}};
  data.sources.space={days:[{date:today,leftCombo:20,rightCombo:0,actions:[{id:7,left:20,right:0}]}]};
  row.keyPressCounts={A:100,B:50,L:20,Left:40,Backspace:15};
  const partial=model.build(data).equation.keyboard;
  assert.deepEqual([partial.partial,partial.letterTotal,partial.letterSquares,partial.navigation,partial.navCombos],
    [true,150,12500,40,20]);
  near(partial.mix,Math.sqrt((150-12500/150)*56));
  row.keyCleaning={spaceSource:'ahk'};
  row.keyPressCounts.Space=75;
  const clean=model.build(data).equation.keyboard;
  assert.deepEqual([clean.partial,clean.letterTotal,clean.navigation],[false,150,60]);
  near(clean.mix,Math.sqrt((150-12500/150)*76));
  delete row.keyCleaning;
  row.directVersion=1;
  const physical=model.build(data).equation.keyboard;
  assert.deepEqual([physical.partial,physical.navigation],[false,60]);
});
check('a rare second letter survives cancellation beside a maximum safe letter count',()=>{
  const max=Number.MAX_SAFE_INTEGER,first=max-3;
  const r=scoreEvents({A:first,B:1,Backspace:2}),kb=r.equation.keyboard;
  const pairs=2n*BigInt(first),squares=BigInt(first)**2n+1n;
  assert.deepEqual([kb.letterTotal,kb.letterSquares,kb.edits],[max-2,String(squares),2]);
  near(kb.mix,Math.sqrt(Number(pairs)/(max-2)*3));
  assert.equal(r.baseScore,behaviorPoints(max,kb.mix));
});
check('known zero keyboard with no writing shows zero without an opening E',()=>{
  for(const words of [0,null]){
    const report=score(0,words);
    assert.equal(report.complete,true);
    assert.equal(report.grade,null);
    assert.equal(report.score,0);
    assert.equal(report.art,'base');
  }
  assert.equal(score(0,1).grade,'E');
  assert.equal(score(1,0).grade,'E');
});
check('unknown and explicit zero writing stay distinguishable under the same base',()=>{
  const zero=score(50000,0),missing=score(50000,null);
  assert.deepEqual(part(zero,'writing'),{id:'writing',unit:'字',value:0,missingReason:null,valueSource:'daily'});
  assert.equal(part(missing,'writing').missingReason,'missing-value');
  assert.equal(part(missing,'writing').value,null);
  assert.equal(zero.score,missing.score);
  assert.equal(zero.bonusPoints,0);
  assert.equal(zero.writingPoints,0);
  assert.equal(missing.writingPoints,null);
});
check('adding some words can improve points within a grade',()=>{
  const report=score(keysAtA,1200);
  assert.equal(report.baseScore,90);
  assert.equal(report.bonusPoints,7);
  assert.equal(report.score,97);
  assert.equal(report.grade,'A');
  assert.equal(score(125000,1).grade,'A');
});
check('higher grades require both points and the matching confirmed word threshold',()=>{
  for(const [words,rank,preceding] of [[2667,'S','A'],[4800,'SS','S'],[6000,'SSS','SS'],[10000,'SSSS','SSS']]){
    const floor=model.rules.gradeFloors[rank];
    assert.equal(model.grade(100000,words-1),preceding);
    assert.equal(model.grade(floor,words),rank);
    assert.equal(model.grade(floor-1,words),preceding);
    assert.equal(score(500000,words-1).grade,preceding);
    assert.equal(score(500000,words).art,rank);
  }
  assert.equal(score(keysAtA,2666).grade,'A');
  assert.equal(score(keysAtA,2667).grade,'S');
});
check('all earned writing points add to every known keyboard base, including past 100',()=>{
  const cases=[[0,0],[1,0],[2400,15],[4799,29],[4800,30],[4801,30],
    [5999,59],[6000,60],[6001,60],[9999,99],[10000,100],[10099,100],[10100,101],[19000,190]];
  for(const [words,writing] of cases){
    for(const [keys,base] of [[0,0],[15000,38],[keysAtA,90],[65000,69],[125000,102]]){
      const r=score(keys,words),points=base+writing;
      assert.equal(r.writingPoints,writing);
      assert.deepEqual([r.baseScore,r.rawScore,r.score,r.bonusPoints],[base,points,displayed(points),writing]);
      const grade=keys===0&&words===0?null:model.grade(displayed(points),words);
      assert.equal(r.grade,grade);
      assert.equal(r.art,grade?.startsWith('S')?grade:'base');
    }
  }
});
check('a low keyboard base cannot earn a high tier through a writing milestone alone',()=>{
  for(const [keys,words,points] of [[0,4800,30],[15000,4800,68],[15000,6000,98],[15000,10000,138],
    [keysAtA,4800,120],[keysAtA,6000,150],[keysAtA,10000,190]]){
    const r=score(keys,words);
    assert.equal(r.grade,model.grade(displayed(points),words));
    assert.deepEqual([r.rawScore,r.score],[points,displayed(points)]);
  }
});
check('the keyboard tail tends to one point per 2000 and maximum safe observations remain precise',()=>{
  const max=Number.MAX_SAFE_INTEGER;
  // Independent 70-digit decimal reference. The neighbouring inputs straddle one point.
  for(const [k,expected] of [[9007199254740946,4503599627519],[9007199254740947,4503599627520],
    [max-2000,4503599627519],[max,4503599627520],[67000000,33567],[67002000,33568]]){
    assert.equal(score(k,null).baseScore,expected);
  }
  const expectedKeys=4503599627520;
  const expectedWords=100+Number((BigInt(max)-10000n)/100n);
  const r=score(max,max);
  const raw=expectedKeys+expectedWords;
  assert.deepEqual([r.baseScore,r.writingPoints,r.rawScore,r.score],[expectedKeys,expectedWords,raw,displayed(raw)]);
  assert.equal(r.grade,'SSSS');
});
check('no intermediate writing count can cause a multi-point jump or a premature reward',()=>{
  // Evaluate each word across all milestones at both a modest and a high base.
  for(const keys of [15000,65000]){
    const d=snapshot(keys,0),row=d.sources.writing.days[0];
    let prior=model.build(d);
    for(let words=1;words<=10001;words++){
      row.words=words;
      const current=model.build(d);
      for(const field of ['score','writingPoints','bonusPoints']){
        const increase=current[field]-prior[field];
        assert(increase===0||increase===1,field+' jumped at '+words);
      }
      if(words<2667)assert(!current.grade.startsWith('S'));
      if(words<4800)assert(!current.grade.startsWith('SS'));
      if(words<6000)assert(!current.grade.startsWith('SSS'));
      if(words<10000)assert.notEqual(current.grade,'SSSS');
      prior=current;
    }
  }
});
check('the standalone writing curve rejects invalid inputs and preserves missing versus zero',()=>{
  assert.equal(model.writingScore(null),null);
  assert.equal(model.writingScore(0),0);
  assert.equal(model.writingScore(200000),2000);
  for(const invalid of [-1,.5,NaN,Infinity,Number.MAX_SAFE_INTEGER+1,'100',undefined]){
    assert.throws(()=>model.writingScore(invalid));
  }
});
check('compression is monotone, preserves the first 120 points and allows future records beyond 150',()=>{
  const d=snapshot(0,null,[]),row=d.sources.keystats.days[0];
  let prior=-1;
  for(let raw=0;raw<=1000;raw++){
    row.scrollDistance=raw*model.rules.scrollStep;
    const r=model.build(d);
    assert.equal(r.rawScore,raw);
    assert.equal(r.score,displayed(raw));
    assert(r.score>=prior);
    if(raw<=120)assert.equal(r.score,raw);
    if(raw>=150)assert(r.score<raw);
    assert.equal(r.grade,raw===0?null:model.grade(r.score));
    prior=r.score;
  }
  assert(prior>900);
});
check('different raw scores on a compressed plateau share the displayed record and keep the first date',()=>{
  const raw=model.rules.compression.threshold;
  const d=snapshot(null,null,[]);
  d.sources.keystats.days=[{date:today,keyPresses:0,scrollDistance:(raw+1)*model.rules.scrollStep},
    {date:Writing.shift(today,-1),keyPresses:0,scrollDistance:raw*model.rules.scrollStep}];
  const r=model.build(d);
  assert.deepEqual([r.rawScore,r.score,r.achievements.record],[raw+1,raw,'tie']);
  assert.deepEqual(r.achievements.best,{date:Writing.shift(today,-1),score:raw});
});
check('unrecorded keyboard leaves the combined score pending at every writing amount',()=>{
  for(const words of [null,0,20,4799,4800,5999,6000,9999,10000,10001]){
    const r=score(null,words);
    assert.deepEqual([r.baseScore,r.bonusPoints,r.rawScore,r.score,r.grade,r.art,r.complete],[null,null,null,null,null,'base',false]);
    assert.equal(part(r,'writing').value,words);
    assert.equal(r.writingPoints,model.writingScore(words));
  }
});
check('writing-only milestones retain independent points without granting a badge',()=>{
  for(const [words,points] of [[4800,30],[5999,59],[6000,60],[9999,99],[10000,100]]){
    const d=snapshot(null,words);
    for(const keys of [d.sources.keystats,undefined,{days:[{date:today,keyPresses:'invalid'}]}]){
      d.sources.keystats=keys;
      const r=model.build(d);
      assert.deepEqual([r.baseScore,r.writingPoints,r.bonusPoints,r.score,r.art,r.complete],[null,points,null,null,'base',false]);
    }
  }
});
check('more writing or more keyboard activity never lowers the total',()=>{
  const keys=[0,1,50,500,15000,30000,50000,65000],previous=Array(keys.length).fill(-1);
  for(const words of [0,1,500,1500,3000,4799,4800,5400,5999,6000,9999,10000,20000]){
    let priorKeyScore=-1;
    for(const [i,k] of keys.entries()){
      const r=score(k,words);
      assert(r.score>=previous[i]&&r.score>=priorKeyScore);
      assert.equal(r.baseScore+r.bonusPoints,r.rawScore);
      assert.equal(displayed(r.rawScore),r.score);
      previous[i]=priorKeyScore=r.score;
    }
  }
});
check('card and header reuse a dated report until a new snapshot or writing edit arrives', () => {
  const saved = snapshot(keysAtA, null);
  const report = model.scoreForDisplay(saved);
  assert.equal(report.grade, 'A');
  assert.strictEqual(model.scoreForDisplay(saved, today), report);
  assert.notStrictEqual(model.scoreForDisplay(saved, Writing.shift(today, -1)), report);
  saved.sources.keystats.appIcons = {};
  assert.strictEqual(model.scoreForDisplay(saved), report);

  const edited = { ...saved, sources: { ...saved.sources, writing: snapshot(keysAtA, 4000).sources.writing } };
  assert.deepEqual(model.scoreForDisplay(edited), model.build(edited));
  assert.equal(model.scoreForDisplay(edited).grade, 'S');
});
check('saved writing can upgrade a keyboard-only date on the next build',()=>{
  const d=snapshot(keysAtA,null);
  assert.equal(model.build(d).grade,'A');
  d.sources.writing.days.push({date:today,words:4000});
  assert.equal(model.build(d).grade,'S');
  for(const [words,art] of [[4800,'SS'],[6000,'SS'],[11000,'SSS'],[16000,'SSSS']]){
    d.sources.writing.days[0].words=words;
    assert.equal(model.build(d).art,art);
  }
});
check('input character counts, raw keys, clicks and invalid shortcut totals cannot add points',()=>{
  const d=snapshot(keysAtA,1),before=model.build(d);
  d.sources.windinput={days:'invalid',totalChars:-1};
  d.sources.space={days:[{date:today,leftCombo:-1}]};
  Object.assign(d.sources.keystats.days.at(-1),{rawKeyPresses:99999,leftClicks:10000,rightClicks:-1,leftCombo:88,
    mouseDistance:999999,FormattedScrollDistance:'50 k',appStats:{editor:{ScrollDistance:500000}}});
  assert.deepEqual(model.build(d),before);
  delete d.sources.keystats.days.at(-1).keyPresses;
  assert.equal(model.build(d).baseScore,null);
});
check('scroll uses real standard ticks, handles fractional devices and exact whole-point boundaries',()=>{
  const d=snapshot(keysAtA,4800),row=d.sources.keystats.days.at(-1);
  const maximum=Number.MAX_SAFE_INTEGER;
  const lastMultiple=Number(BigInt(maximum)/5000n*5000n);
  for(const [ticks,points] of [[0,0],[.25,0],[4999.999999999999,0],[5000,1],[5000.25,1],[9999.75,1],
    [10000,2],[15500.5,3],[lastMultiple-1,Number(BigInt(lastMultiple)/5000n)-1],
    [lastMultiple,Number(BigInt(lastMultiple)/5000n)],[maximum,Number(BigInt(maximum)/5000n)]]){
    row.scrollDistance=ticks;
    const r=model.build(d);
    assert.deepEqual(part(r,'scroll'),{id:'scroll',unit:'刻度',value:ticks,missingReason:null,valueSource:'daily'});
    assert.deepEqual([r.baseScore,r.bonusPoints,r.writingPoints,r.scrollPoints,r.rawScore,r.score],
      [90,30,30,points,120+points,displayed(120+points)]);
    assert.equal(r.grade,'SS');
  }
});
check('missing and malformed scrolling remain optional without disguising unknown readings as zero',()=>{
  const d=snapshot(keysAtA,null),row=d.sources.keystats.days.at(-1);
  for(const ticks of [undefined,null,-1,NaN,Infinity,'5000',true,Number.MAX_SAFE_INTEGER+1]){
    row.scrollDistance=ticks;
    const r=model.build(d);
    assert.equal(r.scrollPoints,null);
    assert.equal(part(r,'scroll').value,null);
    assert.equal(part(r,'scroll').missingReason,ticks==null?'missing-value':'invalid-source');
    assert.equal(r.score,90);
  }
  row.scrollDistance=0;
  assert.equal(model.build(d).scrollPoints,0);
});
check('zero keyboard and positive scrolling count as activity; missing keyboard still leaves grading open',()=>{
  const d=snapshot(0,null,[]),row=d.sources.keystats.days[0];
  row.scrollDistance=.5;
  const active=model.build(d);
  assert.deepEqual([active.score,active.grade,active.achievements.countedDays],[0,'E',1]);
  row.scrollDistance=5000000;
  const scrollOnly=model.build(d);
  assert.deepEqual([scrollOnly.rawScore,scrollOnly.score,scrollOnly.grade],[1000,displayed(1000),'A']);
  row.keyPresses=null;
  const unknown=model.build(d);
  assert.deepEqual([unknown.scrollPoints,unknown.score,unknown.grade,unknown.achievements.countedDays],[1000,null,null,0]);
  row.keyPresses=0;
  row.scrollDistance=0;
  assert.equal(model.build(d).achievements.countedDays,0);
});
check('historical scrolling can cross a combined grade boundary and set or tie the daily record',()=>{
  const d=snapshot(0,null,[]);
  d.sources.keystats.days.push({date:'2026-11-07',keyPresses:0,scrollDistance:0},
    {date:'2026-11-08',keyPresses:keysAtA-1,scrollDistance:5000.5},
    {date:'2026-11-09',keyPresses:keysAtA-1,scrollDistance:5000.5});
  d.sources.writing.days.push({date:'2026-11-08',words:4800},{date:'2026-11-09',words:4800});
  const r=model.build(d,'2026-11-09');
  assert.equal(r.score,120);
  assert.deepEqual(r.achievements.counts,{S:0,SS:2,SSS:0,SSSS:0});
  assert.deepEqual(r.achievements.best,{score:120,date:'2026-11-08'});
  assert.equal(r.achievements.record,'tie');
  d.sources.keystats.days.find(row=>row.date==='2026-11-08').scrollDistance=-1;
  const corrected=model.build(d,'2026-11-09');
  assert.deepEqual(corrected.achievements.counts,{S:1,SS:1,SSS:0,SSSS:0});
  assert.equal(corrected.achievements.record,'new');
  assert.deepEqual(corrected.achievements.previousBest,{score:119,date:'2026-11-08'});
});
check('bad counts are not coerced to zero or replaced by raw keys',()=>{
  for(const v of [-1,NaN,Infinity,true,'100',.5,Number.MAX_SAFE_INTEGER+1]){
    const d=snapshot(v,1000);
    d.sources.keystats.days.at(-1).rawKeyPresses=99999;
    const r=model.build(d);
    assert.equal(part(r,'keys').missingReason,'invalid-source');
    assert.equal(r.score,null);
    assert.equal(part(r,'writing').value,1000);
  }
});
check('malformed keyboard sources, invalid dates and ambiguous duplicates are rejected',()=>{
  for(const keys of [[],{days:{}},{days:[],status:'unsupported'},{days:[{date:'bad',keyPresses:100}]},
    {days:[{date:today,keyPresses:10},{date:today,keyPresses:20}]}]){
    const d=snapshot(0,0);
    d.sources.keystats=keys;
    const r=model.build(d);
    assert.equal(part(r,'keys').missingReason,'invalid-source');
    assert.equal(r.complete,false);
  }
});
check('missing or invalid writing sources preserve the keyboard base',()=>{
  for(const [source,reason] of [[null,'missing-source'],[{},'invalid-source'],
    [{...Writing.emptySource(),days:[{date:today,words:-1}]},'invalid-source']]){
    const d=snapshot(keysAtA,null);
    d.sources.writing=source;
    const r=model.build(d);
    assert.equal(part(r,'writing').missingReason,reason);
    assert.equal(r.score,90);
    assert.equal(r.bonusPoints,0);
  }
});
check('empty sources neither produce a false zero nor assign a badge',()=>{
  const r=model.build({version:2,today,sources:{}});
  assert.equal(r.complete,false);
  assert.equal(r.score,null);
  assert.equal(r.grade,null);
  assert(r.components.every(c=>c.value===null&&c.missingReason==='missing-source'));
});
check('stale confirmed history contributes samples without copying yesterday into today',()=>{
  const d=snapshot(null,null);
  d.sources.keystats.status='stale';
  const r=model.build(d);
  assert.equal(r.achievements.countedDays,5);
  assert.equal(r.baseScore,null);
  assert.equal(r.score,null);
});
check('confirmed weekly peak dates earn writing points when keyboard activity is missing',()=>{
  const d=snapshot(null,null);
  peak(d,6000);
  const r=model.build(d);
  assert.equal(part(r,'writing').valueSource,'weekly-peak');
  assert.equal(r.grade,null);
  assert.equal(r.writingPoints,60);
  assert.equal(model.build(d,'2026-11-09').bonusPoints,0);
});
check('weekly totals and undated or time-only peaks cannot create written words',()=>{
  const d=snapshot(null,null);
  peak(d,10000);
  Object.assign(d.sources.writing.weeklyReports[0],{highestDayWeekday:null,longestDayMinutes:30,longestDayWeekday:1});
  d.sources.writing.summaries=[{asOf:today,highestDayWords:10000,highestDayDate:today,totalWords:999999}];
  const r=model.build(d);
  assert.equal(part(r,'writing').value,null);
  assert.equal(r.score,null);
});
check('explicit daily zero wins over a conflicting weekly word peak',()=>{
  const d=snapshot(keysAtA,0);
  peak(d,10000);
  const r=model.build(d);
  assert.equal(part(r,'writing').value,0);
  assert.equal(part(r,'writing').valueSource,'daily');
  assert.equal(r.grade,'A');
});
check('changing selected date uses only that day’s observed values',()=>{
  const d=snapshot(20,10000);
  d.sources.writing.days.push({date:'2026-11-09',words:0});
  const r=model.build(d,'2026-11-09');
  assert.equal(r.isToday,false);
  assert.equal(part(r,'keys').value,20000);
  assert.equal(part(r,'writing').value,0);
  assert.equal(r.grade,'D');
  assert.equal(model.build(d).art,'S');
  assert.equal(model.build(d).writingPoints,100);
});
check('invalid dates, future selections and malformed envelopes are rejected',()=>{
  assert(model.validDate('2024-02-29'));
  for(const invalid of [null,'bad','2025-02-29','2026-02-30','2026-2-01','0000-01-01','2026-11-10T00:00:00Z']){
    assert.equal(model.validDate(invalid),false);
    assert.throws(()=>model.build(snapshot(),invalid));
  }
  assert.throws(()=>model.build(snapshot(),'2026-11-11'));
  for(const d of [null,[],{}, {...snapshot(),version:1},{...snapshot(),sources:[]},{...snapshot(),today:'bad'}]){
    assert.throws(()=>model.build(d));
  }
});
check('frozen input is read without any mutation',()=>{
  const d=freeze(snapshot(50,4800)),before=JSON.stringify(d);
  model.build(d);
  assert.equal(JSON.stringify(d),before);
});

function achievementSnapshot(){
  const d=snapshot(null,null,[]);
  // Deliberately unordered, including repeated high grades, equal records,
  // a writing-only day, a genuine zero-activity day and an out-of-range day.
  for(const [date,keys,words] of [
    ['2026-11-05',keysAtA,16000],['2026-11-02',keysAtA,4000],['2026-11-03',keysAtA,4800],
    ['2026-11-04',keysAtA,11000],['2026-11-01',1,null],['2026-11-06',keysAtA,16000],
    ['2026-11-07',null,20000],['2026-11-08',0,0],['2026-11-09',keysAtA,4800],
    [today,keysAtA,17000],['2026-11-11',500000,99999]
  ]){
    if(keys!==null)d.sources.keystats.days.push({date,keyPresses:keys});
    if(words!==null)d.sources.writing.days.push({date,words});
  }
  return d;
}
check('achievement counts include only complete active days through the selected date',()=>{
  const d=achievementSnapshot();
  const initial=model.build(d,'2026-10-31').achievements;
  assert.deepEqual(initial,{countedDays:0,counts:{S:0,SS:0,SSS:0,SSSS:0},best:null,previousBest:null,record:null});
  const before=model.build(d,'2026-11-02').achievements;
  assert.deepEqual(before.counts,{S:1,SS:0,SSS:0,SSSS:0});
  assert.equal(before.countedDays,2);
  const after=model.build(d).achievements;
  assert.deepEqual(after.counts,{S:1,SS:2,SSS:1,SSSS:3});
  assert.equal(after.countedDays,8);
  assert.deepEqual(after.best,{score:displayed(260),date:today});
  assert.deepEqual(after.previousBest,{score:displayed(250),date:'2026-11-05'});
});
check('first, new, tied and ordinary days are distinct, including a genuine zero-point first score',()=>{
  const d=achievementSnapshot(),achieve=date=>model.build(d,date).achievements;
  const first=achieve('2026-11-01');
  assert.equal(first.record,'first');
  assert.equal(first.previousBest,null);
  assert.deepEqual(first.best,{score:0,date:'2026-11-01'});
  assert.equal(achieve('2026-11-02').record,'new');
  const tie=achieve('2026-11-06');
  assert.equal(tie.record,'tie');
  assert.deepEqual(tie.best,{score:displayed(250),date:'2026-11-05'});
  assert.deepEqual(tie.previousBest,tie.best);
  for(const date of ['2026-11-07','2026-11-08','2026-11-09']){
    const next=achieve(date);
    assert.equal(next.record,null);
    assert.deepEqual(next.best,tie.best);
  }
  assert.equal(achieve(today).record,'new');
});
check('writing corrections reattribute exact-tier counts and recalculate records without double counting',()=>{
  const d=achievementSnapshot(),before=model.build(d).achievements;
  d.sources.writing.days.find(day=>day.date==='2026-11-03').words=22000;
  const corrected=model.build(d).achievements;
  assert.equal(corrected.countedDays,before.countedDays);
  assert.deepEqual(corrected.counts,{S:1,SS:1,SSS:1,SSSS:4});
  assert.deepEqual(corrected.previousBest,{score:displayed(310),date:'2026-11-03'});
  assert.deepEqual(corrected.best,corrected.previousBest);
  assert.equal(corrected.record,null);
});
check('historical peaks rank by total points independently of the writing grade gate',()=>{
  const d=snapshot(keysAtA,16000,[500000,...Array(9).fill(keysAtA)]);
  const a=model.build(d).achievements;
  assert.equal(model.build(d,'2026-11-09').grade,'A');
  assert(a.previousBest.score>200);
  assert.deepEqual(a.best,a.previousBest);
  assert.deepEqual(a.counts,{S:0,SS:0,SSS:0,SSSS:1});
  assert.equal(a.record,null);
});
check('historical grades agree with individually selected days and normalize writing once per build',()=>{
  let normalizations=0,projections=0;
  const spyModel=model.createActivityScoreModel({
    writing:{
      ...Writing,
      normalize(source){normalizations++;return Writing.normalize(source);},
      observedDaysFromNormalized(data){projections++;return Writing.observedDaysFromNormalized(data);}
    }
  });
  const d=achievementSnapshot();
  assert.deepEqual(JSON.parse(JSON.stringify(spyModel.build(d))),model.build(d));
  assert.deepEqual([normalizations,projections],[1,1]);
  const peakDate='2026-11-01';
  d.sources.keystats.days.find(day=>day.date===peakDate).keyPresses=200000;
  d.sources.writing.days.push({date:peakDate,words:10000});
  const counts={S:0,SS:0,SSS:0,SSSS:0};
  let days=0,best=null;
  for(const row of d.sources.keystats.days){
    if(row.date>today)continue;
    const daily=model.build(d,row.date);
    if(!daily.grade)continue;
    days++;
    if(Object.hasOwn(counts,daily.grade))counts[daily.grade]++;
    if(best===null||daily.score>best.score||(daily.score===best.score&&row.date<best.date)){
      best={date:row.date,score:daily.score};
    }
  }
  const history=model.build(d).achievements;
  assert.deepEqual([history.countedDays,history.counts,history.best],[days,counts,best]);
});
check('explicit shortcut-actions.json input matches the default model output',()=>{
  const actions=JSON.parse(fs.readFileSync(path.resolve(__dirname,'../../crates/core/shortcut-actions.json'),'utf8'));
  const explicit=model.createActivityScoreModel({writing:Writing,actions});
  for(const [keys,words] of [[0,0],[50000,2000],[null,6000],[0,10000]]){
    const d=snapshot(keys,words);
    assert.equal(JSON.stringify(explicit.build(d)),JSON.stringify(model.build(d)));
  }
});
// The rare physical key and rare shortcut can be varied independently. Both
// sources record an ordinary, frequently used item on the preceding days.
function heatSnapshot(quietDays=30, rareKeys=1, rareActions=0, peakDayKeys=0){
  const d=snapshot(null,null,[]);
  d.sources.space={started:Writing.shift(today,-40)+' 00:00',days:[]};
  for(let back=quietDays+1;back>=0;back--){
    const date=Writing.shift(today,-back);
    const cold=back===0?rareKeys:Number(back>quietDays);
    const hot=back===0?peakDayKeys:3000;
    const physicalKeyCounts={};
    if(hot)physicalKeyCounts.A=hot;
    if(cold)physicalKeyCounts.F7=cold;
    d.sources.keystats.days.push({date,keyPresses:hot+cold,physicalKeyCounts});
    const shortcuts=back===0?rareActions:Number(back>quietDays);
    const frequent=back===0?0:2000;
    const actions=[];
    if(frequent)actions.push({id:7,left:frequent,right:0});
    if(shortcuts)actions.push({id:41,left:shortcuts-1,right:1});
    d.sources.space.days.push({date,leftCombo:frequent+Math.max(0,shortcuts-1),rightCombo:shortcuts?1:0,actions});
  }
  return d;
}
function near(actual,expected){
  assert(Math.abs(actual-expected)<1e-7,`expected ${expected}, received ${actual}`);
}
check('a thirty-day absence pays 500, 400 and 320 hot-key equivalents on successive presses',()=>{
  let previous=0;
  for(const [i,ratio] of [500,400,320,256].entries()){
    const d=heatSnapshot(30,i+1),r=model.build(d),h=r.heat;
    near(h.keyUnits-previous,.8*ratio);
    near(h.highlight.lastRatio,ratio);
    assert.deepEqual([h.highlight.kind,h.highlight.id,h.highlight.dormantDays,h.highlight.count],['key','F7',30,i+1]);
    near(h.highlight.firstRatio,500);
    near(h.highlight.nextRatio,ratio*.8);
    assert.equal(part(r,'keys').value,i+1);
    assert.equal(h.effectiveKeys,Math.floor(h.keyUnits));
    assert.equal(r.grade?.startsWith('S'),false);
    previous=h.keyUnits;
  }
  assert(model.build(heatSnapshot(30,5)).heat.keyUnits<model.build(heatSnapshot(30,0,0,3000)).heat.keyUnits);
});
check('the same analytic curve permits cold-key and shortcut gains even with few physical presses',()=>{
  const data=heatSnapshot(30,3,20),rare=model.build(data);
  const physical=part(rare,'keys').value,ordinary=score(physical,null,[]);
  assert(rare.heat.comboBoost>0);
  assert(rare.heat.effectiveKeys>physical);
  assert(rare.baseScore>ordinary.baseScore);
  assert.equal(rare.baseScore,behaviorPoints(rare.heat.effectiveKeys,0));
  assert.equal(rare.equation.keyboard.value,rare.heat.effectiveKeys);
});
check('quiet days grow continuously between milestones and stop increasing after day thirty',()=>{
  for(const [days,ratio] of [[7,25],[8,30],[14,60],[21,150],[29,150+350*8/9],[30,500],[35,500]]){
    const {heat}=model.build(heatSnapshot(days));
    near(heat.highlight.firstRatio,ratio);
    near(heat.keyUnits,.8*ratio);
  }
});
check('incomplete, absent and unlabelled history interrupt verified absence',()=>{
  for(const damage of ['missing-date','total-only','unlabelled']){
    const d=heatSnapshot(),rows=d.sources.keystats.days;
    const ix=rows.findIndex(r=>r.date===Writing.shift(today,-4));
    if(damage==='missing-date')rows.splice(ix,1);
    if(damage==='total-only')delete rows[ix].physicalKeyCounts;
    if(damage==='unlabelled')rows[ix].keyPresses++;
    const r=model.build(d);
    assert.equal(r.heat.highlight,null);
    assert(r.heat.keyUnits<400);
  }
  const d=heatSnapshot(),oneDay=d.sources.keystats.days.at(-1);
  d.sources.keystats.days=[oneDay];
  assert.equal(model.build(d).heat.keyUnits,1);
  assert.equal(model.build(d).heat.highlight,null);
});
check('using a key yesterday resets its return multiplier even with otherwise cold history',()=>{
  const d=heatSnapshot(),yesterday=d.sources.keystats.days.at(-2);
  yesterday.physicalKeyCounts.F7=1;
  yesterday.keyPresses++;
  const heat=model.build(d).heat;
  assert.equal(heat.highlight,null);
  near(heat.keyUnits,1.65);
});
check('seven-day heat discounts older use and expires at the eighth calendar day',()=>{
  function contribution(age){
    const d=heatSnapshot(10),rows=d.sources.keystats.days;
    // One recent use prevents the longer return bonus from affecting this comparison.
    for(const row of rows){
      const cold=row.date===Writing.shift(today,-age)?400:row.date>=Writing.shift(today,-1)?1:0;
      row.physicalKeyCounts={A:3000,F7:cold};
      row.keyPresses=3000+cold;
    }
    const r=model.build(d).heat.keyUnits;
    delete rows.at(-1).physicalKeyCounts.F7;
    rows.at(-1).keyPresses--;
    return r-model.build(d).heat.keyUnits;
  }
  assert(contribution(2)<contribution(7));
  assert(contribution(7)<contribution(8));
});
check('a returning combo modifies the same keyboard pool, with bounds independent of writing',()=>{
  let previous=0;
  for(const [i,ratio] of [500,400,320].entries()){
    const d=heatSnapshot(30,0,i+1,10000),r=model.build(d),h=r.heat;
    near(h.keyUnits,8000);
    near(h.comboUnits-previous,.25*ratio);
    assert.equal(h.highlight.kind,'combo');
    assert.equal(String(h.highlight.id),'41');
    near(h.highlight.lastRatio,ratio);
    const logDet=Math.log1p(h.comboUnits/model.rules.comboScale);
    near(h.comboLogDet,logDet);
    near(h.comboBoost,model.rules.comboMaxBoost*(1-Math.exp(-logDet/model.rules.comboTau)));
    assert.equal(h.effectiveKeys,Math.floor(h.keyUnits*(1+h.comboBoost)));
    previous=h.comboUnits;
  }
  const capped=model.build(heatSnapshot(30,0,4000,100)),empty=model.build(heatSnapshot(30,0,4000,0));
  assert(capped.heat.comboBoost>0 && capped.heat.comboBoost<=.10);
  assert.equal(capped.heat.effectiveKeys,Math.floor(80*(1+capped.heat.comboBoost)));
  assert.equal(empty.heat.comboBoost,0);
  assert.equal(empty.score,0);
  assert.equal(empty.grade,null);
  const d=heatSnapshot(30,0,4000,1000000),noWords=model.build(d);
  assert(noWords.score>190);
  assert.equal(noWords.grade,'A');
  d.sources.writing.days.push({date:today,words:10000});
  assert.equal(model.build(d).grade,'SSSS');
});
check('the journal uses the same heat-adjusted history as individual days',()=>{
  const d=heatSnapshot(30,3,2,3000);
  const rows=d.sources.keystats.days.slice(0,-1).map(row=>model.build(d,row.date));
  const day=model.build(d);
  assert.equal(day.achievements.previousBest.score,Math.max(...rows.map(r=>r.score)));
  d.sources.keystats.days.reverse();
  d.sources.space.days.reverse();
  assert.deepEqual(model.build(d),day);
});
function comboHeat(uses,keys=100000){
  // The first day has neutral per-use weights, so these are the exact matrix inputs.
  const d=snapshot(keys,null,[]);
  if(uses!==null){
    const actions=uses.map(([id,left])=>({id,left,right:0}));
    d.sources.space={days:[{date:today,leftCombo:actions.reduce((sum,a)=>sum+a.left,0),rightCombo:0,actions}]};
  }
  return model.build(d).heat;
}
check('same, overlapping and independent action directions have the predicted determinants',()=>{
  const q=model.rules.comboScale,t=100/q;
  const single=comboHeat([[7,200]]),same=comboHeat([[5,100],[7,100]]);
  const partial=comboHeat([[7,100],[17,100]]),independent=comboHeat([[7,100],[41,100]]);
  // det(I+t aa' + t bb') = 1+2t+t²(1−(a'b)²) for unit vectors.
  // Movement and selection share one of the selection action's two directions.
  for(const [h,det] of [[single,1+2*t],[same,1+2*t],[partial,1+2*t+.5*t*t],[independent,(1+t)**2]]){
    near(h.comboUnits,200);
    near(h.comboLogDet,Math.log(det));
    near(h.comboBoost,model.rules.comboMaxBoost*(1-Math.exp(-Math.log(det)/model.rules.comboTau)));
    assert.equal(h.effectiveKeys,Math.floor(100000*(1+h.comboBoost)));
  }
  assert.equal(same.effectiveKeys,single.effectiveKeys);
  assert(partial.effectiveKeys>same.effectiveKeys && independent.effectiveKeys>partial.effectiveKeys);
  near(independent.comboLogDet,comboHeat([[41,100],[7,100]]).comboLogDet);
});
check('the marginal benefit of repeated uses drops and the multiplier has a finite ceiling',()=>{
  let previousBoost=0,previousGain=Infinity;
  for(const n of [1,2,3,4,5,6]){
    const {comboBoost}=comboHeat([[7,n*50]]),gain=comboBoost-previousBoost;
    assert(gain>0 && gain<previousGain);
    previousBoost=comboBoost;
    previousGain=gain;
  }
  // At highly unequal scales a naïve determinant or a cancellation on a
  // nearly rank-one block could erase the orthogonal unit contribution.
  const n=Number.MAX_SAFE_INTEGER-1,q=model.rules.comboScale;
  const huge=comboHeat([[17,n],[7,1]]);
  const expectedDet=1+n/q+1/q+(n/q)*(.5/q);
  near(huge.comboLogDet,Math.log(expectedDet));
  assert(Number.isFinite(huge.comboBoost) && huge.comboBoost>previousBoost && huge.comboBoost<=model.rules.comboMaxBoost);
});
check('future IDs share an other direction; missing and observed zero combo days remain distinct',()=>{
  const missing=comboHeat(null),zero=comboHeat([]);
  assert.deepEqual([missing.comboUnits,missing.comboLogDet,missing.comboBoost],[null,null,0]);
  assert.deepEqual([zero.comboUnits,zero.comboLogDet,zero.comboBoost],[0,0,0]);
  const future=comboHeat([[101,100],[102,100]]);
  near(future.comboLogDet,Math.log1p(200/model.rules.comboScale));
  assert(comboHeat([[101,100],[7,100]]).comboLogDet>future.comboLogDet);
  assert.equal(missing.effectiveKeys,zero.effectiveKeys);
});
check('combo coverage gaps cannot create a thirty-day return, and calendar corrections reprice it',()=>{
  const d=heatSnapshot(30,0,1,10000),missing=d.sources.space.days.at(-2);
  delete missing.actions;
  assert.equal(model.build(d).heat.highlight,null);
  missing.actions=[{id:7,left:2000,right:0}];
  assert.equal(model.build(d).heat.highlight.firstRatio,500);
  missing.actions.push({id:41,left:0,right:1});
  missing.rightCombo++;
  assert.equal(model.build(d).heat.highlight,null);
});
check('a single hot press still counts as an activity day when rounded effective input is zero',()=>{
  const d=heatSnapshot(30,0,0,1),r=model.build(d);
  assert.deepEqual([r.heat.effectiveKeys,r.score,r.grade],[0,0,'E']);
});
check('the selected equation reproduces both components from its published operands',()=>{
  // Verify the displayed operands independently of the model's intermediates.
  function scaled(decimal){
    const [whole,fraction='']=decimal.split('.');
    assert(fraction.length<=3);
    return BigInt(whole)*1000n+BigInt(fraction.padEnd(3,'0'));
  }
  function evaluate(t){
    return t.base+Number((BigInt(t.value)*1000n-scaled(t.start))*BigInt(t.gain)/scaled(t.span));
  }
  for(const target of [45665,50000,53577]){
    for(const k of [0,1,200,300,1000,4567,target-1,target,target+1,120000])for(const words of [0,1,4799,4800,4801,5999,6000,9664,10000,10001,Number.MAX_SAFE_INTEGER]){
      const d=snapshot(k,words,Array(5).fill(target));
      d.sources.keystats.days.at(-1).scrollDistance=12345.75;
      const r=model.build(d),e=r.equation;
      assert.deepEqual(e.keyboard,{value:k,mix:null,letterTotal:null,letterSquares:null,edits:null,navigation:null,navCombos:null,weight,scale,tailStep:2000,partial:true});
      assert(!Object.hasOwn(e,'entryLimit'));
      assert.deepEqual([e.writing.value,e.scroll.value,e.scroll.step],[words,12345.75,5000]);
      const parts=[behaviorPoints(e.keyboard.value,e.keyboard.mix??0),evaluate(e.writing),Math.floor(e.scroll.value/e.scroll.step)];
      assert.deepEqual(parts,[r.baseScore,r.writingPoints,r.scrollPoints]);
      const raw=parts.reduce((a,b)=>a+b);
      assert.equal(raw,r.rawScore);
      assert.equal(displayed(raw),r.score);
    }
  }
});
check('the equation selects the dated effective input and preserves missing readings',()=>{
  const d=heatSnapshot(30,2,1,3000),r=model.build(d);
  assert.equal(r.equation.keyboard.value,r.heat.effectiveKeys);
  assert.notEqual(r.equation.keyboard.value,part(r,'keys').value);
  assert.equal(r.equation.writing,null);
  assert.equal(r.equation.scroll,null);
  const prior=model.build(d,Writing.shift(today,-1));
  assert.equal(prior.equation.keyboard.value,prior.heat.effectiveKeys);
  const row=d.sources.keystats.days.at(-1);
  d.sources.writing.days.push({date:today,words:0});
  row.scrollDistance=0;
  assert.deepEqual(model.build(d).equation.scroll,{value:0,step:5000});
  assert.equal(model.build(d).equation.writing.value,0);
  delete row.keyPresses;
  assert.equal(model.build(d).equation,null);
});
check('seven-day keyboard history uses observed counts through the selected calendar date',()=>{
  const data=snapshot(null,null,[]),days=data.sources.keystats.days;
  for(const [date,keyPresses] of [
    ['2024-02-25',0],['2024-02-26',1.5],['2024-02-29',24],['2024-03-01',7],['2024-03-02',500]
  ])days.push({date,keyPresses});
  const history=model.build(data,'2024-03-01').keyHistory;
  assert.deepEqual(history.map(day=>day.date),['2024-02-24','2024-02-25','2024-02-26','2024-02-27','2024-02-28','2024-02-29','2024-03-01']);
  assert.deepEqual(history.map(day=>day.value),[null,0,null,null,null,24,7]);
  const shifted=model.build(data,'2024-03-02').keyHistory;
  assert.deepEqual(shifted.slice(0,6),history.slice(1));
  assert.deepEqual(shifted.at(-1),{date:'2024-03-02',value:500});
});
check('seven-day keyboard history agrees with raw rather than weighted keys and preserves invalid sources',()=>{
  const data=heatSnapshot(30,2,1,3000),report=model.build(data);
  const latest=report.keyHistory.at(-1).value;
  assert.equal(latest,part(report,'keys').value);
  assert.notEqual(latest,report.heat.effectiveKeys);
  data.sources.keystats.days.push({...data.sources.keystats.days.at(-1)});
  assert.deepEqual(model.build(data).keyHistory.map(day=>day.value),Array(7).fill(null));
});
console.log('Activity score checks passed: '+checks);
