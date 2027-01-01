import { readdirSync } from 'node:fs';
import { spawnSync } from 'node:child_process';

function run(program, ...args) {
  const child = spawnSync(program,args,{stdio:'inherit',windowsHide:true});
  if (child.error) throw child.error;
  if (child.status !== 0) process.exit(child.status || 1);
}
for (const file of readdirSync('tests').filter(name => /^Test.*\.cjs$/.test(name)).sort()) {
  run(process.execPath, 'tests/' + file);
}
run('python','-B','tests/TestWebArchitecture.py');
run(process.execPath,'tests/display-format.mjs');
run(process.execPath,'tests/monitor-model.mjs');
run(process.execPath,'tests/incremental.mjs');
run(process.execPath,'tests/sound-model.mjs');
run(process.execPath,'tests/clipboard-model.mjs');
