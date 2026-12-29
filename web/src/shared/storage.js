/* Unified jilu.* browser storage registry with transparent legacy key migration. */
export const KEYS = Object.freeze({
  theme: 'jilu.theme',
  scales: 'jilu.scales',
  monitor: 'jilu.monitor',
  floatingNav: 'jilu.floatingNav',
  handStyle: 'jilu.handStyle',
  heatmapPrefs: 'jilu.heatmapPrefs',
  wordPrefs: 'jilu.wordPrefs',
  wordView: 'jilu.wordView',
  observatoryDay: 'jilu.observatoryDay',
  observatoryIntro: 'jilu.observatoryIntro',
  observatoryPaused: 'jilu.observatoryPaused',
  tideVisit: 'jilu.tideVisit',
  writingDayDraft: 'jilu.writingDayDraft',
  writingWeekSelection: 'jilu.writingWeekSelection',
  writingWeekDraftPrefix: 'jilu.writingWeekDraft.',
});

export const LEGACY_LOCAL_KEYS = Object.freeze({
  [KEYS.theme]: ['alice.stats.theme.v1'],
  [KEYS.scales]: ['alice.stats.scales.v1'],
  [KEYS.floatingNav]: ['alice.stats.floatingNav.v1'],
  [KEYS.handStyle]: ['jilu-hand-style-v1'],
  [KEYS.wordPrefs]: ['alice.stats.wordcloud.v1'],
});

export const LEGACY_SESSION_KEYS = Object.freeze({
  [KEYS.wordView]: ['jilu-word-view'],
  [KEYS.writingDayDraft]: ['stats-writing-day-draft-v1'],
  [KEYS.writingWeekSelection]: ['stats-writing-week-selection-v1'],
});

export function writingWeekDraftKey(start) {
  return KEYS.writingWeekDraftPrefix + start;
}

export function createStorage(env = globalThis) {
  const safeGet = (area, key) => {
    try {
      return area?.getItem(key) ?? null;
    } catch {
      return null;
    }
  };
  const safeSet = (area, key, value) => {
    try {
      area?.setItem(key, value);
    } catch {}
  };
  const safeRemove = (area, key) => {
    try {
      area?.removeItem(key);
    } catch {}
  };
  const resolveLegacyList = (key, explicitLegacy = null, legacyMap = {}) => {
    if (Array.isArray(explicitLegacy)) return explicitLegacy;
    if (key.startsWith(KEYS.writingWeekDraftPrefix)) {
      return ['stats-writing-week-draft-v1-' + key.slice(KEYS.writingWeekDraftPrefix.length)];
    }
    return legacyMap[key] || [];
  };

  function readWithMigration(areaName, key, legacyKeys) {
    let area = null;
    try { area = env?.[areaName] ?? null; } catch { return null; }
    if (!area) return null;
    const current = safeGet(area, key);
    if (current !== null) return current;
    for (const oldKey of legacyKeys) {
      const oldValue = safeGet(area, oldKey);
      if (oldValue !== null) {
        safeSet(area, key, oldValue);
        return oldValue;
      }
    }
    return null;
  }

  return {
    readLocal(key, legacyKeys = null) {
      return readWithMigration('localStorage', key, resolveLegacyList(key, legacyKeys, LEGACY_LOCAL_KEYS));
    },
    writeLocal(key, value) {
      try { safeSet(env?.localStorage, key, String(value)); } catch {}
    },
    readLocalJson(key, fallback = null, legacyKeys = null) {
      const raw = readWithMigration('localStorage', key, resolveLegacyList(key, legacyKeys, LEGACY_LOCAL_KEYS));
      if (raw === null) return fallback;
      try { return JSON.parse(raw); } catch { return fallback; }
    },
    writeLocalJson(key, value) {
      try { safeSet(env?.localStorage, key, JSON.stringify(value)); } catch {}
    },
    readSession(key, legacyKeys = null) {
      return readWithMigration('sessionStorage', key, resolveLegacyList(key, legacyKeys, LEGACY_SESSION_KEYS));
    },
    writeSession(key, value) {
      try { safeSet(env?.sessionStorage, key, String(value)); } catch {}
    },
    removeSession(key, legacyKeys = null) {
      try {
        const area = env?.sessionStorage;
        safeRemove(area, key);
        for (const oldKey of resolveLegacyList(key, legacyKeys, LEGACY_SESSION_KEYS)) safeRemove(area, oldKey);
      } catch {}
    },
    readSessionJson(key, fallback = null, legacyKeys = null) {
      const raw = readWithMigration('sessionStorage', key, resolveLegacyList(key, legacyKeys, LEGACY_SESSION_KEYS));
      if (raw === null) return fallback;
      try { return JSON.parse(raw); } catch { return fallback; }
    },
    writeSessionJson(key, value) {
      try { safeSet(env?.sessionStorage, key, JSON.stringify(value)); } catch {}
    },
  };
}

const defaultStorage = createStorage();
export const readLocal = defaultStorage.readLocal;
export const writeLocal = defaultStorage.writeLocal;
export const readLocalJson = defaultStorage.readLocalJson;
export const writeLocalJson = defaultStorage.writeLocalJson;
export const readSession = defaultStorage.readSession;
export const writeSession = defaultStorage.writeSession;
export const removeSession = defaultStorage.removeSession;
export const readSessionJson = defaultStorage.readSessionJson;
export const writeSessionJson = defaultStorage.writeSessionJson;
