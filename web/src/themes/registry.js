/* Single source of truth for registered web themes and their metadata. */
export const DEFAULT_THEME_ID = 'light';

import { showcases } from './showcases.js';

// The keyboard, hand diagrams and legend use the same sRGB stops, including
// when the read-only page is rendered without access to a browser's CSS.
function heatmap(ink, ...stops) {
  return Object.freeze({ ink: Object.freeze(ink), stops: Object.freeze(stops.map(rgb => Object.freeze(rgb))) });
}

export const THEMES = Object.freeze([
  Object.freeze({
    id: 'light',
    label: '晨光',
    tagline: '暖纸 · 矿彩 · 晨光',
    scheme: 'light',
    faviconSymbol: 'favicon-light',
    stylesheet: '/assets/themes/light/theme.css',
    heatmap: heatmap([34, 44, 59], [247, 245, 239], [215, 230, 238], [141, 182, 225], [66, 121, 194], [49, 87, 183], [25, 47, 104]),
  }),
  Object.freeze({
    id: 'forest',
    label: '森屿',
    tagline: '松绿 · 色带 · 书房',
    scheme: 'light',
    faviconSymbol: 'favicon-forest',
    stylesheet: '/assets/themes/forest/theme.css',
    heatmap: heatmap([29, 51, 42], [246, 247, 237], [220, 232, 203], [175, 204, 156], [107, 158, 118], [54, 116, 91], [22, 76, 58]),
  }),
  ...showcases(heatmap),
]);

export const THEME_BY_ID = Object.freeze(
  Object.fromEntries(THEMES.map((theme) => [theme.id, theme])),
);

export function hasTheme(id) {
  return Boolean(id) && Object.hasOwn(THEME_BY_ID, id);
}

export function getTheme(id) {
  return hasTheme(id) ? THEME_BY_ID[id] : THEME_BY_ID[DEFAULT_THEME_ID];
}

export function themeScheme(id) {
  return getTheme(id).scheme;
}
