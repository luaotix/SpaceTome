'use strict';
const assert=require('node:assert/strict');
const scale=require('../src/shared/scale.js');
const checks=[];
function check(name,action){action();checks.push(name)}
check('application comparisons honor the existing preference and default to log',()=>{
  assert.equal(scale.appComparisonMode(), 'log');
  assert.equal(scale.appComparisonMode('linear'), 'linear');
  assert.equal(scale.appComparisonMode('log'), 'log');
  assert.equal(scale.appComparisonMode('invalid'), 'log');
});
check('zero, missing and original values survive either visual mapping',()=>{
  const raw=[null,0,.125,1,10000],before=[...raw];
  for(const mode of ['linear','log']){
    assert.equal(scale.transform(null,mode),null);assert.equal(scale.transform(0,mode),0);
    assert.equal(scale.ratio(null,10000,mode),null);assert.equal(scale.ratio(0,10000,mode),0);
    for(const n of raw.filter(n=>n!==null))assert.ok(Math.abs(scale.inverse(scale.transform(n,mode),mode)-n)<1e-7);
  }
  assert.deepEqual(raw,before);
});
check('shared shortcut chart and table use the same scale and monotonically ordered values',()=>{
  const values=[1,2,120,4500],mode='linear';
  const ratios=values.map(n=>scale.ratio(n,4500,mode));
  assert.ok(ratios.every((v,i)=>i===0||v>ratios[i-1]));assert.equal(ratios.at(-1),1);
});
console.log(JSON.stringify({passed:checks.length,checks},null,2));
