/* Run entirely in memory. No personal data, observer or browser needed. */
'use strict';
const assert = require('node:assert/strict');
const { move, spots, room, safe, level } = require('../src/themes/tide/floor.js');
const { exhibition, label } = require('../src/themes/tide/model.js');
const { layouts } = require('../src/keyboard/keyboard-heatmap-view.js');
const { allocatePositions, primaryKeyCounts, isUnreportedPosition } = require('../src/keyboard/key-positions.js');
const { scoreForDisplay } = require('../src/score/activity-score-model.js');

function check(name, fn) {
  fn();
  console.log('PASS', name);
}
const same = (a, b) => assert.ok(Math.abs(a-b) < 1e-6, a+' != '+b);
check('all landing points, save and restore', () => {
  for (const [key,p] of Object.entries(spots)) {
    assert.ok(safe(p), key);
    const above = ['bridge','terrace'].includes(key);
    assert.equal(room(p), above ? 'home' : key);
    same(level(p), above ? 7.6 : 0);
    assert.ok(safe(JSON.parse(JSON.stringify(p))));
  }
  assert.ok(!safe({...spots.home, pitch:NaN}));
  assert.ok(!safe({...spots.bridge, x:77}));
});
check('walk up one ramp, cross the real overhead gallery, descend the other', () => {
  for (const s of [-1,1]) {
    let p = spots.home;
    const walk = (x,z) => {
      p = move(p, x-p.x,z-p.z);
      assert.ok(safe(p)); same(p.x,x); same(p.z,z);
    };
    walk(15.6*s,p.z);
    walk(15.6*s,1.5); same(level(p),3.8);
    const low = {...p,deck:false};
    assert.ok(safe(low)); same(level(low),0);
    walk(15.6*s,-14); same(level(p),7.6);
    walk(0,-14); walk(0,-17); walk(0,-14);
    walk(-15.6*s,-14); walk(-15.6*s,17.5); same(level(p),0);
    assert.equal(p.deck,false);
    walk(0,17.5);
  }
});
check('both side wings reachable on foot, including their connecting passages', () => {
  for (const s of [-1,1]) {
    let p=move(spots.home,s*25-spots.home.x,0);
    same(p.x,s*25); assert.equal(room(p),s<0?'keyboard':'space');
    p=move(p,-6.43*s,0); p=move(p,0,1.42-p.z);
    same(p.z,1.42); p=move(p,6.43*s,0);
    same(p.x,s*25); p=move(p,0,-3.4);
    assert.equal(room(p),s<0?'text':'writing');
  }
});
check('long movements cannot tunnel through exhibits, rails or pools', () => {
  assert.ok(move(spots.home,0,-60).z>7.8);
  assert.ok(move(spots.keyboard,0,-30).z>11.5);
  assert.ok(move(spots.writing,0,-30).z> -8.5);
  assert.ok(move(spots.bridge,0,30).z< -13);
  assert.ok(move(spots.terrace,0,-60).z>=-19.45);
  assert.ok(move({...spots.home,x:15.6,z:0,deck:true},-20,0).x>=14.3);
});
const date = '2026-12-10', today = '2026-12-11';
const daily = { A:8, B:1, Space:12, Return:4, F13:3, Backspace:1 };
const values = k => Array.from({length:24},(_,h)=>h===k?29:0);
const snapshot={today,version:2,actionLabels:{1:{label:'上翻页',key:'-'}},sources:{
  space:{today,days:[{date,leftCombo:3,rightCombo:2,actions:[{id:1,left:3,right:2}]}]},
  keystats:{days:[{date,keyPresses:29,keyPressCounts:{A:999},physicalKeyCounts:daily,scrollDistance:5513,
    hourlyKeyPresses:values(3),hourlyClicks:values(13)}]},
  windinput:{days:[{date,totalChars:29,hours:values(12)}]},
  writing:{version:1,days:[{date:'2026-12-08',words:0},{date,words:2450}]}
}};
check('physical layout mappings on both keyboards', () => {
  require('../src/shared/device-profile.js').useDeviceProfile({keyboardProfile:require('../../docs/examples/alice.json')});
  for (const [id,n] of [['custom',83],['standard108',108],['laptop',84]]) {
    const m=exhibition(snapshot,date,id);
    assert.equal(m.keys.length,n);
    const assigned=allocatePositions(primaryKeyCounts(daily),id);
    for (const [i,key] of layouts[id].keys.entries()) {
      assert.equal(m.keys[i].id,key.id);
      assert.equal(m.keys[i].value,isUnreportedPosition(key.id,assigned)?null:assigned[key.id]||0);
    }
  }
});
check('hour bands, paired actions, contributions and daily writing', () => {
  const m=exhibition(snapshot,date);
  assert.equal(m.score,scoreForDisplay(snapshot,date));
  assert.deepEqual(m.sides,[3,2]); assert.equal(m.actions[0].value,5);
  for (const [i,h] of m.hours.entries()){
    assert.equal(h.value,values(12)[i]); assert.equal(h.keys,values(3)[i]);
    assert.equal(h.clicks,values(13)[i]);
  }
  assert.match(label(m,'text',12).note,/高峰/);
  assert.equal(m.week[6].value,2450);
  assert.equal(label(m,'writing',4).day,'2026-12-08');
  assert.equal(m.week[4].value,0);assert.equal(m.week[5].value,null);
});
check('a weekly peak is attached to its stated day only', () => {
  const evidenceId='a'.repeat(64);
  const report={start:'2026-11-02',end:'2026-11-08',words:700,durationMinutes:140,evidenceId,highestDayWords:300,highestDayWeekday:2};
  const evidence={id:evidenceId,sha256:evidenceId,mime:'image/png',filename:'synthetic.png',
    capturedAt:'2026-11-10T15:00:00+08:00',kind:'weekly-report',description:'fixture'};
  const writing={version:1,days:[],summaries:[],weeklyReports:[report],historySnapshots:[],evidence:[evidence]};
  const m=exhibition({...snapshot,sources:{writing}},report.end);
  assert.equal(m.week[2].value,300);
  assert.equal(label(m,'writing',2).note,'周报峰值');
  assert.equal(m.week.filter(d=>d.value!==null).length,1);
});
check('missing observations stay empty while sources load or on old dates', () => {
  const m=exhibition(null,null);
  assert.ok(m.keys.every(k=>k.value===null));
  assert.equal(label(m,'home').value,'—');
  const missing=exhibition(snapshot,'2026-10-10');
  assert.equal(missing.hours[12].value,null);
  assert.equal(missing.actions[0].value,null);
  assert.equal(missing.week[6].value,null);
  assert.equal(exhibition(snapshot,'2040-01-01').date,today);
});
