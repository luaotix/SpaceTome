// Standalone browser tests use the same evidence and cleanup as build.ps1.
import { execFileSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';

const root = fileURLToPath(new URL('../../', import.meta.url));
const runs = (...args) => execFileSync('python', ['-B', 'scripts/test_runs.py', ...args], {
  cwd:root, windowsHide:true, encoding:'utf8', stdio:['ignore','pipe','inherit']
}).trim();

export function testOutput() {
  let key = process.env.SPACE_TEST_RUN;
  if (!key) {
    key = runs('begin', String(process.pid), 'web');
    process.env.SPACE_TEST_RUN = key;
    process.once('exit', code => runs('finish', key, code ? 'failed' : 'passed'));
  }
  if (!/^[0-9a-f]{12}$/.test(key)) throw Error('Invalid test run');
  const dir = resolve(root, '.artifacts/runs', key);
  const data = resolve(dir, '.artifacts');
  if (realpathSync(data) !== data || JSON.parse(readFileSync(resolve(dir,'owner.json'),'utf8')).key !== key)
    throw Error('Unexpected test root');
  return data;
}
