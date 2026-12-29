import { request } from '../core/api.ts';
import { el } from '../shared/dom.js';
import { formatDate, validDate } from '../shared/dates.js';
import { number } from '../shared/format.js';
import { totals, historyView } from './history.js';
import { dayCard, hardware } from './day.js';
import { metricNames } from './model.js';
import { applicationTraffic } from './applications.js';
import { createComparison } from './comparison.js';

const get = name => el('mon-' + name);
const endpoint = '/api/activity/monitor';

export function createMonitor({ online, navigate }) {
  let active = false, timer, controller, revision = 0;
  let selected = '', rows = [], data = null, locate = true;
  const apps = applicationTraffic(day => select(day, true));
  const compare = createComparison(day => navigate('monitor-overview', 'push', true, false, true, day));
  for (const [kind, title] of metricNames) get('measure').add(new Option(title, kind));
  const list = historyView(day => {
    apps.selectDay();
    select(day, false);
    if (get('focus').getBoundingClientRect().top > innerHeight - 130) {
      get('date').scrollIntoView({ block: 'start' });
    }
  });
  function message(text = '') {
    get('message').textContent = text;
    get('message').hidden = !text;
  }
  function showContent(visible) {
    for (const name of ['grid', 'totals', 'foot']) get(name).hidden = !visible;
    el('monitor-hardware').hidden = !visible;
    el('monitor-apps').hidden = !visible;
    if (!visible) apps.clear();
    el('monitor-compare').hidden = !visible;
  }
  function render(result) {
    if (!result.local) {
      showContent(false);
      get('status').dataset.running = 'false';
      get('status').textContent = '仅本机记录';
      message('当前设备没有这台主机的监控记录。请切换到全部设备或本机查看。');
      return;
    }
    if (!result.delta) rows = [];
    if (result.days.length || !result.delta) {
      const map = new Map(rows.map(r => [r.date, r]));
      for (const r of result.days) map.set(r.date, r);
      rows = [...map.values()].sort((a, b) => b.date.localeCompare(a.date));
    }
    const rollover = data && result.today !== data.today && !selected;
    data = result;
    revision = data.revision;
    const { status, history: past, updated } = data;
    const state = get('status');
    state.dataset.running = String(status.running && !status.writeError);
    state.textContent = status.writeError ? '写入重试中' : status.failed ? '监控已中断' : status.running ?
      '本机采集中' + (updated ? ' · ' + (updated.slice(0, 10) !== data.today ? formatDate(updated.slice(0, 10)) + ' ' : '') + updated.slice(11, 19) + ' 已保存' : '') :
      data.enabled ? '当前未采集' : '未接入监控';
    message(status.failed && status.reason ? status.reason + '，正在自动重试。' : status.writeError ? '当前增量正在内存中等待重试，下方显示上次保存的记录。' :
      status.failed ? '本次监控未能正常运行，已有记录仍可查看。' : '');
    showContent(true);
    totals(rows, data.today, data.limit);
    list(rows, data, locate || rollover);
    locate = false;
    dayCard(rows, data);
    apps.update(data);
    hardware(rows, data);
    compare.update(rows, data.today);
    const source = past.count ? 'TrafficMonitor ' + number(past.count) + ' 天 · ' + formatDate(past.start) + ' 至 ' + formatDate(past.end) + '。' : '';
    get('foot').textContent = source + '仅统计本机，缺失日期不计入日均值。1 GB = 1,024 MB。';
  }
  async function refresh() {
    if (!active || document.hidden) return;
    if (!online) {
      message('请从正在运行的 SpaceTome 查看机况。');
      get('status').textContent = '离线';
      return;
    }
    clearTimeout(timer);
    controller?.abort();
    const current = controller = new AbortController();
    let poll = true;
    try {
      const query = new URLSearchParams({ day: selected, since: String(revision) });
      const res = await request(endpoint + '?' + query, { signal: current.signal });
      if (!res.ok) throw Error(String(res.status));
      const result = await res.json();
      poll = result.local !== false;
      if (controller === current && !current.signal.aborted) render(result);
    } catch (e) {
      if (current.signal.aborted) return;
      message('监控记录暂时无法刷新。' + (data ? '已保留上次成功读取的数据。' : '请检查 SpaceTome 数据服务。'));
      get('status').textContent = '等待重试';
      get('status').dataset.running = 'false';
      console.warn('读取监控记录失败', e);
    } finally {
      if (poll && controller === current && active && !document.hidden) timer = setTimeout(refresh, 16000);
    }
  }
  function select(day, reposition) {
    if (!validDate(day)) return;
    selected = data?.today === day ? '' : day;
    locate = reposition;
    if (active) history.replaceState(selected ? { observationDay: selected } : null, '', location.href);
    refresh();
  }
  function activate(value) {
    active = value;
    if (value && !document.hidden) refresh();
    else { clearTimeout(timer); controller?.abort(); apps.cancel(); }
  }
  document.addEventListener('visibilitychange', () => activate(active));
  for (const name of ['series', 'measure']) {
    get(name).addEventListener('change', () => { if (data) dayCard(rows, data); });
  }
  get('today').onclick = () => { if (data) { apps.selectDay(); select(data.today, true); } };
  get('detail-link').onclick = () => navigate('monitor-hardware', 'push', true, false, true, selected || undefined);
  get('return').onclick = () => navigate('monitor-overview', 'push', true, false, true, selected || undefined);
  for (const b of get('activity').querySelectorAll('button')) {
    b.onclick = () => navigate(b.dataset.jump, 'push', true, false, true, data.date);
  }
  return {
    activate,
    refresh() { compare.invalidate(); apps.invalidate(); return refresh(); },
    showDay(day) { apps.selectDay(); select(day, true); }
  };
}
