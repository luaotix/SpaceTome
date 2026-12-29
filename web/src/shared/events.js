/* Centralized custom event names and pub-sub helpers. */
export const EVENTS = Object.freeze({
  THEME_CHANGE: 'stats-theme-change',
  ROUTE_CHANGE: 'stats-route-change',
  NAVIGATE: 'stats-navigate',
  LAYOUT_CHANGE: 'stats-layout-change',
  TAB_CHANGE: 'stats-tab-change',
  OVERVIEW_DATE: 'stats-overview-date',
  SPACE_UPDATED: 'stats-space-updated',
  SOURCE_UPDATED: 'stats-source-updated',
  SOURCE_CAPTION: 'jilu-source-caption',
  REFRESH_STATE: 'stats-refresh-state',
});

export function emit(name, detail) {
  if (typeof document === 'undefined') return;
  document.dispatchEvent(new CustomEvent(name, { detail }));
}

export function on(name, handler) {
  if (typeof document === 'undefined') return () => {};
  document.addEventListener(name, handler);
  return () => document.removeEventListener(name, handler);
}
