'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { parseHTML } = require('../../web/Render/linkedom.mjs');
const overview = require('../../web/src/overview/overview-model.js');
const { heatmapProfile } = require('../../web/src/keyboard/keystats-model.js');
const { render } = require('../../web/src/keyboard/keyboard-heatmap-view.js');

const { useDeviceProfile } = require('../../web/src/shared/device-profile.js');
const keyboardProfile = require('../../docs/examples/alice.json');
function verifyKeycaps(raw, expected, label, split) {
  const { document } = parseHTML('<html><body><main></main></body></html>');
  const container = document.querySelector('main');
  const { layoutId, known } = render(container, raw);
  assert.equal(layoutId, split ? 'custom' : 'standard108', label);
  assert.equal(known, true, label);
  const caps = container.querySelectorAll('.kb-key');
  assert.equal(caps.length, split ? 83 : 108, label + ' 键帽数');
  const seen = new Set();
  for (const cap of caps) {
    const key = cap.dataset.key;
    const count = expected.get(key) ?? 0;
    const context = label + ' / ' + key;
    assert.ok(!seen.has(key), context + ' 键帽重复');
    seen.add(key);
    assert.equal(cap.dataset.active, String(count > 0), context + ' 热度');
    // Fn 的固件不独立上报。页面为此显示破折号，其他未按键应显示 0。
    const unreported = key === 'Fn' || key === 'Fn2';
    assert.equal(cap.dataset.count, unreported ? '' : String(count), context + ' 次数');
    assert.equal(cap.querySelector('.kb-key-count').textContent, unreported ? '—' : String(count), context + ' 键面');
  }
  const extras = [...container.querySelectorAll('.kb-extra-key')];
  const extended = split ? [] : ['F13'].filter(key => expected.has(key));
  assert.deepEqual(extras.map(cap => cap.dataset.key), extended, label + ' 配列外按键');
  for (const cap of extras) {
    const key = cap.dataset.key;
    assert.equal(cap.dataset.count, String(expected.get(key)), label + ' 配列外次数');
    seen.add(key);
  }
  for (const key of expected.keys()) assert.ok(seen.has(key), label + ' 缺少按键 ' + key);
}

const cases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8').replace(/^\uFEFF/, ''));
assert.ok(Array.isArray(cases) && cases.length, '需要至少一组导航用例');
for (const { id, summary, detail, physicalKeys } of cases) {
  assert.equal(summary.date, detail.date, id + ' 两个视图的日期');
  const expected = new Map();
  for (const key of physicalKeys) expected.set(key, (expected.get(key) ?? 0) + 1);
  const today = summary.date;
  const home = overview.build({}, { today, sources: { keystats: { days: [summary] } } }, today);
  const keyboard = heatmapProfile([detail], { mode: 'day', today, date: today });
  assert.equal(home.metrics.keys.value, physicalKeys.length, id + ' 首页键盘总数');
  assert.equal(keyboard.total, physicalKeys.length, id + ' 键鼠详情总数');
  assert.equal(keyboard.sampleDays, 1, id + ' 键鼠明细完整日');
  for (const split of [false, true]) {
    useDeviceProfile(split ? {keyboardProfile} : {});
    const keys = new Map(expected);
    if (!split && keys.has('Space')) {
      keys.set('SpaceCombined', keys.get('Space'));
      keys.delete('Space');
    }
    verifyKeycaps(home.heatmap, keys, id + ' 首页', split);
    verifyKeycaps(keyboard.counts, keys, id + ' 键鼠详情', split);
  }
}
console.log(`${cases.length} 组实体热图通过，逐组核对首页和键鼠详情的标准 108 键、导入的 83 键和配列外按键。`);

const score = require('../../web/src/score/activity-score-model.js');
for (const {id,summary,actions} of cases) {
  const day=summary.date;
  const snapshot={version:2,today:day,sources:{keystats:{days:[summary]},space:{days:[actions]}}};
  const {keyboard}=score.build(snapshot).equation;
  assert.equal(keyboard.letterTotal,0,id);
  assert.equal(keyboard.navCombos,1,id);
}
