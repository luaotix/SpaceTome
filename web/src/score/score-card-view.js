/* Both paper themes share one scorecard, journal and set of botanical plates. */
import { el, setText as set, node } from '../shared/dom.js';
import { getTheme } from '../themes/registry.js';
import { finite, number } from '../shared/format.js';
import { formatDate as dateText } from '../shared/dates.js';
import { EVENTS, on } from '../shared/events.js';
import { rules as heatRules, scoreForDisplay as buildScoreReport } from './activity-score-model.js';
import { renderBadge, badgeNameFor } from './score-badges.js';

export function createScoreCardView({ openWritingDay, openKeyboardDay, initialSnapshot = null, initialDate = '', visible = false } = {}) {
  if (typeof document === 'undefined') return { update() {} };
  const root = el('forest-score');
  if (!root) return { update() {} };

  const definitions = [['keys', '键击', '次'], ['writing', '写作', '字'], ['scroll', '滚轮', '刻度']];
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  const finePointer = window.matchMedia('(hover: hover) and (pointer: fine)');
  let snapshot = initialSnapshot, date = initialDate, viewVisible = visible, inViewport = false, signature = '', current = null;
  const slots = new Map();
  let renderedArt;

  root.innerHTML = `
    <div class="fs-main">
      <button type="button" id="fs-badge-action" class="fs-stage" aria-label="轻触徽章">
        <span class="fs-medal-shadow"></span>
        <svg class="fs-sprig" viewBox="0 0 260 240" fill="none" aria-hidden="true">
          <path d="M41 202C37 151 65 100 96 64M204 207c20-40 16-77-4-114"/>
          <path d="M43 177c-26-5-36-22-31-43 21 8 29 21 31 43Zm9-32c-3-24 6-40 28-44-1 24-11 37-28 44Zm15-33c-23-12-29-29-18-47 18 12 24 28 18 47Zm17-28c3-24 14-35 34-33-6 22-17 32-34 33Zm121 101c24-9 31-25 23-41-18 11-25 24-23 41Zm4-37c-4-22-16-33-34-29 8 20 19 29 34 29Z"/>
          <g class="fs-etched" display="none" stroke-width=".9">
            <path d="M42 176Q22 160 15 140M31 166L20 161M31 166L29 154M53 143L77 106M60 132L60 122M60 132L71 124M66 109Q50 88 49 72M56 95L48 87M56 95L57 86M85 83L112 55M95 72L97 63M95 72L105 69M206 184L226 150M213 172L213 164M213 172L223 165M207 146L181 123M198 138L195 129M198 138L189 136"/>
          </g>
        </svg>
        <span class="fs-medal" aria-hidden="true">
          <span class="fs-medal-back"></span><span class="fs-medal-edge"></span>
          <span class="fs-medal-face"><span class="fs-medal-ticks"></span><span class="fs-medal-rule"></span><span id="fs-medal-theme" class="fs-medal-kicker"></span><strong id="fs-badge-grade">—</strong><span class="fs-medal-subtitle">DAILY INDEX</span></span>
          <span id="fs-badge-caption" class="fs-medal-ribbon">待定</span>
        </span>
        <span id="fs-award" class="fs-award" aria-hidden="true"></span>
      </button>
      <div class="fs-content">
        <div class="fs-head">
          <div class="fs-heading-line"><div><p id="fs-score-date" class="fs-date"></p><h2 id="forest-score-title">今日综合指数</h2></div></div>
          <div class="fs-reading" aria-live="polite" aria-atomic="true"><strong id="fs-score-value">—</strong><span class="fs-denominator">分</span><span id="fs-score-accessible" class="fs-sr-only"></span></div>
          <div class="fs-status-line"><span id="fs-score-status" class="fs-status">等待记录</span><span id="fs-score-earned" class="fs-earned"></span><button id="fs-writing-action" class="fs-writing-action" type="button">补记写作 <span aria-hidden="true">↗</span></button></div>
          <button type="button" id="fs-achievement-action" class="fs-achievement" aria-haspopup="dialog" aria-controls="fs-achievements-dialog">
            <span class="fs-achievement-icon" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><path d="M6 3.5h12v17l-6-4-6 4z"/><path d="M9 9.5c3-3.8 5-2.8 6-3.3-.3 3.4-2.5 6.4-5.5 4.7M9 13q1.8-2.9 4.1-4.5"/></svg></span>
            <span class="fs-achievement-copy"><small>成就手记</small><strong id="fs-achievement-highlight"></strong></span><span class="fs-achievement-arrow" aria-hidden="true">↗</span>
          </button>
        </div>
        <div class="fs-breakdown">
          <section id="fs-rhythm" class="fs-rhythm" aria-labelledby="fs-rhythm-title" hidden>
            <div class="fs-panel-heading"><h3 id="fs-rhythm-title">近七日键击</h3><span id="fs-rhythm-reading"></span></div>
            <div class="fs-rhythm-plot">
              <svg viewBox="0 0 700 72" preserveAspectRatio="none" aria-hidden="true">
                <defs><linearGradient id="fs-rhythm-wash" x1="0" y1="0" x2="0" y2="1" gradientUnits="objectBoundingBox"><stop offset="0" stop-color="currentColor" stop-opacity=".22"/><stop offset="1" stop-color="currentColor" stop-opacity=".025"/></linearGradient></defs>
                <path class="fs-rhythm-guide" d="M0 26H700 M0 49H700"/>
                <path class="fs-rhythm-base" d="M0 70H700"/>
                <path id="fs-rhythm-area" fill="url(#fs-rhythm-wash)"/><path id="fs-rhythm-line" class="fs-rhythm-line"/>
              </svg>
              <div id="fs-rhythm-days" class="fs-rhythm-days"></div>
            </div>
          </section>
          <div class="fs-breakdown-caption">当日贡献占比</div>
          <div id="fs-score-band" class="fs-band" role="img" aria-label="原始分的构成"></div>
          <div id="fs-score-components" class="fs-components" aria-label="原始分的键击、写作与滚轮分项"></div>
        </div>
      </div>
    </div>
    <details id="fs-score-details" class="fs-methods">
      <summary><span>评分公式与说明</span><span id="fs-return-hint" class="fs-return-hint" hidden></span><i aria-hidden="true"></i></summary>
      <div class="fs-methods-content">
        <p id="fs-calculation-pending" class="fs-step-description" hidden></p>
        <div id="fs-calculation-steps" class="fs-calculation-steps" hidden>
          <section class="fs-step fs-step-total">
            <div class="fs-step-heading"><h3>综合分</h3><strong id="fs-result-score"></strong></div>
            <div class="fs-equations">
              <p id="fs-equation-score" role="math"></p>
              <p id="fs-equation-excess" role="math" hidden></p>
              <p id="fs-equation-final" role="math" hidden></p>
            </div>
            <p id="fs-description-score" class="fs-step-description"></p>
            <div id="fs-equation-extras" class="fs-equations" hidden>
              <p id="fs-equation-writing" role="math" hidden></p>
              <p id="fs-equation-scroll" role="math" hidden></p>
            </div>
          </section>
          <section class="fs-step">
            <div class="fs-step-heading"><h3>有效键击 K</h3><strong id="fs-result-keys"></strong></div>
            <div class="fs-equations"><p id="fs-equation-keys" role="math"></p></div>
            <p id="fs-description-keys" class="fs-step-description"></p>
            <div id="fs-key-return" class="fs-key-return" hidden>
              <div><small>久未使用</small><strong id="fs-return-name"></strong><p id="fs-return-span"></p></div>
              <div class="fs-return-gain"><span>首次 <b id="fs-return-first"></b></span><span>当日下一次 <b id="fs-return-next"></b></span></div>
            </div>
          </section>
          <section class="fs-step">
            <div class="fs-step-heading"><h3>编辑活动量 M</h3><strong id="fs-result-mix"></strong></div>
            <div id="fs-equation-editing" class="fs-equations" hidden>
              <p id="fs-equation-diversity" role="math"></p>
              <p id="fs-equation-mix" role="math"></p>
            </div>
            <p id="fs-description-mix" class="fs-step-description"></p>
          </section>
          <section class="fs-step">
            <div class="fs-step-heading"><h3>键击基础分 B</h3><strong id="fs-result-base"></strong></div>
            <div class="fs-equations">
              <p id="fs-equation-base" class="fs-equation-label"></p>
              <p id="fs-equation-count-points" role="math"></p>
              <p id="fs-equation-key-points" role="math"></p>
              <p id="fs-equation-edit-points" role="math" hidden></p>
            </div>
            <p id="fs-rule-calibration" class="fs-step-description"></p>
          </section>
        </div>
        <section class="fs-score-rules">
          <h3>计分规则与参数</h3>
          <dl class="fs-rule-list">
            <div><dt>有效键击</dt><dd><span class="fs-rule-math">K = ⌊冷热折算量 × (1 + 组合加成率)⌋</span>每次键击按当时的倍率折算，合计后乘以组合加成系数，最后向下取整。</dd></div>
            <div><dt>日常热度</dt><dd><span class="fs-rule-math">H₇ = Σ(w<sub>d</sub> × 次数<sub>d</sub>) ÷ Σw<sub>d</sub>，w<sub>d</sub> = 2<sup>−(d−1)/3</sup></span>d 从昨日的 1 到七日前的 7，只纳入有明细的日期。当天第 n 次按 H₇ + n − 1 查倍率。没有可用历史时按原次数起步。<ul id="fs-heat-bands" class="fs-heat-bands" aria-label="各热度区间的折算倍率"></ul></dd></div>
            <div><dt>久未使用</dt><dd><span class="fs-rule-math">第 n 次贡献 = max(常规倍率, 热档倍率 × 首次倍率 × 0.8<sup>n−1</sup>)</span><span id="fs-rule-return"></span></dd></div>
            <div><dt>组合加成</dt><dd><span id="fs-rule-matrix" class="fs-rule-math"></span><span id="fs-rule-boost" class="fs-rule-math"></span>uᵢ 是一种组合的折算量，vᵢ 代表其功能方向。反复用同一方向时，加成逐渐放缓。<p id="fs-equation-combo" class="fs-equation-row" role="math" hidden></p></dd></div>
            <div><dt>编辑活动量</dt><dd><span class="fs-rule-math">D = T − Σtᵢ² / T，M = √[D × (1 + 修订次数 + 导航次数)]</span>T 是扣除快捷命令用键后的字母总次数，tᵢ 是每个字母的次数。无字母时 D 取 0。修订计退格和删除，导航计方向键、定位、翻页及移动与选区组合。</dd></div>
            <div><dt>键击基础分</dt><dd><span id="fs-rule-keys" class="fs-rule-math"></span>每项按原精度计算，求和后再向下取整。编辑明细不足时只计 K 项。</dd></div>
            <div><dt>写作分</dt><dd id="fs-rule-writing"></dd></div>
            <div><dt>滚轮分</dt><dd id="fs-rule-scroll"></dd></div>
            <div><dt>综合分</dt><dd><span id="fs-rule-compression" class="fs-rule-math"></span><span id="fs-rule-threshold"></span></dd></div>
            <div><dt>评级与花章</dt><dd id="fs-rule-milestones"></dd></div>
          </dl>
        </section>
      </div>
    </details>
    <dialog id="fs-achievements-dialog" aria-labelledby="fs-journal-title">
      <div class="fs-journal-head"><div class="fs-journal-heading"><p id="fs-journal-date" class="fs-date"></p><h3 id="fs-journal-title">成就手记</h3></div>
        <button type="button" class="fs-journal-close" aria-label="关闭成就手记" autofocus>×</button></div>
      <div class="fs-journal-body">
        <div class="fs-journal-record"><p>个人最高分</p><strong id="fs-journal-best"></strong><span id="fs-journal-best-date"></span></div>
        <h4>花章次数</h4><dl class="fs-journal-ranks"></dl>
        <p id="fs-journal-note"></p>
      </div>
    </dialog>`;

  async function openComponent(id) {
    if (!current) return;
    if (id === 'writing') openWritingDay?.(current.date);
    else if (await openKeyboardDay?.(current.date, 'keyboard-overview') && id === 'scroll') {
      requestAnimationFrame(() => {
        const metric = el('ks-scrollDistance')?.closest('article');
        if (!metric) return;
        metric.tabIndex = -1;
        metric.focus({ preventScroll: true });
        metric.scrollIntoView({ block: 'center', behavior: reduced.matches ? 'instant' : 'smooth' });
      });
    }
  }

  for (const [id, label, unit] of definitions) {
    const segment = node('span', undefined, 'fs-band-segment');
    segment.dataset.scoreSegment = id;
    const steps = node('i');
    segment.append(steps);
    el('fs-score-band').append(segment);
    const button = node('button', undefined, 'fs-component');
    button.type = 'button';
    button.dataset.scoreComponent = id;
    const name = node('span', undefined, 'fs-component-name');
    name.append(node('i'), node('span', label));
    const value = node('strong', '—', 'fs-component-value');
    const share = node('span', undefined, 'fs-component-share');
    name.append(share);
    button.append(name, value);
    button.addEventListener('click', () => openComponent(id));
    el('fs-score-components').append(button);
    slots.set(id, { label, unit, segment, steps, button, value, share });
  }

  function renderBandSegment(slot, id, points, rawScore, caption) {
    const ratio = finite(points) && rawScore > 0 ? points / rawScore : null;
    slot.segment.style.width = (ratio === null ? 0 : ratio * 100) + '%';
    const percent = ratio === null ? '' : ratio > 0 && ratio < .001 ? '＜0.1%' : number(ratio * 100, 1) + '%';
    slot.share.textContent = percent;
    slot.steps.replaceChildren();
    slot.segment.title = slot.label + ' · ' + caption;
    if (!(ratio > 0)) return;

    // Keyboard marks label familiar badge scores along the continuous curve.
    const marks = id === 'keys' ? ['D', 'C', 'B', 'A'].map((rank) => heatRules.gradeFloors[rank])
      : id === 'writing' ? heatRules.writingAnchors.map(([, score]) => score) : [];
    const ends = marks.filter((score) => score > 0 && score < points);
    let start = 0;
    for (const end of [...ends, points]) {
      const step = node('span', undefined, 'fs-band-step'), gain = end - start;
      step.style.flexGrow = String(gain);
      step.title = `${slot.label} · ${number(start)}–${number(end)} 分（本段 ${number(gain)} 分）`;
      slot.steps.append(step);
      start = end;
    }
  }
  el('fs-writing-action').addEventListener('click', () => openComponent('writing'));

  const rhythm = el('fs-rhythm'), rhythmReading = el('fs-rhythm-reading');
  let rhythmRange = '';
  const rhythmMarks = Array.from({ length: 7 }, () => {
    const mark = node('span', undefined, 'fs-rhythm-day');
    mark.tabIndex = 0;
    mark.setAttribute('role', 'img');
    const dot = node('i'), dateLabel = node('small');
    mark.append(dot, dateLabel);
    el('fs-rhythm-days').append(mark);
    const inspect = () => { rhythmReading.textContent = mark.getAttribute('aria-label'); };
    mark.addEventListener('pointerenter', inspect);
    mark.addEventListener('focus', inspect);
    return mark;
  });

  function restoreRhythmReading() {
    const active = rhythmMarks.find(mark => mark === document.activeElement || (finePointer.matches && mark.matches(':hover')));
    rhythmReading.textContent = active?.getAttribute('aria-label') || rhythmRange;
  }
  rhythm.addEventListener('pointerleave', restoreRhythmReading);
  rhythm.addEventListener('focusout', (event) => {
    if (!rhythm.contains(event.relatedTarget)) rhythmReading.textContent = rhythmRange;
  });

  function renderRhythm(history) {
    rhythm.hidden = history?.length !== 7;
    if (rhythm.hidden) return;
    const first = history[0].date, last = history[6].date;
    rhythmRange = dateText(first) + ' — ' + dateText(last);
    const peak = Math.max(1, ...history.map((day) => day.value ?? 0));
    const base = 70, area = [], line = [];
    let run = [];
    function finishRun() {
      if (run.length > 1) {
        const trace = 'M' + run.map(([x, y]) => x + ' ' + y).join(' L');
        line.push(trace);
        area.push(trace + ' V' + base + ' H' + run[0][0] + ' Z');
      }
      run = [];
    }
    history.forEach(({ date: dayDate, value }, index) => {
      const mark = rhythmMarks[index], known = finite(value);
      const y = known ? base - 62 * value / peak : base;
      mark.style.setProperty('--fs-mark-y', (100 * y / 72) + '%');
      mark.dataset.rhythmDate = dayDate;
      mark.dataset.state = known ? (value === 0 ? 'zero' : 'recorded') : 'missing';
      mark.setAttribute('aria-label', dateText(dayDate) + ' · ' + (known ? number(value) + ' 次键击' : '未记录'));
      mark.lastElementChild.textContent = Number(dayDate.slice(8)) + '日';
      if (known) run.push([50 + index * 100, y]);
      else finishRun();
    });
    finishRun();
    el('fs-rhythm-line').setAttribute('d', line.join(' '));
    el('fs-rhythm-area').setAttribute('d', area.join(' '));
    restoreRhythmReading();
  }

  const achievementButton = el('fs-achievement-action'), journal = el('fs-achievements-dialog');
  const rankEntries = new Map();
  for (const rank of Object.keys(heatRules.gradeWords)) {
    const item = node('div'), times = node('dd');
    item.append(node('dt', rank), times);
    journal.querySelector('.fs-journal-ranks').append(item);
    rankEntries.set(rank, times);
  }
  achievementButton.addEventListener('click', () => {
    if (!journal.querySelector('.fs-journal-plate')) {
      for (const [rank, count] of rankEntries) {
        count.previousElementSibling.insertAdjacentHTML('afterbegin', renderBadge(rank, true));
      }
    }
    if (!journal.open) journal.showModal();
  });
  journal.querySelector('.fs-journal-close').addEventListener('click', () => journal.close());
  journal.addEventListener('click', (event) => {
    if (event.target !== journal) return;
    const bounds = journal.getBoundingClientRect();
    if (event.clientX < bounds.left || event.clientX > bounds.right || event.clientY < bounds.top || event.clientY > bounds.bottom) journal.close();
  });

  function renderAchievements(report) {
    const history = report.achievements;
    const best = history?.best, prior = history?.previousBest;
    const ordinal = history?.counts[report.grade];
    let highlight = '尚无评分';
    if (history?.record === 'new') highlight = '刷新个人纪录';
    else if (history?.record === 'tie') highlight = '追平个人纪录';
    else if (ordinal) highlight = ordinal === 1 ? `首次获得 ${report.grade}` : `第 ${number(ordinal)} 次 ${report.grade}`;
    else if (history?.record === 'first') highlight = '首次评分';
    else if (best) highlight = '查看历史纪录';
    set('fs-achievement-highlight', highlight);
    achievementButton.title = '成就手记 · ' + highlight;
    achievementButton.setAttribute('aria-label', '打开成就手记，' + highlight);
    set('fs-journal-date', '截至 ' + dateText(report.date));
    set('fs-journal-best', best ? number(best.score) + ' 分' : '—');
    set('fs-journal-best-date', best ? dateText(best.date) + ' 首次达到' : '暂无已评分日期');
    for (const [rank, entry] of rankEntries) {
      const times = history?.counts[rank] ?? 0;
      entry.textContent = number(times) + ' 次';
      entry.parentElement.classList.toggle('is-current', rank === report.grade);
    }
    const notes = [];
    if (history?.record === 'new') notes.push(`较此前最高分多 ${number(report.score - prior.score)} 分`);
    else if (history?.record === 'tie') notes.push('本日追平个人最高分');
    else if (history?.record === 'first') notes.push('这是首个有评分的日子');
    if (ordinal) notes.push(`本日是第 ${number(ordinal)} 次获得 ${report.grade}`);
    if (history?.countedDays) notes.push(`共 ${number(history.countedDays)} 个评分日，每天只计最终所在档位`);
    set('fs-journal-note', notes.join('。') + (notes.length ? '。' : ''));
  }

  const badge = el('fs-badge-action');
  let bloomTimer = 0;
  function stopBloom() {
    window.clearTimeout(bloomTimer);
    bloomTimer = 0;
    delete badge.dataset.blooming;
  }
  badge.addEventListener('click', () => {
    if (root.hidden || document.hidden) return;
    if (badge.dataset.blooming) {
      stopBloom();
      // Commit the resting pose so a second tap restarts even mid-bloom.
      void badge.offsetWidth;
    }
    badge.dataset.blooming = 'true';
    if (reduced.matches) bloomTimer = window.setTimeout(stopBloom, 450);
  });
  badge.addEventListener('animationend', (event) => {
    if (event.target === badge && event.animationName === 'fs-badge-sway') stopBloom();
  });

  const compression = heatRules.compression;
  set('fs-rule-matrix', `G = I + Σ(uᵢ vᵢ vᵢᵀ) / ${heatRules.comboScale}，L = ln det G`);
  set('fs-rule-boost', `组合加成率 g = ${number(100 * heatRules.comboMaxBoost)}% × (1 − exp(−L / ${heatRules.comboTau}))`);
  set('fs-rule-compression', `x = max(R − ${compression.threshold}, 0)，S = ⌊R − ${compression.limit} × x² / (x² + ${compression.width}²)⌋`);
  set('fs-rule-threshold', `原始分 R 在 ${compression.threshold} 分以内时直接记分。超过后按曲线折算，综合分 S 可继续增长。`);
  for (const [lower, keyWeight, comboWeight] of heatRules.heatBands || []) {
    const band = node('li');
    band.append(node('strong', `热度 ≥ ${number(lower)}`), node('span', `按键 ×${keyWeight} · 组合 ×${comboWeight}`));
    el('fs-heat-bands').append(band);
  }
  if (heatRules.dormancyAnchors) {
    const intervals = heatRules.dormancyAnchors.slice(1).map(([days, ratio]) => `${days} 天 ×${ratio}`).join('、');
    set('fs-rule-return', `首次倍率随连续可确认的未用天数递增，${intervals}（相对同类最热档），中间各天按比例计算。当天每次再用，久未使用的倍率保留 ${number(heatRules.repeatDecay * 100)}%，直到回到日常倍率。满 30 天后，首三次依次为 500、400、320 倍。`);
  }

  function renderKeyReturn(found) {
    el('fs-return-hint').hidden = !found;
    el('fs-key-return').hidden = !found;
    if (!found) return;
    const action = found.kind === 'combo' ? snapshot?.actionLabels?.[found.id] : null;
    const name = found.kind === 'key' ? found.id : action?.key ? `空格＋${action.key}` : action?.label || `组合功能 ${found.id}`;
    set('fs-return-hint', `${name} · 首次 ${number(found.firstRatio, 2)}×`);
    set('fs-return-name', action?.label && action?.key ? `${name} · ${action.label}` : name);
    set('fs-return-span', `${found.dormantDays === 30 ? '至少' : ''}${number(found.dormantDays)} 天未用 · 当日已用 ${number(found.count)} 次 · 倍率相对同类最热档`);
    set('fs-return-first', `${number(found.firstRatio, 2)}×`);
    set('fs-return-next', `${number(found.nextRatio, 2)}×`);
  }

  function mathNode(tag, ...children) {
    const element = document.createElementNS('http://www.w3.org/1998/Math/MathML', tag);
    element.append(...children);
    return element;
  }
  const op = (symbol) => mathNode('mo', symbol);
  const variable = (name) => mathNode('mi', name);
  const group = (...items) => mathNode('mrow', ...items);
  const fraction = (top, bottom) => mathNode('mfrac', top, bottom);
  const power = (base, exponent) => mathNode('msup', base, exponent);
  const floor = (expression) => group(op('⌊'), expression, op('⌋'));

  function numeral(value) {
    // The model supplies exact anchors as decimal strings; preserve every digit.
    const raw = String(value);
    if (raw.includes('e')) {
      const [mantissa, exponent] = raw.split('e');
      return group(numeral(mantissa), op('×'), power(numeral(10), numeral(exponent)));
    }
    const [whole, decimal] = raw.split('.');
    const integer = whole.length <= 10 ? whole.replace(/\B(?=(\d{3})+(?!\d))/g, ',') : whole;
    return mathNode('mn', decimal === undefined ? integer : integer + '.' + decimal);
  }

  function mathTerm(...items) {
    const term = mathNode('math', group(...items));
    term.setAttribute('displaystyle', 'true');
    term.setAttribute('class', 'fs-equation-term');
    return term;
  }

  function mathReading(element) {
    const children = [...element.children].map(mathReading);
    switch (element.localName) {
      case 'mfrac': return `（${children[0]}）除以（${children[1]}）`;
      case 'msqrt': return '平方根（' + children.join(' ') + '）';
      case 'msup': return children[1] === '2' ? children[0] + '的平方' : `${children[0]} 的（${children[1]}）次方`;
      case 'mo': return ({ '⌊': '向下取整（', '⌋': '）', '⌈': '向上取整（', '⌉': '）' })[element.textContent] ?? element.textContent;
      default: return children.length ? children.join(' ') : element.textContent;
    }
  }

  function curveExpression(term) {
    let offset = numeral(term.value);
    if (term.start !== '0') {
      if (String(term.value).length + term.start.length > 22) {
        // Evaluate an exceptionally wide subtraction in exact thousandths.
        // This keeps its fraction together on a narrow screen.
        const [whole, decimal = ''] = term.start.split('.');
        const delta = (BigInt(term.value) - BigInt(whole)) * 1000n - BigInt(decimal.padEnd(3, '0'));
        const tail = String(delta % 1000n).padStart(3, '0').replace(/0+$/, '');
        offset = numeral(String(delta / 1000n) + (tail ? '.' + tail : ''));
      } else {
        offset = group(numeral(term.value), op('−'), numeral(term.start));
        if (term.gain !== 1) offset = group(op('('), offset, op(')'));
      }
    }
    const step = Number(term.span) / term.gain;
    if (Number.isSafeInteger(step)) return floor(fraction(offset, numeral(step)));
    return floor(fraction(group(numeral(term.gain), op('×'), offset), numeral(term.span)));
  }

  function setEquation(id, label, ...terms) {
    const row = el(id);
    row.replaceChildren(...terms.map((items) => mathTerm(...items)));
    row.setAttribute('aria-label', label + '。' + mathReading(row));
  }
  const mathText = (text) => mathNode('mtext', text);

  function renderEquation(report) {
    const { heat, equation, rawScore, baseScore, writingPoints, scrollPoints, score } = report;
    const { value, mix, letterTotal, letterSquares, edits, navigation, tailStep, weight, scale } = equation.keyboard;
    const hasMix = finite(mix);
    const amount = Number(heat.keyUnits.toFixed(3)), factor = Number((1 + heat.comboBoost).toFixed(6));
    const input = heat.comboBoost > 0 ? group(numeral(amount), op('×'), numeral(factor)) : numeral(amount);
    const rounded = amount !== heat.keyUnits || factor !== 1 + heat.comboBoost;
    setEquation('fs-equation-keys', '有效键击',
      [variable('K'), op('='), numeral(value)], [op(rounded ? '≈' : '='), floor(input)]);

    const combo = el('fs-equation-combo');
    combo.hidden = !finite(heat.comboLogDet);
    if (!combo.hidden) {
      const determinant = Number(heat.comboLogDet.toFixed(3)), boost = Number((heat.comboBoost * 100).toFixed(3));
      setEquation('fs-equation-combo', '当日组合加成',
        [variable('L'), op(determinant === heat.comboLogDet ? '=' : '≈'), numeral(determinant)],
        [variable('g'), op(boost / 100 === heat.comboBoost ? '=' : '≈'), numeral(boost), op('%')]);
    }

    el('fs-equation-editing').hidden = !hasMix;
    if (hasMix) {
      const diversity = letterTotal > 0
        ? group(numeral(letterTotal), op('−'), fraction(numeral(letterSquares), numeral(letterTotal)))
        : numeral(0);
      const mixProduct = group(variable('D'), op('×'), op('('), numeral(1), op('+'), numeral(edits), op('+'), numeral(navigation), op(')'));
      const mixRounded = Number(mix.toFixed(3));
      setEquation('fs-equation-diversity', '字母多样量', [variable('D'), op('='), diversity]);
      setEquation('fs-equation-mix', '编辑活动量', [variable('M'), op('='), mathNode('msqrt', mixProduct)],
        [op(mix === mixRounded ? '=' : '≈'), numeral(mixRounded)]);
    }

    const log = (n) => group(variable('b'), variable('ln'), op('('), numeral(1), op('+'), fraction(n, variable('s')), op(')'));
    const points = (id, label, term, amountValue) => {
      const roundedValue = Number(amountValue.toFixed(3));
      setEquation(id, label, [mathText(label + '\u00a0'), op('='), term], [op(amountValue === roundedValue ? '=' : '≈'), numeral(roundedValue)]);
    };
    set('fs-equation-base', `B = ⌊按次数计分 + 键击量加分${hasMix ? ' + 编辑活动加分' : ''}⌋`);
    points('fs-equation-count-points', '按次数计分', fraction(variable('K'), numeral(tailStep)), value / tailStep);
    points('fs-equation-key-points', '键击量加分', log(variable('K')), weight * Math.log1p(value / scale));
    el('fs-equation-edit-points').hidden = !hasMix;
    if (hasMix) points('fs-equation-edit-points', '编辑活动加分', log(variable('M')), weight * Math.log1p(mix / scale));

    const excess = rawScore - compression.threshold;
    const totalLabel = excess > 0 ? group(mathText('原始分\u00a0'), variable('R')) : mathText('综合分');
    const total = [[totalLabel, op('='), mathText('键击\u00a0'), numeral(baseScore)]];
    if (equation.writing) total.push([op('+'), mathText('写作\u00a0'), numeral(writingPoints)]);
    if (equation.scroll) total.push([op('+'), mathText('滚轮\u00a0'), numeral(scrollPoints)]);
    total.push([op('='), numeral(rawScore)]);
    setEquation('fs-equation-score', '当日加总', ...total);

    el('fs-equation-excess').hidden = el('fs-equation-final').hidden = excess <= 0;
    if (excess > 0) {
      setEquation('fs-equation-excess', '超出分数线的部分',
        [variable('x'), op('='), variable('R'), op('−'), numeral(compression.threshold)], [op('='), numeral(excess)]);
      const square = (item) => power(item, numeral(2));
      const delta = fraction(group(numeral(compression.limit), op('×'), square(variable('x'))),
        group(square(variable('x')), op('+'), square(numeral(compression.width))));
      setEquation('fs-equation-final', '高分折算',
        [variable('S'), op('='), floor(group(variable('R'), op('−'), delta))], [op('='), numeral(score)]);
    }

    el('fs-equation-extras').hidden = !equation.writing && !equation.scroll;
    el('fs-equation-writing').hidden = !equation.writing;
    if (equation.writing) {
      const { base } = equation.writing;
      setEquation('fs-equation-writing', '写作分',
        [mathText('写作分'), op('='), ...(base ? [numeral(base)] : [])],
        [...(base ? [op('+')] : []), curveExpression(equation.writing)], [op('='), numeral(writingPoints)]);
    }
    el('fs-equation-scroll').hidden = !equation.scroll;
    if (equation.scroll) {
      setEquation('fs-equation-scroll', '滚轮分',
        [mathText('滚轮分')], [op('='), floor(fraction(numeral(equation.scroll.value), numeral(equation.scroll.step)))],
        [op('='), numeral(scrollPoints)]);
    }
  }

  function gradeExplanation(report) {
    const { grade: rank, score } = report;
    if (!rank) return '已记录的活动量为零，暂不评级。';
    const nextFlower = Object.keys(heatRules.gradeWords).find((key) => heatRules.gradeFloors[key] > heatRules.gradeFloors[rank]);
    if (nextFlower && score >= heatRules.gradeFloors[nextFlower]) {
      return `分数已达到 ${nextFlower} 档，该花章还要求当天写满 ${number(heatRules.gradeWords[nextFlower])} 字。`;
    }
    if (heatRules.gradeWords[rank]) {
      return `当天的得分和字数都达到 ${rank} 的要求（${number(heatRules.gradeFloors[rank])} 分、${number(heatRules.gradeWords[rank])} 字）。`;
    }
    return `${rank} 档从 ${number(heatRules.gradeFloors[rank])} 分起。`;
  }

  function renderCalculation(report, parts, unavailable) {
    const steps = el('fs-calculation-steps'), pending = el('fs-calculation-pending'), combo = el('fs-equation-combo');
    const { heat, equation, score, grade: rank, baseScore, rawScore, writingPoints, scrollPoints } = report;
    const keys = parts.get('keys');
    renderKeyReturn(heat?.highlight);
    steps.hidden = !equation;
    pending.hidden = Boolean(equation);
    if (!equation) {
      combo.hidden = true;
      const known = [];
      if (finite(writingPoints)) known.push(`写作 ${number(writingPoints)} 分`);
      if (finite(scrollPoints)) known.push(`滚轮 ${number(scrollPoints)} 分`);
      const reason = unavailable ? '暂时无法读取当天的评分记录'
        : keys?.missingReason === 'invalid-source' ? '当天的键击记录有待核实' : '当天还没有键击记录';
      pending.textContent = reason + '，暂时无法计算综合分。' + (known.length ? '目前已记录' + known.join('、') + '。' : '');
      return;
    }
    renderEquation(report);

    set('fs-result-score', `${number(score)} 分${rank ? ' · ' + rank + ' 级' : ''}`);
    const scoreNotes = [];
    if (!finite(writingPoints)) scoreNotes.push('写作分待记录');
    if (!finite(scrollPoints)) scoreNotes.push('滚轮分待记录');
    if (rawScore > compression.threshold) scoreNotes.push(`原始分超过 ${compression.threshold} 分，按上式折算`);
    set('fs-description-score', (scoreNotes.length ? scoreNotes.join('，') + '。' : '') + gradeExplanation(report));

    set('fs-result-keys', `${number(heat.effectiveKeys)} 次`);
    const boost = finite(heat.comboLogDet) ? `空格组合加成约 ${number(heat.comboBoost * 100, 3)}%` : '当天没有计入空格组合加成';
    set('fs-description-keys', `实际按键 ${number(keys.value)} 次，冷热折算后约 ${number(heat.keyUnits, 3)} 次，${boost}。按上式取整，得到有效键击。`);

    const { mix, letterTotal, edits, navigation, partial } = equation.keyboard, hasMix = finite(mix);
    set('fs-result-mix', hasMix ? number(mix, 3) : '明细不足');
    const editText = `扣除快捷命令用键后，计入 ${number(letterTotal)} 次字母输入、${number(edits)} 次退格或删除、${number(navigation)} 次导航。字母分布越分散，多样量 D 越大。`;
    set('fs-description-mix', hasMix ? editText + (partial ? '本日只计入可核实的明细。' : '') : '当天的明细不足以辨认编辑活动，键击基础分按有效键击量计算。');
    set('fs-result-base', `${number(baseScore)} 分`);
  }

  {
    set('fs-rule-keys', `B = ⌊K / ${number(heatRules.keyTailStep)} + b[ln(1 + K / s) + ln(1 + M / s)]⌋`);
    set('fs-rule-calibration', `K 和 M 取上面两步的数值。ln 是自然对数，b ≈ ${heatRules.keyWeight.toFixed(5)}，s ≈ ${heatRules.keyScale.toFixed(5)}。按原精度相加，最后向下取整。`);
    el('fs-rule-calibration').title = `b = ${heatRules.keyWeight}，s = ${heatRules.keyScale}`;
    const writingSteps = heatRules.writingAnchors.slice(1).map(([words, points]) => `${number(words)} 字得 ${points} 分`);
    const milestones = Object.entries(heatRules.gradeWords).map(([rank, words]) => `${rank}（${heatRules.gradeFloors[rank]} 分、${number(words)} 字）`);
    set('fs-rule-writing', `从 0 分起，${writingSteps.join('、')}。档间按比例取整，之后每 ${number(heatRules.writingTailStep)} 字再加 1 分。`);
    set('fs-rule-scroll', `横向与纵向滚轮合计，每满 ${number(heatRules.scrollStep)} 刻度加 1 分。`);
    const ordinary = Object.entries(heatRules.gradeFloors).filter(([rank]) => !heatRules.gradeWords[rank]).map(([rank, floorValue]) => `${rank}（${number(floorValue)} 分）`);
    set('fs-rule-milestones', `普通评级的起分依次为 ${ordinary.join('、')}。花章同时看最终分数和当日字数，分别需要 ${milestones.join('、')}。`);
  }

  function render(report, unavailable = false) {
    if (current?.date !== report.date || current?.grade !== report.grade) stopBloom();
    current = report;
    const parts = new Map(report.components.map((item) => [item.id, item]));
    const keys = parts.get('keys'), writing = parts.get('writing');
    const hasWords = finite(writing?.value);
    const scored = finite(report.score), rank = report.grade;
    const art = report.art || 'base';
    if (renderedArt !== art) {
      renderedArt = root.dataset.art = art;
      el('fs-award').innerHTML = renderBadge(art) || '';
    }
    const awardName = badgeNameFor(art) || '';
    badge.title = awardName ? `轻触${awardName}，看花绽放` : '轻触徽章';
    badge.setAttribute('aria-label', [rank && rank + ' 级', badge.title].filter(Boolean).join('，'));
    const waiting = keys?.missingReason === 'invalid-source' ? '键击记录待确认' : '等待键击记录';
    const status = unavailable ? '暂未评分' : !scored ? waiting : !rank ? (report.isToday ? '尚未开始' : '未活动') : report.isToday ? '进行中' : '已评定';
    root.dataset.complete = String(scored);
    root.dataset.grade = rank || 'pending';
    set('forest-score-title', report.isToday ? '今日综合指数' : '当日综合指数');
    set('fs-score-date', dateText(report.date));
    const valueNode = el('fs-score-value'), digits = scored ? String(report.score).length : 1;
    valueNode.textContent = scored ? String(report.score) : '—';
    valueNode.dataset.digits = digits > 6 ? 'huge' : digits > 3 ? 'long' : 'normal';
    valueNode.style.setProperty('--fs-digit-count', String(digits));
    set('fs-badge-grade', rank || '—');
    set('fs-badge-caption', rank ? '综合评级' : scored ? '待启笔' : '待记录');
    set('fs-score-status', status);
    set('fs-score-earned', awardName ? `${rank} · ${awardName}` : '');
    set('fs-score-accessible', rank ? `${rank} 级 ${awardName}` : status);
    el('fs-writing-action').hidden = hasWords || unavailable || writing?.missingReason === 'invalid-source';

    const bandLabels = [];
    const scoreParts = { keys: report.baseScore, writing: report.writingPoints, scroll: report.scrollPoints };
    for (const [id, slot] of slots) {
      const item = parts.get(id), known = finite(item?.value), points = scoreParts[id];
      let caption;
      if (item?.missingReason === 'invalid-source') caption = '记录待确认';
      else if (!known) caption = id === 'writing' ? '补记后可加分' : id === 'keys' ? '暂无键击记录' : '暂无滚轮记录';
      else if (id === 'keys') caption = `基础 ${number(points)} 分`;
      else if (!scored) caption = `${number(points)} 分 · 待键击`;
      else caption = `${id === 'writing' ? '写作' : '滚轮'} +${number(points)} 分`;
      slot.value.textContent = known ? number(item.value, id === 'scroll' ? 20 : 0) + ' ' + slot.unit : caption;
      renderBandSegment(slot, id, points, report.rawScore, caption);
      slot.button.dataset.pending = String(!known);
      slot.button.disabled = unavailable || (id !== 'writing' && !known);
      slot.button.setAttribute('aria-label', [`${slot.label}，${slot.value.textContent}，${caption}`, slot.share.textContent].filter(Boolean).join('，'));
      bandLabels.push(slot.label + ' ' + caption);
    }
    el('fs-score-band').setAttribute('aria-label', '原始分构成，' + bandLabels.join('，'));
    renderRhythm(report.keyHistory);
    renderCalculation(report, parts, unavailable);
    renderAchievements(report);
  }

  function resetTilt() {
    root.style.removeProperty('--fs-tilt-x');
    root.style.removeProperty('--fs-tilt-y');
  }

  function activity() {
    const active = !root.hidden && viewVisible && inViewport && !document.hidden;
    root.dataset.active = String(active);
    if (!active || reduced.matches) resetTilt();
    if (!active) stopBloom();
  }

  function refresh() {
    root.hidden = !(snapshot && viewVisible) || (snapshot.liveSources && !snapshot.sources.keystats);
    if (root.hidden && journal.open) journal.close();
    activity();
    if (root.hidden || document.hidden) return;
    let report, unavailable = false;
    try {
      report = buildScoreReport(snapshot, date);
    } catch {
      unavailable = true;
      report = { date, isToday: date === snapshot.today, components: [], score: null, grade: null };
    }
    const highlight = report.heat?.highlight;
    const action = highlight?.kind === 'combo' ? snapshot.actionLabels?.[highlight.id] : null;
    const next = JSON.stringify([unavailable, report, action]);
    if (next !== signature) {
      signature = next;
      render(report, unavailable);
    }
  }

  root.addEventListener('pointermove', (event) => {
    if (root.dataset.active !== 'true' || reduced.matches || !finePointer.matches || event.pointerType === 'touch') return;
    const bounds = root.getBoundingClientRect();
    const x = Math.max(-.5, Math.min(.5, (event.clientX - bounds.left) / bounds.width - .5));
    const y = Math.max(-.5, Math.min(.5, (event.clientY - bounds.top) / bounds.height - .5));
    root.style.setProperty('--fs-tilt-x', (-y * 8).toFixed(2) + 'deg');
    root.style.setProperty('--fs-tilt-y', (x * 10).toFixed(2) + 'deg');
  }, { passive: true });
  root.addEventListener('pointerleave', resetTilt, { passive: true });
  if (typeof IntersectionObserver === 'function') {
    new IntersectionObserver((entries) => {
      inViewport = entries.some((entry) => entry.isIntersecting);
      activity();
    }, { threshold: 0 }).observe(root);
  } else {
    inViewport = true;
  }
  reduced.addEventListener('change', () => { stopBloom(); activity(); });
  finePointer.addEventListener('change', resetTilt);
  document.addEventListener('visibilitychange', refresh);

  function syncTheme() {
    // The badge may mount before the theme picker has updated its label.
    set('fs-medal-theme', [...getTheme(document.documentElement.dataset.theme).label].join(' '));
    stopBloom();
    resetTilt();
    refresh();
  }
  on(EVENTS.THEME_CHANGE, syncTheme);
  on(EVENTS.TAB_CHANGE, (event) => {
    viewVisible = event.detail === 'home';
    refresh();
  });
  syncTheme();

  return {
    update(value, selected, isVisible) {
      snapshot = value;
      date = selected;
      viewVisible = Boolean(isVisible);
      refresh();
    }
  };
}
