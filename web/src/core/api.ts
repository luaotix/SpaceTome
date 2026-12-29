import { mergeLocal, mergeSource } from './store.ts';
import type { DailySource, Snapshot, SourceName, SourceResult, Revision } from './store.ts';

export type Batch = { local: Promise<Snapshot> } & Record<SourceName, Promise<SourceResult>>;

export function request(path: string, options: RequestInit = {}): Promise<Response> {
  if (!path.startsWith('/api/')) throw Error('只允许访问本地统计接口');
  const source = new URLSearchParams(globalThis.location?.search).get('device');
  if (source && /^[a-f0-9]{32}$/.test(source)) path += (path.includes('?') ? '&' : '?') + 'device=' + source;
  const timeout = AbortSignal.timeout(20000);
  const signal = options.signal ? AbortSignal.any([timeout, options.signal]) : timeout;
  return fetch(path, { ...options, cache: 'no-store', mode: 'same-origin', signal });
}

async function read<T>(path: string, method = 'GET'): Promise<T> {
  const response = await request(path, {method});
  if (!response.ok) throw Error('统计服务返回 ' + response.status);
  return response.json();
}

export async function readSource(name: SourceName, previous?: DailySource, detail = false): Promise<SourceResult> {
  const query = detail ? '?detail=1' : previous?.revision != null ? '?since=' + previous.revision : '';
  const result = await read<SourceResult>('/api/activity/source/' + name + query);
  if (result.projection !== 'detail' && result.projection !== 'summary') {
    throw Error('统计服务返回了未知的明细格式');
  }
  return mergeSource(previous, result);
}

export function localRoute(icons = false, snapshot?: Snapshot) {
  const query = new URLSearchParams({parts:'1'});
  if (!icons) for (const name of ['space', 'writing'] as const) {
    const revision = snapshot?.sources[name]?.revision;
    if (revision != null && Number.isSafeInteger(revision) && revision > 0) query.set(name, String(revision));
  }
  return '/api/activity/' + (icons ? 'icons' : 'refresh') + '?' + query;
}

export function begin(icons = false, snapshot?: Snapshot): Batch {
  const local = read<unknown>(localRoute(icons, snapshot), 'POST').then(data => mergeLocal(snapshot, data));
  const task = (name: SourceName) => {
    const result = local.then(() => readSource(name, snapshot?.sources[name]));
    // Report per-source failures when its panel is attached, including a cold start.
    result.catch(() => {});
    return result;
  };
  return {local, keystats: task('keystats'), windinput: task('windinput')};
}

type RangeData = Pick<DailySource, 'days'> & Revision & { projection: 'app' | 'detail' };

export async function keyboardDays(start: string, end: string, aliases?: Iterable<string>): Promise<RangeData> {
  const purpose = aliases ? 'app' : 'detail';
  const query = new URLSearchParams();
  for (const alias of aliases || []) query.append('app', alias);
  const path = '/api/activity/keyboard/' + purpose + '/' + start + '/' + end;
  const response = await read<RangeData>(path + (query.toString() ? '?' + query : ''));
  if (response.projection !== purpose || !Array.isArray(response.days) ||
      response.days.some(row => row.date < start || row.date > end)) {
    throw Error('未取得所选范围的键鼠记录');
  }
  return response;
}
