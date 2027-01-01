import assert from 'node:assert/strict';
import { number, signed, byteSize, duration } from '../src/shared/format.js';

assert.equal(number(999), '999');
assert.equal(number(12345678), '12,345,678');
assert.equal(number(-1234.5, 2), '-1,234.5');
assert.equal(signed(1234.5, 1), '+1,234.5');
assert.equal(byteSize(1024 * 1000), '1,000.0 KB');
assert.equal(byteSize(1024 * 1024 * 1234), '1,234.00 MB');
assert.equal(duration(60 * 1222), '1,222 小时');
assert.equal(number(null), '—');
assert.equal(number('1234'), '—');
console.log('PASS grouped web quantities, signed decimals, precision, sizes and duration');
