import { number } from '../shared/format.js';

export function merge(spans) {
  const result = [];
  for (const [a,b] of [...spans].sort((x,y) => x[0]-y[0])) {
    const prev = result.at(-1);
    if (prev && a <= prev[1]) prev[1] = Math.max(b,prev[1]);
    else result.push([a,b]);
  }
  return result;
}
export const duration = spans => spans.reduce((n,[a,b]) => n+b-a,0);
export function bins(spans) {
  return Array.from({length:24},(_,h) => spans.reduce((n,[a,b]) =>
    n + Math.max(0,Math.min(b,3600*(h+1))-Math.max(a,3600*h)),0));
}
export function dayModel(tracks) {
  const rows = Object.entries(tracks).filter(([id])=>id)
    .map(([id,line])=>({id,line,seconds:duration(line),hours:bins(line)}))
    .sort((a,b)=>b.seconds-a.seconds);
  const all = merge(rows.flatMap(row=>row.line));
  const observed = tracks[''] || [];
  return {rows,all,seconds:duration(all),hours:bins(all),observed,coverage:bins(observed)};
}
export function archive(history,today,tracks) {
  const byId = new Map(history.map(a=>[a.app,{...a}]));
  for (const {id,line,seconds} of dayModel(tracks).rows) {
    const row = byId.get(id) || {app:id,first:today,total:0,days:0,longest:0};
    row.last=today;
    row.days++;
    row.total+=seconds;
    row.longest=line.reduce((n,[a,b])=>Math.max(n,b-a),row.longest);
    byId.set(id,row);
  }
  return [...byId.values()];
}
export function time(n) {
  if (n==null) return '—';
  if (n<60) return number(n)+' 秒';
  const h=Math.floor(n/3600), m=Math.floor(n/60)%60;
  return h ? number(h)+' 小时'+(m?' '+m+' 分':'') : m+' 分'+(n%60?' '+n%60+' 秒':'');
}
export const pad=n=>String(n).padStart(2,'0');
export const clock=n=>[Math.floor(n/3600),Math.floor(n/60)%60,n%60].map(pad).join(':');
