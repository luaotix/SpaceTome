/* Live clock, today's composite score, and latest source sync indicator for compact header layouts. */
import { el } from './dom.js';
import { finite, number } from './format.js';
import { formatTimestamp, todayLocal } from './dates.js';
import { EVENTS, on } from './events.js';
import { scoreForDisplay as buildScoreReport } from '../score/activity-score-model.js';
import { badgeNameFor } from '../score/score-badges.js';

const STALE_MINUTES = 20;
const CLOCK_INTERVAL_MS = 1000;
const SOURCE_ENTRIES = [
  { key: 'space', label: '空格', read: s => s?.space?.generated },
  { key: 'keystats', label: '键盘', read: s => s?.keystats?.lastSuccessAt },
  { key: 'windinput', label: '文字', read: s => s?.windinput?.lastSuccessAt },
  { key: 'writing', label: '写作', read: s => s?.writing?.lastSuccessAt }
];

const pad2 = n => String(n).padStart(2, '0');

function parseSyncDate(value) {
  if (!value) return null;
  const date = new Date(String(value).replace(' ', 'T'));
  return Number.isFinite(date.getTime()) ? date : null;
}

function localDayKey(date) {
  return date.getFullYear() + '-' + pad2(date.getMonth() + 1) + '-' + pad2(date.getDate());
}

function formatSyncShort(date) {
  const hhmm = pad2(date.getHours()) + ':' + pad2(date.getMinutes());
  if (localDayKey(date) === todayLocal()) return hhmm;
  return (date.getMonth() + 1) + '月' + date.getDate() + '日 ' + hhmm;
}

function summarizeSync(snapshot) {
  const sources = snapshot?.sources || {};
  let latest = null;
  const details = ['本机统计 · 打开页面或手动刷新时更新'];

  for (const item of SOURCE_ENTRIES) {
    const raw = item.read(sources);
    const parsed = parseSyncDate(raw);
    details.push(item.label + '：' + (raw ? formatTimestamp(raw, true) : '暂无记录'));
    if (parsed && (!latest || parsed.getTime() > latest.ms)) {
      latest = { date: parsed, ms: parsed.getTime() };
    }
  }
  return { latest, tooltip: details.join('\n') };
}

/**
 * Bind live header telemetry widgets without assuming a specific theme name.
 * Clock ticks only while visible (`#header-clock` displayed and tab active).
 */
export function createHeaderTelemetry({ onOpenScore } = {}) {
  const clockEl = el('header-clock');
  const clockDateEl = el('header-clock-date');
  const clockTimeEl = el('header-clock-time');
  const scoreBtn = el('header-score');
  const scoreValueEl = el('header-score-value');
  const scoreUnitEl = el('header-score-unit');
  const scoreGradeEl = el('header-score-grade');
  const syncWrap = document.querySelector('.header-sync');
  const syncDot = syncWrap?.querySelector('.sync-dot') || null;
  const syncPrefixEl = el('header-sync-prefix');
  const syncValueEl = el('header-sync-value');

  let clockTimer = 0;
  let lastSnapshot = null;
  let lastSyncing = false;

  function renderClock() {
    if (!clockEl || !clockDateEl || !clockTimeEl) return;
    const now = new Date();
    const y = now.getFullYear();
    const m = now.getMonth() + 1;
    const d = now.getDate();
    const hh = pad2(now.getHours());
    const mm = pad2(now.getMinutes());
    const ss = pad2(now.getSeconds());
    clockDateEl.textContent = y + '年' + m + '月' + d + '日';
    clockTimeEl.textContent = hh + ':' + mm + ':' + ss;
    clockEl.dateTime = y + '-' + pad2(m) + '-' + pad2(d) + 'T' + hh + ':' + mm + ':' + ss;
  }

  function isClockVisible() {
    return Boolean(clockEl && !document.hidden && getComputedStyle(clockEl).display !== 'none');
  }

  function syncClockTimer() {
    const visible = isClockVisible();
    if (visible && !clockTimer) {
      renderClock();
      clockTimer = window.setInterval(renderClock, CLOCK_INTERVAL_MS);
    } else if (!visible && clockTimer) {
      window.clearInterval(clockTimer);
      clockTimer = 0;
    }
  }

  function renderScore(snapshot) {
    if (!scoreBtn || !scoreValueEl || !scoreUnitEl || !scoreGradeEl) return;
    let report = null;
    if (snapshot?.sources?.keystats) {
      try {
        report = buildScoreReport(snapshot, snapshot.today || todayLocal());
      } catch {
        report = null;
      }
    }

    if (report && finite(report.score)) {
      scoreValueEl.textContent = number(report.score, 1);
      scoreUnitEl.hidden = false;
      if (report.grade) {
        scoreGradeEl.textContent = report.grade;
        scoreGradeEl.dataset.grade = report.grade;
        scoreGradeEl.hidden = false;
      } else {
        scoreGradeEl.textContent = '';
        delete scoreGradeEl.dataset.grade;
        scoreGradeEl.hidden = true;
      }
      const badge = report.grade ? badgeNameFor(report.grade) : '';
      const label = number(report.score, 2) + ' 分' + (report.grade ? '（' + report.grade + (badge ? ' · ' + badge : '') + '）' : '');
      scoreBtn.title = '今日活动评分 ' + label + ' · 点击跳转到今日概览';
      return;
    }

    scoreValueEl.textContent = '--';
    scoreUnitEl.hidden = true;
    scoreGradeEl.textContent = '';
    delete scoreGradeEl.dataset.grade;
    scoreGradeEl.hidden = true;
    scoreBtn.title = '今日评分尚未生成 · 点击跳转到今日概览';
  }

  function renderSync(snapshot, syncing) {
    const { latest, tooltip } = summarizeSync(snapshot);
    const states = ['keystats', 'windinput'].map(name => snapshot?.sources?.[name]?.status);
    const failed = states.includes('error');
    const partial = failed || states.includes('stale');
    if (syncWrap) {
      syncWrap.title = (syncing ? '正在同步\n' : failed ? '部分来源同步失败\n' : partial ? '部分来源保留上次记录\n' : '') + tooltip;
      syncWrap.dataset.sync = syncing ? 'syncing' : failed ? 'error' : partial ? 'stale' : 'normal';
    }

    if (syncing) {
      if (syncDot) syncDot.dataset.status = 'syncing';
      if (syncPrefixEl) syncPrefixEl.textContent = '正在同步';
      if (syncValueEl) syncValueEl.textContent = '…';
      return;
    }

    if (partial) {
      if (syncDot) syncDot.dataset.status = 'stale';
      if (syncPrefixEl) syncPrefixEl.textContent = '部分同步';
      if (syncValueEl) syncValueEl.textContent = latest ? formatSyncShort(latest.date) : '暂无';
      return;
    }

    if (!latest) {
      if (syncDot) syncDot.dataset.status = 'stale';
      if (syncPrefixEl) syncPrefixEl.textContent = '同步';
      if (syncValueEl) syncValueEl.textContent = '暂无';
      return;
    }

    const ageMinutes = (Date.now() - latest.ms) / 60000;
    if (syncDot) syncDot.dataset.status = ageMinutes > STALE_MINUTES ? 'stale' : 'ok';
    if (syncPrefixEl) syncPrefixEl.textContent = '本机更新';
    if (syncValueEl) syncValueEl.textContent = formatSyncShort(latest.date);
  }

  function update(snapshot = lastSnapshot, syncing = lastSyncing) {
    const previous = lastSnapshot;
    if (snapshot && snapshot.version === 2 && snapshot.sources) {
      lastSnapshot = snapshot;
    } else if (snapshot === null) {
      lastSnapshot = null;
    }
    lastSyncing = Boolean(syncing);
    if (previous !== lastSnapshot) renderScore(lastSnapshot);
    renderSync(lastSnapshot, lastSyncing);
    syncClockTimer();
  }

  if (scoreBtn) {
    scoreBtn.addEventListener('click', () => {
      onOpenScore?.(lastSnapshot?.today || todayLocal());
    });
  }

  document.addEventListener('visibilitychange', () => {
    syncClockTimer();
    if (!document.hidden && lastSnapshot) renderSync(lastSnapshot, lastSyncing);
  });
  // The compact header hides the clock. Restart as soon as its box returns.
  if (clockEl && typeof ResizeObserver === 'function') new ResizeObserver(syncClockTimer).observe(clockEl);
  on(EVENTS.THEME_CHANGE, syncClockTimer);
  on(EVENTS.SOURCE_UPDATED, event => {
    const next = event?.detail;
    if (next?.version === 2 && next?.sources) update(next, lastSyncing);
  });

  syncClockTimer();

  return { update };
}
