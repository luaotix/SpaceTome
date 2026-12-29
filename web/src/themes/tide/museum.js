import { currentSnapshot } from '../../core/store.ts';
import { EVENTS, on } from '../../shared/events.js';
import { initDatePickers, setDateInput, validDate, todayLocal, formatDate } from '../../shared/dates.js';
import { KEYS, readSessionJson, writeSessionJson } from '../../shared/storage.js';
import { activeLayout, selectLayout, syncLayoutChoices } from '../../keyboard/keyboard-heatmap-view.js';
import { exhibition, label } from './model.js';
import { room, level, safe, spots } from './floor.js';
import { controls, rotate } from './controls.js';
import { markup, rooms, icon } from './visitor-view.js';

const clamp = (i, n) => Number.isSafeInteger(i) && i >= 0 && i < n ? i : 0;
const byId = id => document.getElementById('tide-' + id);
const dateOf = visit => validDate(visit?.day) ? visit.day : null;
const related = {
  home: [['home-overview', '成就手记']],
  keyboard: [['keyboard-mouse-buttons', '鼠标统计'], ['keyboard-apps', '应用统计']],
  text: [['text-words', '当天词云'], ['text-efficiency', '输入效率']]
};

export function createExhibit() {
  const root = document.documentElement, gallery = document.getElementById('tide');
  gallery.innerHTML = markup;
  gallery.setAttribute('aria-labelledby', 'tide-title');
  const back = byId('return'), canvas = byId('canvas'), guide = byId('guide'), card = byId('card');
  const date = byId('date'), piece = byId('piece'), layout = byId('layout'), still = byId('still');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const selection = { home: 0, keyboard: 0, space: 0, text: 12, writing: 6 };
  let page = 'home', pose = spots.home, day, visit, destination, walking = false;
  let enabled = false, visible = true, scene = null, loading = false, failed = false;
  let frame = 0, last = 0, time = 0, lastSave = 0, lastPick = 0, changed = false;
  let snapshot, model, markedAction, markedKey, markedHour, toast, journalObserver;
  const active = () => enabled && !gallery.hidden;
  const live = () => active() && visible && !document.hidden;
  const viewing = () => root.hasAttribute('data-tide-pure');
  const hideNote = () => { clearTimeout(toast); byId('note').hidden = true; };

  back.innerHTML = icon('back') + '返回美术馆';
  initDatePickers(gallery);

  // The history entry describes this exact view. The session copy is used only
  // to return from a detail page or while opening a new entry without a pose.
  function remember() {
    if (!active()) return;
    visit = { page, pose, day, layoutId: activeLayout(document), selection: { ...selection }, markedAction, markedKey, markedHour };
    writeSessionJson(KEYS.tideVisit, visit);
    if (location.hash === '#' + page + '-exhibit' && root.dataset.theme === 'tide') {
      try { history.replaceState({ ...history.state, tideVisit: visit }, ''); } catch {}
    }
    lastSave = performance.now();
    changed = false;
  }

  function restore(target, saved) {
    page = target;
    pose = saved?.page === page && safe(saved.pose) && room(saved.pose) === page ? saved.pose : spots[page];
    day = dateOf(saved);
    markedAction = saved?.markedAction;
    markedKey = saved?.markedKey;
    markedHour = saved?.markedHour;
    selection.space = clamp(saved?.selection?.space, 10000);
    selection.text = markedHour ? clamp(saved?.selection?.text, 24) : 12;
    selection.keyboard = clamp(saved?.selection?.keyboard, 108);
    selection.writing = Number.isInteger(saved?.selection?.writing) ? clamp(saved.selection.writing, 7) : 6;
  }

  function request(section, selected = null, replace = false) {
    const detail = { section, day: selected, replace };
    const event = new CustomEvent(EVENTS.NAVIGATE, { cancelable: true, detail });
    if (document.dispatchEvent(event)) {
      history[replace ? 'replaceState' : 'pushState'](selected ? { observationDay: selected } : null, '', '#' + section);
      startAtLocation();
    }
  }

  function note(message) {
    hideNote();
    byId('note').textContent = message;
    byId('note').hidden = false;
    toast = setTimeout(hideNote, 2900);
  }

  function pure(value) {
    root.toggleAttribute('data-tide-pure', value);
    if (value) {
      closeCard();
      input.focus();
      note('按 H 或 Esc 恢复界面，也可轻点画面');
    } else hideNote();
    wake();
  }

  function toggleMap() {
    if (guide.open) { guide.close(); return; }
    input.release();
    pure(false);
    closeCard();
    const height = level(pose);
    byId('marker').setAttribute('transform', 'translate(' + pose.x * 10 + ' ' + pose.z * 10 + ') rotate(' + -pose.yaw * 180 / Math.PI + ')');
    byId('here').textContent = '当前位置 · ' + (height === 0 ? rooms[page][4] : height < 7.6 ? '坡道' : pose.z < -16 ? '观海露台' : '高处回廊');
    for (const button of guide.querySelectorAll('[data-spot]')) {
      const target = button.dataset.spot;
      button.disabled = failed && !rooms[target];
      if (target === page && height === 0 || target === (pose.z < -16 ? 'terrace' : 'bridge') && height >= 7.6)
        button.setAttribute('aria-current', 'location');
      else button.removeAttribute('aria-current');
    }
    guide.showModal();
  }

  function jump(target) {
    guide.close();
    const next = rooms[target] ? target : 'home';
    remember();
    destination = { ...visit, page: next, pose: spots[target] };
    request(next + '-exhibit');
  }

  function fillCard() {
    const info = label(model, page, selection[page]);
    byId('metric').textContent = info.title;
    byId('value').textContent = info.value;
    byId('caption').textContent = info.note;
    byId('rows').replaceChildren(...info.rows.flatMap(([key, value]) => {
      const dt = document.createElement('dt'), dd = document.createElement('dd');
      dt.textContent = key;
      dd.textContent = value;
      return [dt, dd];
    }));
    layout.hidden = page !== 'keyboard';
    syncLayoutChoices(layout, model.layoutId);
    piece.selectedIndex = selection[page];
    byId('pieces').hidden = info.count <= 1;
    byId('day').textContent = page === 'writing' ? '截至 ' + formatDate(model.date) : formatDate(model.date);
  }

  function options() {
    const items = { keyboard: model.keys, space: model.actions, text: model.hours, writing: model.week }[page];
    piece.replaceChildren(...(items || []).map((item, i) => new Option(item.name, i)));
    fillCard();
  }

  function refresh() {
    if (!active()) return;
    date.max = snapshot?.today || todayLocal();
    if (day && day > date.max) day = null;
    setDateInput(date, day || date.max);
    model = exhibition(snapshot, date.value, activeLayout(document));
    if (!markedHour && Number.isInteger(model.peak)) selection.text = clamp(model.peak, 24);
    const key = model.keys.findIndex(item => item.id === markedKey);
    selection.keyboard = key >= 0 ? key : model.keys.reduce((best, item, i) => item.value > model.keys[best].value ? i : best, 0);
    selection.space = clamp(model.actions.findIndex(item => item.id === markedAction), model.actions.length);
    options();
    wake();
  }

  function choose(index) {
    const count = label(model, page, selection[page]).count;
    selection[page] = clamp(index, count);
    if (page === 'keyboard') markedKey = model.keys[selection.keyboard].id;
    if (page === 'space') markedAction = model.actions[selection.space].id;
    if (page === 'text') markedHour = true;
    fillCard();
    remember();
    wake();
  }

  function closeCard() {
    card.hidden = true;
    byId('label').setAttribute('aria-expanded', 'false');
  }
  function openCard() {
    input.release();
    hideNote();
    byId('prompt').hidden = true;
    card.hidden = false;
    byId('label').setAttribute('aria-expanded', 'true');
    card.querySelector('.t-close').focus({ preventScroll: true });
  }

  function inspect(x, y, explicit = false) {
    if (viewing()) { pure(false); return; }
    if (!card.hidden && explicit) { closeCard(); input.focus(); return; }
    const hit = scene?.pick(x, y);
    if (hit?.page === page) choose(hit.index);
    else if (!explicit) {
      if (!card.hidden) closeCard();
      else if (hit && rooms[hit.page]) note('走进' + rooms[hit.page][4] + '即可查看');
      return;
    }
    openCard();
  }

  function showDetail(section, journal = false) {
    const info = label(model, page, selection[page]);
    remember();
    request(section, info.day);
    if (!journal) return;
    // The score view can still be loading. Only open a journal dated to this
    // visit, and retire the observer if the user leaves before it arrives.
    const open = () => {
      if (!enabled || location.hash !== '#home-overview') return true;
      const button = document.getElementById('fs-achievement-action');
      if (!button || document.getElementById('fs-journal-date')?.textContent !== '截至 ' + formatDate(info.day)) return false;
      button.click();
      return true;
    };
    if (!open()) {
      const observer = new MutationObserver(() => { if (open()) observer.disconnect(); });
      observer.observe(document.getElementById('home-overview'), { childList: true, subtree: true });
      journalObserver = observer;
      setTimeout(() => observer.disconnect(), 5000);
    }
  }

  function describe() {
    const [no, title, story, section, roomName] = rooms[page];
    gallery.dataset.room = page;
    byId('no').textContent = no;
    byId('title').textContent = byId('work').textContent = title;
    byId('story').textContent = story;
    byId('room').textContent = no + '　' + roomName;
    byId('detail').href = byId('open').href = '#' + section;
    byId('open').textContent = page === 'writing' ? '查看或补记当天写作' : '查看完整明细';
    byId('open').insertAdjacentHTML('beforeend', icon('open'));
    byId('related').replaceChildren(...(related[page] || []).map(([section, name]) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = name;
      button.addEventListener('click', () => showDetail(section, name === '成就手记'));
      return button;
    }));
    if (!scene) still.src = '/assets/themes/tide/art/' + page + '.webp';
    byId('prompt').hidden = true;
  }

  function stop() {
    cancelAnimationFrame(frame);
    frame = last = 0;
  }
  function wake() {
    if (live() && !frame && !failed) frame = requestAnimationFrame(draw);
  }
  function fallback(error) {
    stop();
    input.release();
    failed = true;
    scene?.dispose();
    scene = null;
    gallery.dataset.render = 'fallback';
    describe();
    console.warn('美术馆已切换至静态参观', error);
  }
  async function load() {
    loading = true;
    try {
      const { createScene } = await import('./scene.js');
      if (!live()) return;
      scene = createScene(canvas);
      wake();
    } catch (error) {
      if (enabled) fallback(error);
    } finally { loading = false; }
  }

  let previous;
  function draw(now) {
    frame = 0;
    if (!live() || failed) return;
    if (!scene) { if (!loading) load(); return; }
    const dt = last ? Math.min(.10, Math.max(0, now - last) / 1000) : 1 / 60;
    const next = input.step(pose, dt);
    if (next !== pose) {
      pose = next;
      changed = true;
      if (room(pose) !== page) {
        walking = true;
        try { request(room(pose) + '-exhibit', null, true); } finally { walking = false; }
      }
    }
    if (!reduced.matches) time += dt;
    last = now;
    const moving = previous !== pose;
    try {
      scene.render(pose, model, selection, time, moving);
      previous = next;
      if (gallery.dataset.render !== 'live') gallery.dataset.render = 'live';
      if (now - lastPick > 175 || reduced.matches) {
        lastPick = now;
        const prompt = byId('prompt');
        const hit = !viewing() && card.hidden && !guide.open && (input.locked() || moving) && scene.pick(.5, .5);
        prompt.hidden = !hit || hit.page !== page;
        if (!prompt.hidden) prompt.textContent = 'E　' + label(model, page, hit.index).title + '　·　查看展签';
      }
    } catch (error) { fallback(error); return; }
    if (changed && now - lastSave >= 320) remember();
    if (!reduced.matches || changed || moving) wake();
  }

  const input = controls(canvas, byId('stick'), {
    active, wake,
    canWalk: () => card.hidden && active() && !failed,
    lockError: () => note('未能锁定鼠标，按住画面拖动即可环视'),
    lockChange(value) {
      gallery.toggleAttribute('data-locked', value);
      if (!value) byId('prompt').hidden = true;
      wake();
    },
    escape() {
      input.release();
      closeCard();
      pure(false);
      input.focus();
    },
    turn(yaw, pitch) {
      if (!card.hidden || failed) return;
      pose = rotate(pose, yaw, pitch);
      changed = true;
      wake();
    },
    inspect,
    shortcut(code) {
      if (code === 'KeyM') toggleMap();
      if (code === 'KeyE') inspect(.5, .5, true);
      if (code === 'KeyH') pure(!viewing());
    }
  });

  function suspend() {
    input.release();
    closeCard();
    guide.close();
    pure(false);
    stop();
  }

  function route({ page: target, exhibit }) {
    if (!enabled || (exhibit && !rooms[target])) return;
    journalObserver?.disconnect();
    if (!exhibit) {
      if (active()) remember();
      gallery.hidden = true;
      suspend();
      back.href = '#' + (visit?.page || (rooms[target] ? target : 'home')) + '-exhibit';
      back.hidden = false;
      root.dataset.exhibitView = 'detail';
      return;
    }
    if (walking) {
      page = target;
      describe();
      options();
      remember();
      return;
    }
    const previousVisit = history.state?.tideVisit;
    const saved = destination || previousVisit || visit;
    destination = null;
    suspend();
    restore(target, saved);
    back.hidden = true;
    gallery.hidden = false;
    root.dataset.exhibitView = 'art';
    snapshot = currentSnapshot();
    describe();
    refresh();
    remember();
  }

  function startAtLocation() {
    const hash = location.hash.slice(1), anchor = document.getElementById(hash);
    const target = anchor?.dataset.exhibitPage || anchor?.closest('[role="tabpanel"]')?.id.slice(6) || root.dataset.activeTab || 'home';
    route({ page: target, exhibit: !hash || !!anchor?.dataset.exhibitPage });
  }

  on(EVENTS.ROUTE_CHANGE, event => route(event.detail));
  on(EVENTS.SOURCE_UPDATED, event => { if (active()) { snapshot = event.detail; refresh(); } });
  on(EVENTS.LAYOUT_CHANGE, () => {
    if (active()) { refresh(); remember(); }
  });
  date.addEventListener('change', () => {
    if (!validDate(date.value) || date.value > date.max) return;
    day = date.value === date.max ? null : date.value;
    refresh();
    remember();
  });
  layout.addEventListener('change', () => selectLayout(document, layout.value));
  piece.addEventListener('change', () => choose(piece.selectedIndex));
  byId('pieces').querySelectorAll('button').forEach((button, index) => button.addEventListener('click', () => {
    const n = piece.options.length;
    if (n) choose((selection[page] + n + (index ? 1 : -1)) % n);
  }));
  guide.addEventListener('click', e => {
    const target = e.target.closest('[data-spot]');
    if (target) jump(target.dataset.spot);
    else if (e.target.closest('.t-close')) guide.close();
    else if (e.target === guide) {
      const box = guide.getBoundingClientRect();
      if (e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom) guide.close();
    }
  });
  guide.addEventListener('keydown', e => {
    if (e.code === 'KeyM' && !e.repeat) { e.preventDefault(); guide.close(); }
  });
  byId('map').addEventListener('click', toggleMap);
  byId('view').addEventListener('click', () => pure(true));
  byId('walk').addEventListener('click', input.lock);
  byId('label').addEventListener('click', () => card.hidden ? openCard() : closeCard());
  card.querySelector('.t-close').addEventListener('click', () => { closeCard(); input.focus(); });
  for (const id of ['open', 'detail']) byId(id).addEventListener('click', e => {
    e.preventDefault();
    showDetail(rooms[page][3]);
  });
  back.addEventListener('click', e => {
    e.preventDefault();
    destination = visit;
    request(back.hash.slice(1));
  });
  canvas.addEventListener('webglcontextlost', e => {
    e.preventDefault();
    if (enabled) fallback('WebGL 上下文丢失');
  });
  new ResizeObserver(wake).observe(gallery);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    if (visible) wake(); else stop();
  }).observe(gallery);
  reduced.addEventListener('change', wake);
  document.addEventListener('visibilitychange', () => {
    if (!active()) return;
    if (document.hidden) { remember(); stop(); input.release(); }
    else wake();
  });
  window.addEventListener('pagehide', e => {
    remember();
    stop();
    if (!e.persisted) { scene?.dispose(); scene = null; }
  });
  window.addEventListener('pageshow', wake);

  return {
    enter() {
      const firstLoad = !visit;
      enabled = true;
      failed = false;
      gallery.dataset.render = 'loading';
      visit = readSessionJson(KEYS.tideVisit);
      if (firstLoad && visit?.layoutId) selectLayout(document, visit.layoutId);
      startAtLocation();
    },
    leave() {
      remember();
      enabled = false;
      suspend();
      journalObserver?.disconnect();
      scene?.dispose();
      scene = null;
      gallery.hidden = back.hidden = true;
      delete root.dataset.exhibitView;
    }
  };
}
