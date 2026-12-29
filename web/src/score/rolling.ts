// Per-session, per-calendar-day index. No item frequencies leave this page.
// A key observation can affect its own score and the following 30 calendar
// days. A writing correction affects only the corresponding score.
type Row = { date: string; revision?: number };
type Entry = { row: Row; serial: number; revision?: number; signature?: string };

function synchronize<T>(
  days: Map<string, Row>, today: string, previous: Map<string, Entry>,
  details: Map<number, T>, changed: Set<number>,
  project: (row: Row) => T
) {
  for (const [date, old] of previous) {
    if (date <= today && days.has(date)) continue;
    changed.add(old.serial);
    previous.delete(date);
    details.delete(old.serial);
  }
  for (const [date, row] of days) {
    if (date > today) continue;
    const old = previous.get(date);
    if (old?.row === row && row.revision != null && old.revision === row.revision) continue;
    // v2 snapshots from an older server may carry no per-row revision.
    const signature = row.revision == null ? JSON.stringify(row) : undefined;
    if (old && old.revision === row.revision && old.signature === signature) {
      old.row = row;
      continue;
    }
    const serial = old?.serial ?? Date.parse(date + 'T00:00:00Z') / 86400000;
    details.set(serial, project(row));
    previous.set(date, {row, serial, revision:row.revision, signature});
    changed.add(serial);
  }
}

export class RollingHeat<K, A, H> {
  private keys = new Map<string, Entry>();
  private actions = new Map<string, Entry>();
  private keyHistory = new Map<number, K>();
  private comboHistory = new Map<number, A>();
  private heat = new Map<string, H>();
  private context = '';
  recalculated = 0;

  update(config: {
    keyboard: Map<string, Row>; shortcuts: Map<string, Row>; today: string; context: string;
    physical: (row: Row) => K; combo: (row: Row) => A;
    weight: (row: Row, serial: number, keys: Map<number, K>, actions: Map<number, A>) => H | null;
    lookback: number;
  }) {
    const {keyboard, shortcuts, today, context, physical, combo, weight, lookback} = config;
    const changed = new Set<number>();
    if (this.context !== context) {
      this.keys.clear();
      this.actions.clear();
      this.keyHistory.clear();
      this.comboHistory.clear();
      this.heat.clear();
      this.context = context;
    }
    synchronize(keyboard, today, this.keys, this.keyHistory, changed, physical);
    synchronize(shortcuts, today, this.actions, this.comboHistory, changed, combo);
    this.recalculated = 0;
    if (!changed.size) return this.heat;
    const dirty = new Set<number>();
    for (const first of changed) {
      for (let day = first; day <= first + lookback; day++) dirty.add(day);
    }
    for (const date of this.heat.keys()) if (!this.keys.has(date)) this.heat.delete(date);
    for (const [date, {row, serial}] of this.keys) {
      if (!dirty.has(serial)) continue;
      const result = weight(row, serial, this.keyHistory, this.comboHistory);
      this.recalculated++;
      if (result === null) this.heat.delete(date);
      else this.heat.set(date, result);
    }
    return this.heat;
  }
}
