import { createServer } from 'node:http';
import { realpathSync, readFileSync, existsSync, mkdirSync, mkdtempSync } from 'node:fs';
import { resolve, sep } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fixture } from './fixture.mjs';

import { testOutput } from './output.mjs';

const dist = resolve("dist", "Desktop");
const types = {css:'text/css', js:'text/javascript', webp:'image/webp', png:'image/png'};
function savedPage(snapshot) {
  const executable = resolve(dist, 'Render/qjs.exe');
  if (!existsSync(executable)) {
    throw Error('缺少 QuickJS 渲染器。请在仓库根目录依次运行 python -B scripts/runtime_inputs.py --fetch --web-only 和 pnpm.cmd --dir web run build，再运行 test:chrome。');
  }
  return execFileSync(executable, ['Render/home.mjs',snapshot.today],
    {cwd:dist,windowsHide:true,timeout:10000,input:JSON.stringify(snapshot),maxBuffer:32*1024*1024});
}

async function existing(profile) {
  const artifacts = realpathSync('../.artifacts') + sep;
  const path = realpathSync(profile);
  if (!path.startsWith(artifacts)) throw Error('集成验收仅接受 Rust/.artifacts 内的测试实例');
  const file = realpathSync(resolve(path,'Runtime/activity.json'));
  if (!file.startsWith(path + sep)) throw Error('测试端点清单位置不符');
  const endpoint = JSON.parse(readFileSync(file, 'utf8'));
  const url = new URL(endpoint.url);
  if (url.protocol !== 'http:' || url.hostname !== '127.0.0.1' || !url.port || url.pathname !== '/' ||
      url.username || url.password || url.search || url.hash || !Number.isSafeInteger(endpoint.pid) || !endpoint.profile) {
    throw Error('无法验证本机测试实例');
  }
  const response = await fetch(url.origin + '/health', {redirect:'error',signal:AbortSignal.timeout(3000)});
  const health = await response.json();
  if (!response.ok || health.pid !== endpoint.pid || health.profile !== endpoint.profile) throw Error('测试服务身份不符');
  return {url:url.origin, close(){}};
}

export async function start(profile) {
  const chrome = resolve(testOutput(), 'web-chrome');
  mkdirSync(chrome, {recursive:true});
  const dir = mkdtempSync(resolve(chrome, 'run-'));
  if (profile) return { ...await existing(profile), dir };
  const snapshot = fixture();
  const {keystats,windinput,...local} = snapshot.sources;
  const saved = savedPage(snapshot);
  const server = createServer((req,res) => {
    const reply = (type,data,status = 200) => {
      res.writeHead(status,{'content-type':type,'cache-control':'no-store'});
      res.end(data);
    };
    const json = data => reply('application/json', JSON.stringify(data));
    const url = new URL(req.url,'http://127.0.0.1');
    const path = url.pathname;
    if (path === '/api/tab/wait') return json({stop:true});
    if (path === '/') return reply('text/html; charset=utf-8', readFileSync(resolve(dist, 'index.html')));
    if (path === '/saved') return reply('text/html; charset=utf-8',saved);
    if (path === '/favicon.ico') return reply('image/x-icon','',204);
    if (/^\/assets\/[\w./-]+$/.test(path) && !path.includes('..')) {
      const type = types[path.split('.').at(-1)];
      if (type && existsSync(dist + path)) return reply(type,readFileSync(dist + path));
    }
    if (path === '/api/activity/refresh' || path === '/api/activity/icons') {
      const sources = {...local};
      if (url.searchParams.get('space') === String(local.space.revision)) {
        sources.space = {...local.space, delta:true, days:[]};
      }
      if (url.searchParams.get('writing') === String(local.writing.revision)) delete sources.writing;
      return json({...snapshot,sources});
    }
    if (path === '/api/activity/clipboard') return json({days:[]});
    if (path === '/api/activity') return json(snapshot);
    if (path === '/api/icons' || path === '/api/words/refresh') return json({});
    if (path.startsWith('/api/words/')) {
      const [,,,day,period='day'] = path.split('/');
      return json({day,period,meta:{status:'ok'},first:keystats.days[0].date,terms:[['试验',7],['图表',5]],collecting:false});
    }
    if (/^\/api\/activity\/source\/(keystats|windinput)$/.test(path)) {
      const data = snapshot.sources[path.split('/').at(-1)];
      const delta = url.searchParams.get('since') === String(data.revision);
      const source = delta ? {...data,days:[]} : data;
      return json({source,delta,keyboardDetails:1,projection:'summary',storage:snapshot.storage});
    }
    if (path.startsWith('/api/activity/keyboard/')) {
      const [,,,,projection,first,last] = path.split('/');
      const days = keystats.days.filter(row => row.date >= first && row.date <= last)
        .map(row => ({...row,appStats:{JiluTest:{...row.appStats.JiluTest,KeyPressCounts:row.keyPressCounts,PhysicalKeyCounts:row.physicalKeyCounts}}}));
      return json({projection,days,revision:keystats.revision,lastSuccessAt:keystats.lastSuccessAt});
    }
    reply('text/plain','Missing fixture',404);
  });
  // Test fixtures use a system-assigned loopback port just like the app.
  const blocked = new Set([1719,1720,1723,2049,3659,4045,4190,5060,5061,6000,6566,6665,6666,6667,6668,6669,6679,6697,10080]);
  for (let attempt=0; ; attempt++) {
    await new Promise(resolve => server.listen(0,'127.0.0.1',resolve));
    if (!blocked.has(server.address().port)) break;
    await new Promise(resolve => server.close(resolve));
    if (attempt >= 24) throw Error('系统未分配到浏览器可用的本机端口');
  }
  return {snapshot,dir,url:'http://127.0.0.1:'+server.address().port,close(){ server.close(); server.closeAllConnections(); }};
}
