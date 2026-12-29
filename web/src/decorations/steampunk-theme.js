/* Substitute the engraved copper icons while this theme is selected. */
import { EVENTS, on } from '../shared/events.js';

export function initSteampunkTheme() {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  const gear = '<path d="m9 2-.6 2.3-1.6.9-2.3-.6-2 3.4 1.7 1.7v1.8L2.5 13l2 3.4 2.3-.6 1.6.9L9 19h4l.6-2.3 1.6-.9 2.3.6 2-3.4-1.7-1.5V9.7l1.7-1.7-2-3.4-2.3.6-1.6-.9L13 2Z"/>';
  const glyphs = {
    jilu: '<use href="#favicon-steampunk"/>',
    overview: '<circle cx="12" cy="12" r="9"/><path d="M5.5 15.5a7.4 7.4 0 1 1 13 0M12 5v2M6 8l1.5 1M18 8l-1.5 1M4 12h2m12 0h2M12 13l4-5M8 19h8"/><circle cx="12" cy="13" r="1.3" fill="currentColor"/>',
    space: gear + '<circle cx="11" cy="10.5" r="4"/><path d="M8.5 9.5v3h5v-3M6 22h13"/>',
    keyboard: '<path d="M5 11V3h14v8M8 6h8M8 8h6M4 11h16l2 9H2Z"/><path d="M5 14h14M5 17h1m3 0h1m3 0h1m3 0h1M8 20v2h8v-2"/>',
    writing: '<path d="M3 21h18M5 18h8M5 14h4M5 3h7M4 3v18M12 15l1-6 6-7 3 3-7 7Z"/><path d="m12 15-2 3M17 4l3 3M14 11l2 2"/><circle cx="6.5" cy="7" r=".7" fill="currentColor"/>',
    text: '<path d="M7 3h12a3 3 0 0 1 0 6h-2M7 3a3 3 0 0 0-3 3v12m3-15a3 3 0 0 1 3 3H4m13 0v12a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3h12a3 3 0 0 0 3 3M8 10h5m-5 4h5"/>',
    heatmap: '<rect x="3" y="3" width="18" height="18" rx="1"/><path d="M3 9h18M3 15h18M9 3v18m6-18v18M1 6h2m18 0h2M1 18h2m18 0h2"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/>',
    trend: '<path d="M3 2v19h19M6 15l4-5 4 3 6-8"/><circle cx="6" cy="15" r="1.5"/><circle cx="10" cy="10" r="1.5"/><circle cx="14" cy="13" r="1.5"/><circle cx="20" cy="5" r="1.5"/><path d="M7 21v-2m5 2v-2m5 2v-2"/>',
    clock: '<circle cx="12" cy="13" r="8.5"/><circle cx="12" cy="13" r="6.5" stroke-width=".7"/><path d="M9 1h6m-3 0v3m-6 1L4 3m14 2 2-2M12 8v5l3 2"/>',
    refresh: '<path d="M20 8a8 8 0 0 0-14-2L3 9m0-5v5h5M4 16a8 8 0 0 0 14 2l3-3m0 5v-5h-5"/><circle cx="12" cy="12" r="3"/><path d="M12 7v2m0 6v2m-5-5h2m6 0h2"/>',
    combo: '<circle cx="8" cy="8" r="5"/><circle cx="16" cy="16" r="5"/><circle cx="8" cy="8" r="1.5"/><circle cx="16" cy="16" r="1.5"/><path d="M8 1v2M1 8h2m13 13v2m5-7h2M4 2l1 2m15 18-1-2M13 8h3v3M8 13v3h3"/>',
    press: '<path d="M6 3h12v5H6Zm2 5v5m8-5v5M3 13h18v7H3Zm5 3v2h8v-2M5 20v2m14-2v2M4 4H2m20 0h-2"/>',
    efficiency: '<path d="M4 19a10 10 0 1 1 16 0M12 3v3M5 6l2 2m12-2-2 2M2 13h3m14 0h3M12 14l5-5M8 21h8"/><circle cx="12" cy="14" r="2" fill="currentColor" fill-opacity=".2"/>',
    'steam-engine': '<path d="M3 18h18l-3 3H6ZM5 18V9h12v9M8 9V3h3v6m-5 3h9M9 1c-2 0-2 2 0 2m7 6V6h3v7"/><circle cx="9" cy="15" r="1.5"/><circle cx="14" cy="15" r="1.5"/>'
  };
  const sprite = document.querySelector('.icon-sprite defs');
  if (!sprite) return;
  const originals = new Map();
  for (const [name, markup] of Object.entries(glyphs)) {
    const id = 'icon-' + name;
    let symbol = document.getElementById(id);
    if (!symbol) {
      symbol = document.createElementNS('http://www.w3.org/2000/svg', 'symbol');
      symbol.id = id;
      symbol.setAttribute('viewBox', '0 0 24 24');
      sprite.append(symbol);
      symbol.innerHTML = markup;
    }
    originals.set(symbol, symbol.innerHTML);
  }
  const active = () => root.dataset.theme === 'steampunk';
  function syncIcons() {
    for (const [symbol, original] of originals) {
      symbol.innerHTML = active() ? glyphs[symbol.id.slice(5)] : original;
    }
  }
  on(EVENTS.THEME_CHANGE, syncIcons);
  syncIcons();
}
