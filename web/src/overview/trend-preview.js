/* Paint the saved series before the interactive chart takes over. */
export function renderTrendPreview(canvas, series) {
  const svgElement = (tag, attrs) => {
    const element = canvas.ownerDocument.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [name, value] of Object.entries(attrs)) element.setAttribute(name, value);
    return element;
  };
  const svg = svgElement('svg', {
    class: 'ov-trend-preview', viewBox: '0 0 360 140', preserveAspectRatio: 'none',
    role: 'img', 'aria-label': canvas.getAttribute('aria-label')
  });
  const known = series.filter(point => Number.isFinite(point.value));
  const peak = Math.max(1, ...known.map(point => point.value));
  const path = [];
  let connected = false;
  for (const [index, point] of series.entries()) {
    if (!Number.isFinite(point.value)) {
      connected = false;
      continue;
    }
    const x = 10 + 340 * index / Math.max(1, series.length - 1);
    const y = 118 - 105 * point.value / peak;
    path.push((connected ? 'L' : 'M') + x + ' ' + y);
    connected = true;
    const dot = svgElement('circle', { cx: x, cy: y, r: 3, fill: 'currentColor' });
    const title = svgElement('title', {});
    title.textContent = point.date + ' · ' + point.value.toLocaleString('zh-CN');
    dot.append(title);
    svg.append(dot);
  }
  svg.prepend(svgElement('path', { d: 'M10 118H350 M10 65H350 M10 13H350', opacity: '.15', stroke: 'currentColor' }));
  svg.append(svgElement('path', { d: path.join(' '), fill: 'none', stroke: 'currentColor', 'stroke-width': 2 }));
  for (const [point, x, anchor] of [[series[0], 10, 'start'], [series.at(-1), 350, 'end']]) {
    if (!point) continue;
    const label = svgElement('text', { x, y: 137, 'text-anchor': anchor, fill: 'currentColor', 'font-size': 12 });
    label.textContent = Number(point.date.slice(5, 7)) + '月' + Number(point.date.slice(8)) + '日';
    svg.append(label);
  }
  canvas.parentElement.querySelector('.ov-trend-preview')?.remove();
  canvas.before(svg);
}
