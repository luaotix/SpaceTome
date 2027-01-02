import assert from 'node:assert/strict';
import { range, summarize } from '../src/clipboard/model.js';

assert.deepEqual(range('week','2027-01-03'),['2026-12-28','2027-01-03']);
assert.deepEqual(range('month','2028-02-29'),['2028-02-01','2028-02-29']);
assert.deepEqual(range('year','2026-12-31'),['2026-01-01','2026-12-31']);
assert.deepEqual(range('all','2027-01-01'),['0001-01-01','2027-01-01']);
assert.equal(range('custom','2027-01-03','2027-01-02','2027-01-01'),null);
assert.equal(range('custom','2027-01-03','2027-01-02','2027-02-01'),null);
const day=(date,name)=>({
  date,copyHours:[2,...Array(23).fill(0)],pasteHours:[...Array(23).fill(0),1],
  apps:{[name]:{copies:[1,0,1,0,0,0],pastes:[0,0,0,0,1,0]}},
  inferred:0,characters:4,images:0,files:20,history:1,favorites:0,slots:0,plain:0,batches:1,drops:0,taken:4
});
const result=summarize([day('2026-01-01','Demo'),day('2026-01-02','demo')]);
assert.deepEqual(result.total,[4,2]);
assert.deepEqual(result.peak,[2,1]);
assert.equal(result.files,40);
assert.equal(result.taken,8);
assert.equal(result.ranks[0].length,1);
assert.equal(result.ranks[1][0].counts[4],2);
assert.deepEqual(result.hours[23],[23,0,2]);
assert.deepEqual(summarize([]).total,[0,0]);
const hosts=summarize([day('2026-01-01','Writer'),day('2026-01-02','writer|画稿编辑器'),
  day('2026-01-03','other|画稿编辑器'),day('2026-01-04','msedgewebview2')]);
for (const rank of hosts.ranks) {
  assert.equal(rank.length,3);
  assert.equal(rank[0].name,'Writer');
  assert.equal(rank[0].label,'画稿编辑器');
  assert.equal(rank.find(a=>a.name==='msedgewebview2').label,undefined);
}
assert.deepEqual(hosts.total,[8,4]);
console.log('PASS clipboard periods, operation counts, volume and application totals');
