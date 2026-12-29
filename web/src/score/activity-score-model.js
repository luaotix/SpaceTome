import { RollingHeat } from './rolling.ts';
/* Heat-adjusted key volume and observable editing activity supply the keyboard base.
 * Words and scroll ticks add raw points before the high-score curve.
 * Higher grades also require the corresponding confirmed word count. */
import * as DefaultWriting from '../writing/writing-model.js';
import DefaultPositions from '../keyboard/key-positions.js';

const freezePoints = (points) => Object.freeze(points.map(Object.freeze));
const gradeFloors = Object.freeze({ E: 0, D: 30, C: 50, B: 65, A: 90, S: 100, SS: 120, SSS: 150, SSSS: 190 });
export const rules = Object.freeze({
  keyWeight: 4.382631517049714,
  keyScale: 13.718406305421695,
  keyTailStep: 2000,
  writingTailStep: 100,
  scrollStep: 5000,
  writingAnchors: freezePoints([[0, 0], [4800, 30], [6000, 60], [10000, 100]]),
  heatBands: freezePoints([[0, 1.65, 5], [10, 1.30, 3], [50, 1, 1], [200, .90, .50], [1000, .80, .25]]),
  dormancyAnchors: freezePoints([[0, 1], [7, 25], [14, 60], [21, 150], [30, 500]]),
  repeatDecay: .8,
  comboScale: 110,
  comboTau: 4.15,
  comboMaxBoost: .10,
  compression: Object.freeze({ threshold: 120, limit: 60, width: 46 }),
  gradeWords: Object.freeze({ S: 2667, SS: 4800, SSS: 6000, SSSS: 10000 }),
  gradeFloors
});

const gradeOrder = Object.entries(gradeFloors).reverse();
const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
const isCount = (value) => Number.isSafeInteger(value) && value >= 0;
const scrollReading = (value) => Number.isFinite(value) && value >= 0 && value <= Number.MAX_SAFE_INTEGER;

export function validDate(value) {
  if (typeof value !== 'string' || !/^(?!0000)\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const time = new Date(value + 'T12:00:00Z');
  return Number.isFinite(time.getTime()) && time.toISOString().slice(0, 10) === value;
}

export function grade(score, words = null) {
  if (score === null) return null;
  if (!isCount(score)) throw new RangeError('评分必须为非负安全整数');
  if (words !== null && !isCount(words)) throw new RangeError('写作字数必须为非负安全整数');
  return gradeOrder.find(([rank, floor]) => score >= floor && (words ?? 0) >= (rules.gradeWords[rank] ?? 0))[0];
}

// Date serials keep all history windows on calendar days, including gaps.
const serialDate = (date) => Date.parse(date + 'T00:00:00Z') / 86400000;
const recentWeights = Array.from({ length: 7 }, (_, i) => 2 ** (-i / 3));
const maxDormancy = rules.dormancyAnchors.at(-1)[0];

// Writing anchors use exact thousandths.
const curveScale = 1000n;
const navigationKeys = ['Left', 'Right', 'Up', 'Down', 'Home', 'End', 'PageUp', 'PageDown'];
const letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';

const AXES = { navigation: 0, selection: 1, editing: 2, insertion: 3, tools: 4, clipboard: 5, other: 6 };
const DIMENSIONS = AXES.other + 1;

function loadDefaultActions() {
  if (typeof document !== 'undefined') {
    const tag = document.getElementById('shortcut-actions');
    if (tag?.textContent) {
      try {
        return JSON.parse(tag.textContent);
      } catch {
        // Fall through to filesystem fallback when available.
      }
    }
  }
  const fs = globalThis.process?.getBuiltinModule?.('node:fs');
  if (fs) {
    try {
      const url = new URL(/* @vite-ignore */ '../../../crates/core/shortcut-actions.json', import.meta.url);
      return JSON.parse(fs.readFileSync(url, 'utf8'));
    } catch {
      return [];
    }
  }
  return [];
}

// The stable action IDs are defined in shortcut-actions.json. Each direction has
// equal length, including mixed actions. New IDs share one neutral category.
function compileActionProfiles(actionList) {
  const comboProfiles = [];
  const profileIndexByAxesKey = new Map();
  const profileById = new Map();
  const navProfiles = new Set();

  for (const action of Array.isArray(actionList) ? actionList : []) {
    if (!Number.isSafeInteger(action?.id) || action.id <= 0) continue;
    const axisNames = Array.isArray(action.scoreAxes)
      ? action.scoreAxes.filter((name) => Object.hasOwn(AXES, name) && name !== 'other')
      : [];
    const axes = axisNames.length ? axisNames.map((name) => AXES[name]) : [AXES.other];
    const key = axes.join(',');
    let profile = profileIndexByAxesKey.get(key);
    if (profile === undefined) {
      profile = comboProfiles.length;
      profileIndexByAxesKey.set(key, profile);
      comboProfiles.push({ axes });
      // Nav combos exclude ColonQuotes (["navigation", "insertion"]) to preserve parity with cleaned counts.
      if (axisNames.includes('navigation') && !axisNames.includes('insertion')) {
        navProfiles.add(profile);
      }
    }
    profileById.set(String(action.id), profile);
  }
  const otherProfile = comboProfiles.length;
  comboProfiles.push({ axes: [AXES.other] });
  return { comboProfiles, profileById, navProfiles, otherProfile };
}

function writingTerm(words) {
  if (words === null) return null;
  if (!isCount(words)) throw new RangeError('写作字数必须为非负安全整数');
  let [left, lower] = rules.writingAnchors[0];
  for (const [right, upper] of rules.writingAnchors.slice(1)) {
    if (words <= right) {
      return {
        value: words,
        start: BigInt(left) * curveScale,
        span: BigInt(right - left) * curveScale,
        gain: upper - lower,
        base: lower
      };
    }
    left = right;
    lower = upper;
  }
  return {
    value: words,
    start: BigInt(left) * curveScale,
    span: BigInt(rules.writingTailStep) * curveScale,
    gain: 1,
    base: lower
  };
}

function termPoints(term) {
  if (!term) return null;
  const offset = BigInt(term.value) * curveScale - term.start;
  return term.base + Number(offset * BigInt(term.gain) / term.span);
}

export const writingScore = (words) => termPoints(writingTerm(words));

export function createActivityScoreModel({ writing = DefaultWriting, positions = DefaultPositions, actions } = {}) {
  const Writing = writing || DefaultWriting;
  const keyPositions = positions || DefaultPositions;
  const { comboProfiles, profileById, navProfiles, otherProfile } = compileActionProfiles(
    actions === undefined ? loadDefaultActions() : actions
  );

  function keyboardRows(source) {
    const rows = new Map();
    if (source == null) return { rows, reason: 'missing-source' };
    if (!isObject(source) || !Array.isArray(source.days)
      || (source.status !== undefined && !['ok', 'stale', 'error', 'empty'].includes(source.status))) {
      return { rows, reason: 'invalid-source' };
    }
    for (const row of source.days) {
      if (!isObject(row) || !validDate(row.date) || rows.has(row.date)) return { rows: new Map(), reason: 'invalid-source' };
      rows.set(row.date, row);
    }
    return { rows, reason: null };
  }

  // Let A contain I and one row sqrt(u/q) v per direction. Then A^T A = M.
  // Append rows to its triangular QR factor with Givens rotations. Working
  // on A avoids subtracting nearly equal entries of M for large mixed counts.
  function comboLogDet(profileUnits) {
    const upper = Array.from({ length: DIMENSIONS }, (_, i) => {
      const row = new Float64Array(DIMENSIONS);
      row[i] = 1;
      return row;
    });
    for (const [profile, units] of profileUnits.entries()) {
      if (!units) continue;
      const axes = comboProfiles[profile].axes;
      const row = new Float64Array(DIMENSIONS);
      for (const axis of axes) row[axis] = Math.sqrt(units / (rules.comboScale * axes.length));
      for (let i = 0; i < DIMENSIONS; i++) {
        if (!row[i]) continue;
        const diagonal = Math.hypot(upper[i][i], row[i]);
        const cosine = upper[i][i] / diagonal;
        const sine = row[i] / diagonal;
        upper[i][i] = diagonal;
        for (let j = i + 1; j < DIMENSIONS; j++) {
          const previous = upper[i][j];
          upper[i][j] = cosine * previous + sine * row[j];
          row[j] = cosine * row[j] - sine * previous;
        }
      }
    }
    return 2 * upper.reduce((sum, row, i) => sum + Math.log(row[i]), 0);
  }

  function isPartialStart(date, started) {
    return typeof started === 'string' && date === started.slice(0, 10)
      && !/^.{10}[ T]00:00(?::00)?$/.test(started);
  }

  function physicalDetail(row, space) {
    const raw = row.physicalKeyCounts ?? row.keyPressCounts;
    if (!isObject(raw) || !isCount(row.keyPresses)) return null;
    const items = new Map();
    let total = 0;
    for (const [label, quantity] of Object.entries(raw)) {
      if (!label.trim() || !isCount(quantity)) return null;
      if (!quantity) continue;
      const id = row.physicalKeyCounts != null
        ? (keyPositions?.normalizeKey(label) ?? label)
        : keyPositions?.eventKeys(label)[0];
      if (!id || id === 'Key0' || id === 'Key232') continue;
      total += quantity;
      if (total > row.keyPresses) return null;
      items.set(id, (items.get(id) ?? 0) + quantity);
    }
    return {
      items,
      total,
      complete: total === row.keyPresses,
      partialSpaces: row.keyCleaning?.spaceSource === 'ahk' && isPartialStart(row.date, space?.started)
    };
  }

  function comboDetail(row, started) {
    if (!Array.isArray(row.actions)) return null;
    const items = new Map();
    let left = 0, right = 0;
    for (const action of row.actions) {
      if (!isObject(action) || !isCount(action.id) || action.id === 0
        || !isCount(action.left) || !isCount(action.right) || items.has(String(action.id))) {
        return null;
      }
      left += action.left;
      right += action.right;
      if (!isCount(left + right)) return null;
      items.set(String(action.id), action.left + action.right);
    }
    const hasTotals = isCount(row.leftCombo) && isCount(row.rightCombo);
    if ((row.leftCombo != null || row.rightCombo != null)
      && (!hasTotals || row.leftCombo !== left || row.rightCombo !== right)) {
      return null;
    }
    if (!hasTotals && !items.size) return null;
    // The installation day can prove use, but an incomplete day cannot prove absence.
    return { items, triggerLetters: row.triggerLetters, total: left + right, complete: hasTotals && !isPartialStart(row.date, started) };
  }

  // A missing or partially labelled day neither supplies a zero to the seven-day
  // average nor proves an unbroken run of inactivity for any individual key.
  function priorDays(history, day) {
    const recent = [], consecutive = [];
    let weightSum = 0;
    for (let lag = 1; lag <= maxDormancy; lag++) {
      const previous = history.get(day - lag);
      if (previous?.complete) {
        if (lag <= recentWeights.length) {
          const weight = recentWeights[lag - 1];
          recent.push({ detail: previous, weight });
          weightSum += weight;
        }
        if (consecutive.length === lag - 1) consecutive.push(previous);
      }
      if (lag >= recentWeights.length && consecutive.length < lag) break;
    }
    return { recent, weightSum, consecutive };
  }

  function restRatio(days) {
    let start = 0, low = 1;
    for (const [end, high] of rules.dormancyAnchors.slice(1)) {
      if (days <= end) return low + (high - low) * (days - start) / (end - start);
      start = end;
      low = high;
    }
    return low;
  }

  function nearInteger(value) {
    const rounded = Math.round(value);
    return Math.abs(value - rounded) <= Math.min(1e-8, 4 * Number.EPSILON * Math.abs(value)) ? rounded : value;
  }

  function itemUnits(quantity, heat, dormantDays, column) {
    const bands = rules.heatBands, hot = bands.at(-1)[column];
    const cold = restRatio(dormantDays) * hot;
    const rateAt = (index) => {
      const band = bands.findLast(([lower]) => heat + index >= lower);
      return Math.max(band[column], cold * rules.repeatDecay ** index);
    };
    // The exponential can exceed the regular floor for at most 28 presses.
    // Compute that short prefix directly, then sum the remaining heat bands in bulk.
    let index = 0, units = 0;
    while (index < quantity && cold * rules.repeatDecay ** index > hot) {
      units += rateAt(index);
      index++;
    }
    for (let i = 0; i < bands.length && index < quantity; i++) {
      const next = bands[i + 1]?.[0] ?? Infinity;
      const end = Math.min(quantity, Math.ceil(next - heat));
      if (end > index) {
        units += (end - index) * bands[i][column];
        index = end;
      }
    }
    return {
      units,
      firstRatio: nearInteger(rateAt(0) / hot),
      lastRatio: nearInteger(rateAt(quantity - 1) / hot),
      nextRatio: nearInteger(rateAt(quantity) / hot)
    };
  }

  function weightedDetail(detail, history, day, kind) {
    const prior = priorDays(history, day);
    const profileUnits = kind === 'combo' ? new Float64Array(comboProfiles.length) : null;
    let units = 0, highlight = null;
    for (const [id, quantity] of detail.items) {
      if (!quantity) continue;
      // On the initial AHK day the two replacement space streams can start
      // mid-day even when the other physical keys have full KeyStats coverage.
      const isSpace = kind === 'key' && (id === 'Space' || id === 'F13');
      let weighted = 0, weightSum = 0;
      for (const { detail: previous, weight } of prior.recent) {
        if (isSpace && previous.partialSpaces) continue;
        weighted += (previous.items.get(id) ?? 0) * weight;
        weightSum += weight;
      }
      let dormantDays = 0;
      for (const previous of prior.consecutive) {
        if (previous.items.get(id) > 0 || (isSpace && previous.partialSpaces)) break;
        dormantDays++;
      }
      const value = weightSum ? itemUnits(quantity, nearInteger(weighted / weightSum), dormantDays, kind === 'key' ? 1 : 2) : null;
      const amount = value?.units ?? quantity;
      units += amount;
      if (profileUnits) {
        const profile = profileById.get(id) ?? otherProfile;
        profileUnits[profile] += amount;
      }
      if (dormantDays >= 7 && (!highlight || dormantDays > highlight.dormantDays
        || (dormantDays === highlight.dormantDays && id < highlight.id))) {
        highlight = {
          kind,
          id,
          dormantDays,
          count: quantity,
          firstRatio: value.firstRatio,
          lastRatio: value.lastRatio,
          nextRatio: value.nextRatio
        };
      }
    }
    return { units, highlight, logDet: profileUnits ? comboLogDet(profileUnits) : null };
  }

  function editingEvidence(row, keys, actions, labels) {
    const direct = keys ? navigationKeys.reduce((sum, id) => sum + (keys.items.get(id) ?? 0), 0) : null;
    const evidence = {
      mix: null,
      letterTotal: null,
      letterSquares: null,
      edits: keys ? [...keyPositions.backspaceKeys, 'Delete'].reduce((sum, id) => sum + (keys.items.get(id) ?? 0), 0) : null,
      navigation: direct,
      navCombos: null,
      partial: true
    };
    if (!keys || !actions) return evidence;

    // New records store the actual alphabetic keys consumed by each binding.
    // An explicit empty object means no letter was consumed. Old records keep
    // the catalog-based estimate when no observations were supplied.
    const measured = actions.triggerLetters != null;
    const triggers = new Map();
    let navCombos = 0, bindingsKnown = true;
    if (measured) {
      bindingsKnown = isObject(actions.triggerLetters);
      for (const [letter, count] of Object.entries(actions.triggerLetters)) {
        if (!/^[A-Z]$/.test(letter) || !isCount(count)) bindingsKnown = false;
        else triggers.set(letter, count);
      }
    }
    for (const [id, quantity] of actions.items) {
      if (!quantity) continue;
      const profile = profileById.get(id);
      if (navProfiles.has(profile)) navCombos += quantity;
      if (measured) continue;
      const binding = labels?.[id]?.key;
      if (typeof binding !== 'string' || !binding.trim()) {
        bindingsKnown = false;
        continue;
      }
      for (const part of binding.split(/[＋+]/)) {
        const letter = part.trim();
        if (/^[A-Z]$/.test(letter)) triggers.set(letter, (triggers.get(letter) ?? 0) + quantity);
      }
    }
    evidence.navCombos = navCombos;
    // Cleaned days have already removed the simulated navigation outputs.
    // On older days the two observations can overlap.
    const overlap = direct > 0 && navCombos > 0 && row.directVersion !== 1 && row.keyCleaning?.spaceSource !== 'ahk';
    evidence.navigation = overlap ? Math.max(direct, navCombos) : direct + navCombos;
    if (!bindingsKnown || !actions.complete || !isObject(row.keyPressCounts)) return evidence;
    let labelled = 0;
    for (const [label, quantity] of Object.entries(row.keyPressCounts)) {
      if (!label.trim() || !isCount(quantity)) return evidence;
      labelled += quantity;
      if (labelled > row.keyPresses) return evidence;
    }

    // Use the bare event labels: e.g. Ctrl+C and C share a physical key,
    // but only the latter can supply a letter here. Exclude AHK trigger letters too.
    let total = 0, squares = 0n;
    for (const letter of letters) {
      const used = Math.max(0, (row.keyPressCounts[letter] ?? 0) - (triggers.get(letter) ?? 0));
      total += used;
      squares += BigInt(used) ** 2n;
    }
    // Form the numerator exactly so a rare second letter survives even in a
    // very large count. Its ratio is T times the Gini-Simpson diversity.
    const diversity = total ? Number(BigInt(total) ** 2n - squares) / total : 0;
    evidence.letterTotal = total;
    evidence.letterSquares = squares <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(squares) : String(squares);
    evidence.mix = Math.sqrt(diversity * (1 + evidence.edits + evidence.navigation));
    evidence.partial = !keys.complete || labelled !== row.keyPresses || overlap;
    return evidence;
  }

  function weightRow(row, day, keyHistory, comboHistory, labels) {
    if (!isCount(row.keyPresses)) return null;
    const keys = keyHistory.get(day), actions = comboHistory.get(day);
    const key = keys && weightedDetail(keys, keyHistory, day, 'key');
    const combo = actions && weightedDetail(actions, comboHistory, day, 'combo');
    const keyUnits = row.keyPresses - (keys?.total ?? 0) + (key?.units ?? 0);
    const comboUnits = combo?.units ?? null;
    const logDet = combo?.logDet ?? null;
    const comboBoost = keyUnits > 0 && logDet > 0
      ? rules.comboMaxBoost * (-Math.expm1(-logDet / rules.comboTau))
      : 0;
    const effectiveKeys = Math.floor(nearInteger(keyUnits + keyUnits * comboBoost));
    const highlight = (combo?.highlight?.dormantDays ?? 0) > (key?.highlight?.dormantDays ?? 0)
      ? combo.highlight
      : key?.highlight ?? null;
    const keyboard = {
      value: effectiveKeys,
      weight: rules.keyWeight,
      scale: rules.keyScale,
      tailStep: rules.keyTailStep,
      ...editingEvidence(row, keys, actions, labels)
    };
    return { keyUnits, comboUnits, comboLogDet: logDet, comboBoost, effectiveKeys, highlight, keyboard };
  }

  function weightedDays(rows, space, today, labels, index) {
    const shortcuts = keyboardRows(space).rows;
    if (index) {
      return index.heat.update({
        keyboard: rows, shortcuts, today, lookback: maxDormancy,
        context: JSON.stringify([space?.started, labels]),
        physical: row => physicalDetail(row, space),
        combo: row => comboDetail(row, space.started),
        weight: (row, day, keys, actions) => weightRow(row, day, keys, actions, labels),
      });
    }
    // The standalone build also serves as a stateless reference for imports,
    // mutation-friendly callers and parity tests against the incremental path.
    const keyHistory = new Map(), comboHistory = new Map(), result = new Map();
    for (const [date, row] of rows) {
      if (date <= today) keyHistory.set(serialDate(date), physicalDetail(row, space));
    }
    for (const [date, row] of shortcuts) {
      if (date <= today) comboHistory.set(serialDate(date), comboDetail(row, space.started));
    }
    for (const [date, row] of rows) {
      if (date > today) continue;
      const heat = weightRow(row, serialDate(date), keyHistory, comboHistory, labels);
      if (heat) result.set(date, heat);
    }
    return result;
  }

  function keyboardPoints(operands) {
    if (!operands) return null;
    const { value, mix, weight, scale, tailStep } = operands;
    const bonus = weight * (Math.log1p(value / scale) + (mix === null ? 0 : Math.log1p(mix / scale)));
    const remainder = value % tailStep;
    // Split the integral tail before adding the logs to preserve its low digits.
    return (value - remainder) / tailStep + Math.floor(remainder / tailStep + bonus + 1e-9);
  }

  function component(id, unit, value, reason, source, valid = isCount) {
    const missingReason = reason || (value == null ? 'missing-value' : valid(value) ? null : 'invalid-source');
    return { id, unit, value: missingReason ? null : value, missingReason, valueSource: missingReason ? '' : source };
  }

  function writingRows(source) {
    const rows = new Map();
    if (source == null) return { rows, reason: 'missing-source' };
    const data = Writing.normalize(source);
    if (!data.valid) return { rows, reason: 'invalid-source' };
    for (const row of Writing.observedDaysFromNormalized(data)) rows.set(row.date, row);
    return { rows, reason: null };
  }

  function decimalAnchor(thousandths) {
    const whole = thousandths / curveScale;
    const fraction = String(thousandths % curveScale).padStart(3, '0').replace(/0+$/, '');
    return fraction ? `${whole}.${fraction}` : String(whole);
  }

  function equationTerm(term) {
    return term && { ...term, start: decimalAnchor(term.start), span: decimalAnchor(term.span) };
  }

  function compressedScore(rawScore) {
    const { threshold, limit, width } = rules.compression;
    if (rawScore === null || rawScore <= threshold) return rawScore;
    const excess = BigInt(rawScore - threshold), square = excess * excess;
    const denominator = square + BigInt(width) ** 2n;
    // floor(R - fraction) = R - ceil(fraction) for integer raw scores.
    return rawScore - Number((BigInt(limit) * square + denominator - 1n) / denominator);
  }

  function dailyScore(heat, words, scroll, rawKeys, includeEquation = false) {
    const writing = writingTerm(words);
    const baseScore = keyboardPoints(heat?.keyboard), writingPoints = termPoints(writing);
    // A device may contribute fractional standard ticks. Remove the fraction
    // before exact integer division, including near the largest safe reading.
    const scrollPoints = scrollReading(scroll) ? Number(BigInt(Math.floor(scroll)) / BigInt(rules.scrollStep)) : null;
    const bonusPoints = baseScore === null ? null : (writingPoints ?? 0);
    const rawScore = baseScore === null ? null : baseScore + bonusPoints + (scrollPoints ?? 0);
    const score = compressedScore(rawScore);
    const rank = rawKeys === 0 && !(words > 0) && !(scrollReading(scroll) && scroll > 0) ? null : grade(score, words);
    const equation = includeEquation && heat
      ? {
          keyboard: heat.keyboard,
          writing: equationTerm(writing),
          scroll: scrollPoints === null ? null : { value: scroll, step: rules.scrollStep }
        }
      : null;
    return {
      baseScore,
      writingPoints,
      scrollPoints,
      bonusPoints,
      rawScore,
      score,
      grade: rank,
      equation,
      art: rank?.startsWith('S') ? rank : 'base',
      complete: score !== null
    };
  }

  function achievementsThrough(date, selected, keyDays, heatDays, writtenDays, index) {
    const counts = { S: 0, SS: 0, SSS: 0, SSSS: 0 };
    let countedDays = 0, previousBest = null;
    for (const [day, row] of keyDays) {
      if (day >= date || !isCount(row.keyPresses)) continue;
      const heat = heatDays.get(day), words = writtenDays.get(day)?.words ?? null;
      const cached = index?.scores.get(heat);
      let result = cached?.words === words && cached?.scroll === row.scrollDistance ? cached?.result : null;
      if (!result) {
        result = dailyScore(heat, words, row.scrollDistance, row.keyPresses);
        if (index && heat) index.scores.set(heat, { words, scroll: row.scrollDistance, result });
      }
      if (result.grade === null) continue;
      countedDays++;
      if (Object.hasOwn(counts, result.grade)) counts[result.grade]++;
      if (previousBest === null || result.score > previousBest.score
        || (result.score === previousBest.score && day < previousBest.date)) {
        previousBest = { score: result.score, date: day };
      }
    }
    let best = previousBest, record = null;
    if (selected.grade !== null) {
      countedDays++;
      if (Object.hasOwn(counts, selected.grade)) counts[selected.grade]++;
      if (previousBest === null || selected.score > previousBest.score) {
        best = { score: selected.score, date };
        record = previousBest === null ? 'first' : 'new';
      } else if (selected.score === previousBest.score) {
        record = 'tie';
      }
    }
    return { countedDays, counts, best, previousBest, record };
  }

  function compute(snapshot, selectedDate, index) {
    if (!isObject(snapshot) || snapshot.version !== 2 || !isObject(snapshot.sources)) {
      throw new TypeError('需要 version:2 的统一统计快照');
    }
    const today = snapshot.today;
    if (!validDate(today)) throw new RangeError('快照日期无效');
    const date = selectedDate === undefined ? today : selectedDate;
    if (!validDate(date) || date > today) throw new RangeError('只能评分今天或更早的有效日期');

    const keyboard = keyboardRows(snapshot.sources.keystats);
    const heatDays = weightedDays(keyboard.rows, snapshot.sources.space, today, snapshot.actionLabels, index);
    const source = snapshot.sources.writing;
    const written = index?.writing && index.writing.source === source ? index.writing.value : writingRows(source);
    if (index) index.writing = {source, value: written};
    const keyDay = keyboard.rows.get(date);
    const keys = component('keys', '次', keyDay?.keyPresses, keyboard.reason, 'daily');
    const keyHistory = Array.from({ length: 7 }, (_, index) => {
      const day = Writing.shift(date, index - 6);
      const presses = keyboard.rows.get(day)?.keyPresses;
      return { date: day, value: isCount(presses) ? presses : null };
    });
    const scroll = component('scroll', '刻度', keyDay?.scrollDistance, keyboard.reason, 'daily', scrollReading);
    const row = written.rows.get(date);
    const writing = component('writing', '字', row?.words, written.reason, row?.wordSource);
    const heat = heatDays.get(date) ?? null;
    const selected = dailyScore(heat, writing.value, scroll.value, keys.value, true);
    const achievements = achievementsThrough(date, selected, keyboard.rows, heatDays, written.rows, index);
    return { date, today, isToday: date === today, components: [keys, writing, scroll], keyHistory, heat, ...selected, achievements };
  }

  function createIndex() {
    const index = { heat: new RollingHeat(), scores: new WeakMap() };
    return {
      build: (snapshot, date) => compute(snapshot, date, index),
      get recalculated() { return index.heat.recalculated; }
    };
  }

  return Object.freeze({ rules, validDate, grade, writingScore, build: (snapshot, date) => compute(snapshot, date), createIndex });
}

const defaultModel = createActivityScoreModel();
export const build = defaultModel.build;

// The card and the header share a report. A new collection or writing edit
// replaces the snapshot; an icon or sync-indicator update has no score inputs.
let displayedInputs;
const displayedReports = new Map();
const displayIndex = defaultModel.createIndex();
export function scoreForDisplay(snapshot, date = snapshot.today) {
  const inputs = [snapshot.today, snapshot.sources.keystats, snapshot.sources.space, snapshot.sources.writing, snapshot.actionLabels];
  if (!displayedInputs || inputs.some((value, index) => value !== displayedInputs[index])) {
    displayedInputs = inputs;
    displayedReports.clear();
  }
  if (!displayedReports.has(date)) displayedReports.set(date, displayIndex.build(snapshot, date));
  return displayedReports.get(date);
}
export default Object.freeze({ rules, validDate, grade, writingScore, build, createActivityScoreModel });
