import { number } from '../shared/format.js';
import { recordingStatus } from './status.js';
import { request } from '../core/api.ts';
import { formatDate, shiftDate, setDateInput, validDate } from '../shared/dates.js';
import { el } from '../shared/dom.js';
import { dayModel, archive, time, duration, clock, pad } from './model.js';

const get = id => el('snd-'+id);
const endpoint='/api/activity/sound';
const known=new Map(Object.entries({
  cloudmusic:'网易云音乐', qqmusic:'QQ 音乐', chrome:'Chrome', msedge:'Edge',
  firefox:'Firefox', potplayermini64:'PotPlayer', potplayermini:'PotPlayer', spotify:'Spotify',
  music:'音乐', foobar2000:'foobar2000', vlc:'VLC'
}));
const title=id=>known.get(id)||id;
function node(tag,text,cls) {
  const n=document.createElement(tag);
  if (cls) n.className=cls;
  if (text!=null) n.textContent=text;
  return n;
}
const tones = new Map(Object.entries({chrome:0,msedge:2,cloudmusic:1,qqmusic:3,potplayermini64:4,potplayermini:4,firefox:5}));
function color(id) {
  const index = tones.get(id) ?? Array.from(id).reduce((n,c)=>(n*31+c.charCodeAt(0))>>>0,7);
  return ['var(--chart-1)','var(--chart-2)','var(--chart-3)','#d4824d','#947bcb','#429da1'][index%6];
}
function name(id) {
  const n=node('span',title(id),'snd-name');
  n.style.setProperty('--tone',color(id));
  n.title=id;
  return n;
}
const num=n=>number(n,3);
const pct=v=>v/864+'%';
function lane(label,line,tone,total) {
  const row=node('div',null,'snd-row');
  const track=node('div',null,'snd-track');
  for (const [a,b] of line) {
    const mark=node('i');
    Object.assign(mark.style,{left:pct(a),width:pct(b-a),background:tone});
    mark.title=clock(a)+' – '+clock(b)+' · '+time(b-a);
    track.append(mark);
  }
  row.append(label,track,node('span',time(total)));
  return row;
}

export function createSound({ online }) {
  let active=false, timer, ctrl, data, model, selected='', archiveDays=[], lastArchive=0;
  let hour=new Date().getHours(), expanded='', first='', firstSecond=null, dateDirty=false;
  function message(text=''){
    get('message').textContent=text;
    get('message').hidden=!text;
  }
  function timeline() {
    const {observed,rows,seconds,all}=model;
    const covered=duration(observed);
    const longest=all.reduce((n,[a,b])=>Math.max(n,b-a),0);
    get('metrics').replaceChildren(...[
      ['有声时间',time(covered?seconds:null)],['有效观测',time(covered||null)],
      ['发声应用',covered?number(rows.length)+' 个':'—'],['最长连续有声',time(covered?longest:null)]
    ].map(([label,value])=>{
      const item=node('div');
      item.append(node('span',label),node('strong',value));
      return item;
    }));
    get('tracks').replaceChildren(
      lane(node('span','有效观测'),observed,'var(--ink-muted)',covered||null),
      ...rows.map(r=>lane(name(r.id),r.line,color(r.id),r.seconds)));
    get('empty').textContent=!covered?'这一天还没有观测记录。':!seconds?'已开始观测，等待符合条件的持续播放。':'重叠播放的时间只计一次。移到色带上可查看起止时间。';
    get('empty').hidden=false;
  }
  function compare(){
    const kind=get('measure').value;
    const label=kind==='keys'?'按键':'打字';
    const values=data[kind]?.hours;
    function bar(label,values,max,format){
      const row=node('div',null,'snd-row');
      const plot=node('div',null,'snd-plot');
      for(let h=0;h<24;h++){
        const n=values?.[h],slot=node('span');
        slot.title=pad(h)+' 时 · '+format(n);
        slot.dataset.hour=h;
        const fill=node('i');
        fill.style.height=n?Math.max(3,n/max*100)+'%':'0%';
        slot.classList.toggle('missing',n==null);
        slot.append(fill);
        plot.append(slot);
      }
      row.append(node('span',label),plot,node('span',format(values?max:null)));
      return row;
    }
    get('bars').replaceChildren(
      bar('有声时间',model.hours.map((v,i)=>model.coverage[i]?v:null),3600,time),
      bar(label+'数',values,values?Math.max(...values):null,num));
    inspect();
  }
  function inspect(){
    get('hour').value=hour;
    get('time').textContent=pad(hour)+':00';
    for(const b of get('bars').querySelectorAll('[data-hour]')) b.classList.toggle('picked',Number(b.dataset.hour)===hour);
    const sounds=model.rows.filter(r=>r.hours[hour]>0).map(r=>title(r.id)+' '+time(r.hours[hour]));
    const observed=model.coverage[hour];
    get('detail').replaceChildren(node('strong',pad(hour)+' 时'),
      node('span','有声 '+time(observed?model.hours[hour]:null)),
      node('span','按键 '+num(data.keys?.hours?.[hour])),
      node('span','打字 '+num(data.chars?.hours?.[hour])),
      node('div',sounds.join('　·　') || (observed?'未检测到持续播放':'这一小时没有观测记录')));
  }
  function apps(){
    const key=get('order').value;
    const rows=archive(archiveDays,data.today,data.current||data.tracks).sort((a,b)=>b[key]-a[key]);
    const items=rows.map(r=>{
      const item=node('div',null,'snd-app');
      const btn=node('button');
      btn.type='button';
      btn.dataset.app=r.app;
      btn.setAttribute('aria-expanded',String(r.app===expanded));
      btn.append(name(r.app),node('span',number(r.days)+' 天'),node('strong',time(key==='longest'?r.longest:r.total)));
      btn.style.setProperty('--share',r[key]/rows[0][key]*100+'%');
      btn.style.setProperty('--tone',color(r.app));
      item.append(btn);
      if(r.app===expanded){
        const info=node('div',null,'snd-record');
        info.append(node('span',r.app+' · 累计 '+time(r.total)+' · 最长单段 '+time(r.longest)));
        for(const [text,date] of [['首次',r.first],['最近',r.last]]){
          const link=node('button',text+' '+formatDate(date));
          link.type='button';
          link.dataset.date=date;
          info.append(link);
        }
        item.append(info);
      }
      return item;
    });
    const focused=get('apps').contains(document.activeElement)?document.activeElement.dataset:null;
    get('apps').replaceChildren(...(items.length?items:[node('p','持续播放后，这里会逐日累积应用的声音记录。')]));
    if(focused) [...get('apps').querySelectorAll('button')].find(b=>focused.app?b.dataset.app===focused.app:b.dataset.date===focused.date)?.focus({preventScroll:true});
  }
  function render(){
    const {info,today,day}=data;
    get('policy').textContent='当前规则 · 每 '+number(data.sampleSeconds)+' 秒采样一次，不足 '+number(data.sampleSeconds)+' 秒不记录。同一应用发声间隔不超过 '+number(data.mergeSeconds)+' 秒时合并。';
    const start=get('start');
    const sec=first ? firstSecond : (data.current||data.tracks)['']?.[0]?.[0];
    start.textContent=sec==null ? '暂无观测记录' : '记录始于 '+formatDate(first||today)+' '+clock(sec);
    start.hidden=false;
    get('status').textContent=recordingStatus(info);
    get('status').dataset.running=String(info.status==='running'&&!info.writeError);
    get('date').max=today;
    if(!dateDirty) setDateInput(get('date'),day);
    get('next').disabled=day>=today;
    get('back').disabled=day<=(first||today);
    get('today').disabled=!selected;
    get('edit').disabled=false;
    model=dayModel(data.tracks);
    timeline();
    compare();
    apps();
    const events=info.recent.map(e=>{
      const row=node('div',null,'snd-event');
      const when=(e.day===today?'':formatDate(e.day)+' ')+clock(e.start);
      const length=node('span',e.live?'播放中':time(e.end-e.start));
      if(e.live) length.className='snd-live';
      row.append(node('time',when),name(e.app),length);
      return row;
    });
    get('events').replaceChildren(...(events.length?events:[node('p','等待下一次发声。这里显示当前运行期间的记录，不随日期切换。')]));
  }
  async function refresh(force=true){
    clearTimeout(timer);
    ctrl?.abort();
    if(!active || document.hidden)return;
    if(!online){get('status').textContent='需连接本地服务';get('content').hidden=true;return;}
    const task=ctrl=new AbortController();
    let poll=true;
    const full=force || Date.now()-lastArchive>=60000;
    try{
      const res=await request(endpoint+'?day='+selected+'&archive='+(full?'1':'0'),{signal:task.signal});
      if(!res.ok) throw Error();
      const next=await res.json();
      if(task.signal.aborted)return;
      get('content').hidden=!next.local;
      if(!next.local){
        poll=false;
        get('start').hidden=true;
        get('status').textContent='仅限本机';
        get('edit').disabled=true;
        get('form').hidden=true;
        message('请选择本机或全部设备查看声音活动。');
        return;
      }
      if(!full && data && data.today!==next.today) return refresh(true);
      if(full){archiveDays=next.archive;first=next.first;firstSecond=next.firstSecond;lastArchive=Date.now();}
      data=next;
      if(selected===data.today)selected='';
      message();
      render();
    }catch{
      if(!task.signal.aborted){get('status').textContent='连接中断';message('声音活动读取失败，将自动重试。');}
    }finally{
      if(poll && active && !task.signal.aborted && !document.hidden)timer=setTimeout(()=>refresh(false),(data?.sampleSeconds||10)*1000);
    }
  }
  function choose(date){
    if(date!=='' && (!validDate(date) || (data && date>data.today)))return false;
    selected=date===data?.today?'':date;
    dateDirty=false;
    if(active)window.history.replaceState(selected ? {observationDay:selected} : null,'',location.href);
    refresh();
    return true;
  }
  get('date').addEventListener('focus',()=>{dateDirty=true;});
  get('date').addEventListener('blur',()=>{dateDirty=false;});
  get('date').onchange=e=>{if(e.target.value && e.target.validity.valid)choose(e.target.value);};
  for(const [id,step] of [['back',-1],['next',1]])get(id).onclick=()=>{
    if(data)choose(shiftDate(data.day,step));
  };
  get('today').onclick=()=>choose('');
  get('order').onchange=()=>{if(data)apps();};
  get('measure').onchange=()=>{if(data)compare();};
  get('hour').oninput=e=>{if(data){hour=+e.target.value;inspect();}};
  function point(e){
    const plot=e.target.closest('.snd-track,.snd-plot');
    if(!plot || !data)return;
    const rect=plot.getBoundingClientRect();
    hour=Math.max(0,Math.min(23,Math.floor((e.clientX-rect.left)*24/rect.width)));
    inspect();
  }
  get('tracks').onpointermove=get('bars').onpointermove=point;
  get('tracks').onclick=get('bars').onclick=point;
  get('apps').onclick=e=>{
    const btn=e.target.closest('button');
    if(!btn)return;
    if(btn.dataset.date){choose(btn.dataset.date);el('sound-overview').scrollIntoView();return;}
    expanded=btn.dataset.app===expanded?'':btn.dataset.app;
    apps();
  };
  function form(open){
    get('form').hidden=!open;
    get('edit').setAttribute('aria-expanded',String(open));
    if(open){
      get('enabled').checked=data.info.settings.enabled;
      get('ignore').value=data.info.settings.exclude.join(', ');
      get('result').textContent='';
    }
  }
  get('edit').onclick=()=>form(get('form').hidden);
  get('cancel').onclick=()=>form(false);
  get('form').onsubmit=async e=>{
    e.preventDefault();
    const exclude=get('ignore').value.split(/[,，;\n；]+/).map(s=>s.trim()).filter(Boolean);
    const btn=get('form').querySelector('button[type=submit]');
    btn.disabled=true;
    try{
      const response=await request(endpoint,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({enabled:get('enabled').checked,exclude})});
      if(!response.ok) throw Error();
      form(false);
      refresh();
    }catch{get('result').textContent='保存失败，请检查程序名，最多 128 个，不要填路径。';}
    finally{btn.disabled=false;}
  };
  document.addEventListener('visibilitychange',()=>{if(active)refresh(false);});
  return {activate(value){active=value;refresh();},refresh,showDay:choose};
}
