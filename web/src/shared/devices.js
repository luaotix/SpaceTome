import { request } from '../core/api.ts';
import { EVENTS, on } from './events.js';
import { formatDate, formatTimestamp, validDate, setDateInput } from './dates.js';
import { columns, intervals, describe, labelMap, rangeName, scopeName, showDeviceSources } from './source-model.js';
import { PRODUCT_NAME } from './edition.js';

const byId = id => document.getElementById(id);
function node(tag, text = '') {
  const element = document.createElement(tag);
  element.textContent = text;
  return element;
}

const tabKinds = {keyboard:'keystats',space:'space',text:'windinput',writing:'days'};
function activeKind() {
  if (location.hash.endsWith('-words')) return 'words';
  return tabKinds[document.documentElement.dataset.activeTab] || '';
}

function dayTable(info,date,kind) {
  const host = byId('device-contributions');
  host.replaceChildren();
  const daily = info.days[date] || {};
  const entries = Object.entries(daily).filter(([k]) => columns[k] && (!kind || k===kind));
  if (!entries.length) {host.append(node('p','这一天没有所选记录。')); return;}
  const names = labelMap(info);
  const table = node('table'), header = table.createTHead().insertRow();
  const owners = [...new Set(entries.flatMap(([,row]) => Object.keys(row.parts || {})))];
  const number = new Intl.NumberFormat('zh-CN',{maximumFractionDigits:2});
  for (const label of ['指标',...owners.map(id => names.get(id)), '有效合计']) header.append(node('th',label));
  const body = table.createTBody();
  for (const [k,row] of entries) {
    const [label, ...measures] = columns[k];
    const title = node('th', label + '  ·  ' + describe(daily,names,k));
    title.colSpan = owners.length + 2;
    body.insertRow().append(title);
    for (const [key,caption] of measures) {
      const tr = body.insertRow();
      tr.insertCell().textContent = caption;
      for (const value of [...owners.map(id => row.parts?.[id]),row.total]) {
        tr.insertCell().textContent = !value ? '—' : value[key] == null ? '未知' : number.format(value[key]);
      }
    }
    for (const held of row.held || []) {
      const item = body.insertRow().insertCell();
      item.colSpan = owners.length + 2;
      const values = measures.map(([key,caption]) =>
        caption + ' ' + (held.data?.[key] == null ? '未知' : number.format(held.data[key])));
      item.textContent = [names.get(held.owner) || '既有资料',held.reason,
        '待确认，尚未计入',...values].join(' · ');
      item.className='device-held';
    }
  }
  host.append(table);
  host.append(node('p','— 表示没有记录，0 表示记录为零。周报和累计值不计入单日字数。'));
}

export function mountDevices(snapshot) {
  if (!snapshot.devices?.devices?.length) return;
  const strip=byId('device-strip'), selector=byId('device-filter'), panel=byId('device-panel');
  const date=byId('device-date'), kind=byId('device-kind'), ranges=byId('device-periods');
  const toggle=byId('device-open'), notice=byId('device-notice');
  const result=byId('device-result'), status=byId('device-status');
  let selectedDay=snapshot.today, data, pending, version;
  function populate(info) {
    const names = labelMap(info);
    selector.replaceChildren(new Option('全部设备',''));
    const sorted=[...info.devices].sort((a,b) => Number(b.id===info.local)-Number(a.id===info.local) ||
      Number(a.origin==='history')-Number(b.origin==='history') || a.label.localeCompare(b.label,'zh'));
    for (const d of sorted) selector.add(new Option(names.get(d.id),d.id));
    selector.value=info.scope || '';
  }
  kind.add(new Option('所有栏目',''));
  for (const [key, [title]] of Object.entries(columns)) kind.add(new Option(title,key));
  selector.addEventListener('change',()=>{
    const url = new URL(location.href);
    if (selector.value) url.searchParams.set('device',selector.value);
    else url.searchParams.delete('device');
    const remembered = history.state?.observationDay || selectedDay;
    if (validDate(remembered)) url.searchParams.set('on',remembered);
    location.assign(url.href);
  });
  if (snapshot.devices.scope) {
    // Editors may update button.disabled after a date change. Keep the
    // entire form read-only, including Enter and the overwrite shortcuts.
    const forms=document.querySelectorAll('#panel-writing form');
    for(const form of forms){
      form.addEventListener('submit',event=>{event.preventDefault();event.stopImmediatePropagation();},true);
      for(const input of form.querySelectorAll('input,textarea')){
        input.readOnly=true;
      }
    }
    for (const button of document.querySelectorAll('#panel-writing form [type="submit"], #wr-week-edit')) {
      button.disabled=true;
      button.title='切换至全部设备后可编辑';
    }
  }
  function summary(snap) {
    if (!snap.devices) return;
    const info=snap.devices;
    const stamp=[info.epoch,snap.generated,info.otherThrough].join('/');
    if (stamp===version) return;
    version=stamp; data=null;pending=null;
    if (!showDeviceSources(info)) {
      strip.hidden=panel.hidden=true;
      toggle.setAttribute('aria-expanded','false');
      return;
    }
    if (strip.hidden) populate(info);
    strip.hidden=false;
    byId('device-version').textContent=info.edition+'  '+info.version+'  ·  迁移格式 '+info.format;
    const local=node('span','本机刷新 '+formatTimestamp(snap.generated || snap.sources.space?.generated,true));
    const through=node('span','其他电脑截至 '+(info.otherThrough ? formatDate(info.otherThrough) : '暂无记录'));
    const imported=node('span','上次导入 '+(info.lastImport ? formatTimestamp(info.lastImport) : '尚未导入'));
    const print=node('span',PRODUCT_NAME+'  ·  数据来源  '+scopeName(info));
    print.className='device-print';
    status.replaceChildren(print,local,through,imported);
    notice.textContent=selector.value ? '单独查看 · 写作请切回全部设备后录入' : '';
    if (!panel.hidden) void show();
  }
  function load() {
    if (data) return Promise.resolve(data);
    if (pending) return pending;
    const current=version;
    pending=request('/api/activity/devices').then(response=>{
      if (!response.ok) throw Error('来源暂时不可用');
      return response.json();
    }).then(value=>{
      if (current!==version) return load();
      if (!value.days || !Array.isArray(value.devices)) throw Error('来源格式无法读取');
      data=value;
      if (data.pending) notice.textContent=data.pending+' 项待确认';
      if (data.otherThrough) status.children[2].textContent='其他电脑截至 '+formatDate(data.otherThrough);
      return data;
    }).finally(()=>{if(current===version)pending=null;});
    return pending;
  }
  const issue = () => {result.textContent='暂时无法读取来源，其他统计仍可查看。请关闭面板后重试。';};
  function display(day) {
    if (!data || !validDate(day)) return;
    setDateInput(date,day);
    for (const b of ranges.children) b.setAttribute('aria-pressed',String(b.dataset.start<=day && b.dataset.end>=day));
    dayTable(data,day,kind.value);
  }
  async function show() {
    result.textContent='正在读取来源…';
    try {
      const info=await load();
      if (panel.hidden) return;
      const periods=intervals(info,kind.value);
      ranges.replaceChildren();
      const fragment=document.createDocumentFragment();
      for (const range of periods.reverse()) {
        const item=node('button');
        item.type='button';
        item.dataset.start=range.from;
        item.dataset.end=range.to;
        item.append(node('span',rangeName(range)),node('strong',range.label));
        item.addEventListener('click',()=>display(range.to));
        fragment.append(item);
      }
      ranges.append(fragment);
      const missing=info.unavailable?.length ? ' · 暂缺'+info.unavailable.join('、') : '';
      result.textContent='按实际记录划分 '+periods.length+' 段 · '+info.pending+' 项待确认'+missing+'。点击区间查看最后一天，也可另选日期。';
      display(date.value || selectedDay || periods[0]?.to);
    } catch {issue();}
  }
  function close() {
    panel.hidden=true;toggle.setAttribute('aria-expanded','false');toggle.focus({preventScroll:true});
  }
  toggle.addEventListener('click',()=>{
    if (!panel.hidden) return close();
    panel.hidden=false;
    toggle.setAttribute('aria-expanded','true');
    kind.value=activeKind();
    setDateInput(date,selectedDay);
    void show();
  });
  byId('device-close').addEventListener('click',close);
  panel.addEventListener('keydown',e=>{if(e.key==='Escape')close();});
  kind.addEventListener('change',show);
  date.addEventListener('change',()=>display(date.value));
  on(EVENTS.OVERVIEW_DATE,e=>{if(validDate(e.detail)) selectedDay=e.detail;});
  on(EVENTS.ROUTE_CHANGE,e=>{if(validDate(e.detail.day)) selectedDay=e.detail.day;});
  on(EVENTS.SOURCE_UPDATED,e=>summary(e.detail));
  document.addEventListener('change',e=>{
    if (e.target?.type==='date' && e.target!==date && validDate(e.target.value)) selectedDay=e.target.value;
  });
  // Calendar and chart annotations reuse one immutable result per refresh.
  on(EVENTS.SOURCE_CAPTION,event=>{
    const {element,day,calendar} = event.detail;
    if (!validDate(day)) return;
    const key=activeKind();
    load().then(info=>{
      if (!element.isConnected || key!==activeKind()) return;
      const caption=describe(info.days[day],labelMap(info),key);
      if (calendar) {
        element.title=formatDate(day)+' · '+caption;
        element.setAttribute('aria-label',element.title);
        if (caption!=='无记录') element.dataset.recorded='true';
      } else element.textContent=caption;
    }).catch(()=>{});
  });
  summary(snapshot);
}
