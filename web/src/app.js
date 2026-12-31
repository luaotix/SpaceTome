import { useDeviceProfile } from './shared/device-profile.js';
import * as api from './core/api.ts';
import { isSnapshot, publishSnapshot, sameRevision, selectWriting } from './core/store.ts';
import { resources, charts, words } from './core/resources.ts';
/* Application entrypoint: boots shared modules, wires domain dashboards,
 * applies fresh source results independently and optionally loads visual decorations. */
import { el } from './shared/dom.js';
import { updateAppIcons } from './shared/icons.js';
import { renderSources, sourceSummary } from './overview/sources.js';
import { initDatePickers, forLiveDay, validDate, todayLocal } from './shared/dates.js';
import { EVENTS, emit, on } from './shared/events.js';
import { region } from './shared/regions.js';

const areas = {
  home: region('活动总览', 'panel-home'),
  keyboard: region('键迹', 'panel-keyboard'),
  space: region('空格与快捷键', 'panel-space'),
  text: region('文字输入', 'panel-text'),
  writing: region('写作记录', 'panel-writing'),
  clipboard: region('剪贴板统计', 'panel-clipboard'),
  sound: region('声音活动', 'panel-sound'),
  monitor: region('机况', 'panel-monitor'),
  words: region('词云', 'home-words', 'text-words'),
  score: region('评分卡', 'home-overview'),
  telemetry: region('顶栏状态', 'home-overview'),
  storage: region('数据展示', 'activity-storage'),
  navigation: region('栏目导航', 'dashboard-nav'),
  icons: region('应用图标', 'keyboard-apps')
};
region('主题设置', 'panel-home')(async () => (await import('./shared/theme.js')).initTheme());

const pageModules = {
  home: () => import('./overview/overview-view.js'),
  keyboard: () => import('./keyboard/keyboard-overview.js'),
  space: () => import('./space/space-view.js'),
  text: () => import('./text/text-view.js'),
  writing: () => import('./writing/writing-view.js'),
  clipboard: () => import('./clipboard/view.js'),
  sound: () => import('./sound/view.js'),
  monitor: () => import('./monitor/view.js')
};

async function start(activityTag) {
  const target = el(location.hash.slice(1));
  const initialTab = (target?.dataset.exhibitPage) || target?.closest('[role="tabpanel"]')?.id.slice(6) || 'home';
  pageModules[initialTab]?.().catch(() => {});
  if (initialTab === 'home') import('./score/score-card-view.js').catch(() => {});
  let snapshot = JSON.parse(activityTag.textContent);
  const initialBatch = resources.first;
  resources.first = undefined;
  if (initialBatch) snapshot = { ...await initialBatch.local, liveSources: true };
  if (snapshot === null) {
    const response = await api.request('/api/activity?icons=0', { signal: AbortSignal.timeout(20000) });
    if (!response.ok) throw new Error(`读取统计失败（${response.status}）`);
    snapshot = await response.json();
  }
  if (!isSnapshot(snapshot)) throw new Error('统计格式无法读取');
  useDeviceProfile(snapshot,document);
  const online = location.protocol === 'http:' && location.hostname === '127.0.0.1' && location.pathname !== '/saved';
  if (online) snapshot = forLiveDay(snapshot);
  const today = () => snapshot.today || snapshot.sources?.space?.today;
  let emptyWriting = { version: 1, status: 'empty', days: [] };
  let writingWarning = '';
  const names = { keyboard: 'keystats', text: 'windinput', writing: 'writing' };
  const tabs = [...document.querySelectorAll('[data-stats-tab]')];

  let activeTab = 'home', pending = null, writingRevision = 0;
  document.documentElement.dataset.activeTab ||= activeTab;
  let cachedIcons = snapshot.sources?.keystats?.appIcons && typeof snapshot.sources.keystats.appIcons === 'object'
    ? snapshot.sources.keystats.appIcons
    : {};
  let iconsLoaded = Boolean(snapshot.sources?.keystats?.appIcons && typeof snapshot.sources.keystats.appIcons === 'object');

  const sourceFor = (kind) => snapshot.sources?.[names[kind]]
    || (kind === 'writing' ? emptyWriting : { status: 'error', error: '尚未获取到这项统计。', days: [] });

  updateAppIcons(cachedIcons);
  const views = {};
  const loading = {};
  const states = {};
  let overviewDate, jump = 0;
  let keyboardIsSummary = false, supportsKeyboardRanges = false, legacyKeyboard;
  let pendingKeyboardDay = null;
  let nav;
  const navigate = (...args) => nav?.navigate(...args);
  let navigatingKeyboardDay = false;
  function navigateKeyboardDay(section, day, mode = 'push') {
    if (mode === 'replace' && location.hash === '#' + section) {
      history.replaceState(day ? { observationDay: day } : null, '', location.href);
      return;
    }
    navigatingKeyboardDay = true;
    try { navigate(section, mode, false, false, true, day); }
    finally { navigatingKeyboardDay = false; }
  }

  function renderSource(kind) {
    const view = views[kind];
    if (kind === 'keyboard' && !snapshot.sources.keystats) return;
    const option = kind === 'keyboard' ? keyboardIsSummary : kind === 'writing' ? writingWarning : '';
    if (view) areas[kind](() => view.update(sourceFor(kind), today(), activeTab === kind, option));
  }

  function updateOverview(visible = activeTab === 'home') {
    if (views.home) areas.home(() => views.home.update(snapshot, visible));
  }

  // A late dashboard receives the current snapshot and visibility, even after a tab switch.
  function loadView(kind) {
    return loading[kind] ??= areas[kind](mounts[kind]).then(view => {
      if (!view) return;
      views[kind] = view;
      if (view.state) states[kind] = view.state;
      if (kind in names) renderSource(kind);
      else if (kind === 'monitor' || kind === 'sound' || kind === 'clipboard') view.activate(activeTab === kind);
      else if (kind === 'home') updateOverview();
      else if (kind === 'score') areas.score(() => view.update(snapshot, overviewDate || today(), activeTab === 'home'));
      else if (kind === 'telemetry') areas.telemetry(() => view.update(snapshot, Boolean(pending)));
      return view;
    });
  }

  async function openIn(kind, method, ...args) {
    const ticket = ++jump;
    const [view] = await Promise.all([loadView(kind), navigationReady]);
    if (ticket !== jump || !view) return;
    if (kind === 'keyboard' && !snapshot.sources.keystats) {
      if (activeTab !== 'keyboard') selectTab('keyboard');
      pendingKeyboardDay = { ticket: jump, hash: location.hash, args };
      return;
    }
    return view[method](...args);
  }



  const monitorCard = el('store-monitor');
  const soundCard = el('store-sound');
  const clipboardCard = el('store-clipboard');
  const localCards = Boolean(online && monitorCard && soundCard);
  // Only load these summaries when the section comes into view. Scrolling
  // within the overview must not re-read the database or close a preview.
  let storageRequest, storageNear = false;
  function resetStorage() {
    storageRequest?.abort();
    storageRequest = null;
    if (activeTab === 'home' && storageNear) loadStorage();
  }
  function loadStorage() {
    if (!localCards || storageRequest || activeTab !== 'home') return;
    storageRequest = new AbortController();
    const { signal } = storageRequest;
    const inventory = el('store-inventory');
    inventory.hidden = false;
    inventory.textContent = '正在统计本机数据…';
    el('store-sound-history').textContent = '';
    import('./overview/inventory.js').then(m => m.showInventory(inventory, signal)).catch(() => {
      if (!signal.aborted) inventory.textContent = '暂时无法读取空间明细，请刷新后重试。';
    });
    async function update(card, read) {
      try {
        await read();
      } catch {
        if (signal.aborted) return;
        card.dataset.status = 'error';
        card.querySelector('.store-source-status').textContent = '状态暂不可用';
        card.hidden = false;
      }
      if (!signal.aborted) sourceSummary(online);
    }
    if (clipboardCard) update(clipboardCard, async () => {
      el('store-clipboard-today').textContent = '';
      const day = todayLocal();
      const response = await api.request('/api/activity/clipboard?start=' + day + '&end=' + day, { signal });
      if (!response.ok) throw Error();
      const { days } = await response.json();
      if (signal.aborted) return;
      const sum = key => (days[0]?.[key] || []).reduce((n, count) => n + count, 0).toLocaleString('zh-CN');
      clipboardCard.dataset.status = days.length ? 'ok' : 'empty';
      el('store-clipboard-state').textContent = days.length ? '已归集' : '今日暂无记录';
      el('store-clipboard-today').textContent = '今日复制 ' + sum('copyHours') + ' 次 · 粘贴 ' + sum('pasteHours') + ' 次';
    });
    update(monitorCard, async () => {
      const { renderMonitorSource } = await import('./monitor/storage.js');
      await renderMonitorSource(monitorCard, signal);
    });
    update(soundCard, async () => {
      const { recordingStatus } = await import('./sound/status.js');
      const response = await api.request('/api/activity/sound?archive=0', { signal });
      if (!response.ok) throw Error();
      const { local, info, sampleSeconds, mergeSeconds } = await response.json();
      if (signal.aborted) return;
      soundCard.hidden = !local;
      if (!local) return;
      soundCard.dataset.status = info.writeError ? 'error' : info.status === 'running' ? 'ok' : 'empty';
      el('store-sound-state').textContent = recordingStatus(info);
      el('store-sound-rule').textContent = '每 ' + sampleSeconds + ' 秒采样 · 同一应用间隔不超过 ' + mergeSeconds + ' 秒合并';
    });
  }
  if (localCards) {
    monitorCard.hidden = soundCard.hidden = false;
    if (clipboardCard) clipboardCard.hidden = false;
    if ('IntersectionObserver' in window) {
      const observer = new IntersectionObserver(([entry]) => {
        storageNear = entry.isIntersecting;
        if (storageNear) loadStorage();
      }, {rootMargin:'160px 0px'});
      observer.observe(el('activity-storage'));
    } else {
      storageNear = true;
      loadStorage();
    }
  }

  function renderStorage() {
    renderSources(snapshot, { online, soundCard, monitorCard, clipboardCard, writingWarning, emptyWriting });
  }

  function render(changedTab) {
    areas.storage(renderStorage);
    if (changedTab) renderSource(changedTab);
    else for (const kind of Object.keys(names)) renderSource(kind);
    publishSnapshot(snapshot);
    updateOverview();
    emit(EVENTS.SOURCE_UPDATED, snapshot);
  }

  function selectTab(kind, focus = false) {
    if (!tabs.some(button => button.dataset.statsTab === kind)) return;
    jump++;
    if (kind !== 'home') {
      document.documentElement.removeAttribute('data-home-reload');
      document.documentElement.removeAttribute('data-home-ready');
    }
    const leavingHome = activeTab === 'home' && kind !== 'home';
    activeTab = kind;
    if (leavingHome) resetStorage();
    if (kind === 'home' && storageNear) loadStorage();
    views.clipboard?.activate(kind === 'clipboard');
    views.sound?.activate(kind === 'sound');
    views.monitor?.activate(kind === 'monitor');
    pendingKeyboardDay = null;
    document.documentElement.dataset.activeTab = kind;
    for (const button of tabs) {
      const selected = button.dataset.statsTab === kind;
      button.setAttribute('aria-selected', String(selected));
      button.tabIndex = selected ? 0 : -1;
      const panel = el(`panel-${button.dataset.statsTab}`);
      if (panel) panel.hidden = !selected;
      if (selected && focus) button.focus();
    }
    const demoToggle = el('demo-toggle');
    if (demoToggle) demoToggle.hidden = kind !== 'space';
    loadView(kind);
    if (kind === 'home') loadView('score');
    if (kind in names) renderSource(kind);
    updateOverview();
    publishSnapshot(snapshot);
    emit(EVENTS.TAB_CHANGE, kind);
  }

  let iconRequest;
  function loadIcons() {
    // Only the most recent request may replace the cache after another collection.
    iconRequest?.abort();
    const controller = new AbortController();
    iconRequest = controller;
    return areas.icons(async () => {
      try {
        const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(20000)]);
        const response = await api.request('/api/icons', { cache: 'no-store', signal });
        if (!response.ok) throw Error(`获取图标失败（${response.status}）`);
        const icons = await response.json();
        if (iconRequest === controller) {
          cachedIcons = icons;
          iconsLoaded = true;
          updateAppIcons(icons);
          if (snapshot.sources.keystats) snapshot.sources.keystats.appIcons = icons;
          renderSource('keyboard');
          areas.home(() => views.home?.updateAppIcon());
        }
      } catch (error) {
        if (!controller.signal.aborted) throw error;
      } finally {
        if (iconRequest === controller) iconRequest = null;
      }
    });
  }

  function applySource(name, data, projection = 'detail', ranges = false) {
    if (!Array.isArray(data?.days)) throw Error('该来源缺少按日记录');
    if (name === 'keystats') {
      data.appIcons = cachedIcons;
      keyboardIsSummary = projection === 'summary';
      supportsKeyboardRanges = ranges;
      legacyKeyboard = null;
    }
    const generated = data.lastSuccessAt && data.lastSuccessAt > (snapshot.generated || '') ? data.lastSuccessAt : snapshot.generated;
    snapshot = { ...snapshot, generated, sources: { ...snapshot.sources, [name]: data } };
    if (name === 'keystats' && views.space) {
      areas.space(() => views.space.update(snapshot.sources.space, snapshot.actionLabels, data));
    }
    render(name === 'keystats' ? 'keyboard' : 'text');
    if (name === 'keystats' && activeTab === 'text') areas.text(() => views.text?.updateKeyHours());
    if (name === 'keystats' && pendingKeyboardDay) {
      const { args, ticket, hash } = pendingKeyboardDay;
      pendingKeyboardDay = null;
      if (ticket === jump && hash === location.hash) areas.keyboard(() => views.keyboard.openDay(...args));
    }
  }

  async function loadKeyboardDays(start, end, appId) {
    const source = snapshot.sources.keystats;
    if (!supportsKeyboardRanges) {
      // New web assets can be served by an observer started before the update.
      const request = legacyKeyboard ??= api.readSource('keystats', undefined, true);
      try {
        const result = await request;
        if (result.projection !== 'detail') throw Error('统计服务只返回了摘要');
        return result.source.days.filter(day => day.date >= start && day.date <= end);
      } catch (error) {
        if (legacyKeyboard === request) legacyKeyboard = null;
        throw error;
      }
    }
    let aliases;
    if (appId) {
      const model = await import('./keyboard/keystats-model.js');
      const id = model.appID(appId);
      aliases = new Set();
      for (const day of source.days) {
        if (day.date < start || day.date > end) continue;
        for (const key of Object.keys(day.appStats || {})) if (model.appID(key) === id) aliases.add(key);
      }
      if (!aliases.size) aliases.add(appId);
    }
    const part = await api.keyboardDays(start, end, aliases);
    if (!sameRevision(source, part)) {
      // Another page refreshed this source between the summary and the detail read.
      if (source === snapshot.sources.keystats) {
        const latest = await api.readSource('keystats', source);
        if (source === snapshot.sources.keystats) applySource('keystats', latest.source, latest.projection, latest.keyboardDetails === 1);
      }
      throw Error('键鼠数据已更新');
    }
    return part.days;
  }

  function refreshSources(icons = false, initial = null) {
    if (pending) return icons ? pending.catch(() => {}).then(() => refreshSources(true)) : pending;
    if (!online) return Promise.resolve(false);
    const message = el('source-refresh-error');
    message.hidden = true;
    el('collection-state').textContent = '正在同步统计…';
    views.telemetry?.update(snapshot, true);
    const revision = writingRevision;
    const batch = initial || api.begin(icons, snapshot);
    pending = (async () => {
      const local = await batch.local;
      if (!isSnapshot(local)) throw Error('本机统计格式无法读取');
      if (!initial) {
        const writing = selectWriting(snapshot.sources.writing, local.sources.writing, revision !== writingRevision);
        snapshot = forLiveDay({ ...local, liveSources: true, sources: { ...snapshot.sources, ...local.sources, writing } });
        render();
      }
      const results = await Promise.allSettled(['keystats', 'windinput'].map(async name => {
        let received = false;
        try {
          const part = await batch[name];
          const data = part.source;
          const current = snapshot.sources[name];
          if (current?.revision != null && data.revision < current.revision) return;
          if (part.storage) snapshot = { ...snapshot, storage: part.storage };
          applySource(name, data, part.projection, part.keyboardDetails === 1);
          received = true;
          if (data.status === 'stale' || data.status === 'error') throw Error(data.error || '来源暂不可用');
        } catch (error) {
          if (!received) {
            const previous = snapshot.sources[name];
            const data = { ...previous, days: previous?.days ?? [], status: previous?.lastSuccessAt ? 'stale' : 'error', error: error.message };
            const summary = name === 'keystats' && (keyboardIsSummary || !previous);
            applySource(name, data, summary ? 'summary' : 'detail', supportsKeyboardRanges);
          }
          throw Error((name === 'keystats' ? '键鼠' : '输入法') + '：' + error.message);
        }
      }));
      const failures = results.filter(r => r.status === 'rejected').map(r => r.reason.message);
      if (icons) await loadIcons();
      if (failures.length) throw Error(failures.join('；'));
      return true;
    })().catch(error => {
      message.textContent = error.message;
      message.hidden = false;
      throw error;
    }).finally(() => {
      pending = null;
      el('collection-state').textContent = '手动刷新';
      views.telemetry?.update(snapshot, false);
      if (activeTab === 'clipboard' && !initial) views.clipboard?.refresh();
      if (activeTab === 'sound') views.sound?.refresh();
      if (activeTab === 'monitor') views.monitor?.refresh();
      if (!initial && activeTab === 'home' && localCards) resetStorage();
      emit(EVENTS.REFRESH_STATE);
    });
    return pending;
  }

  el('refresh-data').addEventListener('click', async () => {
    const button = el('refresh-data'), message = el('refresh-error');
    if (button.disabled) return;
    message.hidden = true;
    if (!online) {
      message.textContent = '当前是离线快照。请从正在运行的 SpaceTome 打开可刷新的统计页。';
      message.hidden = false;
      return;
    }
    button.disabled = true;
    button.setAttribute('aria-busy', 'true');
    el('refresh-label').textContent = '刷新中';
    try {
      loadView('words').then(view => {
        if (view) areas.words(() => view.refreshWords());
      });
      await refreshSources(false).catch(() => {});
    } finally {
      button.disabled = false;
      button.removeAttribute('aria-busy');
      el('refresh-label').textContent = '刷新';
      emit(EVENTS.REFRESH_STATE);
    }
  });

  tabs.forEach((button, index) => {
    button.addEventListener('click', () => selectTab(button.dataset.statsTab));
    button.addEventListener('keydown', (event) => {
      let target;
      if (event.key === 'ArrowRight' || event.key === 'ArrowDown') target = (index + 1) % tabs.length;
      else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') target = (index + tabs.length - 1) % tabs.length;
      else if (event.key === 'Home') target = 0;
      else if (event.key === 'End') target = tabs.length - 1;
      else return;
      event.preventDefault();
      selectTab(tabs[target].dataset.statsTab, true);
    });
  });

  on(EVENTS.THEME_CHANGE, () => render());
  region('日期选择', 'panel-home')(initDatePickers);
  function startNavigation() {
    return areas.navigation(async () => {
      const { createNavigation } = await import('./shared/navigation.js');
      nav = createNavigation({
        selectTab, getState: () => ({ activeTab, states, snapshot }),
        onReopen(page) {
          if (page === 'clipboard') views.clipboard?.refresh();
        },
      });
      nav.restoreLocation();
      return nav;
    }).then(ready => {
      // Keep the normal tab buttons accessible if the floating navigation fails to load.
      const menu = el('dashboard-nav');
      if (!ready && menu) {
        menu.hidden = false;
        menu.inert = false;
        menu.dataset.open = 'true';
      }
    });
  }

  const mounts = {
    async clipboard() {
      const { createClipboard } = await pageModules.clipboard();
      return createClipboard({ online });
    },
    async sound() {
      const { createSound } = await pageModules.sound();
      return createSound({ online });
    },
    async monitor() {
      const { createMonitor } = await pageModules.monitor();
      return createMonitor({ online, navigate });
    },
    async home() {
      const { createOverviewView } = await pageModules.home();
      return createOverviewView({
        getSpaceSnapshot: () => snapshot.sources.space,
        getActionLabels: () => snapshot.actionLabels,
        openKeyboardDay: (...args) => openIn('keyboard', 'openDay', ...args),
        openSpaceDay: date => openIn('space', 'showDay', date),
        openWritingDay: date => openIn('writing', 'showDay', date),
        openTextDay: (...args) => openIn('text', 'showDay', ...args),
        onScoreUpdate(value, date, visible) {
          overviewDate = date;
          if (views.score) areas.score(() => views.score.update(value, date, visible));
        }
      });
    },
    async space() {
      const [{ createSpaceView }] = await Promise.all([pageModules.space(),charts()]);
      return createSpaceView({ initialSpace: snapshot.sources.space, initialLabels: snapshot.actionLabels,
        initialKeystats: snapshot.sources.keystats, navigate });
    },
    async keyboard() {
      const [{ createKeyboardDashboard }] = await Promise.all([pageModules.keyboard(),charts()]);
      return createKeyboardDashboard({ navigate, navigateDay: navigateKeyboardDay, refreshIcons: () => refreshSources(true), loadKeyboardDays });
    },
    async writing() {
      const [{ createWritingDashboard }, model] = await Promise.all([
        pageModules.writing(), import('./writing/writing-model.js')
      ]);
      emptyWriting = model.emptySource();
      return createWritingDashboard({
        navigate,
        acceptWriting(value) {
          if (!model.normalize(value).valid) return false;
          if (value.revision != null && value.revision < snapshot.sources.writing?.revision) return false;
          snapshot = { ...snapshot, sources: { ...snapshot.sources, writing: structuredClone(value) } };
          writingWarning = '';
          writingRevision++;
          render();
          return true;
        }
      });
    },
    async text() {
      const [{ createTextDashboard }] = await Promise.all([pageModules.text(),charts()]);
      return createTextDashboard({ navigate, getKeyboardSource: () => snapshot.sources.keystats,
        onShowWordDay: date => openIn('words', 'showDay', date) });
    },
    async words() {
      await words();
      return (await import('./text/text-words.js')).initWordCloud();
    },
    async score() {
      const { createScoreCardView } = await import('./score/score-card-view.js');
      return createScoreCardView({
        initialSnapshot: snapshot, initialDate: overviewDate || today(), visible: activeTab === 'home',
        openWritingDay: date => openIn('writing', 'showDay', date),
        openKeyboardDay: (...args) => openIn('keyboard', 'openDay', ...args)
      });
    },
    async telemetry() {
      const { createHeaderTelemetry } = await import('./shared/header-telemetry.js');
      return createHeaderTelemetry({
        onOpenScore: () => {
          navigate('home-overview');
          loadView('home').then(() => el('ov-today')?.click());
        }
      });
    }
  };

  // A dated route replays the same domain selection on reload and history traversal.
  let currentSection;
  on(EVENTS.ROUTE_CHANGE, ({ detail }) => {
    const { page, section, day } = detail;
    if (currentSection && currentSection !== section) {
      jump++;
      pendingKeyboardDay = null;
    }
    currentSection = section;
    if (navigatingKeyboardDay || !day || (detail.exhibit) || !validDate(day) || day > today()) return;
    if (page === 'keyboard') openIn(page, 'openDay', day, section);
    else if (section === 'text-words') openIn('words', 'showDay', day);
    else openIn(page, 'showDay', day, section, { allowMissing: true });
  });
  selectTab(initialTab);
  const navigationReady = startNavigation();
  if (online) region('数据来源','device-strip')(async () => {
    const view = await import('./shared/devices.js');
    view.mountDevices(snapshot);
  });
  const remembered = new URLSearchParams(location.search).get('on');
  if (validDate(remembered) && remembered <= today()) {
    const url = new URL(location.href);
    url.searchParams.delete('on');
    history.replaceState(history.state,'',url.href);
    const section = location.hash.slice(1) || initialTab + '-overview';
    const target = section.endsWith('-words') ? 'words' : initialTab;
    openIn(target, target === 'keyboard' ? 'openDay' : 'showDay', remembered, section, {allowMissing:true});
  }
  emit(EVENTS.SOURCE_UPDATED, snapshot);
  areas.storage(renderStorage);
  loadView('telemetry');
  if (online) refreshSources(false, initialBatch).catch(() => {});
  loadView('words');
  charts().then(() => updateOverview());
  // Start optional icons and decoration after the current page gets a frame.
  loadView(initialTab).then(() => requestAnimationFrame(() => setTimeout(() => {
    if (online && !iconsLoaded && !iconRequest) loadIcons();
    import('./decorations/index.js').catch(() => {});
  }, 0)));
}

const activityTag = el('activity-data');
if (activityTag?.textContent) start(activityTag).catch(error => {
  const message = el('source-refresh-error');
  message.textContent = `暂时无法加载统计明细。${error.message}`;
  message.hidden = false;
  el('refresh-data').addEventListener('click', () => location.reload(), { once: true });
});
