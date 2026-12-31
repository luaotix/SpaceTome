import { defineConfig } from 'vite';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, statSync, cpSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve, dirname, relative } from 'node:path';
import { stripTypeScriptTypes } from 'node:module';
import { THEMES, DEFAULT_THEME_ID } from './src/themes/registry.js';

const read = file => readFileSync(file, 'utf8');
const edition = 'Desktop';
const themes = THEMES;
const brand = '迹录';
const catalog = JSON.stringify(JSON.parse(read('../crates/core/shortcut-actions.json')).map(({runtime, ...item}) => item)).replaceAll('<', '\\u003c');
const safe = input => JSON.stringify(input).replaceAll('<', '\\u003c');

// Keep one HTML structure for the browser and the no-script renderer. No file or
// directory outside the explicit presentation inputs becomes a public asset.
function shell(entry, out) {
  const prepaint = Object.fromEntries(themes.map(t => [t.id, t.scheme]));
  const exhibits = themes.filter(t => t.exhibit).map(t => t.id);
  let html = read('src/stats-template.html')
    .replace('<html ', '<html data-edition="' + edition + '" ')
    .replaceAll('__BRAND__', brand)
    .replace('__SCHEMES__', safe(prepaint))
    .replace('__EXHIBITS__', safe(exhibits))
    .replace('__DEFAULT_THEME__', safe(DEFAULT_THEME_ID))
    .replace('__KEYSTATS_PANEL__', () => read('src/keystats-panel.html'))
    .replace('__TEXT_PANEL__', () => read('src/text-panel.html'))
    .replace('__WRITING_PANEL__', () => read('src/writing-panel.html'))
    .replace('__CLIPBOARD_PANEL__', () => read('src/clipboard/panel.html'))
    .replace('__SOUND_PANEL__', () => read('src/sound/panel.html'))
    .replace('__MONITOR_PANEL__', () => read('src/monitor/panel.html'))
    .replace('__SHORTCUT_ACTIONS__', () => catalog)
    .replace('__ENTRY__', '/' + entry);

  // Keep the exact ordering of the existing art direction. Combining these
  // files avoids nineteen competing stylesheet requests on a cold start.
  const links = [...html.matchAll(/<link rel="stylesheet" href="\/assets\/([\w./-]+)">/g)];
  const css = links.map(match => read('src/' + match[1])).join('\n');
  const hash = createHash('sha256').update(css).digest('hex').slice(0, 16);
  const stylesheet = 'assets/dashboard-' + hash + '.css';
  writeFileSync(resolve(out, stylesheet), css);
  for (const [index, [tag]] of links.entries()) {
    html = html.replace(tag, index === 0 ? '<link rel="stylesheet" href="/' + stylesheet + '">' : '');
  }
  if (/__[A-Z_]+__/.test(html) || !links.length) throw Error('Unresolved dashboard template');
  return html;
}

// QuickJS loads the same modules as the interactive views. Copy only its import
// graph and strip types at build time. Its executable is never in /assets/.
function renderer(out) {
  const copied = new Set();
  const visit = file => {
    const absolute = resolve(file);
    if (copied.has(absolute)) return;
    copied.add(absolute);
    const name = relative(process.cwd(), absolute);
    if (name.startsWith('..')) throw Error('Unexpected renderer dependency ' + name);
    const dest = resolve(out, name);
    mkdirSync(dirname(dest), {recursive:true});
    const content = read(absolute);
    writeFileSync(dest, name.endsWith('.ts') ? stripTypeScriptTypes(content) : content);
    if (name.endsWith('linkedom.mjs')) return;
    for (const match of content.matchAll(/(?:from\s+|import\(\s*)['"](\.[^'"]+\.(?:ts|js|mjs))['"]/g)) {
      visit(resolve(dirname(absolute), match[1]));
    }
  };
  visit('Render/home.mjs');
  if (statSync('Render/qjs.exe', {throwIfNoEntry:false})?.isFile()) {
    cpSync('Render/qjs.exe', resolve(out, 'Render/qjs.exe'));
  } else {
    console.warn('缺少 web/Render/qjs.exe，test:chrome 需要 QuickJS。请在仓库根目录运行 python -B scripts/runtime_inputs.py --fetch --web-only 后重新构建网页。');
  }
  for (const file of readdirSync('Render').filter(file => file.endsWith('LICENSE.txt'))) {
    cpSync('Render/' + file, resolve(out, 'Render', file));
  }
}

export default defineConfig({
  publicDir: false,
  build: {
    outDir: 'dist/' + edition,
    target: 'es2023',
    rollupOptions: {input:'src/main.ts'},
    chunkSizeWarningLimit: 850
  },
  plugins: [{
    name: 'jilu-shell',
    writeBundle(options, bundle) {
      const out = options.dir;
      const entry = Object.values(bundle).find(asset => asset.type === 'chunk' && asset.isEntry);
      if (!entry || !out) throw Error('Vite entry missing');
      writeFileSync(resolve(out, 'index.html'), shell(entry.fileName, out));
      for (const file of ['chart.umd.min.js','wordcloud2.js', ...readdirSync('src').filter(f => f.includes('LICENSE'))]) {
        cpSync('src/' + file, resolve(out, 'assets', file));
      }
      for (const { id, exhibit } of themes) {
        if (exhibit) cpSync('src/themes/' + id + '/art', resolve(out, 'assets/themes', id, 'art'), {recursive:true});
      }
      renderer(out);
    }
  }]
});
