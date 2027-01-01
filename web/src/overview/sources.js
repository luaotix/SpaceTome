import { el, node as make } from '../shared/dom.js';
import { number, byteSize } from '../shared/format.js';
import { formatDate, formatTimestamp } from '../shared/dates.js';

// The saved page can render its four snapshot sources without a local service.
export function sourceSummary(online) {
  const cards = el('store-source-cards');
  const visible = [...cards.children].filter(card => !card.hidden);
  cards.classList.toggle('store-compact', visible.length === 4 || visible.length === 5);
  const manual = visible.filter(card => card.dataset.source === 'writing').length;
  el('store-summary').textContent = (online ? '' : '离线快照 · ') +
    number(visible.length) + ' 类数据来源 · ' + number(visible.length - manual) + ' 类自动采集或同步 · ' + number(manual) + ' 类手动录入';
}

export function renderSources(snapshot, {online = false, soundCard, monitorCard, clipboardCard, writingWarning = '', emptyWriting} = {}) {
  const cards = el('store-source-cards');
  const localCards = online && soundCard && monitorCard;
  const storage = snapshot.storage || {}, sources = snapshot.sources || {};
  const time = (v) => (v ? formatTimestamp(v) : '尚未同步');
  cards.replaceChildren();
  const keyboard = sources.keystats;
  const legacy = !keyboard?.directActive && (keyboard?.lastSuccessAt || keyboard?.days?.length);
  const sourcesByPage = [
    ['keystats', legacy ? 'KeyStats' : '键迹 · SpaceInput', '实体按键与鼠标活动', 'keyboard'],
    ['space', '键控 · SpaceKeys', '空格与快捷键使用次数', 'space'],
    ['windinput', '清风输入法', '文字输入、输入节律与词频', 'text'],
    ['writing', '写作软件', '写作记录 · 手动录入', 'writing']
  ];
  for (const [name, title, note, page] of sourcesByPage) {
    if (name === 'writing' && localCards) cards.append(soundCard, monitorCard);
    const s = sources[name] || (name === 'writing' ? emptyWriting || {status:'empty'} : {}), days = s.days || [], card = make('article', '', 'store-source-card');
    card.dataset.source = name;
    let status = s.status || (!sources[name] && online ? 'pending' : 'error');
    if (name === 'space' && sources.space) status = s.warning ? 'stale' : 'ok';
    if (name === 'writing' && writingWarning) status = sources.writing ? 'stale' : 'error';
    card.dataset.status = status;
    const heading = make('div', ''), dot = make('i', '');
    dot.setAttribute('aria-hidden', 'true');
    const link = online ? make('a', title + ' ↗') : make('span', title);
    if (online) link.href = '#' + page + '-overview';
    const label = { ok: name === 'writing' ? '已录入' : '已归集', empty: name === 'writing' ? '待录入' : '暂无记录',
      stale: '保留上次', pending: '读取中' }[status] || '未获取';
    const headingText = make('strong', '');
    headingText.append(link);
    heading.append(dot, headingText, make('span', label, 'store-source-status'));
    const sorted = days.map(d => d.date).sort();
    let history = number(days.length) + ' 天记录';
    if (days.length) history += ' · ' + formatDate(sorted[0]) + (days.length > 1 ? ' — ' + formatDate(sorted.at(-1)) : '');
    const stamp = name === 'space' ? s.generated : s.lastSuccessAt;
    let updated = stamp ? '最近入库 ' + time(stamp) : '尚未同步';
    if (name === 'writing') {
      updated = writingWarning || (status === 'empty' ? '等待首次手动录入' :
        (s.weeklyReports?.length || 0) + ' 份周报 · ' + (s.summaries?.length || 0) + ' 份累计快照' + (stamp ? ' · ' + time(stamp) : ''));
    }
    card.append(heading, make('span', note, 'store-source-note'), make('p', history), make('small', updated));
    if (name === 'keystats' && s.intradayAt) card.title = time(s.intradayAt) + ' 由 KeyStats 切换至键迹直采';
    if (name === 'keystats' && s.directFrom && !s.intradayAt) card.title = formatDate(s.directFrom) + '起使用键迹直采';
    if (name === 'keystats' && s.archiveWarning) card.append(make('small', s.archiveWarning, 'notice warning'));
    cards.append(card);
  }
  if (online && clipboardCard) cards.append(clipboardCard);
  sourceSummary(online);
  const facts = el('store-facts');
  facts.replaceChildren();
  for (const [labelText, value] of [['最新原始文件', number(storage.rawFiles) + ' 份'], ['近 7 天日版本', number(storage.rawVersions) + ' 份'], ['原始文件去重后占用', byteSize(storage.rawBytes)], ['历史记录', '长期保留']]) {
    const item = make('div', '');
    item.append(make('span', labelText), make('strong', value));
    facts.append(item);
  }
  el('store-cleanup').textContent = '最近清理 ' + time(storage.lastCleanup) + ' · 累计清理过期日版本 ' + number(storage.prunedVersions) + ' 份 · 安全副本 ' + time(storage.backupAt);
}
