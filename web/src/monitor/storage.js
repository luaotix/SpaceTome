import { request } from '../core/api.ts';
import { el } from '../shared/dom.js';
import { formatDate, formatTimestamp } from '../shared/dates.js';
import { number } from '../shared/format.js';

// Revision 1 is the original import. Only its coverage, not 1,000+ daily
// totals, is needed when the user views the overview's storage inspector.
export async function renderMonitorSource(card, signal) {
  const response = await request('/api/activity/monitor?since=1', { signal });
  if (!response.ok) throw Error('监控归集状态不可用');
  const { local, history, status, updated } = await response.json();
  if (signal.aborted) return;
  card.hidden = !local;
  if (card.hidden) return;
  card.dataset.status = status.failed || status.writeError ? 'error' : status.running ? 'ok' : 'stale';
  el('store-monitor-state').textContent = status.writeError ? '写入重试中' : status.failed ? (status.reason || '采集中断') :
    status.running ? '采集中' : history.count ? '已保留记录' : '未采集';
  el('store-monitor-history').textContent = history.count ?
    'TrafficMonitor 历史 ' + number(history.count) + ' 天 · ' + formatDate(history.start) + ' — ' + formatDate(history.end) :
    '网速、负载和可用温度按小时汇总';
  el('store-monitor-updated').textContent = updated ? '最近保存 ' + formatTimestamp(updated, true) : '暂无新增采样';
}
