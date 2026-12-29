// Output synthetic inputs and the real Jilu model's answer for Rust parity tests.
const { build } = require('../../web/src/score/activity-score-model.js');
const { shift, emptySource } = require('../../web/src/writing/writing-model.js');
const catalog = require('../../crates/core/shortcut-actions.json');
const actionLabels = Object.fromEntries(catalog.map(a => [a.id, a]));
const today = '2026-12-21';
for (let i = 0; i < 128; ++i) {
  const writing = emptySource();
  const space = {days: [], started: shift(today,-30)+' 10:00'};
  const keystats = {days: []};
  const words = [0, 2666, 2667, 4799, 4800, 6000, 10000, 16382][i%8];
  if (i) writing.days.push({date: today, words});
  for (let lag = i%3 ? 30 : 0; lag >= 0; --lag) {
    if (lag && lag === i%10 && i%5 === 2) continue;
    const date = shift(today,-lag);
    const n = lag ? (lag*i)%310 : i*489;
    const keyPressCounts = {A:n,B:Math.floor(n/7),Backspace:n%155,Left:n%55,Space:n%51,'Ctrl+C':n%85, F13:n%15};
    if (!lag && i%2) keyPressCounts.Z = 30;
    const keyPresses = Object.values(keyPressCounts).reduce((a,b)=>a+b,0);
    const day = {date,keyPresses,keyPressCounts,scrollDistance:4999.5*(i%11),directVersion:1};
    if (i%6===1) day.physicalKeyCounts = {...keyPressCounts};
    if (i%11===3) delete day.keyPressCounts;
    if (i%7===1) day.keyCleaning={spaceSource:'ahk'};
    keystats.days.push(day);
    const actions = [1,4,7,13,22,32,52,999].map((id,j)=>({id,left:(j*n)%300,right:0}));
    const row = {date,actions,leftCombo:actions.reduce((v,a)=>v+a.left,0),rightCombo:0};
    if (i%2===0) row.triggerLetters={A:n%37};
    if (i%4===1) row.actions.pop(),row.leftCombo-= (7*n)%300;
    if (i%9!==3) space.days.push(row);
  }
  const {score,grade} = build({version:2,today,actionLabels,sources:{keystats,space,writing}});
  console.log(JSON.stringify([today,keystats.days,space,writing,score,grade || '']));
}
