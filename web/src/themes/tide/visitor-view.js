/* Only static labels and museum artwork enter this template.
 * All imported readings, action names and dates use textContent. */
export const rooms = {
  home:    ['01', '洄游', '沿水庭绕行，看一头鲸散作鱼群。', 'home-overview', '中央水庭'],
  keyboard:['02', '潮间带', '晶石的起伏，记录指尖落下的位置。', 'keyboard-heatmap', '键盘厅'],
  space:   ['03', '合流', '循着两色织带，追溯左右手的交会。', 'space-actions', '快捷厅'],
  text:    ['04', '昼夜潮汐', '沿着光幕走过一天的二十四个小时。', 'text-rhythm', '文字厅'],
  writing: ['05', '七日风帆', '风吹起的每一面帆，都藏着一天的字。', 'writing-history', '写作厅']
};

const glyphs = {
  map: 'M3 6l6-3 6 3 6-3v15l-6 3-6-3-6 3Zm6-3v15m6-12v15',
  label: 'M3 5h18v14H3ZM7 9h10M7 13h6',
  open: 'M5 19 19 5M6 5h13v13',
  close: 'M6 6l12 12M18 6 6 18',
  view: 'M3 9V4h6m6 0h6v5M3 15v5h6m6 0h6v-5',
  walk: 'M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0ZM12 6v4',
  back: 'M20 12H4m6-6-6 6 6 6',
  prev: 'm15 5-7 7 7 7',
  next: 'm9 5 7 7-7 7'
};
export const icon = name => '<svg aria-hidden="true" viewBox="0 0 24 24" class="t-icon"><path d="' + glyphs[name] + '"/></svg>';

// The plan uses 10 SVG units per metre. The position marker uses the very
// same coordinate system, even in the passages underneath the two ramps.
const plan = `<dialog id="tide-guide" aria-labelledby="t-guide-title">
  <div class="t-dialog-head">
    <div><small>潮汐美术馆</small><h2 id="t-guide-title">全馆导览</h2></div>
    <button type="button" class="t-close" aria-label="关闭导览图" autofocus>${icon('close')}</button>
  </div>
  <div class="t-plan">
    <svg viewBox="-350 -230 700 460" aria-hidden="true" fill="none">
      <path d="M-350-230H350V230H-350Z" fill="#d3e9e9"/>
      <g stroke="#fff" stroke-width="2" opacity=".8">
        <path d="M-340-212q42-10 84 0t84 0t84 0M112-212q42-10 84 0t84 0t84 0"/>
        <path d="M-336 213q42-10 84 0t84 0M150 213q42-10 84 0t84 0"/>
      </g>
      <g stroke="#758d89" stroke-width="3">
        <path d="M-330-200H330V200H-330Z" fill="#fcfbf5"/>
        <path d="M-143 160V-130H143V160H170V-200H-170V160Z" fill="#e5ddcb" stroke="#b39b73"/>
        <path d="M-330 0h45m70 0h39M330 0h-45m-70 0h-39M-177 165V44m0-51v-97m0-62v-34M177 165V44m0-51v-97m0-62v-34"/>
      </g>
      <ellipse rx="116" ry="75" fill="#b2dbdc" stroke="#77b9bc" stroke-width="2"/>
      <ellipse rx="128" ry="87" stroke="#a1c5c3" stroke-width="2" stroke-dasharray="6 5"/>
      <path d="M-156 143V-108l-8 12m8-12 8 12M156-108v251l-8-12m8 12 8-12M-20 181l20-10 20 10" stroke-width="3" stroke="#916f47"/>
      <path d="M-105-130H105" stroke="#a18c68" stroke-width="2"/>
      <g id="tide-marker">
        <path d="M0 0-16-26A31 31 0 0 1 16-26Z" fill="#068497" fill-opacity=".45"/>
        <circle r="10" fill="#00798c" stroke="#fff" stroke-width="4"/>
      </g>
    </svg>
    ${Object.entries(rooms).map(([key,[no,title,,,room]]) =>
      `<button type="button" data-spot="${key}"><small>${no} · ${room}</small>${title}</button>`).join('')}
    <button type="button" data-spot="bridge">高处回廊</button>
    <button type="button" data-spot="terrace">观海露台</button>
  </div>
  <div class="t-map-note"><span id="tide-here"></span><span>点选地点即可抵达</span></div>
  <p class="t-keys">W A S D 行走　 Shift 加速　 拖动或方向键环视　 E 展签　 H 纯观赏　 Esc 退出</p>
  <p class="t-touch">左下摇杆移动，拖动画面环视，轻点作品查看展签。</p>
</dialog>`;

export const markup = `
  <img id="tide-still" alt="">
  <canvas id="tide-canvas" tabindex="0" aria-label="三维美术馆。W A S D 行走，方向键环视，E 查看展签，M 打开导览图。"></canvas>
  <div id="tide-stick" aria-hidden="true"><i></i></div>
  <div class="t-tools">
    <input type="date" id="tide-date" aria-label="参观日期">
    <button type="button" id="tide-walk" title="鼠标自由环视，Esc 释放鼠标">${icon('walk')}漫游</button>
    <button type="button" id="tide-view" title="纯观赏（H）" aria-label="隐藏界面，进入纯观赏">${icon('view')}</button>
  </div>
  <div class="t-title">
    <div class="t-no"><span id="tide-no"></span><i></i>潮汐美术馆</div>
    <h1 id="tide-title"></h1>
    <p id="tide-story"></p>
  </div>
  <div class="t-nav">
    <p class="t-keys">W A S D 行走　·　拖动环视　·　点击作品</p>
    <p class="t-touch">摇杆行走　·　拖动环视</p>
    <p class="t-static">静态示意　·　当日读数见展签</p>
    <nav aria-label="美术馆操作">
      <button type="button" id="tide-map" aria-haspopup="dialog">${icon('map')}导览图<kbd>M</kbd></button>
      <button type="button" id="tide-label" aria-controls="tide-card" aria-expanded="false">${icon('label')}展签<kbd>E</kbd></button>
      <a id="tide-detail">查看明细${icon('open')}</a>
    </nav>
  </div>
  <div id="tide-aim" aria-hidden="true"></div>
  <div id="tide-prompt" hidden></div>
  <div id="tide-note" role="status" hidden></div>
  <aside id="tide-card" aria-labelledby="tide-work" hidden>
    <div class="t-dialog-head">
      <div><small id="tide-room"></small><h2 id="tide-work"></h2></div>
      <button type="button" class="t-close" aria-label="关闭展签">${icon('close')}</button>
    </div>
    <p id="tide-day"></p>
    <select id="tide-layout" aria-label="键盘配列"><option value="standard108">标准 108 键</option><option value="laptop">通用 84 键</option></select>
    <div id="tide-pieces">
      <button type="button" aria-label="上一件">${icon('prev')}</button>
      <select id="tide-piece" aria-label="展品读数"></select>
      <button type="button" aria-label="下一件">${icon('next')}</button>
    </div>
    <div aria-live="polite" aria-atomic="true">
      <h3 id="tide-metric"></h3>
      <strong id="tide-value"></strong>
      <p id="tide-caption"></p>
    </div>
    <dl id="tide-rows"></dl>
    <div id="tide-related"></div>
    <a id="tide-open"></a>
  </aside>
  ${plan}
`;
