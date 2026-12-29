import { currentSnapshot } from '../../core/store.ts';
import { EVENTS, on } from '../../shared/events.js';
import { validDate, todayLocal, setDateInput } from '../../shared/dates.js';
import { KEYS, readSession, writeSession, removeSession } from '../../shared/storage.js';
import { activeLayout, selectLayout, syncLayoutChoices } from '../../keyboard/keyboard-heatmap-view.js';
import { observation, reading, stations } from './observations.js';
import { paintStill, nearestKey } from './instrument-face.js';
import { armillary, armillaryScale, ringPosition } from './armillary-art.js';
import { hourAtLight, stillOpticsScale } from './spectral-light.js';

export function createExhibit() {
  const byId = id => document.getElementById(id);
  const root = document.documentElement, exhibit = byId('observatory'), back = byId('ob-return');
  const surface = byId('ob-stage'), canvas = byId('ob-canvas'), still = byId('ob-still');
  let plate = byId('ob-plate'), cameraChange = 0;
  const slider = byId('ob-control'), dateInput = byId('ob-date'), layouts = byId('ob-layout'), detail = byId('ob-detail');
  const pause = byId('ob-pause'), motion = matchMedia('(prefers-reduced-motion: reduce)');
  const manualSelection = new Set();
  const values = { home: 36, keyboard: 0, space: 0, text: 12, writing: 6 };
  let enabled = false, showing = false, visible = false, page = 'home', data, snapshot;
  let requestedDay = readSession(KEYS.observatoryDay), paused = readSession(KEYS.observatoryPaused) === '1';
  let renderer, loading = false, failed = false, raf = 0, last = 0, elapsed = 0, time = 0, impulse = 0;
  let opening = false, interacted = false, pointer = null, stillDirty = true;
  let plateReady = false;
  const canDraw = () => enabled && showing && visible && !document.hidden;
  const isStill = () => motion.matches || paused || failed;
  const maximum = () => ({ home: 360, keyboard: data?.keys.length - 1 || 0, space: 1, text: 23, writing: 6 })[page];
  const stop = () => { cancelAnimationFrame(raf); raf = 0; last = 0; };
  function updateText() {
    if (!data)
      return;
    const index = values[page], [metric, value, note] = reading(data, index);
    byId('ob-metric').textContent = metric;
    byId('ob-value').textContent = value;
    byId('ob-note').textContent = note;
    if (page === 'home')
      byId('ob-control-label').textContent = '外环 ' + index + '°';
    slider.max = maximum();
    slider.value = index;
    slider.setAttribute('aria-valuetext', page === 'home' ? index + ' 度' : metric + ' ' + value + ' ' + note);
    stillDirty = true;
  }
  function refreshData() {
    if (!enabled || !showing)
      return;
    snapshot = currentSnapshot() || snapshot;
    const today = snapshot?.today || todayLocal();
    const date = validDate(requestedDay) && requestedDay <= today ? requestedDay : today;
    const layoutId = activeLayout(document);
    data = observation(page, snapshot, date, layoutId);
    if (!manualSelection.has(page)) {
      if (page === 'text' && data.peak >= 0)
        values.text = data.peak;
      if (page === 'keyboard' && data.keys.some(key => key.value > 0)) {
        values.keyboard = data.keys.reduce((best, key, i) => key.value > data.keys[best].value ? i : best, 0);
      }
    }
    values[page] = Math.min(maximum(), values[page]);
    dateInput.max = today;
    setDateInput(dateInput, date);
    syncLayoutChoices(layouts, layoutId);
    updateText();
    wake();
  }
  function staticFrame() {
    if (stillDirty && data) {
      paintStill(still, data, values[page]);
      stillDirty = false;
    }
  }
  function draw(now) {
    raf = 0;
    if (!canDraw() || !data || !plateReady)
      return;
    const animated = renderer && !isStill();
    if (animated && last && now - last < 1000 / 30 - 1) {
      raf = requestAnimationFrame(draw);
      return;
    }
    const interval = last ? (now - last) / 1000 : 0;
    const dt = Math.min(interval, .16);
    last = now;
    if (renderer && !failed) {
      if (animated) {
        time += dt;
        elapsed += interval;
      }
      const duration = opening ? 4 : .56;
      const ratio = Math.min(1, elapsed / duration), intro = interacted || !animated ? 1 : ratio * ratio * (3 - 2 * ratio);
      try {
        renderer.render({ data, index: values[page], t: time, dt, elapsed, intro, opening, instant: !animated, interacted, impulse });
        exhibit.dataset.render = animated ? 'live' : 'still';
        canvas.hidden = false;
        still.hidden = true;
        exhibit.style.setProperty('--ob-reveal', String(opening ? intro : .92 + .08 * intro));
      }
      catch (error) {
        unavailable(error);
        return;
      }
      if (animated)
        raf = requestAnimationFrame(draw);
    }
    else if (!isStill()) {
      // The original painting is the loading view; swapping two different models mid-opening reads as a flash.
      canvas.hidden = true;
      still.hidden = true;
      exhibit.dataset.render = 'loading';
      exhibit.style.setProperty('--ob-reveal', opening ? '0' : '1');
    }
    else {
      canvas.hidden = true;
      still.hidden = false;
      exhibit.dataset.render = failed ? 'fallback' : 'still';
      exhibit.style.setProperty('--ob-reveal', '1');
      staticFrame();
    }
  }
  function wake() {
    if (!canDraw()) {
      stop();
      return;
    }
    if (!raf)
      raf = requestAnimationFrame(draw);
    if (!renderer && !loading && !isStill())
      startRenderer();
  }
  async function startRenderer() {
    loading = true;
    try {
      const { createRenderer } = await import('./renderer.js');
      if (!canDraw() || isStill())
        return;
      renderer = createRenderer(canvas);
      last = 0;
      if (opening)
        writeSession(KEYS.observatoryIntro, '1');
    }
    catch (error) {
      unavailable(error);
    }
    finally {
      loading = false;
      if (canDraw() && !raf)
        raf = requestAnimationFrame(draw);
    }
  }
  function unavailable(error) {
    failed = true;
    renderer?.dispose();
    renderer = null;
    stillDirty = true;
    console.warn('观星台使用静态仪器。', error);
    syncMotion();
    wake();
  }
  function syncMotion() {
    pause.textContent = motion.matches || failed ? '静态观赏' : paused ? '继续' : '暂停';
    pause.disabled = motion.matches || failed;
    pause.setAttribute('aria-pressed', String(isStill()));
    exhibit.dataset.still = String(isStill());
    stillDirty = true;
    last = 0;
    wake();
  }
  function visit(next, art) {
    if (!enabled)
      return;
    const changed = next !== page || !showing;
    page = Object.hasOwn(stations, next) ? next : 'home';
    showing = art;
    root.dataset.exhibitView = art ? 'art' : 'detail';
    exhibit.hidden = !art;
    back.hidden = art;
    back.href = '#' + page + '-exhibit';
    if (!art) {
      stop();
      return;
    }
    const meta = stations[page];
    byId('ob-title').textContent = meta.title;
    byId('ob-instruction').textContent = meta.hint;
    byId('ob-control-label').textContent = meta.control;
    detail.href = '#' + meta.section;
    layouts.hidden = page !== 'keyboard';
    for (const item of exhibit.querySelectorAll('[data-exhibit-page]')) {
      if (item.dataset.exhibitPage === page)
        item.setAttribute('aria-current', 'location');
      else
        item.removeAttribute('aria-current');
    }
    if (changed) {
      pointer = null;
      stop();
      elapsed = 0;
      interacted = false;
      opening = page === 'home' && !readSession(KEYS.observatoryIntro) && !isStill();
      exhibit.dataset.opening = String(opening);
      if (opening && renderer)
        writeSession(KEYS.observatoryIntro, '1');
      plateReady = false;
      exhibit.style.setProperty('--ob-reveal', isStill() || !opening ? '1' : '0');
      changePlate(page);
      stillDirty = true;
    }
    refreshData();
    syncMotion();
  }
  function locationRoute() {
    const hash = location.hash.slice(1), anchor = byId(hash);
    const next = anchor?.dataset.exhibitPage || anchor?.closest('[role="tabpanel"]')?.id.slice(6) || root.dataset.activeTab || 'home';
    visit(next, !hash || !!anchor?.dataset.exhibitPage);
  }
  function request(section, day = null) {
    const ev = new CustomEvent(EVENTS.NAVIGATE, { cancelable: true, detail: { section, day } });
    if (document.dispatchEvent(ev)) {
      history.pushState(day ? { observationDay: day } : null, '', '#' + section);
      locationRoute();
    }
  }
  // Register the foot with the brass compass in the painting, accounting for its cover crop.
  function registerArmillary() {
    if (exhibit.dataset.station !== 'home' || !plate.naturalWidth) return;
    const frame = surface.parentElement, w = frame.clientWidth, h = frame.clientHeight;
    if (!w || !h) return;
    const crop = Math.max(w / plate.naturalWidth, h / plate.naturalHeight);
    const iw = plate.naturalWidth*crop, ih = plate.naturalHeight*crop;
    const style = getComputedStyle(frame);
    const aimX = iw*.615 + (w-iw)*Number(style.getPropertyValue('--ob-art-x'));
    const aimY = ih*.782 + (h-ih)*Number(style.getPropertyValue('--ob-art-y'));
    const sw = surface.clientWidth, sh = surface.clientHeight, scale = armillaryScale(sw,sh);
    const left = Math.max(0,Math.min(w-sw,aimX-sw/2));
    const top = aimY - sh/2 - (armillary.viewY-armillary.restY-armillary.floorY)*scale;
    surface.style.setProperty('--ob-home-left', left+'px');
    surface.style.setProperty('--ob-home-top', top+'px');
  }
  // Decode offscreen so the browser cannot present new scenery underneath the outgoing instrument.
  async function changePlate(station) {
    const ticket = ++cameraChange;
    let next = plate;
    if (plate.dataset.station !== station || !plate.naturalWidth) {
      next = document.createElement('img');
      next.id = plate.id;
      next.alt = '';
      next.setAttribute('aria-hidden', 'true');
      next.decoding = 'async';
      for (const path of ['./art/' + station + '.webp', './art/compat/' + station + '.png']) {
        if (ticket !== cameraChange || !enabled || !showing) return;
        next.src = '/assets/themes/steampunk/' + path.slice(2);
        try {
          await next.decode();
          break;
        } catch {
          // The already-running host can still have its former PNG-only asset allowlist.
        }
      }
    }
    if (!enabled || !showing || page !== station || ticket !== cameraChange) return;
    canvas.hidden = true;
    still.hidden = true;
    if (next !== plate) {
      next.dataset.station = station;
      next.hidden = !next.naturalWidth;
      plate.replaceWith(next);
      plate = next;
    }
    exhibit.dataset.station = station;
    registerArmillary();
    plateReady = true;
    last = 0;
    if (!opening && !isStill()) {
      for (const layer of [plate, surface]) {
        for (const anim of layer.getAnimations()) anim.cancel();
        layer.animate([{ opacity: .70 }, { opacity: 1 }], { duration: 380, easing: 'ease-out' });
      }
    }
    wake();
  }
  detail.addEventListener('click', event => { event.preventDefault(); request(stations[page].section, data.date); });
  back.addEventListener('click', event => { event.preventDefault(); request(page + '-exhibit'); });
  on(EVENTS.ROUTE_CHANGE, ({ detail: route }) => visit(route.page, route.exhibit));
  on(EVENTS.SOURCE_UPDATED, event => { snapshot = event.detail; refreshData(); });
  on(EVENTS.LAYOUT_CHANGE, refreshData);
  window.addEventListener('hashchange', locationRoute);
  dateInput.addEventListener('change', () => {
    if (!validDate(dateInput.value) || dateInput.value > dateInput.max)
      return;
    requestedDay = dateInput.value === dateInput.max ? null : dateInput.value;
    if (requestedDay)
      writeSession(KEYS.observatoryDay, requestedDay);
    else
      removeSession(KEYS.observatoryDay);
    refreshData();
  });
  function choose(value, pulse = false) {
    const index = Math.max(0, Math.min(maximum(), Math.round(value)));
    manualSelection.add(page);
    if (index === values[page] && !pulse)
      return;
    interacted = true;
    values[page] = index;
    impulse++;
    updateText();
    wake();
  }
  slider.addEventListener('input', () => choose(+slider.value, true));
  layouts.addEventListener('change', () => { manualSelection.delete('keyboard'); values.keyboard = 0; selectLayout(document, layouts.value); refreshData(); });
  pause.addEventListener('click', () => { paused = !paused; writeSession(KEYS.observatoryPaused, paused ? '1' : '0'); syncMotion(); });
  function turnOuterRing(event, bounds, start) {
    if (!pointer) return;
    const grip = ringPosition(bounds.width, bounds.height, event.clientX - bounds.left, event.clientY - bounds.top);
    if (start) {
      interacted = true;
      pointer.grip = grip;
      pointer.bearing = grip.bearing;
      pointer.degrees = values.home;
      wake();
      return;
    }
    const dx = event.clientX - pointer.x, dy = event.clientY - pointer.y;
    if (!pointer.mode) {
      const distance = Math.hypot(dx,dy);
      if (distance < 2) return;
      const first = pointer.grip, tangent = -Math.sin(first.bearing)*dx + Math.cos(first.bearing)*dy;
      pointer.mode = first.radius >= .65 && first.radius <= 1.29 && Math.abs(tangent) > .50*distance ? 'circle' : 'swipe';
    }
    if (pointer.mode === 'circle') {
      if (grip.radius < .18) { pointer.bearing = null; return; }
      if (pointer.bearing !== null) {
        const delta = grip.bearing - pointer.bearing;
        pointer.degrees += Math.atan2(Math.sin(delta), Math.cos(delta)) * 180 / Math.PI;
      }
      pointer.bearing = grip.bearing;
    } else {
      const diameter = 2 * armillary.ringRadius * armillaryScale(bounds.width, bounds.height);
      pointer.degrees = pointer.value + dx * 180 / diameter;
    }
    choose((Math.round(pointer.degrees) % 360 + 360) % 360);
  }
  function position(event, start = false) {
    if (!data)
      return;
    const r = surface.getBoundingClientRect(), x = (event.clientX - r.left) / r.width, y = (event.clientY - r.top) / r.height;
    if (page === 'home')
      turnOuterRing(event, r, start);
    else if (page === 'keyboard' || page === 'writing') {
      let hit = renderer ? renderer.pick(x, y, data) : null;
      if (hit === null && !renderer) {
        const s = Math.min(r.width / 600, r.height / 420);
        const u = ((x - .5) * r.width / s + 259) / 518, v = ((y - .5) * r.height / s + 138) / 276;
        if (u >= 0 && u <= 1 && v >= 0 && v <= 1)
          hit = page === 'writing' ? Math.round((u - .115) / .77 * 6) : nearestKey(data, u, v);
      }
      if (hit !== null)
        choose(hit);
    }
    else if (page === 'space')
      choose(x < .5 ? 0 : 1, start);
    else if (page === 'text') {
      const s = Math.min(r.width / 600, r.height / 420);
      const band = renderer ? renderer.pick(x, y, data)
        : hourAtLight((x - .5) * r.width / (s * stillOpticsScale), (4 + (.5 - y) * r.height / s) / stillOpticsScale);
      choose(band ?? (y - .17) / .63 * 23);
    }
  }
  surface.addEventListener('pointerdown', e => {
    if (e.button !== 0 || !e.isPrimary)
      return;
    pointer = { id: e.pointerId, x: e.clientX, y: e.clientY, value: values[page] };
    surface.setPointerCapture(e.pointerId);
    position(e, true);
  });
  surface.addEventListener('pointermove', e => { if (pointer?.id === e.pointerId || page === 'keyboard' && e.pointerType === 'mouse')
    position(e); });
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'])
    surface.addEventListener(type, e => { if (pointer?.id === e.pointerId) pointer = null; });
  canvas.addEventListener('webglcontextlost', e => { e.preventDefault(); unavailable('WebGL context lost'); });
  motion.addEventListener('change', syncMotion);
  const intersection = new IntersectionObserver(entries => { visible = entries[0].isIntersecting; wake(); });
  intersection.observe(surface);
  const size = new ResizeObserver(() => { registerArmillary(); stillDirty = true; wake(); });
  size.observe(surface);
  size.observe(surface.parentElement);
  document.addEventListener('visibilitychange', wake);
  window.addEventListener('pagehide', e => { stop(); if (!e.persisted) {
    renderer?.dispose();
    renderer = null;
  } });
  window.addEventListener('pageshow', wake);
  return {
    enter() { if (enabled)
      return; enabled = true; failed = false; snapshot = currentSnapshot(); locationRoute(); },
    leave() { enabled = false; showing = false; stop(); renderer?.dispose(); renderer = null; exhibit.hidden = true; back.hidden = true; delete root.dataset.exhibitView; }
  };
}
