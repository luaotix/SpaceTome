// Embedded or older browsers may predate these built-ins.
// Only used in the browser. Storage, network and charts stay independent.
function missing(object, property, value) {
  if (!(property in object)) Object.defineProperty(object, property, { value, configurable: true, writable: true });
}
missing(Object, 'hasOwn', (target, key) => Object.prototype.hasOwnProperty.call(target,key));
for (const prototype of [Array.prototype,String.prototype]) {
  missing(prototype, 'at', function (index) {
    const i = Math.trunc(index) || 0;
    return this[i < 0 ? this.length + i : i];
  });
}
missing(Array.prototype, 'findLastIndex', function (match, ctx) {
  for (let i = this.length-1; i >= 0; --i) if (match.call(ctx, this[i], i, this)) return i;
  return -1;
});
missing(Array.prototype, 'findLast', function (match, ctx) {
  const i = this.findLastIndex(match, ctx);
  return i < 0 ? undefined : this[i];
});
// The only use in dashboard code is for JSON data.
missing(globalThis,'structuredClone', value => JSON.parse(JSON.stringify(value)));
missing(AbortSignal,'timeout', ms => {
  const controller = new AbortController();
  setTimeout(() => controller.abort(), ms);
  return controller.signal;
});
missing(AbortSignal, 'any', signals => {
  const controller = new AbortController();
  function done() {
    signals.forEach(s => s.removeEventListener('abort',done));
    controller.abort();
  }
  if (signals.some(s => s.aborted)) controller.abort();
  else signals.forEach(s => s.addEventListener('abort',done,{once:true}));
  return controller.signal;
});
