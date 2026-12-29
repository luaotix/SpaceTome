/* Icons are local cached PNGs in the same snapshot; no remote image URLs. */
let cache = {};
const valid = (value) => typeof value === 'string'
  && value.length < 87500
  && /^data:image\/png;base64,iVBORw0KGgo[A-Za-z0-9+/=]+$/.test(value);

export function updateAppIcons(value) {
  cache = value && typeof value === 'object' ? value : {};
}

export function getAppIcons() {
  return cache;
}

export function createAppIcon(app, large = false) {
  const box = document.createElement('span');
  box.className = 'app-icon' + (large ? ' app-icon-large' : '');
  box.setAttribute('aria-hidden', 'true');
  const text = String(app?.displayName || app?.appName || '?').trim();
  const letters = Array.from(text);
  const initial = letters[0] || '?';
  const fallback = document.createElement('span');
  fallback.className = 'app-icon-letter';
  fallback.textContent = /[\u3400-\u9fff]/.test(initial)
    ? letters.slice(0, 2).join('')
    : initial.toLocaleUpperCase();
  box.append(fallback);
  const entry = cache[String(app?.id || app?.appName || '').trim().toLowerCase()];
  if (valid(entry?.dataUri)) {
    const image = document.createElement('img');
    image.width = 48;
    image.height = 48;
    image.alt = '';
    image.decoding = 'async';
    image.addEventListener('load', () => box.classList.add('app-icon-ready'), { once: true });
    image.addEventListener('error', () => image.remove(), { once: true });
    image.src = entry.dataUri;
    box.append(image);
  }
  return box;
}
