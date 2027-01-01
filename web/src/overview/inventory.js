import { request } from '../core/api.ts';
import { byteSize, number } from '../shared/format.js';
import { formatDate, shiftDate } from '../shared/dates.js';

const route='/api/activity/inventory';
const labels={
  receipts:['键鼠提交回执','条明细','防止重试重复计数。保留今天、昨天和待确认的明细，早期编号合并为区间。'],
  apps:['分应用键鼠','条日记录','按日期和软件保存键鼠统计，预览按键与左键点击。'],
  days:['每日输入汇总','条来源记录','键鼠与清风按日分别存储，预览按日期对齐。'],
  legacy:['历史统计','条来源记录','原有统计与历史校正依据，预览日期与来源。'],
  devices:['设备与迁移','条来源记录','保留历史来源与合并依据，预览各类型的日记录数。'],
  clipboard:['剪贴板统计','个记录日','按日汇总复制、粘贴次数和应用分布。原文和图片保存在独立的剪藏库。'],
  sound:['声音活动','段发声','已保存的程序名和发声时段。占用包括观测区间与设置，不保存音频。'],
  writing:['写作记录','天','包含日记录、周报、历史汇总及导入资料，预览每日字数与时长。'],
  monitor:['机况','天','网卡、应用流量与分时硬件数据，预览每日网卡流量。'],
  space:['空格与快捷键','天','左右空格、快捷键及动作汇总，预览每日空格次数。'],
  icons:['应用图标','个已缓存','本机图标和缓存状态，预览图标编码长度。'],
  raw:['原始文件副本','个日版本','保留最新文件与最近七天的日版本，内容相同的文件共享空间。'],
  other:['结构与其他','张表（全库）','数据库目录、页映射、校正依据和其他内部状态。']
};
const el=(tag,cls='',text=null)=>{
  const n=document.createElement(tag);
  n.className=cls;
  if(text!=null)n.textContent=text;
  return n;
};
function button(text,action){
  const b=el('button','inv-act',text);
  b.type='button';
  b.addEventListener('click',action);
  return b;
}
function dateRange(item){
  if(!item.first)return '—';
  return formatDate(item.first)+(item.last!==item.first?' 至 '+formatDate(item.last):'');
}
function csvCell(x){
  const raw=String(x??'');
  const escaped=typeof x==='string' && /^[\s\0]*[=+\-@]/.test(raw)?"'"+raw:raw;
  return '"'+escaped.replaceAll('"','""')+'"';
}
function download(name,ext,{headers,rows}){
  const csv=ext==='csv';
  const text=csv ? '\uFEFF'+[headers,...rows].map(r=>r.map(csvCell).join(',')).join('\r\n')
    : JSON.stringify(rows.map(row=>Object.fromEntries(headers.map((label,i)=>[label,row[i]]))),null,2);
  const url=URL.createObjectURL(new Blob([text],{type:csv?'text/csv;charset=utf-8':'application/json'}));
  const a=el('a');
  a.href=url;
  a.download='迹录-'+name+'.'+ext;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(url),30000);
}
async function read(query,signal){
  const response=await request(route+query,{signal});
  if(!response.ok)throw Error();
  return response.json();
}
function growth(data){
  const box=el('details','inv-growth');
  const latest=data.history.at(-1);
  const title=el('summary','', '主库变化 · '+number(data.history.length)+' 份备份快照');
  box.append(title);
  const periods=el('div','inv-compare');
  for(const n of [7,30,365]){
    const match=data.history.findLast(x=>x.day===shiftDate(data.day,-n));
    const change=match?data.main-match.bytes:null;
    periods.append(el('span','',number(n)+' 天前对比　'+(change==null?'暂无快照':(change<0?'−':change>0?'+':'')+byteSize(Math.abs(change)))));
  }
  box.append(periods);
  if(latest){
    const samples=[...data.history.slice(-30),{day:data.day,bytes:data.main,now:true}];
    const bars=el('div','inv-bars');
    const max=Math.max(...samples.map(x=>x.bytes),1);
    for(const sample of samples){
      const label=(sample.now?'当前':formatDate(sample.day))+' · '+byteSize(sample.bytes);
      const mark=el('i');
      mark.title=label;
      mark.style.height=Math.max(2,sample.bytes/max*100)+'%';
      bars.append(mark);
    }
    box.append(bars,el('p','inv-muted','最近 '+number(samples.length-1)+' 份主库备份及当前大小，按时间排列。最近一次备份于 '+formatDate(latest.day)+'，主库 '+byteSize(latest.bytes)+'。'));
  }
  return box;
}

async function preview(host,item,signal){
  const [title,,desc]=labels[item.id];
  const note=el('p','inv-muted',desc);
  host.replaceChildren(note);
  if(item.id==='other'||!item.count)return;
  const section='?section='+item.id;
  const result=await read(section,signal);
  if(signal.aborted || !result.local)return;
  const wrap=el('div','inv-scroll');
  const table=el('table');
  table.setAttribute('aria-label',title+'预览');
  const head=table.createTHead().insertRow();
  for(const label of result.headers)head.append(el('th','',label));
  const body=table.createTBody();
  for(const row of result.rows){
    const tr=body.insertRow();
    for(const [i,value] of row.entries()){
      const text=value==null?'—':result.headers[i]==='日期'?formatDate(value):typeof value==='number'?number(value,2):value;
      tr.append(el('td','',text));
    }
  }
  wrap.append(table);
  const tools=el('div','inv-tools');
  const status=el('span','inv-muted',result.more?'预览前 5 行，可按这些字段导出，单次上限 50,000 行。':'已显示全部记录，按这些字段导出。');
  tools.append(status);
  for(const ext of ['csv','json']){
    const b=button('导出 '+ext.toUpperCase(),async()=>{
      b.disabled=true;
      try{
        const payload=await read(section+'&export=1',signal);
        if(signal.aborted || !payload.local)return;
        if(payload.more){status.textContent='超过 50,000 行，未导出。';return;}
        download(title,ext,payload);
      }catch{status.textContent='导出失败，请刷新后重试。';}
      finally{b.disabled=false;}
    });
    tools.append(b);
  }
  host.append(wrap,tools);
}
function breakdown(data,signal){
  const box=el('details','inv-breakdown');
  box.open = true;
  box.append(el('summary','','主库构成与记录预览 · '+byteSize(data.main)));
  box.append(el('p','inv-muted',data.measured?'按存储用途分类，含索引、回执和缓存。点击分类可查看或导出本机记录。':'本次仅显示记录数和日期，空间明细不可用。'));
  const sorted=[...data.items].sort((a,b)=>b.bytes-a.bytes);
  const tools=el('div','inv-tools');
  for(const ext of ['csv','json']){
    tools.append(button('清单 '+ext.toUpperCase(),()=>download('主库构成-'+data.day,ext,{
      headers:['分类','字节','数量','单位','最早日期','最近日期'],
      rows:sorted.map(r=>[labels[r.id][0],r.bytes,r.count,labels[r.id][1],r.first,r.last])
    })));
  }
  box.append(tools);
  let opened=null;
  for(const item of sorted){
    const [name,unit]=labels[item.id];
    const section=el('div','inv-item');
    const detail=el('div','inv-detail');
    detail.hidden=true;
    const b=button('',()=>{
      if(opened && opened!==b)opened.click();
      const show=detail.hidden;
      detail.hidden=!show;
      b.setAttribute('aria-expanded',String(show));
      opened=show?b:null;
      if(show&&!detail.childElementCount)preview(detail,item,signal).catch(()=>{
        if(!signal.aborted)detail.textContent='预览暂时不可用。';
      });
    });
    b.className='inv-row';
    b.dataset.group=item.id;
    b.setAttribute('aria-expanded','false');
    const track=el('span','inv-track');
    const bar=el('i');
    bar.style.width=100*item.bytes/data.main+'%';
    track.append(bar);
    if(item.bytes==null)track.hidden=true;
    b.append(el('strong','',name),track,el('span','inv-size',byteSize(item.bytes)),
      el('span','inv-count',number(item.count)+' '+unit),el('span','inv-range',dateRange(item)));
    section.append(b,detail);
    box.append(section);
  }
  return box;
}
export async function showInventory(root,signal){
  if(signal.aborted)return;
  const data=await read('',signal);
  if(signal.aborted)return;
  root.hidden=!data.local;
  if(!data.local){root.replaceChildren();return;}
  const sound = data.items.find(item => item.id === 'sound');
  if (sound) {
    document.getElementById('store-sound-history').textContent = sound.count
      ? '已保存 '+number(sound.count)+' 段发声 · '+dateRange(sound) : '尚无已保存的发声时段';
  }
  const header=el('div','inv-header');
  const info=data.personal;
  const grouped=info && !info.unavailable;
  header.append(el('strong','','数据管理 · SpaceData'),el('span','inv-muted',grouped?'本机个人资料及备份':'本机统计文件及备份'),el('strong','',byteSize(data.total)));
  const parts=el('div','inv-parts');
  const groups=grouped
    ? [['迹录',data.disk+data.logs+data.words],['剪藏 · 含文匣',info.clip],['个人设置',info.settings],['便笺 · '+number(info.documents)+' 篇',info.notes]]
    : [['主库 · SpaceData.db',data.disk],['词频 · SpaceData.Words.db',data.words],['运行日志',data.logs],['备份目录',data.backups]];
  const active=groups.reduce((sum,[,size])=>sum+size,0);
  for(const [label,size] of groups){
    const item=el('div');
    const line=el('span','inv-track');
    const mark=el('i');
    mark.style.width=100*size/Math.max(1,active)+'%';
    line.append(mark);
    item.append(el('span','inv-muted',label),el('strong','',size<1024?number(size)+' B':byteSize(size)),line);
    parts.append(item);
  }
  const detail=breakdown(data,signal);
  const history=growth(data);
  const sweep=data.swept?'上次整理于 '+formatDate(data.swept):'等待首次整理';
  const receipt=el('p','inv-muted','键鼠回执 · '+sweep+'，已将 '+number(data.covered)+' 条旧回执合并为 '+number(data.ranges)+' 个编号区间。写作截图保留 '+data.images+' 张。');
  root.replaceChildren(header,parts);
  if(grouped){
    const storage=el('p','inv-muted','迹录包含 SpaceData.db '+byteSize(data.disk)+'、SpaceData.Words.db '+byteSize(data.words)+' 和运行日志 '+byteSize(data.logs)+'。');
    const labels={wenxia:'文匣',history:'剪藏历史（含固定位置）',settings:'设置',notes:'便笺'};
    if(info.versions?.slots>0)labels.slots='独立位置备份';
    const versions=info.versions && Object.entries(labels).map(([key,label])=>label+' '+number(info.versions[key]??0)+' 版').join(' · ');
    const backups=el('p','inv-muted','备份目录共 '+byteSize(data.backups)+'，其中个人版本库 '+byteSize(info.versionBytes)+'。');
    const status=el('p','inv-muted',versions||'个人版本库暂时无法读取。');
    root.append(storage,backups,status);
  }else if(info?.unavailable){
    root.append(el('p','inv-muted','部分个人资料暂时无法统计，上方仅列出迹录及备份。'));
  }
  root.append(detail,history,receipt);
  if(data.disk!==data.main)root.append(el('p','inv-muted','运行日志中的改动尚未全部写回主库文件，主库构成按已提交内容计算。'));
}
