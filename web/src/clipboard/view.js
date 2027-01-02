import { number } from '../shared/format.js';
import { request } from '../core/api.ts';
import { el } from '../shared/dom.js';
import { createAppIcon } from '../shared/icons.js';
import { todayLocal, formatDate, setDateInput } from '../shared/dates.js';
import { range, summarize, labels } from './model.js';

const get = id => el('clp-'+id);
const num = n => number(n,1);
const known = new Map(Object.entries({
  msedge:'Microsoft Edge', chrome:'Google Chrome', explorer:'文件资源管理器', wechat:'微信', weixin:'微信',
  code:'Visual Studio Code', spacetome:'SpaceTome', winword:'Word', excel:'Excel', notepad:'记事本',
  spacelayout:'窗序', spacemonitor:'机况', spacedata:'数据服务', spacewindlink:'清风关联', spacetransfer:'资料迁移',
  spacenotes:'便笺', powershell:'Windows PowerShell', python:'Python', pixpin:'PixPin', obsidian:'Obsidian', qq:'QQ', firefox:'Firefox'
}));
function node(tag,text,cls) {
  const n=document.createElement(tag);
  if (text != null) n.textContent=text;
  if (cls) n.className=cls;
  return n;
}
function bar(value,total) {
  const track=node('span',null,'clp-track'), fill=node('i');
  fill.style.width=(total ? value/total*100 : 0)+'%';
  track.append(fill);
  return track;
}

function card(id,label,total,counts,detail) {
  const header=node('div',null,'mon-line');
  header.append(node('h2',label),node('strong',num(total),'clp-total'));
  const list=node('div',null,'clp-list');
  counts.forEach((value,i)=>{
    const line=node('div');
    line.append(node('span',labels[i]),bar(value,total),node('b',num(value)));
    line.title=total ? num(value*100/total)+'%' : '';
    list.append(line);
  });
  get(id).replaceChildren(header,list,node('p',detail));
}

function ranks(id,items,total) {
  const target=get(id);
  const open=new Set(Array.from(target.querySelectorAll('details[open]'),item=>item.dataset.app));
  target.replaceChildren();
  if (!items.length) target.append(node('p','所选范围内暂无记录'));
  for (const {name,label,counts,total:n} of items) {
    const item=node('details');
    item.dataset.app=name;
    item.open=open.has(name);
    const summary=node('summary');
    const title=node('span',known.get(name.toLowerCase())||label||name);
    title.title=(label && name.startsWith('spacetome.')) || name==='取色' || name==='调色'
      ? 'SpaceTome.exe' : name;
    summary.append(createAppIcon({id:name,displayName:title.textContent}),title,
      node('b',num(n)),node('small',num(100*n/total)+'%'),bar(n,items[0].total));
    item.append(summary,node('p',counts.map((v,i)=>v?labels[i]+' '+num(v):'').filter(Boolean).join('　')));
    target.append(item);
  }
}

function methods(m) {
  get('uses').replaceChildren(...[
    ['历史粘贴',m.history],['文匣粘贴',m.favorites],['独立存储粘贴',m.slots],
    ['纯文本粘贴',m.plain],['批量粘贴',m.batches],['拖出次数',m.drops],['取用条数',m.taken]
  ].map(([label,v])=>{
    const box=node('div');
    box.append(node('span',label),node('b',num(v)));
    return box;
  }));
}

function select(id,field,value) {
  for (const btn of get(id).querySelectorAll('button')) btn.setAttribute('aria-pressed',String(btn.dataset[field]===value));
}

export function createClipboard({online}) {
  let active=false, span='today', mode='hour', ctrl, model, focus=0;
  const chart=get('chart');
  const start=get('start'),end=get('end');
  function message(text='') {
    get('status').textContent=text;
    get('status').hidden=!text;
  }
  function highlight(i,scroll=false) {
    if (!chart.children.length) return;
    chart.children[focus]?.classList.remove('active');
    focus=Math.min(chart.children.length-1,Math.max(0,i));
    const point=chart.children[focus];
    point.classList.add('active');
    get('point').textContent=point.title;
    if (scroll) {
      const delta=point.getBoundingClientRect().left-chart.getBoundingClientRect().left;
      if (delta<0 || delta+point.clientWidth>chart.clientWidth) chart.scrollLeft+=delta-chart.clientWidth/2;
    }
  }
  function draw() {
    if (!model) return;
    select('mode','mode',mode);
    chart.dataset.mode=mode;
    const hourly=mode==='hour';
    const rows=hourly ? model.hours : model.days;
    const max=rows.reduce((a,[,x,y])=>Math.max(a,x,y),1);
    chart.replaceChildren(...rows.map(([t,x,y],i)=>{
      const col=node('div',null,'clp-col');
      col.dataset.point=i;
      col.title=(hourly?t+' 时':formatDate(t))+'　复制 '+num(x)+'　粘贴 '+num(y);
      for (const v of [x,y]) {
        const stick=node('i');
        stick.style.height=v ? 'max(2px,'+100*v/max+'%)':'0';
        col.append(stick);
      }
      const tick=hourly?t+'时':t.slice(5).replace('-','/');
      if (i%(hourly?3:rows.length<10?1:4)===0) col.append(node('small',tick));
      return col;
    }));
    get('point').textContent='';
    highlight(hourly ? new Date().getHours() : rows.length-1,true);
    const count=model.days.length;
    get('average').textContent=count ? '日均复制 '+num(model.total[0]/count)+' 次 · 粘贴 '+num(model.total[1]/count)+' 次' : '';
  }
  chart.onpointermove=e=>{
    const point=e.target.closest('[data-point]');
    if (point) highlight(Number(point.dataset.point));
  };
  chart.onkeydown=e=>{
    if (['ArrowLeft','ArrowRight'].includes(e.key)) {
      e.preventDefault();
      highlight(focus+(e.key==='ArrowLeft'?-1:1),true);
    }
  };
  function render(m) {
    card('copy','复制',m.total[0],m.copies,'文字 '+num(m.characters)+' 字符 · 图片 '+num(m.images)+' 张 · 文件 '+num(m.files)+' 项');
    card('paste','粘贴',m.total[1],m.pastes,'程序发出 '+num(m.total[1]-m.inferred)+' 次 · 快捷键推断 '+num(m.inferred)+' 次');
    ranks('sources',m.ranks[0],m.total[0]);
    ranks('targets',m.ranks[1],m.total[1]);
    methods(m);
    const n=m.days.length;
    get('peak').textContent=n ? '共 '+number(n)+' 个记录日，单日最高复制 '+num(m.peak[0])+' 次、粘贴 '+num(m.peak[1])+' 次。' : '';
    draw();
  }
  async function refresh() {
    ctrl?.abort();
    if (!active) return;
    if (!online) {
      message('请在本机打开迹录查看剪贴板统计，离线快照未包含这项统计。');
      return;
    }
    const today=todayLocal();
    start.max=end.max=today;
    const limits=range(span,today,start.value,end.value);
    if (!limits) {
      message('请检查起止日期，结束日期不能晚于今天。');
      return;
    }
    const [lo,hi]=limits;
    const ticket=ctrl=new AbortController();
    message('正在读取剪贴板统计…');
    try {
      const res=await request('/api/activity/clipboard?start='+lo+'&end='+hi,{signal:ticket.signal});
      if (!res.ok) throw Error();
      const data=await res.json();
      if (ticket.signal.aborted) return;
      model=summarize(data.days);
      const first=span==='all'?model.days[0]?.[0]:lo;
      get('range').textContent=first===hi || !first ? formatDate(hi) : formatDate(first)+' 至 '+formatDate(hi);
      render(model);
      message(model.days.length?'':'所选范围内暂无记录。可在剪藏设置中开启记录和活动统计。');
    } catch {
      if (ticket.signal.aborted) return;
      message('未能读取剪贴板统计，请点击手动刷新。');
      get('range').textContent='';
      model=summarize([]);
      render(model);
    }
  }
  get('period').onclick=e=>{
    const key=e.target.closest('button')?.dataset.span;
    if (!key || key===span) return;
    const custom=key==='custom';
    if (custom) {
      const today=todayLocal();
      const [lo,hi]=range(span,today);
      setDateInput(start,span==='all' ? (model?.days[0]?.[0]||today) : lo);
      setDateInput(end,hi);
    }
    span=key;
    select('period','span',key);
    get('form').hidden=!custom;
    mode=key==='today'?'hour':'day';
    refresh();
  };
  get('form').onsubmit=e=>{e.preventDefault();refresh();};
  get('mode').onclick=e=>{
    if (e.target.dataset.mode) { mode=e.target.dataset.mode; draw(); }
  };
  document.addEventListener('visibilitychange',()=>{if(active && !document.hidden)refresh();});
  return {activate(value){if(active!==value){active=value;refresh();}},refresh};
}
