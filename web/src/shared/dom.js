/* Shared DOM construction and lookup helpers. */
export const el = (id, root = document) => (
  root === document ? document.getElementById(id) : root.querySelector('#' + CSS.escape(id))
);

export function setText(id, text, root = document) {
  const target = el(id, root);
  if (target) target.textContent = text;
}

export function node(tag, text, className = '') {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

export function svgNode(tag, attrs = {}, text) {
  const element = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [key, value] of Object.entries(attrs)) {
    element.setAttribute(key, String(value));
  }
  if (text !== undefined) element.textContent = text;
  return element;
}
