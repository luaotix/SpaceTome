(() => {
'use strict';
const get=s=>document.querySelector(s);
const all=s=>Array.from(document.querySelectorAll(s));
const active=(els,current)=>els.forEach(el=>el.setAttribute('aria-pressed',String(el===current)));
const nodes=all('.node');
nodes.forEach(el=>el.addEventListener('click',()=>{
  active(nodes,el);
  get('#node-note b').textContent=el.querySelector('b').textContent;
  get('#node-note span').textContent=el.dataset.fact;
  const route=el.dataset.route.split('|');
  all('.route span').forEach((s,i)=>s.textContent=route[i]);
}));
const scenes=all('[data-scene]');
scenes.forEach(el=>el.addEventListener('click',()=>{
  active(scenes,el);
  get('.scene').dataset.current=el.dataset.scene;
  get('.scopy b').textContent=el.dataset.title;
  get('.scopy p').textContent=el.dataset.note;
}));
const inputPair=[get('#act'),get('#rec')];
const on=el=>el.getAttribute('aria-pressed')==='true';
inputPair.forEach(el=>el.addEventListener('click',()=>{
  el.setAttribute('aria-pressed',String(!on(el)));
  el.querySelector('span').textContent=on(el)?'开':'关';
  const v=2*Number(on(inputPair[0]))+Number(on(inputPair[1]));
  get('#keyout b').textContent=v?'共用的键鼠监听在运行':'共用的键鼠监听已停止';
  get('#keyout span').textContent=['只保留约 5 秒一次的消息补查。托盘、独立全局热键和机况仍可继续工作。','只记录键鼠统计，键控的组合动作已暂停。','可以用键控执行组合动作，键迹已暂停记录。','组合动作和键鼠统计都在工作，监听每 750 毫秒自检。'][v];
}));
const uses=all('.sensor-demo button');
uses.forEach(el=>el.addEventListener('click',()=>{
  el.setAttribute('aria-pressed',String(!on(el)));
  el.querySelector('span').textContent=on(el)?'开':'关';
  const [history,bar,alarm,overview]=uses.map(on);
  const load=history||bar||overview;
  const temp=history||alarm||overview;
  get('#sensorout b').textContent=['停止查询，释放显卡接口','只读取显卡温度','只读取显卡占用','读取显卡占用和温度'][2*Number(load)+Number(temp)];
  get('#sensorout span').textContent=history?'有效读数计入今后的显卡历史。':'不再新增显卡历史，已保存的记录保留。';
}));
const usage=all('[data-usage]');
usage.forEach(el=>el.addEventListener('click',()=>{
  active(usage,el);
  all('.usage-view').forEach(chart=>chart.hidden=chart.dataset.metric!==el.dataset.usage);
}));
const filters=all('[data-filter]'),group=all('#timers .tbl'),rows=all('#timers tbody tr'),q=get('#query');
let mode=0;
function filter(){
  const text=q.value.trim().toLowerCase();
  get('#timers').classList.toggle('showFast',mode===4);
  get('#shortNote').hidden=mode!==4;
  let n=0;
  rows.forEach(el=>{
    const a=el.dataset;
    const match=[true,a.bg==='1',a.group==='visible',a.group==='sampling'||a.group==='taskbar',!!a.short][mode] && el.textContent.toLowerCase().includes(text);
    el.hidden=!match;
    if(match)n++;
  });
  for(const t of group){
    const hide=!t.querySelector('tbody tr:not([hidden])');
    t.hidden=hide;
    t.previousElementSibling.hidden=hide;
  }
  get('#tcount').textContent=(n===rows.length?'共 '+n+' 项':'显示 '+n+' / '+rows.length+' 项');
  get('#empty').hidden=!!n;
}
q.addEventListener('input',filter);
filters.forEach(el=>el.addEventListener('click',()=>{
  mode=Number(el.dataset.filter);
  active(filters,el);
  filter();
}));
filter();
const menubtn=get('.menubtn');
function menu(x){
  menubtn.setAttribute('aria-expanded',String(x));
  menubtn.setAttribute('aria-label',x?'收起目录':'展开目录');
  document.body.classList.toggle('open',x);
}
menubtn.addEventListener('click',()=>menu(!document.body.classList.contains('open')));
document.addEventListener('click',e=>{ if(!e.target.closest('.menubtn'))menu(false) });
document.addEventListener('keydown',e=>{if(e.key==='Escape' && document.body.classList.contains('open')){menu(false);menubtn.focus()}});
const links=all('nav a'),sections=all('main section');
let scheduled=false,prev=-1;
function highlight(){
  let i=0;
  sections.forEach((s,j)=>{if(s.getBoundingClientRect().top<Math.min(230,innerHeight*.35))i=j});
  if(window.scrollY+innerHeight>document.documentElement.scrollHeight-10)i=sections.length-1;
  if(prev!==i){
    if(prev>=0)links[prev].removeAttribute('aria-current');
    links[i].setAttribute('aria-current','location');
    prev=i;
  }
  scheduled=false;
}
function scroll(){if(!scheduled){scheduled=true;requestAnimationFrame(highlight)}}
addEventListener('scroll',scroll,{passive:true});
addEventListener('resize',scroll,{passive:true});
get('#print').addEventListener('click',()=>window.print());
document.documentElement.classList.add('ready');
highlight();
})();
