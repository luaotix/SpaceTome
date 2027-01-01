import { request as localRequest } from '../core/api.ts';
/* Shared word-cloud state store + independent mounted views (#home-words and #text-words)
 * rendered from <template id="word-cloud-template"> without cross-tab DOM reparenting. */
import { region } from '../shared/regions.js';
import { el } from '../shared/dom.js';
import { number } from '../shared/format.js';
import { validDate, formatDate, shiftDate, setDateInput, initDatePickers } from '../shared/dates.js';
import { KEYS, readLocalJson, writeLocalJson, readSessionJson, writeSessionJson } from '../shared/storage.js';
import { EVENTS, on } from '../shared/events.js';

const common = new Set(('的 了 是 在 和 与 與 也 就 着 著 过 過 把 被 又 都 而 及 或 从 從 到 对 對 向 让 讓 ' +
  '地 得 吗 嗎 呢 吧 啊 哦 嗯 我 你 他 她 它 我们 我們 你们 你們 他们 他們 她们 她們 它们 它們 ' +
  '这 這 那 这个 這個 那个 那個 一 一个 一個 一些 有 没 沒 没有 沒有 不 还 還 很 但 但是 因为 因為 所以 然后 然後').split(/\s+/));
const tones = [1, 3, 2, 4, 5];
const rowHeight = 34;
const shareLabels = { day: '当日', '7': '近 7 天', '30': '近 30 天', all: '累计' };
const outlines = { circle: '自然', square: '全图' };
const defaults = { shape: 'square', palette: 'multi', font: 'ui', angle: 'orthogonal', spacing: 'tight', limit: '120', hideCommon: true };
const optionFields = ['palette', 'font', 'angle', 'spacing', 'limit'];
const allowedLimits = ['60', '120', '200', '500'];
const collator = new Intl.Collator('zh-CN');

const localDay = () => {
  const d = new Date();
  return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')].join('-');
};
const sortTerms = (rows) => rows.slice().sort((a, b) => b[1] - a[1] || collator.compare(a[0], b[0]));
const tone = (index) => 'var(--chart-' + tones[index % tones.length] + ')';

function createMask(width, height, gridSize, shape) {
  const canvas = document.createElement('canvas');
  // Whole grid cells keep the mask and the library's occupancy grid aligned at the edges.
  canvas.width = Math.floor(width / gridSize) * gridSize;
  canvas.height = Math.floor(height / gridSize) * gridSize;
  const w = canvas.width - 2 * gridSize, h = canvas.height - 2 * gridSize;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  ctx.fillStyle = '#000';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = '#fff';
  if (shape === 'square') {
    ctx.fillRect(gridSize, gridSize, w, h);
  } else {
    ctx.beginPath();
    ctx.ellipse(canvas.width / 2, canvas.height / 2, w / 2, h / 2, 0, 0, 2 * Math.PI);
    ctx.fill();
  }
  return { canvas, w, h, area: w * h * (shape === 'square' ? 1 : Math.PI / 4) };
}

// Canvas reserves ink at its middle baseline. HTML line boxes can shift CJK
// fallback glyphs by well over a grid cell. Anchor the visible ink to the same
// alphabetic baseline while keeping the library's positioned, focusable button.
function alignWordInk(token, ctx) {
  const word = token.dataset.word;
  ctx.font = token.style.fontWeight + ' ' + token.style.fontSize + ' ' + token.style.fontFamily;
  ctx.textBaseline = 'middle';
  const baseline = ctx.measureText(word).alphabeticBaseline;
  if (!Number.isFinite(baseline)) return;
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const label = document.createElementNS(svg.namespaceURI, 'text');
  label.setAttribute('y', parseFloat(token.style.fontSize) / 2 - baseline);
  label.textContent = word;
  svg.setAttribute('aria-hidden', 'true');
  svg.append(label);
  token.replaceChildren(svg);
}

function createWordCloudStore() {
  const online = location.protocol === 'http:' && location.hostname === '127.0.0.1';
  const initialTag = el('word-initial');
  const initial = initialTag?.textContent ? JSON.parse(initialTag.textContent) : null;
  const browserReload = performance.getEntriesByType('navigation')[0]?.type === 'reload';

  let selectedDay = '', period = 'day', first = '', terms = [], filtered = [], chosen = '', searchQuery = '';
  let filterCount = 0, totals = null;
  let hits = 0, charKinds = 0, displayedView = '', serialized = '', emptyNotice = '正在读取词频…';
  let statusText = '正在读取词频…', readFailed = false, request = null, starting = false, startFailed = false, lastReadView = '';
  let status = 'loading';
  const preferences = { ...defaults };

  // Restore saved appearance & filter preferences via unified jilu.wordPrefs key.
  const savedPrefs = readLocalJson(KEYS.wordPrefs, {});
  if (savedPrefs && typeof savedPrefs === 'object') {
    if (Object.hasOwn(outlines, savedPrefs.shape)) preferences.shape = savedPrefs.shape;
    if (typeof savedPrefs.hideCommon === 'boolean') preferences.hideCommon = savedPrefs.hideCommon;
    for (const [name, validSet] of [
      ['palette', ['tonal', 'multi', 'ink']],
      ['font', ['ui', 'serif']],
      ['angle', ['orthogonal', 'flat', 'tilt', 'mixed']],
      ['spacing', ['tight', 'normal', 'loose']],
      ['limit', allowedLimits],
    ]) {
      if (validSet.includes(savedPrefs[name])) preferences[name] = savedPrefs[name];
    }
  }

  const day = () => selectedDay || localDay();
  const viewKey = () => day() + '/' + period;
  const views = new Set();

  const notifyAll = () => {
    for (const view of views) view.sync();
  };
  const notifyReadout = () => {
    for (const view of views) view.syncReadout();
  };
  const notifyList = () => {
    for (const view of views) view.syncList();
  };
  const anyVisible = () => [...views].some((view) => view.isVisible());

  const savePreferences = () => writeLocalJson(KEYS.wordPrefs, preferences);

  function emptyMessage() {
    if (!terms.length && (status === 'loading' || status === 'stale')) return statusText;
    return emptyNotice || (terms.length ? '当前筛选已隐藏全部词语，可关闭筛选查看。' : period === 'day' ? '这一天还没有词频记录' : '所选时段还没有词频记录');
  }

  function applyFilter() {
    filtered = terms.filter(([word]) => !(preferences.hideCommon && common.has(word)));
    if (chosen && !filtered.some(([word]) => word === chosen)) chosen = '';
    for (const view of views) view.invalidateWords();
    notifyAll();
  }

  function setTerms(rows) {
    terms = sortTerms(rows);
    const characters = new Set();
    hits = 0;
    for (const [word, count] of terms) {
      hits += count;
      for (const character of word) characters.add(character);
    }
    charKinds = characters.size;
    applyFilter();
  }

  function clearView() {
    totals = null;
    displayedView = '';
    serialized = '';
    chosen = '';
    readFailed = false;
    emptyNotice = '正在读取词频…';
    statusText = starting ? '处理中…' : emptyNotice;
    status = 'loading';
    setTerms([]);
  }

  function showReadFailure() {
    readFailed = true;
    status = displayedView === viewKey() ? 'stale' : 'error';
    const message = online ? '词频读取失败，点击当前时间范围可重试' : '此快照的词频不可用';
    if (displayedView === viewKey()) {
      statusText = '显示上次读取的词频。' + message;
      notifyAll();
    } else {
      emptyNotice = message;
      statusText = message;
      for (const view of views) view.invalidateWords();
      notifyAll();
    }
  }

  function show(data) {
    const key = viewKey(), meta = data.meta || {};
    if (data.day !== day() || (data.period || 'day') !== period || !Array.isArray(data.terms) || meta.status === 'unavailable') {
      showReadFailure();
      return;
    }
    if (data.filterUnavailable) {
      clearView();
      readFailed = true;
      emptyNotice = statusText = '已选词库不可用，词语已隐藏。点击当前时间范围可重试，或检查「屏蔽部分词库」。';
      status = 'error';
      notifyAll();
      return;
    }
    const retain = data.failed && !data.terms.length && !data.totals && displayedView === key && terms.length > 0;
    const stamp = meta.updated ? new Date(meta.updated).toLocaleTimeString('zh-CN', { hour12: false }) : '';
    let message = online ? '清风词频 · ' + (stamp ? '同步于 ' + stamp : '等待同步') : '离线快照';
    if (meta.status === 'missing') message = '尚无可读取的清风词频，刷新可重试';
    if (startFailed || data.failed) message = '词频同步失败，请点击「刷新」重试';
    if (data.segmentationFailed) message = '分词失败，请检查清风「每日词云」扩展后刷新';
    if (retain || ((startFailed || data.failed) && data.terms.length)) message += '。当前显示上次词频';
    if (data.collecting || starting) message = '处理中…';
    statusText = message;
    status = data.collecting || starting ? 'loading' : startFailed || data.failed || meta.status === 'missing' ? 'stale' : 'ok';
    emptyNotice = '';
    readFailed = false;
    if (retain) {
      notifyAll();
      return;
    }
    first = data.first || '';
    filterCount = data.filterCount || 0;
    totals = data.totals || null;
    if (totals?.kinds && !data.terms.length) emptyNotice = '已选词库屏蔽了当前时段的全部词语。';
    const counts = JSON.stringify([data.terms, totals, filterCount]);
    if (displayedView === key && serialized === counts) {
      notifyAll();
      return;
    }
    displayedView = key;
    serialized = counts;
    setTerms(data.terms);
  }

  function showSnapshot() {
    if (!initial) {
      showReadFailure();
      return;
    }
    const rows = period === 'day' ? initial.terms : initial.rankings?.[period];
    show({ ...initial, period, terms: rows });
  }

  function stop() {
    request?.abort();
    request = null;
  }

  async function readWords() {
    const key = viewKey(), path = period === 'day' ? day() : key;
    if (displayedView && displayedView !== key) clearView();
    const controller = new AbortController();
    request = controller;
    const current = () => request === controller && key === viewKey();
    const get = async (subpath) => {
      const response = await localRequest('/api/words/' + subpath, { cache: 'no-store', signal: AbortSignal.any([controller.signal, AbortSignal.timeout(20000)]) });
      if (!response.ok) throw Error('词频读取失败');
      return response.json();
    };
    try {
      let data = await get(path);
      if (!current()) return;
      show(data);
      while (data.collecting) {
        if (!current() || !anyVisible()) return;
        const status = await get('status?wait=1');
        if (!current()) return;
        if (status.collecting) continue;
        data = await get(path);
        if (!current()) return;
        show(data);
      }
      lastReadView = key;
    } catch {
      if (current()) {
        showReadFailure();
        lastReadView = key;
      }
    } finally {
      if (request === controller) request = null;
    }
  }

  function checkVisibility() {
    if (!online || !anyVisible()) {
      stop();
      return;
    }
    if (!starting && !request && viewKey() !== lastReadView) readWords();
  }

  function reloadView() {
    stop();
    lastReadView = '';
    checkVisibility();
  }

  async function refreshWords() {
    if (!online || starting) return;
    starting = true;
    startFailed = false;
    stop();
    statusText = '处理中…';
    status = 'loading';
    notifyAll();
    try {
      const response = await localRequest('/api/words/refresh?wait=1', { method: 'POST', cache: 'no-store', signal: AbortSignal.timeout(20000) });
      if (!response.ok) throw Error('启动失败');
    } catch {
      startFailed = true;
      status = 'stale';
      statusText = '词频同步失败，请点击「刷新」重试';
      notifyAll();
    } finally {
      starting = false;
      reloadView();
    }
  }

  function choose(date, nextPeriod = period) {
    if (!validDate(date) || date > localDay()) return;
    if (date !== day()) searchQuery = '';
    selectedDay = date === localDay() ? '' : date;
    period = nextPeriod;
    if (displayedView !== viewKey()) clearView();
    notifyAll();
    if (online) reloadView();
    else showSnapshot();
  }

  // Only invalidate. Dictionary names, selections and words stay out of messages.
  let filterChanges;
  function resetFilteredView() {
    searchQuery = '';
    clearView();
    reloadView();
  }

  if (online) {
    function listenForFilters() {
      if (!window.BroadcastChannel) return;
      try {
        filterChanges = new window.BroadcastChannel('SpaceTome.wordFilters');
        filterChanges.onmessage = ({ data }) => { if (data === null) resetFilteredView(); };
      } catch {
        // A browser policy may disable cross-tab messages. Local filtering still works.
      }
    }
    listenForFilters();
    window.addEventListener('pageshow', (event) => {
      if (!event.persisted) return;
      listenForFilters();
      resetFilteredView();
    });
    // Restore the view only on a reload of this tab; fresh navigation starts at today.
    if (browserReload) {
      const view = readSessionJson(KEYS.wordView, {});
      if (validDate(view?.date) && view.date <= localDay()) selectedDay = view.date;
      if (typeof view?.query === 'string') searchQuery = view.query;
      const savedPeriod = view?.period || view?.rankScope;
      if (['day', '7', '30', 'all'].includes(savedPeriod)) period = savedPeriod;
    }
    window.addEventListener('pagehide', () => {
      filterChanges?.close();
      filterChanges = undefined;
      writeSessionJson(KEYS.wordView, { date: selectedDay, query: searchQuery, period });
    });
  }

  return {
    online,
    initial,
    browserReload,
    preferences,
    day,
    emptyMessage,
    choose,
    refreshWords,
    checkVisibility,
    filtersChanged() {
      resetFilteredView();
      filterChanges?.postMessage(null);
    },
    register(view) { views.add(view); },
    get state() {
      return {
        selectedDay, period, first, terms, filtered, chosen, searchQuery,
        filterCount, totals, hits, charKinds, emptyNotice, statusText, status, readFailed, request
      };
    },
    setChosen(next) {
      chosen = chosen === next ? '' : next;
      notifyReadout();
    },
    setSearchQuery(query) {
      searchQuery = query;
      notifyList();
    },
    setPreference(key, value, { refilter = false } = {}) {
      preferences[key] = value;
      savePreferences();
      if (refilter) applyFilter();
      else notifyAll();
    },
    resetPreferences() {
      Object.assign(preferences, defaults);
      savePreferences();
      applyFilter();
    },
    initData() {
      if (initial) {
        selectedDay = initial.day;
        showSnapshot();
      } else {
        notifyAll();
      }
      if (online && browserReload) refreshWords();
    },
  };
}

function mountWordCloud(section, prefix, template, store, run) {
  section.replaceChildren(template.content.cloneNode(true));
  const role = (name) => section.querySelector(`[data-word-role="${name}"]`);

  const heading = role('heading');
  const periodDates = role('period-dates');
  const statusEl = role('status');
  const charKindsEl = role('char-kinds') || role('chars');
  // Older offline snapshots embed the previous metric label in their template.
  if (charKindsEl.dataset.wordRole === 'chars') charKindsEl.previousElementSibling.textContent = '用字种数';
  const hitsEl = role('hits');
  const kindsEl = role('kinds');
  const rangeButtons = [...section.querySelectorAll('[data-word-range]')];
  const dateLabel = role('date-label');
  const prevBtn = role('prev');
  const dateInput = role('date');
  const nextBtn = role('next');
  const todayBtn = role('today');
  const commonCheckbox = role('common');
  const dictionaryToggle = role('dictionary');
  const filterDialog = role('filter-dialog');
  const shapesEl = role('shapes');
  const optionsToggle = role('options-toggle');
  const optionsPanel = role('options');
  const resetBtn = role('reset');
  const plot = role('plot');
  const readoutEl = role('readout');
  const plottedEl = role('plotted');
  const searchInput = role('search');
  const ranking = role('ranking');
  const pagesEl = role('pages');

  const dateId = `word-date-${prefix}`;
  const optionsId = `word-options-${prefix}`;
  const shapeName = `word-shape-${prefix}`;
  dateInput.id = dateId;
  dateLabel.setAttribute('for', dateId);
  optionsPanel.id = optionsId;
  optionsToggle.setAttribute('aria-controls', optionsId);

  if (prefix === 'text') heading.id = 'word-heading';
  initDatePickers(section);

  if (shapesEl) {
    for (const [value, name] of Object.entries(outlines)) {
      const labelEl = document.createElement('label');
      labelEl.innerHTML = `<input type="radio" name="${shapeName}" value="${value}"><span>${name}</span>`;
      shapesEl.append(labelEl);
    }
  }
  const limitSelect = role('limit');
  limitSelect?.replaceChildren(...allowedLimits.map((limit) => new Option(limit)));

  const optionEls = Object.fromEntries(optionFields.map((name) => [name, role(name)]));
  // The template in an older saved page may predate the horizontal/vertical option.
  if (optionEls.angle && !optionEls.angle.querySelector('[value="orthogonal"]')) {
    optionEls.angle.add(new Option('横竖混排', 'orthogonal'), 0);
  }
  let matches = [], rankPeak = 1, windowStart = -1, windowEnd = -1;
  let renderedWords = null, renderedLayout = '', inView = false, layoutFrame = 0;
  let listedTerms = null, listedQuery = '', previewWord = '';
  const linkRanks = () => getComputedStyle(section).getPropertyValue('--word-link-rank').trim() === '1';

  const isVisible = () => inView && !document.hidden && !section.closest('[role="tabpanel"]')?.hidden;

  // The ranking and the cloud have different visible subsets. Both refer to
  // the original filtered rank, before search, layout limits or size rejection.
  function setWordInk(item, index, count) {
    item.style.setProperty('--word-tone', tone(index));
    item.style.setProperty('--word-strength', Math.round(100 * Math.sqrt(count / rankPeak)) + '%');
  }

  function previewRank(word) {
    if (word === previewWord) return;
    for (const item of section.querySelectorAll('[data-word-preview]')) item.removeAttribute('data-word-preview');
    previewWord = word;
    if (!word) return;
    for (const item of section.querySelectorAll(`[data-word="${CSS.escape(word)}"]`)) item.dataset.wordPreview = '';
  }

  function syncReadout(preview = '') {
    const { filtered, chosen, hits, period } = store.state;
    const active = chosen || preview;
    const entry = active ? filtered.find(([word]) => word === active) : filtered[0];
    readoutEl.textContent = entry
      ? (active ? '' : '最高频 · ') + entry[0] + ' · ' + number(entry[1]) + ' 次 · 占' + shareLabels[period] + '词次 '
        + (entry[1] * 100 / hits).toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + '%'
      : '';
    if (!preview) {
      for (const node of section.querySelectorAll('[data-word]')) {
        const pressed = String(node.dataset.word === chosen);
        if (node.getAttribute('aria-pressed') !== pressed) node.setAttribute('aria-pressed', pressed);
      }
    }
  }

  function rankSpacer(rows) {
    const li = document.createElement('li');
    li.setAttribute('aria-hidden', 'true');
    li.style.height = rows * rowHeight + 'px';
    return li;
  }

  function renderRankWindow() {
    if (!matches.length) return;
    const start = Math.max(0, Math.floor(ranking.scrollTop / rowHeight) - 6);
    const end = Math.min(matches.length, Math.ceil((ranking.scrollTop + ranking.clientHeight) / rowHeight) + 6);
    if (start === windowStart && end === windowEnd) return;
    windowStart = start;
    windowEnd = end;
    const { chosen } = store.state;
    const focused = ranking.contains(document.activeElement) ? document.activeElement.dataset.word : '';
    const fragment = document.createDocumentFragment();
    fragment.append(rankSpacer(start));
    for (let i = start; i < end; i++) {
      const { word, n, index } = matches[i];
      const li = document.createElement('li'), button = document.createElement('button');
      button.className = 'word-row';
      button.type = 'button';
      button.dataset.word = word;
      button.dataset.rank = index;
      li.setAttribute('aria-posinset', String(i + 1));
      li.setAttribute('aria-setsize', String(matches.length));
      button.setAttribute('aria-pressed', String(word === chosen));
      button.setAttribute('aria-label', word + '，' + number(n) + '次，第' + number(index + 1) + '名');
      button.innerHTML = '<span class="word-pos"></span><span class="word-term"><b></b><span class="word-track"><i></i></span></span><strong class="word-qty"></strong>';
      button.querySelector('.word-pos').textContent = number(index + 1).padStart(2, '0');
      button.querySelector('b').textContent = word;
      button.querySelector('i').style.width = n / rankPeak * 100 + '%';
      setWordInk(button, index, n);
      if (previewWord === word) button.dataset.wordPreview = '';
      button.querySelector('.word-qty').textContent = number(n);
      li.append(button);
      fragment.append(li);
    }
    fragment.append(rankSpacer(matches.length - end));
    ranking.replaceChildren(fragment);
    if (focused) (Array.from(ranking.querySelectorAll('button')).find((b) => b.dataset.word === focused) || ranking).focus({ preventScroll: true });
  }

  function syncList() {
    previewRank('');
    const { filtered, emptyNotice, searchQuery } = store.state;
    if (searchInput.value !== searchQuery) searchInput.value = searchQuery;
    const query = searchQuery.trim();
    // Appearance changes should not move the reader away from a linked row.
    if (matches.length && listedTerms === filtered && listedQuery === query && linkRanks()) {
      syncReadout();
      return;
    }
    listedTerms = filtered;
    listedQuery = query;
    matches = [];
    rankPeak = filtered[0]?.[1] || 1;
    filtered.forEach(([word, n], index) => { if (word.includes(query)) matches.push({ word, n, index }); });
    ranking.scrollTop = 0;
    windowStart = windowEnd = -1;
    const total = number(filtered.length);
    pagesEl.textContent = emptyNotice ? '' : (query ? number(matches.length) + ' / ' + total + ' 词' : '共 ' + total + ' 词');
    if (!matches.length) {
      const empty = document.createElement('li');
      empty.className = 'word-blank';
      empty.textContent = filtered.length ? '没有匹配的词语' : store.emptyMessage();
      ranking.replaceChildren(empty);
    } else renderRankWindow();
    syncReadout();
  }

  function showPlotMessage(text) {
    const empty = document.createElement('p');
    empty.className = 'word-blank';
    empty.textContent = text;
    plot.replaceChildren(empty);
    plottedEl.textContent = '';
    plot.removeAttribute('aria-busy');
  }

  function drawCloud() {
    if (!isVisible()) return;
    const w = plot.clientWidth, h = plot.clientHeight;
    if (w < 40 || h < 40) return;
    const { filtered, chosen } = store.state;
    const { shape, font, angle, spacing, limit } = store.preferences;
    const layout = [w, h, shape, font, angle, spacing, limit].join('/');
    if (filtered.length && filtered === renderedWords && layout === renderedLayout) return;
    renderedWords = filtered;
    renderedLayout = layout;
    if (!filtered.length) { showPlotMessage(store.emptyMessage()); return; }
    if (!window.WordCloud?.isSupported) { showPlotMessage('词云组件未能加载，可在词频排行中查看全部词语'); return; }

    const gridSize = { tight: 4, normal: 7, loose: 11 }[spacing];
    const mask = createMask(w, h, gridSize, shape);
    const diameter = Math.hypot(mask.w, mask.h);
    const entries = filtered.slice(0, Number(limit)).map(([word, count], rank) => [word, count, rank])
      .filter(([word]) => Array.from(word).length * 12 <= diameter);
    if (!entries.length) { showPlotMessage('词语较长，可在词频排行中查看'); return; }
    const highest = entries[0][1], lowest = entries.at(-1)[1];
    const floor = Math.sqrt(lowest), span = Math.sqrt(highest) - floor;
    const strength = (count) => (span ? (Math.sqrt(count) - floor) / span : 0);
    const factor = (count) => 1 + 12 * strength(count) ** 1.5;
    const demand = entries.reduce((sum, [word, count]) => sum + Array.from(word).length * factor(count) ** 2, 0);
    const full = shape === 'square';
    // Leave room for grid rounding when packing small words out to the rectangle's corners.
    const base = Math.sqrt(mask.area * (full ? .72 : .82) / demand);
    const fontFamily = font === 'serif' ? '"Source Han Serif SC","思源宋体","Songti SC",SimSun,serif' : getComputedStyle(plot).fontFamily;
    const ctx = mask.canvas.getContext('2d');
    ctx.font = '700 100px ' + fontFamily;
    const leaderWidth = ctx.measureText(entries[0][0]).width / 100;
    const quarterTurns = angle === 'orthogonal' && entries.length > 1;
    const availableWidth = quarterTurns ? Math.min(mask.w, mask.h) : mask.w;
    const heightLimit = mask.h * (entries.length === 1 ? .85 : .58);
    const ceiling = Math.min(heightLimit, availableWidth * (full ? .90 : .78) / leaderWidth);
    const size = (count) => Math.round(Math.max(12, Math.min(ceiling, base * factor(count))));
    const list = entries.map(([word, count, rank], index) => {
      const value = strength(count);
      return {
        word,
        weight: count,
        attributes: {
          class: 'word-token', role: 'button', tabindex: '0', 'data-word': word,
          'data-level': count === highest ? 'high' : value >= .30 ? 'mid' : 'low',
          'data-color': index % 5, 'data-rank': rank, 'aria-pressed': String(word === chosen),
          'aria-label': word + '，' + number(count) + ' 次', title: word + ' · ' + number(count) + ' 次'
        }
      };
    });
    const surface = document.createElement('div');
    surface.className = 'word-surface';
    plot.replaceChildren(surface);
    plot.setAttribute('aria-busy', 'true');
    plottedEl.textContent = '';
    surface.addEventListener('wordclouddrawn', (event) => {
      if (surface.parentNode !== plot) event.preventDefault();
      else if (!isVisible()) { renderedWords = null; event.preventDefault(); }
      else if (event.detail.drawn) {
        const token = surface.lastElementChild, rank = Number(token.dataset.rank);
        setWordInk(token, rank, filtered[rank][1]);
        if (previewWord === token.dataset.word) token.dataset.wordPreview = '';
        alignWordInk(token, ctx);
      }
    });
    surface.addEventListener('wordcloudstop', () => {
      if (surface.parentNode !== plot) return;
      plot.removeAttribute('aria-busy');
      const count = surface.childElementCount;
      if (count) plottedEl.textContent = '显示 ' + number(count) + ' 词';
      else showPlotMessage('当前空间较小，可在词频排行中查看全部词语');
      syncReadout();
    }, { once: true });
    const tilt = { orthogonal: quarterTurns ? Math.PI / 2 : 0, flat: 0, tilt: Math.PI / 12, mixed: Math.PI / 4 }[angle];
    window.WordCloud([mask.canvas, surface], {
      list, gridSize, shape, ellipticity: mask.h / mask.w, clearCanvas: false, backgroundColor: '#fff',
      fontFamily,
      fontWeight: (_word, count) => (count === highest || strength(count) >= .55 ? '700' : '500'),
      weightFactor: size, color: null, shuffle: false, rotateRatio: tilt ? .40 : 0,
      minRotation: quarterTurns ? tilt : -tilt, maxRotation: tilt, rotationSteps: angle === 'mixed' ? 5 : 2,
      drawOutOfBound: false, shrinkToFit: false
    });
  }

  function syncControls() {
    const { first, period, terms, hits, charKinds, statusText, totals, filterCount } = store.state;
    const until = store.day(), online = store.online;
    setDateInput(dateInput, until);
    dateInput.max = localDay();
    prevBtn.disabled = !online || !first || until <= first;
    nextBtn.disabled = !online || until >= localDay();
    todayBtn.disabled = !online || until === localDay();
    dateInput.disabled = !online;
    for (const button of rangeButtons) button.setAttribute('aria-pressed', String(button.dataset.wordRange === period));
    if (periodDates) {
      const from = period === 'day' ? until : period === 'all' ? first : shiftDate(until, 1 - Number(period));
      periodDates.textContent = from && from < until ? formatDate(from) + ' 至 ' + formatDate(until) : formatDate(until);
    }
    statusEl.textContent = statusText;
    statusEl.dataset.status = store.state.status;
    const kinds = totals?.kinds ?? terms.length;
    charKindsEl.textContent = kinds ? number(totals?.charKinds ?? charKinds) : '—';
    hitsEl.textContent = kinds ? number(totals?.hits ?? hits) : '—';
    kindsEl.textContent = kinds ? number(kinds) : '—';
    if (dictionaryToggle) {
      dictionaryToggle.hidden = !online || !filterDialog;
      dictionaryToggle.textContent = '屏蔽部分词库' + (filterCount ? '（' + filterCount + '）' : '');
    }
    for (const radio of section.querySelectorAll(`input[name="${shapeName}"]`)) radio.checked = radio.value === store.preferences.shape;
    for (const name of optionFields) if (optionEls[name]) optionEls[name].value = store.preferences[name];
    commonCheckbox.checked = store.preferences.hideCommon;
    plot.dataset.palette = store.preferences.palette;
    section.dataset.wordPalette = store.preferences.palette;
  }

  function sync() {
    syncControls();
    syncList();
    drawCloud();
  }

  function scheduleViewport() {
    cancelAnimationFrame(layoutFrame);
    layoutFrame = requestAnimationFrame(() => {
      const rect = section.getBoundingClientRect();
      inView = rect.height > 0 && rect.bottom > 0 && rect.top < innerHeight;
      if (inView) drawCloud();
      store.checkVisibility();
    });
  }

  for (const area of [plot, ranking]) {
    area.addEventListener('click', (event) => {
      const word = event.target.closest('[data-word]')?.dataset.word;
      if (!word) return;
      store.setChosen(word);
      if (area !== plot || store.state.chosen !== word || !linkRanks()) return;
      const index = matches.findIndex(item => item.word === word);
      if (index < 0) return;
      const y = index * rowHeight;
      if (y < ranking.scrollTop || y + rowHeight > ranking.scrollTop + ranking.clientHeight) {
        ranking.scrollTop = y - (ranking.clientHeight - rowHeight) / 2;
        renderRankWindow();
      }
    });
    for (const name of ['pointerover', 'focusin']) {
      area.addEventListener(name, (event) => {
        const word = event.target.closest('[data-word]')?.dataset.word || '';
        const linked = linkRanks();
        if (linked) previewRank(word);
        if (area === plot || linked) syncReadout(word);
      });
    }
    for (const name of ['pointerleave', 'focusout']) {
      area.addEventListener(name, () => {
        if (area === plot || previewWord) {
          previewRank('');
          syncReadout();
        }
      });
    }
  }
  plot.addEventListener('keydown', (event) => {
    if ((event.key === 'Enter' || event.key === ' ') && event.target.matches('.word-token')) {
      event.preventDefault();
      event.target.click();
    }
  });
  dateInput.addEventListener('change', (event) => { if (event.target.validity.valid) store.choose(event.target.value); });
  prevBtn.addEventListener('click', () => store.choose(shiftDate(store.day(), -1)));
  nextBtn.addEventListener('click', () => store.choose(shiftDate(store.day(), 1)));
  todayBtn.addEventListener('click', () => store.choose(localDay()));

  commonCheckbox.addEventListener('change', () => store.setPreference('hideCommon', commonCheckbox.checked, { refilter: true }));
  if (filterDialog && dictionaryToggle) {
    const list = role('filter-items'), note = role('filter-note'), apply = role('filter-save');
    const url = '/api/words/dictionaries';
    let reading;
    dictionaryToggle.addEventListener('click', async () => {
      const controller = new AbortController();
      reading = controller;
      list.replaceChildren();
      note.textContent = '正在读取本机词库列表…';
      apply.disabled = true;
      filterDialog.showModal();
      try {
        const response = await localRequest(url, {signal:controller.signal});
        if (!response.ok) throw Error();
        const {items, missing, unavailable} = await response.json();
        if (reading !== controller || !filterDialog.open) return;
        for (const {id, name, checked} of items) {
          const label = document.createElement('label');
          const box = document.createElement('input');
          box.type = 'checkbox';
          box.checked = checked;
          box.value = id;
          label.append(box, document.createTextNode(name));
          list.append(label);
        }
        apply.disabled = !items.length && !missing;
        note.textContent = missing ? '有 ' + number(missing) + ' 个已选词库不可用。应用后只保留上面勾选的词库。'
          : unavailable ? '无法读取本机词库，请检查清风来源。' : items.length ? '' : '暂无可选词库，请检查清风来源。';
      } catch {
        if (!controller.signal.aborted) note.textContent = '无法读取词库，请稍后重试。';
      }
    });
    filterDialog.addEventListener('close', () => {
      reading?.abort();
      list.replaceChildren();
      note.textContent = '';
    });
    role('filter-cancel').addEventListener('click', () => filterDialog.close());
    let saving = false;
    filterDialog.addEventListener('cancel', event => { if (saving) event.preventDefault(); });
    apply.addEventListener('click', async () => {
      const ids = Array.from(list.querySelectorAll('input:checked'), box => box.value);
      const cancel = role('filter-cancel');
      saving = apply.disabled = cancel.disabled = true;
      for (const input of list.querySelectorAll('input')) input.disabled = true;
      note.textContent = '正在应用…';
      try {
        const response = await localRequest(url, {method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(ids)});
        if (!response.ok) throw Error();
        filterDialog.close();
        store.filtersChanged();
      } catch {
        // Even if a response is lost the write may already have completed.
        store.filtersChanged();
        note.textContent = '未能确认保存结果，请检查词库后重试。';
      } finally {
        saving = apply.disabled = cancel.disabled = false;
        for (const input of list.querySelectorAll('input')) input.disabled = false;
      }
    });
  }
  searchInput.addEventListener('input', () => store.setSearchQuery(searchInput.value));

  for (const name of optionFields) {
    optionEls[name]?.addEventListener('change', () => store.setPreference(name, optionEls[name].value));
  }
  shapesEl?.addEventListener('change', (event) => {
    if (Object.hasOwn(outlines, event.target.value)) store.setPreference('shape', event.target.value);
  });
  optionsToggle?.addEventListener('click', () => {
    optionsPanel.hidden = !optionsPanel.hidden;
    optionsToggle.setAttribute('aria-expanded', String(!optionsPanel.hidden));
  });
  resetBtn?.addEventListener('click', () => store.resetPreferences());

  ranking.tabIndex = 0;
  ranking.style.setProperty('--word-row-height', rowHeight + 'px');
  ranking.addEventListener('scroll', renderRankWindow, { passive: true });
  new ResizeObserver(renderRankWindow).observe(ranking);
  for (const button of rangeButtons) {
    const scope = button.dataset.wordRange;
    button.disabled = !store.online && scope !== 'day' && !Array.isArray(store.initial?.rankings?.[scope]);
    button.addEventListener('click', () => {
      if (scope !== store.state.period || (store.state.readFailed && !store.state.request)) store.choose(store.day(), scope);
    });
  }

  new ResizeObserver(scheduleViewport).observe(plot);
  if ('IntersectionObserver' in window) new IntersectionObserver(scheduleViewport).observe(section);
  else window.addEventListener('scroll',scheduleViewport,{passive:true});

  const view = {
    isVisible,
    sync: () => run(sync),
    syncReadout: () => run(syncReadout),
    syncList: () => run(syncList),
    invalidateWords() {
      renderedWords = null;
      // Hidden views skip drawCloud. Detach old tokens now, including a layout in flight.
      plot.replaceChildren();
      plot.removeAttribute('aria-busy');
      plottedEl.textContent = '';
    },
    scheduleViewport
  };
  store.register(view);
  return view;
}

export function initWordCloud() {
  if (typeof document === 'undefined') return { refreshWords: async () => {}, showDay() {} };
  const template = el('word-cloud-template');
  const homeSection = el('home-words');
  const textSection = el('text-words');
  if (!template || (!homeSection && !textSection)) return { refreshWords: async () => {}, showDay() {} };

  const store = createWordCloudStore();
  const mounted = [];
  for (const [prefix, section] of [['home', homeSection], ['text', textSection]]) {
    if (!section) continue;
    const run = region('词云', section.id);
    const view = run(() => mountWordCloud(section, prefix, template, store, run));
    if (view) mounted.push(view);
  }

  if (homeSection) {
    on(EVENTS.OVERVIEW_DATE, (event) => {
      if (store.online && event.detail !== store.day()) store.choose(event.detail);
    });
  }
  const scheduleAll = () => mounted.forEach((view) => view.scheduleViewport());
  on(EVENTS.TAB_CHANGE, scheduleAll);
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) store.checkVisibility();
    else scheduleAll();
  });
  window.addEventListener('focus', () => store.checkVisibility());

  store.initData();
  scheduleAll();

  return {
    refreshWords: () => store.refreshWords(),
    showDay(date) {
      if (store.online || store.initial) store.choose(store.online ? date : store.initial.day, 'day');
    }
  };
}
