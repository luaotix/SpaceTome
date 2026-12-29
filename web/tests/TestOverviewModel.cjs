/* Synthetic in-memory checks for OverviewModel and shared storage key migration. */
'use strict';
const assert = require('node:assert/strict');
const overview = require('../src/overview/overview-model.js');
const storageMod = require('../src/shared/storage.js');

let checks = 0;
function check(name, action) {
  action();
  checks++;
  console.log(`PASS ${name}`);
}

function memArea(seed = {}) {
  const map = new Map(Object.entries(seed).map(([k, v]) => [k, String(v)]));
  return {
    getItem(k) { return map.has(k) ? map.get(k) : null; },
    setItem(k, v) { map.set(k, String(v)); },
    removeItem(k) { map.delete(k); },
    dump() { return Object.fromEntries(map); }
  };
}

check('missing dates remain null while explicit zeros count in prior averages and series', () => {
  const space = {
    today: '2026-11-10',
    days: [
      { date: '2026-11-08', left: 2, right: 3, leftCombo: 1, rightCombo: 2, actions: [{ id: 2, left: 0, right: 2 }, { id: 1, left: 1, right: 1 }] },
      { date: '2026-11-10', left: 10, right: 5, leftCombo: 4, rightCombo: 2, actions: [{ id: 4, left: 1, right: 0 }, { id: 2, left: 3, right: 2 }] }
    ]
  };
  const snapshot = {
    today: '2026-11-10',
    sources: {
      keystats: {
        days: [
          { date: '2026-11-03', keyPresses: 0, leftClicks: 0, rightClicks: 0, middleClicks: 0, sideBackClicks: 0, sideForwardClicks: 0 },
          { date: '2026-11-09', keyPresses: 100, leftClicks: 10, rightClicks: 2, middleClicks: 1, sideBackClicks: 0, sideForwardClicks: 0 },
          { date: '2026-11-10', keyPresses: 250, physicalKeyCounts: { A: 200, B: 50 }, keyPressCounts: { A: 999 } }
        ]
      },
      windinput: {
        days: [
          { date: '2026-11-05', totalChars: 400 },
          { date: '2026-11-10', totalChars: 600 }
        ]
      },
      writing: {
        version: 1,
        status: 'ok',
        days: [{ date: '2026-11-09', words: 1200 }],
        summaries: [],
        weeklyReports: [
          { start: '2026-11-02', end: '2026-11-08', words: 7000, durationMinutes: 120, highestDayWords: 2400, highestDayWeekday: 2, origin: 'manual' }
        ]
      }
    }
  };

  const model = overview.build(space, snapshot, '2026-11-10', 7);
  assert.equal(model.date, '2026-11-10');
  assert.equal(model.trendStart, '2026-11-04');
  assert.equal(model.priorStart, '2026-11-03');
  assert.equal(model.priorEnd, '2026-11-09');
  assert.equal(model.metrics.keys.value, 250);
  assert.equal(model.metrics.keys.samples, 2);
  assert.equal(model.metrics.keys.average, 50);
  assert.equal(model.metrics.keys.periodDays, 2);
  assert.equal(model.metrics.keys.periodTotal, 350);
  assert.equal(model.metrics.clicks.value, null);
  assert.equal(model.metrics.clicks.samples, 2);
  assert.equal(model.metrics.clicks.average, 6.5);
  assert.equal(model.metrics.chars.value, 600);
  assert.equal(model.metrics.chars.samples, 1);
  assert.equal(model.metrics.chars.average, 400);
  assert.equal(model.metrics.combos.value, 6);
  assert.equal(model.metrics.combos.samples, 1);
  assert.equal(model.metrics.combos.average, 3);
  assert.equal(model.presses, 15);
  assert.deepEqual(model.actions.map((a) => [a.id, a.total]), [[2, 5], [4, 1]]);
  assert.deepEqual(model.heatmap, { A: 200, B: 50 });

  // Prior writing average must ignore weekly-peak projections and only average observed daily rows.
  assert.equal(model.metrics.writing.value, null);
  assert.equal(model.metrics.writing.samples, 1);
  assert.equal(model.metrics.writing.average, 1200);
  assert.equal(model.metrics.writing.series.filter((r) => r.value !== null).length, 2);
});

check('future selected date clamps to today and invalid dates throw', () => {
  const space = { today: '2026-11-10', days: [] };
  const snapshot = { today: '2026-11-09', sources: {} };
  assert.equal(overview.build(space, snapshot, '2026-12-01').date, '2026-11-10');
  assert.equal(overview.build({}, snapshot, '').date, '2026-11-09');
  assert.throws(() => overview.build({}, { today: 'bad-date', sources: {} }), /总览日期不可用/);
});

check('invalid heatmap maps and partial combo rows do not poison overview fields', () => {
  const space = {
    today: '2026-11-10',
    days: [{ date: '2026-11-10', left: 3, actions: [{ id: 1, left: 0, right: 0 }] }]
  };
  const snapshot = {
    today: '2026-11-10',
    sources: {
      keystats: { days: [{ date: '2026-11-10', physicalKeyCounts: { A: -1 } }] }
    }
  };
  const model = overview.build(space, snapshot);
  assert.equal(model.presses, null);
  assert.deepEqual(model.actions, []);
  assert.equal(model.heatmap, null);
});

check('storage migrates legacy local and session keys into jilu.* keys and prefers existing jilu.* values', () => {
  const localStorage = memArea({
    'alice.stats.theme.v1': 'forest',
    'jilu.heatmapPrefs': JSON.stringify({ scale: 'log', layout: 'standard108' }),
    'jilu.handStyle': 'rig',
    'jilu-hand-style-v1': 'flat'
  });
  const sessionStorage = memArea({
    'jilu-word-view': 'trend',
    'stats-writing-week-draft-v1-2026-11-09': JSON.stringify({ words: 3200 })
  });
  const store = storageMod.createStorage({ localStorage, sessionStorage });

  assert.equal(store.readLocal(storageMod.KEYS.theme), 'forest');
  assert.equal(localStorage.getItem('jilu.theme'), 'forest');
  assert.deepEqual(store.readLocalJson(storageMod.KEYS.heatmapPrefs), { scale: 'log', layout: 'standard108' });
  assert.equal(localStorage.getItem('jilu.heatmapPrefs'), JSON.stringify({ scale: 'log', layout: 'standard108' }));
  assert.equal(store.readLocal(storageMod.KEYS.handStyle), 'rig');

  assert.equal(store.readSession(storageMod.KEYS.wordView), 'trend');
  assert.equal(sessionStorage.getItem('jilu.wordView'), 'trend');

  const weekKey = storageMod.writingWeekDraftKey('2026-11-09');
  assert.deepEqual(store.readSessionJson(weekKey), { words: 3200 });
  assert.equal(sessionStorage.getItem('jilu.writingWeekDraft.2026-11-09'), JSON.stringify({ words: 3200 }));

  store.removeSession(weekKey);
  assert.equal(sessionStorage.getItem('jilu.writingWeekDraft.2026-11-09'), null);
  assert.equal(sessionStorage.getItem('stats-writing-week-draft-v1-2026-11-09'), null);
});

console.log('Overview checks passed: ' + checks);
