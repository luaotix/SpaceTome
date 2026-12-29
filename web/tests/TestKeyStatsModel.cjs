/* Meaningful model checks on synthetic in-memory fixtures only. */
'use strict';
const deviceProfile = require('../src/shared/device-profile.js');
const keyboardProfile = require('../../docs/examples/alice.json');
deviceProfile.useDeviceProfile({keyboardProfile});
const assert = require('node:assert/strict');
const model = require('../src/keyboard/keystats-model.js');
const keyPositions = require('../src/keyboard/key-positions.js');
let checks = 0;
function check(name, action) { action(); checks++; console.log(`PASS ${name}`); }
function app(keys, clicks, scroll, labels = {A: keys}, name = 'Editor') {
  return {AppName: name, DisplayName: name, KeyPresses: keys, KeyPressCounts: labels,
    LeftClicks: clicks, RightClicks: 0, MiddleClicks: 0, SideBackClicks: 0, SideForwardClicks: 0, ScrollDistance: scroll};
}
function day(date, keys, clicks, distance, scroll, peak, apps = {}) {
  return {date, keyPresses: keys, keyPressCounts: {A: keys}, leftClicks: clicks,
    rightClicks: 0, middleClicks: 0, sideBackClicks: 0, sideForwardClicks: 0,
    mouseDistance: distance, scrollDistance: scroll, peakKPS: peak, peakCPS: peak / 2, appStats: apps};
}
const rows = [day('2026-11-01', 10, 3, 500, 2, 7, {Editor: app(10, 3, 2)}),
  day('2026-11-03', 20, 5, 2000, 8, 4, {editor: app(12, 2, 6), Browser: app(8, 3, 2, {A: 8}, 'Browser')})];
check('additive counts and peaks use different aggregation', () => {
  const s = model.summarize(rows); assert.equal(s.keyPresses, 30); assert.equal(s.mouseClicks, 8);
  assert.equal(s.mouseDistance, 2500); assert.equal(s.scrollDistance, 10); assert.equal(s.peakKPS, 7); assert.equal(s.peakCPS, 3.5);
});
check('volume event rankings join both sources and retain original labels, app scope and gaps', () => {
  const old = day('2026-12-02', 8, 0, 0, 0, 0, { Editor: app(3, 0, 0, {VolUp:3}) });
  old.keyPressCounts = {VolUp:3, 'Ctrl+VolUp':2, VolDown:2, VolMute:1};
  const direct = day('2026-12-04', 13, 0, 0, 0, 0, { editor: app(4, 0, 0, {VolumeUp:4}) });
  direct.keyPressCounts = {VolumeUp:4, 'Ctrl+VolumeUp':3, VolumeDown:5, VolumeMute:1};
  const days = [old, direct], before = JSON.stringify(days);
  const counts = model.summarize(days).keyPressCounts, rank = model.keyRanking(counts, keyPositions);
  assert.equal(rank.total, 21);
  assert.deepEqual(Object.fromEntries(rank.items.map(({key,count}) => [key,count])),
    {VolumeUp:7, VolumeDown:7, 'Ctrl+VolumeUp':5, VolumeMute:2});
  assert.deepEqual(rank.items.find(row => row.key === 'VolumeUp').sourceLabels, ['VolUp','VolumeUp']);
  assert.deepEqual(model.eventLabelParts(counts, 'VolumeUp'), [{label:'VolUp',count:3},{label:'VolumeUp',count:4}]);
  assert.deepEqual(model.keyHistory(days, 'VolUp', {appId:'editor'}).map(r => r.value), [3,null,4]);
  assert.deepEqual(model.keyHistory(days, 'Ctrl+VolumeUp').map(r => r.value), [2,null,3]);
  assert.equal(JSON.stringify(days),before);
});
check('application names merge case-insensitively and retain every key label', () => {
  const s = model.summarize(rows); assert.equal(Object.keys(s.appStats).length, 2);
  assert.equal(s.appStats.editor.keyPresses, 22); assert.equal(s.appStats.editor.keyPressCounts.A, 22);
  assert.equal(s.appStats.editor.mouseClicks, 5); assert.equal(s.appStats.editor.scrollDistance, 8);
});
check('app distances and peaks are unavailable rather than zero', () => {
  const a = model.summarize(rows).appStats.editor;
  assert.equal(a.mouseDistance, null); assert.equal(a.peakKPS, null); assert.equal(a.peakCPS, null);
});
check('date-scoped app panels reuse recorded names while keeping their own counts and process IDs', () => {
  const entry = (id, title, keys) => ({ ...app(keys, 1, 0), AppName: id, DisplayName: title });
  const days = [
    { date:'2026-12-01', appStats:{ HipsTray:entry('HipsTray','原有名称',8), uTools:entry('uTools','uTools',4),
      old:entry('old','仅首日出现',3) } },
    { date:'2026-12-02', appStats:{ hipstray:entry('hipstray','火绒安全软件托盘程序',2),
      second:entry('second','火绒安全软件托盘程序',3) } },
    { date:'2026-12-03', appStats:{ hipstray:entry('hipstray','hipstray',7), utools:entry('utools','utools',1),
      second:entry('second','second',5) } }
  ];
  const original = structuredClone(days), subset = [days[2]];
  const summary = model.summarize(subset, days);
  const ranked = model.rankedApplications(subset, 'keyPresses', days);
  assert.deepEqual(ranked.map(({id,displayName,keyPresses}) => [id,displayName,keyPresses]), [
    ['hipstray','火绒安全软件托盘程序',7], ['second','火绒安全软件托盘程序',5], ['utools','uTools',1]
  ]);
  assert.equal(summary.appStats.hipstray.displayName, ranked[0].displayName);
  assert.equal(summary.appStats.hipstray.appName, 'hipstray');
  assert.equal(summary.appStats.hipstray.keyPresses, 7);
  assert.equal(summary.appStats.old, undefined);
  assert.equal(model.rankedApplications([days[0]], 'mouseClicks', days)
    .find(app => app.id === 'hipstray').displayName, ranked[0].displayName);
  assert.deepEqual(days, original);
});
check('case variants in one day preserve both app records', () => {
  const row = day('2026-11-01', 7, 4, 0, 5, 0, {Editor: app(3, 1, 2), editor: app(4, 3, 3)});
  const s = model.summarize([row]);assert.equal(Object.keys(s.appStats).length, 1);
  assert.equal(s.appStats.editor.keyPresses, 7);assert.equal(s.appStats.editor.keyPressCounts.A, 7);
  assert.equal(s.appStats.editor.mouseClicks, 4);assert.equal(s.appStats.editor.scrollDistance, 5);
});
check('lightweight app rankings match detailed names, order and missing readings without opening key maps', () => {
  const both = day('2026-11-02', 4, 2, 0, 0, 2, {
    Editor: {...app(1, 2, 0), DisplayName: 'Editor Pro'}, EDITOR: app(3, 0, 0), Viewer: app(0, 0, 0)
  });
  for (const days of [[...rows, both], [both, {date:'2026-11-04'}], [both, {date:'2026-11-04',appStats:{editor:null}}]]) {
    const input = structuredClone(days);
    const expected = model.summarize(input);
    const trap = () => { throw Error('scalar reading opened a key map'); };
    for (const row of input) {
      for (const field of ['keyPressCounts','physicalKeyCounts']) Object.defineProperty(row, field, { get:trap });
      for (const record of Object.values(row.appStats || {})) if (record) {
        for (const field of ['KeyPressCounts','PhysicalKeyCounts']) Object.defineProperty(record, field, { get:trap });
      }
    }
    for (const field of ['keyPresses','mouseClicks','scrollDistance']) {
      const project = ({id,appName,displayName,[field]:value}) => ({id,appName,displayName,[field]:value});
      assert.deepEqual(model.rankedApplications(input,field),model.apps(expected,field).map(project));
      for (const row of input) for (const id of ['', 'editor', 'absent']) {
        const original = days.find(day => day.date === row.date);
        const detailed = model.summarize([original]);
        const knownApp = detailed.appStats[id];
        const value = !id ? detailed[field] : knownApp?.[field] ?? (original.appStats && !Object.keys(original.appStats).some(key => key.toLowerCase() === id) ? 0 : null);
        assert.equal(model.dayMetric(row,field,id),value);
      }
    }
  }
});
check('known absent app is zero, missing day is unknown', () => {
  const series = model.dailySeries(rows, 'keyPresses', {start: '2026-11-01', end: '2026-11-03', appId: 'Browser'});
  assert.deepEqual(series.map(p => p.value), [0, null, 8]);
});
check('missing metrics are not silently summed as zeros', () => {
  const partial = structuredClone(rows); delete partial[1].middleClicks; delete partial[1].mouseDistance;
  const s = model.summarize(partial); assert.equal(s.mouseClicks, null); assert.equal(s.mouseDistance, null);
  assert.equal(s.keyPresses, 30); assert.equal(s.coverage.metrics.mouseDistance, 1);
});
check('missing application dictionary does not become a zero day', () => {
  const partial = structuredClone(rows);delete partial[0].appStats;
  const s = model.summarize(partial);assert.equal(s.appStats.editor.keyPresses, null);
  assert.deepEqual(model.dailySeries(partial, 'keyPresses', {appId: 'Editor'}).map(p => p.value), [null, null, 12]);
});
check('empty and known-zero periods remain different', () => {
  assert.equal(model.summarize([]).keyPresses, null);
  assert.equal(model.summarize([day('2026-11-01', 0, 0, 0, 0, 0)]).keyPresses, 0);
});
check('date filtering uses inclusive local calendar dates without inventing days', () => {
  assert.deepEqual(model.range(rows, 'today', '2026-11-03').map(d => d.date), ['2026-11-03']);
  assert.equal(model.range(rows, 'day', '2026-11-03', '2026-11-02').length, 0);
  assert.deepEqual(model.bounds(rows, '7', '2026-11-03'), {start: '2026-10-28', end: '2026-11-03'});
  assert.deepEqual(model.bounds(rows, '30', '2026-11-03'), {start: '2026-10-05', end: '2026-11-03'});
});
check('duplicate dates cannot be accidentally double counted', () => assert.throws(() => model.summarize([rows[0], rows[0]]), /重复/));
check('series retains gaps and exact selected app values', () => {
  assert.deepEqual(model.dailySeries(rows, 'mouseDistance').map(p => p.value), [500, null, 2000]);
  assert.deepEqual(model.keyHistory(rows, 'A', {appId: 'EDITOR'}).map(p => p.value), [10, null, 12]);
  assert.deepEqual(model.keyHistory(rows, 'Unknown').map(p => p.value), [0, null, 0]);
});
check('unknown key dictionaries remain unavailable', () => {
  const partial = structuredClone(rows); delete partial[0].keyPressCounts;
  assert.equal(model.summarize(partial).keyPressCounts, null);
  assert.equal(model.keyHistory(partial, 'A')[0].value, null);
});
check('mouse formatting uses the captured coefficient and never stored formatted strings', () => {
  assert.equal(model.formatDistance(20000, {mouseMetersPerPixel: .00005, mouseDistanceUnit: 'auto'}), '1.0 m');
  assert.equal(model.formatDistance(20000, {mouseMetersPerPixel: .0001, mouseDistanceUnit: 'auto'}), '2.0 m');
  assert.equal(model.formatDistance(20000, {mouseMetersPerPixel: .00005, mouseDistanceUnit: 'px'}), '20,000 px');
  assert.equal(model.formatDistance(20000, {}), '20,000 px'); assert.equal(model.formatDistance(null), '—');
});
check('application sorting and query share the same reviewed summaries', () => {
  const s = model.summarize(rows); assert.equal(model.apps(s, 'scroll')[0].id, 'editor');
  assert.equal(model.apps(s, 'keys', 'brow')[0].id, 'browser');
  assert.equal(model.apps(s, 'name', 'missing').length, 0);
});
check('model never mutates the retained source object', () => {
  const before = JSON.stringify(rows);model.summarize(rows);model.range(rows, 'all', '2026-11-03');
  model.dailySeries(rows, 'keyPresses');model.keyHistory(rows, 'A');assert.equal(JSON.stringify(rows), before);
});
check('prototype-looking key labels are retained as ordinary data', () => {
  const row = day('2026-11-01', 3, 0, 0, 0, 0);row.keyPressCounts = JSON.parse('{"__proto__":2,"constructor":1}');
  const counts = model.summarize([row]).keyPressCounts;assert.equal(counts.__proto__, 2);assert.equal(counts.constructor, 1);
});
check('persisted main-key counts aggregate globally and for applications', () => {
  const input=structuredClone(rows);
  input[0].physicalKeyCounts={LCtrl:2,C:8};input[1].physicalKeyCounts={C:20};
  input[0].appStats.Editor.PhysicalKeyCounts={LCtrl:2,C:8};
  input[1].appStats.editor.PhysicalKeyCounts={C:12};input[1].appStats.Browser.PhysicalKeyCounts={C:8};
  const summary=model.summarize(input);
  assert.deepEqual({...summary.primaryKeyCounts},{LCtrl:2,C:28});
  assert.deepEqual({...summary.appStats.editor.primaryKeyCounts},{LCtrl:2,C:20});
  assert.equal(model.summarize(rows).primaryKeyCounts,null);
});
check('hand totals use stored corrected counts, preserve Shift sides and do not count held modifiers', () => {
  const input=day('2026-11-01',100,0,0,0,0);
  input.keyPressCounts={'Ctrl+C':80,LShift:10,RShift:10};
  input.physicalKeyCounts={C:5,LShift:2,RShift:3,Space:7,F13:4,Ctrl:1,F22:2};
  const profile=model.handProfile([input],{today:'2026-11-03'},keyPositions);
  assert.equal(profile.participations,24);assert.equal(profile.averageParticipations,24);
  assert.equal(profile.fingers.find(f=>f.id==='LP').count,2);
  assert.equal(profile.fingers.find(f=>f.id==='RP').count,3);
  assert.equal(profile.fingers.find(f=>f.id==='LT').count,7);
  assert.equal(profile.fingers.find(f=>f.id==='RT').count,4);
  assert.deepEqual(profile.unknown.map(k=>[k.key,k.count]),[['F22',2],['Ctrl',1]]);
  assert.equal(profile.hands.left.count+profile.hands.right.count+profile.unassigned,24);
});
check('key position history reads the stored physical counts before opening legacy event labels', () => {
  const physical = day('2026-12-03', 3, 0, 0, 0, 1, {Editor: app(3,0,0)});
  physical.physicalKeyCounts = {J:3};
  physical.appStats.Editor.PhysicalKeyCounts = {J:3};
  const unusedEvents = {get(){ throw Error('event labels opened despite physical counts'); }};
  Object.defineProperty(physical,'keyPressCounts',unusedEvents);
  Object.defineProperty(physical.appStats.Editor,'KeyPressCounts',unusedEvents);
  const legacy = day('2026-12-02',2,0,0,0,1,{editor:app(2,0,0,{'Ctrl+J':2})});
  legacy.keyPressCounts = {'Ctrl+J':2};
  for (const appId of ['', 'editor']) {
    assert.deepEqual(model.keyPositionHistory([legacy,physical],'J',{appId},keyPositions).map(row=>row.value), [2,3]);
  }
});
check('Fn2 tap history, daily averages and right thumb agree for stored, legacy and app records', () => {
  const one=day('2026-11-01',20,0,0,0,0,{Editor:app(5,0,0,{NumEnter:1,'Alt+NumEnter':1,Enter:3})});
  one.keyPressCounts={NumEnter:3,'Shift+NumEnter':1,F13:5,Enter:10,Fn2:1};
  one.physicalKeyCounts={NumEnter:4,F13:5,Enter:10,Fn2:1};
  const zero=day('2026-11-02',0,0,0,0,0),input=[one,zero,{date:'2026-11-03'}];
  for(const [appId,taps,thumb,mainEnter] of [['',4,10,10],['editor',2,2,3]]){
    const opts={today:'2026-11-04',appId};
    assert.deepEqual(model.keyPositionHistory(input,'Fn2Tap',opts,keyPositions).map(r=>r.value),[taps,0,null]);
    const avg=model.heatmapProfile(input,{...opts,mode:'average'});
    assert.equal(keyPositions.positionCounts(avg.counts).Fn2Tap,taps/2);
    const hands=model.handProfile(input,opts,keyPositions),finger=id=>hands.fingers.find(f=>f.id===id);
    assert.equal(finger('RT').count,thumb);assert.equal(finger('RT').breakdown.find(k=>k.key==='Fn2Tap').count,taps);
    assert.equal(finger('RP').count,mainEnter);assert.equal(hands.unassigned,0);
  }
});
check('Fn2 media actions agree with layout-specific faces, history, ranking and hands', () => {
  const raw={Right:70,'Ctrl+Right':2,Left:9,PlayPause:10,'Shift+Key179':2,NextTrack:3,NumEnter:5};
  const one=day('2026-11-01',101,0,0,0,0,{Editor:app(3,0,0,{Right:1,PlayPause:2})});
  one.keyPressCounts=raw;
  one.physicalKeyCounts={Right:72,Left:9,PlayPause:12,NextTrack:3,NumEnter:5};
  const days=[one,{date:'2026-11-02',keyPressCounts:{}},{date:'2026-11-03'}];
  assert.deepEqual(model.fn2MediaDays(days,keyPositions).map(row=>row.counts),[[12,3],[0,0],null]);
  for(const [layoutId,right,left] of [['custom',84,12],['standard108',72,9]]){
    const positions=keyPositions.positionCounts(raw,layoutId);
    assert.equal(positions.Right,right);assert.equal(positions.Left,left);
    assert.equal(Object.values(positions).reduce((a,b)=>a+b,0),101);
    assert.equal(keyPositions.keyBreakdown(raw,'Right',layoutId).reduce((s,row)=>s+row.count,0),right);
    const opts={today:'2026-11-04',layoutId};
    assert.deepEqual(model.keyPositionHistory(days,'Right',opts,keyPositions).map(row=>row.value),[right,0,null]);
    assert.equal(model.keyPositionHistory(days,'Right',{...opts,appId:'editor'},keyPositions)[0].value,layoutId==='custom'?3:1);
    const avg=model.heatmapProfile(days,{...opts,mode:'average'});
    assert.equal(keyPositions.positionCounts(avg.counts,layoutId).Right,right/2);
  }
  const hands=model.handProfile(days,{today:'2026-11-04'},keyPositions);
  for(const [id,n] of [['RI',12],['RR',84],['RT',5]])assert.equal(hands.fingers.find(f=>f.id===id).count,n);
  assert.equal(keyPositions.mediaLabel('Shift+Key179'),'Shift+Fn2 + → · 播放／暂停');
  assert.equal(model.keyRanking(raw,keyPositions).categories.find(g=>g.id==='navigation').count,96);
});
check('legacy and application hand views also count only the pressed main key', () => {
  const input=day('2026-11-01',12,0,0,0,0,{Editor:app(12,0,0,{'Ctrl+C':10,LCtrl:2})});
  input.keyPressCounts={'Ctrl+C':10,LCtrl:2};
  for(const appId of ['', 'Editor']){
    const profile=model.handProfile([input],{today:'2026-11-03',appId},keyPositions);
    assert.equal(profile.participations,12);assert.equal(profile.unassigned,0);
    assert.equal(profile.fingers.find(f=>f.id==='LP').count,2);
  }
});
check('unknown positions remain separate from measured fingers', () => {
  const input=day('2026-11-01',23,0,0,0,0);
  input.keyPressCounts={Backspace:6,'Ctrl+Backspace':3,B:5,LCtrl:2,CapsLock:7};
  input.physicalKeyCounts={Backspace:9,B:5,LCtrl:2,CapsLock:7};
  const saved=JSON.stringify(input),profile=model.handProfile([input],{today:'2026-11-03'},keyPositions);
  assert.equal(profile.fingers.find(f=>f.id==='LP').count,2);
  assert.equal(profile.fingers.find(f=>f.id==='LI').count,5);
  assert.equal(profile.unassigned,16);
  assert.equal(profile.hands.left.count+profile.hands.right.count+profile.unassigned,23);
  assert.equal(JSON.stringify(input),saved);
});
check('Backspace daily means retain fractions, include zero and exclude missing or unfinished days', () => {
  const input=[day('2026-11-01',1,0,0,0,0),day('2026-11-02',0,0,0,0,0),day('2026-11-03',0,0,0,0,0),day('2026-11-04',9,0,0,0,0)];
  input[0].keyPressCounts={Backspace:1};input[1].keyPressCounts={};delete input[2].keyPressCounts;input[3].keyPressCounts={Backspace:9};
  const profile=model.heatmapProfile(input,{mode:'average',today:'2026-11-04'}),allocated=keyPositions.positionCounts(profile.counts);
  assert.equal(profile.sampleDays,2);assert.equal(profile.missingDays,1);assert.equal(profile.total,.5);
  assert.deepEqual({...allocated},{Backspace:.5});
  assert.equal(Object.values(allocated).reduce((a,b)=>a+b,0),.5);
  const hands=model.handProfile(input,{today:'2026-11-04'},keyPositions);
  assert.equal(hands.averageDays,2);assert.equal(hands.participations,10);assert.equal(hands.averageParticipations,.5);
  assert.equal(hands.unassigned,10);
  const includingToday=model.handProfile(input,{today:'2026-11-04',includeToday:true},keyPositions);
  assert.equal(includingToday.averageDays,3);assert.equal(includingToday.averageParticipations,10/3);
});
check('application Backspace allocation keeps app scope, known absence, missing dates and totals', () => {
  const input=[day('2026-11-01',99,0,0,0,0,{Editor:app(9,0,0,{Backspace:9}),Browser:app(90,0,0,{Backspace:90})}),
    day('2026-11-02',0,0,0,0,0,{}),day('2026-11-03',8,0,0,0,0)];
  input[0].keyPressCounts={Backspace:99};delete input[2].appStats;
  const saved=JSON.stringify(input),profile=model.handProfile(input,{today:'2026-11-04',appId:'EDITOR'},keyPositions);
  assert.equal(profile.recorded,2);assert.equal(profile.missing,1);assert.equal(profile.averageDays,2);
  assert.equal(profile.participations,9);assert.equal(profile.averageParticipations,4.5);
  assert.equal(profile.hands.left.count,0);assert.equal(profile.hands.right.count,0);assert.equal(profile.unassigned,9);
  const rows=model.keyPositionHistory(input,'BackspaceRightB',{appId:'editor'},keyPositions);
  assert.deepEqual(rows.map(r=>r.value),[0,0,null]);
  const unknown=model.handProfile([input[2]],{today:'2026-11-04',appId:'Editor'},keyPositions);
  assert.equal(unknown.participations,null);assert.equal(unknown.averageParticipations,null);
  assert.equal(JSON.stringify(input),saved);
});
check('position trends use the heatmap main-key source and share allocation with event breakdowns', () => {
  const input=[day('2026-11-01',90,0,0,0,0),day('2026-11-03',0,0,0,0,0)];
  input[0].keyPressCounts={Backspace:60,'Ctrl+Backspace':30,B:5};
  input[0].physicalKeyCounts={Backspace:9,B:5};input[1].keyPressCounts={};
  const saved=JSON.stringify(input),options={start:'2026-11-01',end:'2026-11-03'};
  for(const key of ['BackspaceLeft','BackspaceRightB','BackspaceUpper']){
    assert.deepEqual(model.keyPositionHistory(input,key,options,keyPositions).map(r=>r.value),[0,null,0]);
  }
  assert.deepEqual(keyPositions.keyBreakdown({Backspace:6,'Ctrl+Backspace':3},'BackspaceRightB'),[]);
  assert.deepEqual(model.keyHistory(input,'Backspace',options).map(r=>r.value),[60,null,0]);
  assert.deepEqual(model.keyPositionHistory(input,'B',options,keyPositions).map(r=>r.value),[5,null,0]);
  assert.equal(JSON.stringify(input),saved);
});
check('108-key space and Backspace use the selected date and app for trends and daily means', () => {
  const first=day('2026-11-01',31,0,0,0,0,{Editor:app(15,0,0,{'Alt+Space':3,Key124:1,Backspace:11})});
  first.keyPressCounts={Space:8,'Ctrl+Key124':5,Backspace:18};
  first.physicalKeyCounts={Space:9,F13:4,Backspace:18};
  first.appStats.Editor.PhysicalKeyCounts={Space:2,F13:2,Backspace:11};
  const zero=day('2026-11-02',0,0,0,0,0),unknown={date:'2026-11-03'};
  const input=[first,zero,unknown],saved=JSON.stringify(input);
  for(const [appId,space,backspace] of [['',13,18],['editor',4,11]]){
    const average=model.heatmapProfile(input,{mode:'average',today:'2026-11-04',appId});
    const counts=keyPositions.positionCounts(average.counts,'standard108');
    assert.equal(average.sampleDays,2);
    for(const [key,expected] of [['SpaceCombined',space],['Backspace',backspace]]){
      assert.equal(counts[key],expected/2);
      assert.equal(keyPositions.keyBreakdown(average.events,key).reduce((s,p)=>s+p.count,0),counts[key]);
      assert.deepEqual(model.keyPositionHistory(input,key,{appId},keyPositions).map(r=>r.value),[expected,0,null]);
    }
  }
  assert.equal(JSON.stringify(input),saved);
});
check('heatmap today, lifetime total and selected date use independent date scopes', () => {
  const input=structuredClone(rows);input[0].physicalKeyCounts={C:10};input[1].physicalKeyCounts={C:20};
  assert.equal(model.heatmapProfile(input,{mode:'today',today:'2026-11-03'}).counts.C,20);
  assert.equal(model.heatmapProfile(input,{mode:'all',today:'2026-11-03'}).counts.C,30);
  assert.equal(model.heatmapProfile(input,{mode:'day',today:'2026-11-03',date:'2026-11-01'}).counts.C,10);
  assert.equal(model.heatmapProfile(input,{mode:'day',today:'2026-11-03',date:'2026-11-02'}).counts,null);
  assert.throws(()=>model.heatmapProfile(input,{mode:'day',today:'2026-11-03',date:'2026-11-04'}),/不能晚于/);
});
check('heatmap average excludes today and missing records, retains zero days and fractions', () => {
  const input=[day('2026-11-01',1,0,0,0,0),day('2026-11-02',0,0,0,0,0),day('2026-11-04',99,0,0,0,0)];
  const partial=day('2026-11-03',8,0,0,0,0);delete partial.keyPressCounts;input.push(partial);
  const result=model.heatmapProfile(input,{mode:'average',today:'2026-11-04'});
  assert.equal(result.counts.A,.5);assert.equal(result.events.A,.5);assert.equal(result.total,.5);
  assert.equal(result.sampleDays,2);assert.equal(result.missingDays,1);assert.equal(result.includesToday,false);
  assert.deepEqual(result.days.map(day=>day.date),['2026-11-01','2026-11-02']);
  assert.equal(result.period.end,'2026-11-03');
});
check('heatmap app averages count known absence as zero and unknown app dictionaries as missing', () => {
  const input=structuredClone(rows);delete input[1].appStats;
  input.push(day('2026-11-02',0,0,0,0,0,{}));
  const result=model.heatmapProfile(input,{mode:'average',today:'2026-11-04',appId:'Editor'});
  assert.equal(result.counts.A,5);assert.equal(result.sampleDays,2);assert.equal(result.missingDays,1);
  assert.equal(result.appId,'editor');
});
check('a heatmap mean with no completed dates stays unknown and source objects stay immutable', () => {
  const input=[day('2026-11-03',5,0,0,0,0)],before=JSON.stringify(input);
  const result=model.heatmapProfile(input,{mode:'average',today:'2026-11-03'});
  assert.equal(result.counts,null);assert.equal(result.events,null);assert.equal(result.sampleDays,0);
  model.heatmapProfile(input,{mode:'all',today:'2026-11-03'});
  assert.equal(JSON.stringify(input),before);
});
check('single-day key detail includes six preceding dates while keeping zero and missing distinct', () => {
  const input=[day('2026-11-01',10,0,0,0,0),day('2026-11-03',0,0,0,0,0),day('2026-11-06',8,0,0,0,0),day('2026-11-09',13,0,0,0,0)];
  const period=model.keyTrendWindow(input,{start:'2026-11-09',end:'2026-11-09'});
  assert.deepEqual(period,{start:'2026-11-03',end:'2026-11-09'});
  assert.deepEqual(model.keyHistory(input,'A',period).map(r=>r.value),[0,null,null,8,null,null,13]);
});
check('historical key detail ends at the selected date and stops before unavailable source history', () => {
  const period=model.keyTrendWindow(rows,{start:'2026-11-03',end:'2026-11-03'});
  assert.deepEqual(period,{start:'2026-11-01',end:'2026-11-03'});
  assert.deepEqual(model.keyHistory(rows,'A',{...period,appId:'Browser'}).map(r=>r.value),[0,null,8]);
});
check('multi-day key selections retain their requested period', () => {
  const period={start:'2026-11-01',end:'2026-11-03'};
  assert.deepEqual(model.keyTrendWindow(rows,period),period);
  const invalid={start:'2026-11-03',end:'2026-11-02'};
  assert.deepEqual(model.keyHistory(rows,'A',model.keyTrendWindow(rows,invalid)),[]);
});
check('a single day before source coverage remains unknown rather than showing later activity', () => {
  const period=model.keyTrendWindow(rows,{start:'2026-10-31',end:'2026-10-31'});
  assert.deepEqual(model.keyHistory(rows,'A',period).map(r=>r.value),[null]);
  assert.throws(()=>model.keyTrendWindow(rows,{start:'2026-02-30',end:'2026-02-30'}),/无效/);
});
console.log(`${checks} KeyStats model checks passed`);
