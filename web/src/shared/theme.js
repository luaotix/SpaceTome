/* Shared appearance tokens keep canvas charts, controls and CSS in one theme. */
import { EVENTS, emit } from './events.js';
import { KEYS, readLocal, writeLocal } from './storage.js';
import { DEFAULT_THEME_ID, THEMES, getTheme, hasTheme } from '../themes/registry.js';

const root = typeof document !== 'undefined' ? document.documentElement : null;

export const color = (name) => (root ? getComputedStyle(root).getPropertyValue(name).trim() : '');
export const palette = () => Array.from({ length: 10 }, (_, i) => color(`--chart-${i + 1}`));
export const categories = () => ['--accent', '--category-english', '--right', '--chart-neutral'].map(color);

export function getChartTokens() {
  const theme = getTheme(root?.dataset.theme);
  const isLight = theme.scheme === 'light';
  const tooltipBg = color('--tooltip-bg') || color('--tooltip');
  return {
    scheme: theme.scheme,
    isLight,
    primary: color('--left'),
    secondary: color('--right'),
    mutedInk: color(isLight ? '--ink-secondary' : '--ink-muted'),
    grid: color('--chart-grid'),
    surface: color('--bg-surface') || color('--card'),
    palette: palette(),
    categories: categories(),
    tooltip: {
      bg: tooltipBg,
      ink: color('--tooltip-ink') || '#fff',
      border: tooltipBg,
    },
    line: {
      width: Number(color('--plot-stroke')) || (isLight ? 2.6 : 2.25),
      peakRoom: Number(color('--plot-label-padding')) || 0,
      fillAlpha: '14',
    },
  };
}

function syncThemeAppearance() {
  if (!root) return;
  const theme = getTheme(root.dataset.theme);
  root.dataset.scheme = theme.scheme;
  const favicon = document.getElementById('app-favicon');
  const glyph = document.getElementById(theme.faviconSymbol);
  if (favicon && glyph) {
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="9" fill="${color('--accent')}"/><g transform="translate(4 4)" color="${color('--bg-canvas') || color('--paper')}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${glyph.innerHTML}</g></svg>`;
    favicon.href = 'data:image/svg+xml,' + encodeURIComponent(svg);
  }
  const label = document.getElementById('theme-label');
  if (label) label.textContent = theme.label;
  document.querySelectorAll('[data-set-theme]').forEach((item) => {
    item.setAttribute('aria-pressed', String(item.dataset.setTheme === theme.id));
  });
}

const originalPadding = new WeakMap();
function applyChartTheme(chart) {
  if (!root) return;
  const options = chart.config.options;
  const tokens = getChartTokens();
  const muted = tokens.mutedInk;
  options.color = muted;
  const plugins = (options.plugins ||= {});
  if (plugins.tooltip !== false) {
    Object.assign((plugins.tooltip ||= {}), {
      backgroundColor: tokens.tooltip.bg,
      titleColor: tokens.tooltip.ink,
      bodyColor: tokens.tooltip.ink,
      borderColor: tokens.tooltip.border,
      borderWidth: 1,
      cornerRadius: 12,
    });
  }
  if (plugins.legend && plugins.legend !== false) {
    Object.assign((plugins.legend.labels ||= {}), {
      color: muted,
      usePointStyle: true,
      boxWidth: 8,
      boxHeight: 8,
    });
  }
  for (const scale of Object.values(options.scales || {})) {
    if (!scale || typeof scale !== 'object') continue;
    const ticks = (scale.ticks ||= {});
    ticks.color = muted;
    ticks.font = { ...(ticks.font || {}), size: Math.max(12, ticks.font?.size || 12) };
    Object.assign((scale.grid ||= {}), { color: tokens.grid, drawTicks: false });
    Object.assign((scale.border ||= {}), { display: false });
  }
  const id = chart.canvas.id;
  if (chart.config.type === 'line' && plugins.chartExperience?.peakLabel !== false) {
    const layout = options.layout ||= {};
    chart.$peakRoom = tokens.line.peakRoom;
    if (chart.$peakRoom) {
      if (!originalPadding.has(layout)) originalPadding.set(layout, layout.padding);
      const base = originalPadding.get(layout);
      const edges = typeof base === 'number' ? { top: base, left: base, bottom: base, right: base } : base;
      layout.padding = { ...edges, top: Math.max(edges?.top || 0, chart.$peakRoom + 4) };
    } else if (originalPadding.has(layout)) {
      layout.padding = originalPadding.get(layout);
      originalPadding.delete(layout);
    }
  }
  chart.data.datasets.forEach((series, i) => {
    if (chart.config.type === 'doughnut') {
      series.borderColor = tokens.surface;
      if (id === 'text-composition-chart') series.backgroundColor = tokens.categories;
      return;
    }
    const tone = (series.chartToken && color(series.chartToken)) || (i ? tokens.secondary : tokens.primary);
    series.borderColor = tone;
    series.pointBorderColor = tokens.surface;
    series.pointBackgroundColor = tone;
    series.backgroundColor = chart.config.type === 'line' && (tokens.isLight || id === 'text-chart')
      ? `${tone}${tokens.line.fillAlpha}`
      : tone;
    series.hoverBackgroundColor = tone;
    if (chart.config.type === 'line') {
      series.fill = (tokens.isLight && i === 0) || id === 'text-chart';
      series.borderWidth = tokens.line.width;
      if (tokens.isLight) {
        series.pointHoverRadius = 5;
        series.pointBorderWidth = 2;
      }
    }
  });
}

export function setTheme(name, persist = true) {
  if (!root || !hasTheme(name)) return;
  const theme = getTheme(name);
  root.dataset.theme = theme.id;
  root.dataset.scheme = theme.scheme;
  if (persist) writeLocal(KEYS.theme, theme.id);
  syncThemeAppearance();
  const ChartLib = globalThis.Chart;
  if (typeof ChartLib !== 'undefined') Object.values(ChartLib.instances).forEach(applyChartTheme);
  emit(EVENTS.THEME_CHANGE, theme.id);
  if (typeof ChartLib !== 'undefined') Object.values(ChartLib.instances).forEach((chart) => chart.update());
}

export const StatsTheme = {
  color,
  palette,
  categories,
  getChartTokens,
  list: THEMES,
  set: setTheme,
  get name() {
    return getTheme(root?.dataset.theme).id;
  },
  get scheme() {
    return getTheme(root?.dataset.theme).scheme;
  },
  get isLight() {
    return getTheme(root?.dataset.theme).scheme === 'light';
  },
};

let initialized = false;

export function initTheme() {
  if (initialized || !root) return;
  initialized = true;
  const stored = readLocal(KEYS.theme);
  const active = hasTheme(stored) ? getTheme(stored) : getTheme(root.dataset.theme);
  root.dataset.theme = active.id;
  root.dataset.scheme = active.scheme;

  const button = document.getElementById('theme-toggle');
  const panel = document.getElementById('theme-panel');
  const close = (restoreFocus = false) => {
    if (!panel || !button) return;
    panel.hidden = true;
    button.setAttribute('aria-expanded', 'false');
    if (restoreFocus) button.focus({ preventScroll: true });
  };
  button?.addEventListener('click', () => {
    panel.hidden = !panel.hidden;
    button.setAttribute('aria-expanded', String(!panel.hidden));
    if (!panel.hidden) panel.querySelector('[aria-pressed="true"]')?.focus({ preventScroll: true });
  });
  document.querySelectorAll('[data-set-theme]').forEach((item) => {
    item.addEventListener('click', () => {
      setTheme(item.dataset.setTheme);
      close(true);
    });
  });
  document.addEventListener('pointerdown', (event) => {
    if (!event.target.closest('.theme-picker')) close();
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && panel && !panel.hidden) {
      event.preventDefault();
      close(true);
    }
  });
  panel?.addEventListener('focusout', (event) => {
    if (event.relatedTarget && !event.relatedTarget.closest('.theme-picker')) close();
  });
  window.addEventListener('storage', (event) => {
    if (event.key === KEYS.theme || event.key === 'alice.stats.theme.v1') {
      setTheme(event.newValue || DEFAULT_THEME_ID, false);
    }
  });
  syncThemeAppearance();
  const ChartLib = globalThis.Chart;
  if (typeof ChartLib !== 'undefined') {
    ChartLib.register({ id: 'dashboardAppearance', beforeInit: applyChartTheme, beforeUpdate: applyChartTheme });
  }
}
