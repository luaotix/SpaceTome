import { request } from '../core/api.ts';
import { el, node } from '../shared/dom.js';
import { formatDate, shiftDate } from '../shared/dates.js';
import { bytes, duration } from './model.js';
import { appRange, rank, series } from './app-model.js';

const field = name => el('net-' + name);
const button = cls => Object.assign(node('button', undefined, cls), { type: 'button' });
const unit = () => field('period').value;
const TOTAL = 'all-apps';
function traffic(rows, relay) {
  let up = 0, down = 0;
  for (const row of rows) {
    if (row.relay !== relay) continue;
    up += row.up;
    down += row.down;
  }
  return { id: TOTAL, name: relay ? '代理转发合计' : '全部应用', up, down, total: up + down };
}
const sum = rows => rows.reduce((total, v) => total + v.ms, 0);

export function applicationTraffic(chooseDay) {
  let observation, result, chart, range, key, controller;
  let visible = false, enabled = false, revision, loadedOn;
  let relay = false, selected = '', slice = '';
  const normal = field('normal'), proxy = field('relay');
  const list = field('rows'), plot = field('plot'), summary = field('total');
  summary.onclick = () => { selected = TOTAL; draw(); };
  const reset = () => { selected = ''; slice = ''; };
  const cancel = () => { controller?.abort(); controller = null; };
  function clear() {
    cancel();
    enabled = false;
    observation = result = chart = key = revision = null;
    reset();
    list.replaceChildren();
    summary.replaceChildren();
    plot.replaceChildren();
    field('app').textContent = field('sum').textContent = field('readout').textContent = '';
    field('content').hidden = true;
  }
  function status() {
    const s = observation.status;
    const note = !s.running ? '当前未采集' : ({
      Paused: '已暂停应用记录', Starting: '正在读取进程计数',
      Unsupported: '系统不支持进程计数', Unavailable: '进程计数暂不可用'
    })[s.apps] || '';
    const started = result.first && formatDate(result.first) + ' 起记录';
    const coverage = sum([...chart.buckets.values()]);
    const summary = coverage ? '本期观测 ' + duration(coverage) : '这段时间没有应用记录';
    field('status').textContent = [note, started, summary].filter(Boolean).join(' · ');
    field('prev').disabled = !result.first || range.start <= result.first;
    field('next').disabled = range.end >= observation.today;
  }

  function draw() {
    if (!chart) return;
    const sort = field('sort').value;
    const { totals, buckets } = chart;
    const slots = [...buckets.values()];
    const focus = document.activeElement?.dataset.netFocus;
    const sliceData = buckets.get(slice);
    const scope = sliceData?.apps ?? totals;
    const rows = rank(scope, relay, sort);
    const all = rank(totals, relay, sort);
    const combined = selected === TOTAL;
    const app = combined ? traffic(all, relay) : totals.get(selected) || rows[0] || all[0];
    const current = traffic(rows, relay);
    summary.replaceChildren(node('span', '总计　' + bytes(current.total)), node('span', bytes(current.down)), node('span', bytes(current.up)));
    summary.setAttribute('aria-pressed', String(combined));
    summary.title = current.name + ' · 总计 ' + bytes(current.total) + ' · 点击查看整体趋势';
    const hasRelay = [...totals.values()].some(item => item.relay);
    const measured = slots.some(b => b.ms);
    field('content').hidden = !measured;
    normal.setAttribute('aria-pressed', String(!relay));
    proxy.setAttribute('aria-pressed', String(relay));
    proxy.textContent = hasRelay ? '代理转发 · ' + rank(totals, true, sort).length.toLocaleString('zh-CN') : '代理转发';
    field('scope').textContent = sliceData ? sliceData.label : '应用';
    field('clear').hidden = !sliceData;
    list.dataset.sort = sort;
    const peak = Math.max(1, rows[0]?.[sort] || 0);
    list.replaceChildren(...rows.map(row => {
      const item = button('net-row');
      item.dataset.netFocus = 'app-' + row.id;
      item.setAttribute('aria-pressed', String(row.id === app?.id));
      const name = node('span', row.name);
      name.title = row.name;
      const bar = node('i');
      bar.style.width = (100 * row[sort] / peak) + '%';
      bar.hidden = row[sort] === 0;
      name.append(bar);
      item.append(name, node('span', bytes(row.down)), node('span', bytes(row.up)));
      item.title = row.name + ' · 合计 ' + bytes(row.total);
      item.onclick = () => { selected = row.id; draw(); };
      return item;
    }));
    if (!rows.length) {
      list.append(node('p', sliceData ? '这个时段未观测到相关收发。' : relay ?
        '未记录到可识别的代理流量。' : '这段时间未观测到应用收发。', 'mon-empty'));
    }
    field('app').textContent = app?.name || (relay ? '代理转发' : '应用明细');
    field('sum').replaceChildren();
    plot.replaceChildren();
    field('readout').textContent = '';
    if (app) {
      const pair = field('sum');
      pair.append(node('span', '↓ 下载 ' + bytes(app.down)), node('span', '↑ 上传 ' + bytes(app.up)));
      const points = slots.map(b => combined ? traffic(b.apps.values(), relay) : b.apps.get(app.id));
      const max = Math.max(1, ...points.map(a => a?.total || 0));
      const readout = field('readout');
      const prompt = sliceData ? sliceData.label + ' 的应用排行 · 再次点选可还原' : '点选柱形查看该时段的应用排行，斜纹表示缺测。';
      readout.textContent = prompt;
      for (const [i,b] of slots.entries()) {
        const a = points[i];
        const bar = button('net-bar');
        bar.dataset.netFocus = 'bucket-' + b.id;
        bar.dataset.empty = String(!b.ms);
        bar.disabled = !b.ms;
        bar.setAttribute('aria-pressed', String(b.id === slice));
        const caption = b.label + (b.ms ? ' · 观测 ' + duration(b.ms) +
          (a ? ' · ↓ ' + bytes(a.down) + '　↑ ' + bytes(a.up) : ' · 未观测到该应用收发') : ' · 缺测');
        bar.setAttribute('aria-label', caption);
        const fill = node('span');
        for (const dir of ['up','down']) {
          const part = node('i', undefined, 'net-' + dir);
          const n = a?.[dir] || 0;
          part.style.height = n ? 'max(2px, ' + (n / max * 96) + '%)' : '0';
          fill.append(part);
        }
        const tick = slots.length <= 7 || i % Math.ceil(slots.length / 6) === 0;
        bar.append(fill, node('small', tick ? b.tick : ''));
        bar.onmouseenter = bar.onfocus = () => { readout.textContent = caption; };
        bar.onmouseleave = bar.onblur = () => { readout.textContent = prompt; };
        bar.onclick = () => {
          slice = slice === b.id ? '' : b.id;
          selected = app.id;
          draw();
        };
        plot.append(bar);
      }
    }
    if (focus) [...field('content').querySelectorAll('[data-net-focus]')]
      .find(b => b.dataset.netFocus === focus)?.focus({ preventScroll: true });
  }

  async function load(explicit = false) {
    if (!observation || !enabled) return;
    const next = appRange(observation.date, unit());
    const id = next.start + '/' + next.end;
    if (id !== key) {
      slice = '';
      field('content').hidden = true;
      field('status').textContent = '正在读取应用流量…';
      result = chart = null;
      key = id;
    }
    range = next;
    field('range').textContent = range.label;
    field('next').disabled = range.end >= observation.today;
    cancel();
    if (!visible && !explicit) return;
    const closed = loadedOn === observation.today && range.end < observation.today;
    if (chart && (revision === observation.revision || closed)) { status(); return; }
    const current = controller = new AbortController();
    try {
      const args = new URLSearchParams({ start: range.start, end: range.end });
      if (['quarter', 'year'].includes(unit())) args.set('bucket', 'month');
      const res = await request('/api/activity/monitor/apps?' + args, { signal: current.signal });
      if (!res.ok) throw Error(String(res.status));
      const data = await res.json();
      if (controller !== current || current.signal.aborted) return;
      if (!data.local) { clear(); return; }
      chart = series(data, unit());
      revision = observation.revision;
      loadedOn = observation.today;
      result = data;
      status();
      draw();
    } catch {
      if (!current.signal.aborted) field('status').textContent = '应用流量暂时无法刷新。' + (chart ? '保留上次成功读取的汇总。' : '');
    } finally {
      if (current === controller) controller = null;
    }
  }

  const observer = new IntersectionObserver(entries => {
    // Chrome can deliver both sides of a resize or fast scroll together.
    // Use the last state. A user-initiated change can shrink the section
    // while data loads, so leaving the viewport only defers future reads.
    visible = entries.at(-1).isIntersecting;
    if (visible && !controller) load();
  }, { rootMargin: '220px' });
  observer.observe(el('monitor-apps'));
  for (const b of [normal, proxy]) b.onclick = () => { relay = b === proxy; reset(); draw(); };
  field('sort').onchange = () => { if (selected !== TOTAL) selected = ''; draw(); };
  field('clear').onclick = () => { slice = ''; draw(); };
  field('period').onchange = () => load(true);
  el('mon-period').addEventListener('change', () => {
    field('period').value = el('mon-period').value;
    load();
  });
  field('prev').onclick = () => { if (range) chooseDay(shiftDate(range.start,-1)); };
  field('next').onclick = () => { if (range) chooseDay(shiftDate(range.end,1)); };
  field('today').onclick = () => {
    if (!observation) return;
    field('period').value = 'day';
    chooseDay(observation.today);
  };
  return {
    cancel() { enabled = false; cancel(); },
    clear,
    selectDay() { field('period').value = 'day'; },
    invalidate() { loadedOn = revision = null; cancel(); },
    update(data) {
      enabled = true;
      if (!observation) field('period').value = el('mon-period').value;
      observation = data;
      load();
    }
  };
}
