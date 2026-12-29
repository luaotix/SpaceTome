import assert from 'node:assert/strict';
import { adjacentMonth, calendar, groups, extent, metric, hourlySeries, reference, median, intensity, GiB } from '../src/monitor/model.js';
import { pairDays } from '../src/monitor/comparison.js';

const days = [
  {date:'2025-12-28', up:null, down:null},
  {date:'2025-12-29', up:0, down:0},
  {date:'2025-12-31', up:6, down:20},
  {date:'2026-01-01', up:25, down:10},
  {date:'2026-01-02', up:100, down:131}
];
const week = groups(days, 'week', 'date');
assert.equal(week.length, 2);
assert.equal(week[0].total, 292);
assert.equal(week[0].count, 4);
assert.equal(week[1].total, null);
assert.equal(groups(days, 'quarter', 'date')[0].total, 266);
assert.equal(groups(days, 'month', 'date')[1].total, 26);
assert.equal(groups(days, 'year', 'total')[0].id, '2026');
assert.equal(groups(days, 'day', 'up')[1].up, 25);
assert.deepEqual(reference(days, '2026-01-01'), {count:2, average:13, median:13});
assert.deepEqual(reference(days, '2026-01-03'), {count:4, average:73, median:30.5});
assert.deepEqual(reference(days, '2025-12-29'), {count:0, average:null, median:null});
assert.equal(intensity({count:2,total:18 * GiB}), 'low');
assert.equal(intensity({count:2,total:20 * GiB}), 'mid');
assert.equal(intensity({count:2,total:201 * GiB}), 'high');
assert.equal(extent(1, 4, 'linear'), .25);
assert.ok(extent(1, 4, 'log') > .25);
assert.equal(extent(0, 0, 'log'), 0);
assert.equal(calendar('2024-02').at(-1), '2024-02-29');
assert.equal(calendar('2026-12')[1], '2026-12-01');
assert.equal(adjacentMonth('2026-01',-1),'2025-12');
assert.equal(adjacentMonth('2024-02',1),'2024-03');
const hours = [null, {netMs:1, up:0, down:0, metrics:{cpu:{avg:0,peak:0,ms:1000}}},
  {netMs:2, up:5, down:4, metrics:{cpu:{avg:90,peak:99,ms:2000}}}];
assert.equal(metric(hours,'cpu').avg,60);
assert.equal(metric(hours,'cpu').at,2);
assert.equal(metric(hours,'cpuTemp').peak,null);
assert.deepEqual(hourlySeries(hours, 'traffic').top, {hour:2,value:9,ms:2});
assert.equal(hourlySeries(hours,'cpu').top.value,90);
assert.equal(hourlySeries(hours,'cpu').count,2);
assert.equal(hourlySeries(hours,'cpu').points[1].value,0);
assert.equal(hourlySeries(hours,'cpuTemp').top,null);
assert.equal(hourlySeries(hours.slice(0,2),'cpu').count,1);
const counts = days.map((row, i) => ({date:row.date, keys:i === 1 ? 0 : i, chars:null}));
const pairs = pairDays(days, counts, '2026-01-02', 30, 'keys', 'total');
assert.equal(pairs.length,3);
assert.equal(pairs[0].x,0);
assert.equal(pairs[0].y,0);
assert.equal(pairDays(days, counts, '2026-01-02', 30, 'chars', 'up').length,0);
assert.equal(median([7,4,8,1]),5.5);
console.log('PASS monitor calendar, scale, missing values, weighted means and paired days');
