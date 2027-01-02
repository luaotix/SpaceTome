import { weekStart, validDate } from '../shared/dates.js';

export const labels = ['文字','图片','文件','链接','混合','未知'];
const zeros = n => Array(n).fill(0);
const sum = a => a.reduce((n,v) => n+v,0);
const add = (a,b) => b.forEach((v,i) => { a[i]+=v; });

export function range(span,today,start,end) {
  if (span === 'custom') return validDate(start) && validDate(end) && start <= end && end <= today ? [start,end] : null;
  return [{today,week:weekStart(today),month:today.slice(0,8)+'01',year:today.slice(0,4)+'-01-01',all:'0001-01-01'}[span],today];
}

export function summarize(days) {
  const out = { copies:zeros(6),pastes:zeros(6),hours:Array.from({length:24},(_,i)=>[i,0,0]),days:[],
    inferred:0,characters:0,images:0,files:0,history:0,favorites:0,slots:0,plain:0,batches:0,drops:0,taken:0 };
  const apps = new Map();
  for (const d of days) {
    out.days.push([d.date,sum(d.copyHours),sum(d.pasteHours)]);
    out.hours.forEach((item,i) => { item[1]+=d.copyHours[i]; item[2]+=d.pasteHours[i]; });
    for (const name of ['inferred','characters','images','files','history','favorites','slots','plain','batches','drops','taken']) {
      out[name] += d[name];
    }
    for (const [source,app] of Object.entries(d.apps)) {
      const [name,label]=source.split('|',2);
      const id=name.toLowerCase();
      if (!apps.has(id)) apps.set(id,{name,copies:zeros(6),pastes:zeros(6)});
      if (label) apps.get(id).label=label;
      for (const key of ['copies','pastes']) {
        add(out[key],app[key]);
        add(apps.get(id)[key],app[key]);
      }
    }
  }
  out.total=[sum(out.copies),sum(out.pastes)];
  out.peak=out.days.reduce((peak,row)=>[Math.max(peak[0],row[1]),Math.max(peak[1],row[2])],[0,0]);
  out.ranks=['copies','pastes'].map(key=>Array.from(apps.values(),a=>({name:a.name,label:a.label,counts:a[key],total:sum(a[key])}))
    .filter(x=>x.total).sort((a,b)=>b.total-a.total || a.name.localeCompare(b.name)));
  return out;
}
