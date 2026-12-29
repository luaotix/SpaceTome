import { readFileSync } from 'node:fs';
import { todayLocal, shiftDate } from '../src/shared/dates.js';

// Deterministic synthetic counters. No desktop hooks, app history or real words.
const actions = JSON.parse(readFileSync(new URL('../../crates/core/shortcut-actions.json', import.meta.url), 'utf8'));
const actionLabels = Object.fromEntries(actions.map(({id, key, label}) => [id, {key, label}]));
const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'.split('');
const hours = n => Array.from({length:24}, (_, i) => i === 9 ? n : 0);

export function fixture(n = 16, today = todayLocal()) {
  const stamp = today + 'T10:04:00+08:00';
  const base = {status:'ok', revision:1, lastSuccessAt:stamp, sourceUpdatedAt:stamp};
  const keyboard = [], space = [], writing = [], text = [];
  for (let i = 0; i < n; i++) {
    const date = shiftDate(today, i - n + 1);
    const keys = Object.fromEntries(alphabet.map((key, k) => [key,(i * 31 + k * 19) % 520 + 11]));
    Object.assign(keys, {Space:18, F13:12, BackspaceLeft:12, BackspaceRightB:10, Left:3, Enter:3});
    const count = Object.values(keys).reduce((a,b) => a + b, 0);
    const app = { AppName:'JiluTest', DisplayName:'隔离测试编辑器', KeyPresses:count,
      LeftClicks:10, RightClicks:3, MiddleClicks:0, SideBackClicks:0, SideForwardClicks:0, ScrollDistance:35 };
    keyboard.push({ date, revision:1, directVersion:1, keyPresses:count,
      physicalKeyCounts:{...keys}, keyPressCounts:keys, appStats:{ JiluTest:app },
      mouseDistance:16530, scrollDistance:35, leftClicks:10, rightClicks:3, middleClicks:0,
      sideBackClicks:0, sideForwardClicks:0, peakKPS:10, peakCPS:2, injectedKeyDowns:5,
      repeatKeyDowns:0, hourlyKeyPresses:hours(count), hourlyClicks:hours(13) });
    space.push({date, revision:1, left:18, right:12, leftCombo:3, rightCombo:2,
      actions:[{id:11,left:3,right:2}], triggerLetters:{J:5}});
    writing.push({date, words:4400+i*3, durationMinutes:100});
    text.push({date, revision:1, totalChars:2200, chinese:2060, english:10, punct:130, other:0, commitCount:1500,
      activeSeconds:100, codeLenSum:2400, codeLenCount:1500, codeLenDist:[600,900,0,0,0,0],
      candidateDist:[1400,100,0,0,0], bySource:[2060,10,130,...Array(10).fill(0)], hours:hours(2200)});
  }
  return {
    version:2, today, actionLabels, generated:stamp,
    sources:{
      space:{version:1, revision:1, today, started:shiftDate(today,-n) + ' 00:00', generated:stamp, days:space, actions:[{id:11,left:3*n,right:2*n}]},
      keystats:{...base, directActive:true, legacyFinalized:true, directFrom:keyboard[0].date, days:keyboard},
      windinput:{...base, displaySettings:{speedFactor:1}, days:text},
      writing:{version:1, revision:1, status:'ok', lastSuccessAt:stamp, days:writing, summaries:[]}
    },
    storage:{schemaVersion:4,rawBytes:0,rawFiles:0,rawVersions:0,rawObjects:0,retentionDays:7,prunedVersions:0}
  };
}
