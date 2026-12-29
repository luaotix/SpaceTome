import { validDate } from '../shared/dates.js';

export type SourceName = 'keystats' | 'windinput';
export interface Revision { revision?: number; lastSuccessAt?: string }
export interface DailyRow {
  date: string;
  revision?: number;
  appStats?: Record<string, unknown> | null;
  triggerLetters?: Record<string, number>;
}

export interface DailySource extends Revision {
  days: DailyRow[];
  started?: string;
  status?: 'ok' | 'stale' | 'error' | 'empty';
  delta?: boolean;
}

export interface SourceResult extends Revision {
  projection: 'summary' | 'detail';
  keyboardDetails?: 1;
  delta?: boolean;
  source: DailySource;
  storage?: Record<string, unknown>;
}

export interface Snapshot {
  version: 2;
  today: string;
  sources: Partial<Record<SourceName | 'writing' | 'space', DailySource>>;
  storage: Record<string, unknown>;
  actionLabels: Record<string, { key: string; label: string }>;
}

export function sameRevision(a: Revision, b: Revision): boolean {
  if (a.revision != null || b.revision != null) return a.revision === b.revision;
  return (a.lastSuccessAt ?? null) === (b.lastSuccessAt ?? null);
}

const validRevision = (n: unknown): n is number => Number.isSafeInteger(n) && (n as number) >= 0;

// If a manual save and a refresh overlap, compare committed versions. For old
// snapshots without versions, prefer the user's save when it landed meanwhile.
export function selectWriting(current?: DailySource, incoming?: DailySource, edited = false) {
  if (!incoming) return current;
  if (incoming.revision != null && !validRevision(incoming.revision)) throw Error('写作版本无效');
  if (current?.revision != null && incoming.revision != null) {
    return current.revision >= incoming.revision ? current : incoming;
  }
  return edited ? current : incoming;
}

// A full result replaces its entire source, including removed days. Only an
// explicit delta may inherit previously committed days from this page session.
export function mergeSource(previous: DailySource | undefined, response: SourceResult): SourceResult {
  const source = response.source;
  const revision = source?.revision ?? response.revision;
  const delta = response.delta || source?.delta;
  if (!Array.isArray(source?.days) || (revision != null && !validRevision(revision)) ||
      (source?.revision != null && response.revision != null && response.revision !== source.revision)) {
    throw Error('该来源缺少可用的按日记录或版本');
  }
  if (delta && (previous?.revision == null || revision == null || revision < previous.revision)) {
    throw Error('缺少对应版本的统计快照，请重新加载');
  }
  const seen = new Set<string>();
  const days = new Map(delta && source.days.length ? previous!.days.map(row => [row.date, row]) : []);
  for (const row of source.days) {
    if (!validDate(row?.date) || seen.has(row.date) ||
        row.revision != null && (!validRevision(row.revision) || revision != null && row.revision > revision)) {
      throw Error('来源日期重复或日版本无效');
    }
    seen.add(row.date);
    days.set(row.date, row);
  }
  const ordered = delta && seen.size === 0 ? previous!.days
    : delta ? [...days.values()].sort((a, b) => a.date < b.date ? -1 : 1) : source.days;
  return { ...response, source: { ...(delta ? previous : {}), ...source, delta:false, revision, days:ordered } };
}

export function mergeLocal(previous: Snapshot | undefined, data: unknown): Snapshot {
  if (!isSnapshot(data) || !data.sources.space) throw Error('本机统计格式无法读取');
  const {space, writing} = data.sources;
  const merged = mergeSource(previous?.sources.space,{source:space, projection:'summary'}).source;
  if (space.delta && merged.days.length && typeof merged.started==='string' &&
      (!merged.started || merged.days[0].date < merged.started.slice(0,10))) {
    merged.started = merged.days[0].date + ' 00:00';
  }
  return {...data, sources: {
    ...data.sources,
    space: merged,
    writing: selectWriting(previous?.sources.writing, writing)
  }};
}

export function isSnapshot(input: unknown): input is Snapshot {
  if (!input || typeof input !== 'object') return false;
  const data = input as Partial<Snapshot>;
  return data.version === 2 && !!data.sources && typeof data.sources === 'object' &&
    !Array.isArray(data.sources) && !!data.actionLabels && !!data.storage && validDate(data.today);
}

let active: Snapshot | undefined;
export const currentSnapshot = () => active;
export function publishSnapshot(snapshot: Snapshot) {
  active = snapshot;
}
