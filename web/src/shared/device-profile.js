// The source determines the physical interpretation; a different display
// board alone must never change the meaning of F13 or NumEnter.
let ordinary = true, mixed = false;
export const ordinaryKeys = () => ordinary;
export const mixedKeys = () => mixed;
export const defaultLayout = () => ordinary ? 'standard108' : 'custom';
export const layouts = {};

function validKeyboard(board) {
  if (!board || board.format !== 'SpaceKeys.Split.1' || typeof board.name !== 'string' ||
      !Array.isArray(board.keys) || board.keys.length < 20 || board.keys.length > 160 ||
      !Array.isArray(board.notes) || !board.notes.every(pair => Array.isArray(pair) && pair.length === 2)) return false;
  const ids = new Set();
  for (const key of board.keys) {
    if (!key || typeof key.id !== 'string' || typeof key.label !== 'string' || ids.has(key.id) ||
        !/^[!-~]{1,32}$/.test(key.id) || key.id.startsWith('_') || ['constructor','prototype'].includes(key.id) ||
        (key.finger != null && !/^[LR][PRMIT]$/.test(key.finger)) ||
        ![key.x, key.y, key.width, key.height].every(Number.isFinite) ||
        key.x < 0 || key.y < 0 || key.width < 16 || key.height < 16 ||
        key.x + key.width > 2048 || key.y + key.height > 412) return false;
    ids.add(key.id);
  }
  if (!ids.has('Space') || !ids.has('F13')) return false;
  if (board.fittings != null && !['knob','stick','plate'].every(name => {
    const piece = board.fittings[name];
    if (!Array.isArray(piece) || piece.length !== 3 || !piece.every(Number.isFinite)) return false;
    const [x,y,w] = piece;
    return x >= 0 && y >= 0 && w >= 8 && x + w <= 2048 && y + w <= 412;
  })) return false;
  const sources = new Set(), arrows = new Set();
  const media = board.media ?? [];
  return Array.isArray(media) && media.every(pair => {
    if (!Array.isArray(pair) || pair.length !== 2 || !ids.has('Fn2Tap')) return false;
    const [source, arrow] = pair;
    if (!['PlayPause','NextTrack'].includes(source) || !['Left','Right','Up','Down'].includes(arrow)
        || !ids.has(arrow) || sources.has(source) || arrows.has(arrow)) return false;
    sources.add(source);
    arrows.add(arrow);
    return true;
  });
}

// The online service supplies only the allocation, never the change log.
function allocation(data, keys) {
  const target = key => ['BackspaceLeft','BackspaceUpper','BackspaceRightB'].includes(key) && keys.has(key);
  if (!data || !target(data.unassigned) || !Array.isArray(data.weights) ||
      !data.weights.length || data.weights.length > 3 ||
      !data.weights.every(row => Array.isArray(row) && row.length === 2 && target(row[0]) &&
          Number.isInteger(row[1]) && row[1] > 0 && row[1] <= 1000000) ||
      new Set(data.weights.map(row => row[0])).size !== data.weights.length) return;
  const total = data.weights.reduce((n, [, value]) => n + value, 0);
  const former = new Set(Array.isArray(data.formerKeys) ? data.formerKeys.filter(k => !keys.has(k)) : []);
  return { unassigned:data.unassigned, former,
    positions:data.weights.map(([key, units]) => ({key, weight:units / total, units, total})) };
}

export function keyboardLayout(name, keys) {
  const bounds = { width: Math.max(...keys.map(k => k.x + k.width)) + Math.min(...keys.map(k => k.x)), height: 412 };
  return { name, keys, bounds, supportedKeys: new Set(keys.map(k => k.id)) };
}

export function useDeviceProfile(snapshot, doc) {
  const {scope, local, otherThrough} = snapshot.devices || {};
  mixed = !scope && Boolean(otherThrough);
  const profile = snapshot.keyboardProfile;
  // The local layout never describes another computer or a combined history.
  ordinary = mixed || Boolean(scope && scope !== local) || !validKeyboard(profile);
  delete layouts.custom;
  if (!ordinary) {
    const board = keyboardLayout(profile.name, profile.keys);
    layouts.custom = { ...board, profile, allocation:allocation(snapshot.keyboardAllocation, board.supportedKeys) };
  }
  if (!doc?.documentElement) return;
  doc.documentElement.dataset.keyboard = defaultLayout();
  const media = doc.getElementById('fn2-combos-heading');
  if (media) media.textContent = layouts.custom?.profile.media?.length ? 'Fn2 媒体组合' : '媒体按键';
  if (!ordinary) return;
  for (const element of doc.querySelectorAll('[data-ordinary]')) {
    element.textContent = element.getAttribute('data-ordinary');
  }
  const section = doc.getElementById('panel-space');
  if (!section) return;
  const labels = text => text.replaceAll('左右空格', '空格').replaceAll('左空格', '空格')
    .replaceAll('右空格','历史右空格').replaceAll('左侧组合','空格组合').replaceAll('右侧组合','历史右空格组合')
    .replaceAll('左右对比','来源对比').replaceAll('左右次数','两组次数').replaceAll('左右侧合并','两组合并')
    .replaceAll('按左右侧分别计数','按来源分别计数');
  const visit = node => {
    for (const child of node.childNodes) {
      if (child.nodeType === 3) {
        const old = child.textContent;
        const text = labels(old).replace(/^左侧(\s*)$/, '空格$1').replace(/^右侧(\s*)$/, '历史右空格$1');
        if (old !== text) child.textContent = text;
      } else if (child.nodeType === 1 && !child.hasAttribute('data-ordinary')) {
        for (const attr of ['title','aria-label']) {
          if (child.hasAttribute(attr)) child.setAttribute(attr,labels(child.getAttribute(attr)));
        }
        visit(child);
      }
    }
  };
  visit(section);
  const description = section.querySelector('.page-description');
  if (description) description.textContent = mixed ?
    '不同设备的空格合并显示。切换来源可核对各自记录。' :
    '单空格记入空格一栏。右空格仅保留主机历史，F13 至 F15 为普通按键。';
  const search = doc.getElementById('ks-key-search');
  if (search) search.placeholder = '搜索按键，如 Space、Enter';
}
