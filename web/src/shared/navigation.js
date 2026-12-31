import { PRODUCT_NAME } from './edition.js';
import { request } from '../core/api.ts';
/* Floating navigation owns only view preferences; statistics remain source-owned. */
import { formatDate } from './dates.js';
import { el } from './dom.js';
import { getTheme } from '../themes/registry.js';
import { EVENTS, emit, on } from './events.js';
import { KEYS, readLocalJson, writeLocalJson } from './storage.js';

export function createNavigation({ selectTab, getState, onReopen }) {
  const links = [...document.querySelectorAll('[data-nav-section]')];
  const routes = new Map(links.map((link) => [
    link.dataset.navSection,
    { page: link.dataset.navPage, link, section: el(link.dataset.navSection) },
  ]).filter(([, route]) => route.section));
  const exhibits = [...document.querySelectorAll('[data-exhibit-page]')];
  const isExhibit = route => route?.exhibit;
  const theme = () => getTheme(document.documentElement.dataset.theme);
  const hasExhibit = () => Boolean(theme().exhibit && theme().id !== document.documentElement.dataset.exhibitFailed);
  // The five URL anchors are stable. Their focus target and captions belong to
  // the selected exhibit and can change without a page reload.
  for (const link of exhibits) routes.set(link.id, {
    page: link.dataset.exhibitPage, link, exhibit: true,
    get section() { return el(theme().exhibitHost); },
  });
  const entry = page => page + (hasExhibit() && routes.has(page + '-exhibit') ? '-exhibit' : '-overview');
  let lastTheme = document.documentElement.dataset.theme;
  const titles = { home: '活动总览', keyboard: '键迹', space: '空格与快捷键', text: '文字输入', writing: '写作记录', clipboard: '剪贴板活动', sound: '声音活动', monitor: '机况' };
  const pageIcons = { home: 'overview', space: 'space', keyboard: 'keyboard', text: 'text', writing: 'writing', clipboard: 'clipboard', sound: 'sound', monitor: 'monitor' };
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const hoverCapable = matchMedia('(hover:hover) and (pointer:fine)');
  const floating = el('floating-nav'), nav = el('dashboard-nav'), orb = el('nav-orb'), toggle = el('nav-toggle');
  const handle = el('nav-drag-handle');
  const gap = 12;
  const margin = document.querySelector('[data-page-margin]');

  let activePage = 'home', activeSection = '', routing = false, scrollLock = 0, scrollFrame = 0, unlockTimer = 0;
  let drag = null, suppressClickUntil = 0, menuOpener = orb;
  let openMode = null, hoverTimer = 0, leaveTimer = 0, hideTimer = 0, suppressHoverUntil = 0, keyboardInput = false, hoverNeedsExit = false;

  let preference = { side: 'right', y: 0.32, expanded: false };
  const saved = readLocalJson(KEYS.floatingNav, null);
  if (saved && ['left', 'right'].includes(saved.side) && Number.isFinite(saved.y) && saved.y >= 0 && saved.y <= 1) {
    preference = { side: saved.side, y: saved.y, expanded: false };
  }

  const currentPage = () => getState()?.activeTab || activePage;
  const viewport = () => ({ width: document.documentElement.clientWidth || innerWidth, height: innerHeight });
  const clamp = (value, low, high) => Math.min(Math.max(value, low), Math.max(low, high));
  const remember = () => writeLocalJson(KEYS.floatingNav, { side: preference.side, y: preference.y });

  function panelPosition(left, top) {
    if (nav.hidden) return;
    const size = viewport(), width = nav.offsetWidth, height = nav.offsetHeight;
    const desired = preference.side === 'left' ? left + floating.offsetWidth + 12 : left - width - 12;
    floating.style.setProperty('--panel-left', `${clamp(desired, gap, size.width - width - gap) - left}px`);
    floating.style.setProperty('--panel-top', `${clamp(top - 6, gap, size.height - height - gap) - top}px`);
  }

  function placeAt(x, y) {
    const size = viewport(), width = floating.offsetWidth, height = floating.offsetHeight;
    const edge = parseFloat(getComputedStyle(floating).getPropertyValue('--dock-inset'));
    const inset = Number.isFinite(edge) ? edge : gap;
    const left = clamp(x, inset, size.width - width - inset), top = clamp(y, gap, size.height - height - gap);
    floating.style.left = `${left}px`;
    floating.style.top = `${top}px`;
    panelPosition(left, top);
    return { left, top, width, height };
  }

  function place() {
    if (drag?.moved) return;
    const size = viewport();
    floating.dataset.side = preference.side;
    const point = placeAt(preference.side === 'left' ? 0 : size.width, preference.y * size.height);
    margin?.style.setProperty('--right-dock-y', preference.side === 'right' ? (point.top + point.height / 2) + 'px' : '-200px');
    return point;
  }

  function menuState() {
    clearTimeout(hideTimer);
    floating.dataset.expanded = String(preference.expanded);
    nav.inert = !preference.expanded;
    nav.setAttribute('aria-hidden', String(!preference.expanded));
    toggle.setAttribute('aria-expanded', String(preference.expanded));
    toggle.setAttribute('aria-label', preference.expanded ? '收起浮动目录' : '展开浮动目录');
    orb.setAttribute('aria-expanded', String(preference.expanded));
    if (preference.expanded) {
      nav.hidden = false;
      place();
      requestAnimationFrame(() => { if (preference.expanded) nav.dataset.open = 'true'; });
    } else {
      nav.dataset.open = 'false';
      hideTimer = setTimeout(() => { if (!preference.expanded) nav.hidden = true; }, reduced.matches ? 0 : 220);
    }
    place();
  }

  function openMenu(mode = 'manual') {
    clearTimeout(leaveTimer);
    clearTimeout(hoverTimer);
    if (mode === 'hover' && openMode === 'manual') return;
    openMode = mode;
    menuOpener = document.activeElement === toggle ? toggle : orb;
    preference.expanded = true;
    menuState();
    if (mode === 'manual') el(`tab-${activePage}`).focus({ preventScroll: true });
  }

  function closeMenu(restoreFocus = true) {
    clearTimeout(hoverTimer);
    clearTimeout(leaveTimer);
    if (!preference.expanded) return;
    const hadFocus = nav.contains(document.activeElement);
    preference.expanded = false;
    openMode = null;
    suppressHoverUntil = performance.now() + 450;
    menuState();
    if (restoreFocus) (menuOpener === toggle ? toggle : orb).focus({ preventScroll: true });
    else if (hadFocus) orb.focus({ preventScroll: true });
  }

  function dock(side) {
    finishDrag(true);
    preference.side = side;
    const point = place();
    preference.y = point.top / viewport().height;
    remember();
  }

  function setCurrent(id, writeLocation = false) {
    const route = routes.get(id);
    if (!route || route.page !== activePage) return;
    activeSection = id;
    for (const link of [...links, ...exhibits]) {
      if ((link.dataset.navSection || link.id) === id) link.setAttribute('aria-current', 'location');
      else link.removeAttribute('aria-current');
    }
    const caption = (route.exhibit && theme().exhibitTitles?.[route.page]) || route.link.textContent.trim();
    el('current-section').textContent = caption;
    orb.title = `${titles[activePage]} · ${caption}\n悬停展开 · 点击保持 · 按住拖动换边`;
    if (writeLocation && location.hash !== '#' + id) {
      history.replaceState(['keyboard', 'monitor'].includes(route.page) ? history.state : null, '', '#' + id);
    }
  }

  function applyPage(page) {
    activePage = page;
    const brand = document.querySelector('.workspace-brand');
    if (brand) brand.href = '#' + entry('home');
    floating.dataset.page = page;
    for (const group of document.querySelectorAll('[data-nav-group]')) {
      const selected = group.dataset.navGroup === page;
      group.querySelector('.nav-children').hidden = !selected;
      group.querySelector('.nav-parent').setAttribute('aria-expanded', String(selected));
    }
    document.title = `${titles[page]} · ${PRODUCT_NAME}`;
    el('nav-orb-icon').setAttribute('href', '#icon-' + pageIcons[activePage]);
    place();
  }

  let restoredSection = null, restoredTop = 0, restoredHeight = 0, alignFrame = 0, navigationRevision = 0;
  const documentTop = section => section.getBoundingClientRect().top + scrollY;
  const layoutObserver = new ResizeObserver(() => {
    if (alignFrame || !restoredSection) return;
    alignFrame = requestAnimationFrame(() => {
      alignFrame = 0;
      if (!restoredSection) return;
      const top = documentTop(restoredSection);
      // At the end of the overview the initial scroll may be clamped until
      // the local inventory arrives, even if the section's top is unchanged.
      const grew = restoredSection.id === 'activity-storage' && restoredSection.offsetHeight > restoredHeight;
      if (!grew && Math.abs(top - restoredTop) < 0.5) return;
      restoredHeight = restoredSection.offsetHeight;
      restoredTop = top;
      restoredSection.scrollIntoView({ block: 'start', behavior: 'instant' });
    });
  });

  function trackSection(route) {
    restoredSection = route.section;
    restoredTop = documentTop(restoredSection);
    restoredHeight = restoredSection.offsetHeight;
    layoutObserver.observe(document.body);
    layoutObserver.observe(el(`panel-${route.page}`));
  }

  function releaseRestoredSection() {
    navigationRevision++;
    layoutObserver.disconnect();
    cancelAnimationFrame(alignFrame);
    alignFrame = 0;
    restoredSection = null;
  }

  function navigate(id, mode = 'push', keyboard = false, instant = false, collapse = true, day = null, walking = false) {
    if (routes.get(id)?.exhibit && !hasExhibit()) id = routes.get(id).page + '-overview';
    const route = routes.get(id);
    if (!route) return;
    releaseRestoredSection();
    const revision = navigationRevision;
    routing = true;
    if (currentPage() !== route.page) selectTab(route.page);
    applyPage(route.page);
    setCurrent(id);
    if (location.hash !== '#' + id || day && day !== history.state?.observationDay) {
      const samePage = ['keyboard', 'monitor'].includes(route.page) && routes.get(location.hash.slice(1))?.page === route.page;
      const observationDay = day || (samePage ? history.state?.observationDay : null);
      history[mode === 'replace' ? 'replaceState' : 'pushState'](observationDay ? { observationDay } : null, '', '#' + id);
    }
    emit(EVENTS.ROUTE_CHANGE, { page: route.page, section: id, exhibit: Boolean(route.exhibit), day, replace: mode === 'replace' });
    // Walking across a threshold only updates the route and the active tab.
    // Leave focus and scrolling to the current interaction.
    if (walking && route.exhibit) {
      routing = false;
      return;
    }
    const details = route.section.matches('details') ? route.section : route.section.querySelector(':scope > details');
    if (details) details.open = true;
    if (collapse) closeMenu(false);
    // The first visit can still be loading the keyboard module or its data.
    // Follow a moving destination only until the next navigation or user input.
    if (id === 'activity-storage' || (route.page === 'keyboard' && !isExhibit(route) && id !== 'keyboard-overview')) trackSection(route);
    if (['monitor','sound','clipboard'].includes(route.page) && id !== route.page + '-overview') trackSection(route);
    scrollLock = performance.now() + (instant || reduced.matches ? 100 : 1100);
    clearTimeout(unlockTimer);
    requestAnimationFrame(() => {
      if (revision !== navigationRevision) return;
      if (restoredSection) restoredTop = documentTop(restoredSection);
      if (isExhibit(route) || id === `${route.page}-overview`) window.scrollTo({ top: 0, behavior: instant || reduced.matches ? 'instant' : 'smooth' });
      else route.section.scrollIntoView({ block: 'start', behavior: instant || reduced.matches ? 'instant' : 'smooth' });
      if (keyboard) {
        route.section.tabIndex = -1;
        route.section.focus({ preventScroll: true });
      }
      unlockTimer = setTimeout(() => { scrollLock = 0; }, instant || reduced.matches ? 100 : 1150);
    });
    routing = false;
  }

  function fromLocation(instant = false) {
    const previous = location.hash.slice(1);
    const id = ({ 'text-schemes': 'text-efficiency', 'writing-sources': 'writing-weekly', 'writing-import': 'writing-history' })[previous] || previous;
    navigate(routes.has(id) ? id : entry('home'), 'replace', false, instant, false, history.state?.observationDay);
  }

  function syncScroll() {
    scrollFrame = 0;
    if (isExhibit(routes.get(activeSection)) || restoredSection || routing || performance.now() < scrollLock || drag?.moved) return;
    const relevant = [...routes].filter(([, route]) => route.page === activePage && !isExhibit(route));
    let id = relevant[0]?.[0];
    for (const [key, route] of relevant) if (route.section.getBoundingClientRect().top <= 155) id = key;
    if (scrollY + innerHeight >= document.documentElement.scrollHeight - 5 && scrollY > 0) id = relevant.at(-1)?.[0];
    if (id && id !== activeSection) setCurrent(id, true);
  }

  function sourceStatus() {
    const snapshot = getState()?.snapshot;
    const ok = ['keystats', 'windinput'].every(key => snapshot?.sources?.[key]?.status === 'ok')
      && snapshot?.sources?.space && !snapshot.sources.space.warning;
    el('nav-status').textContent = ok ? '键鼠、快捷键与清风已归集' : '输入统计待更新';
    el('nav-status-dot').dataset.status = ok ? 'ok' : 'error';
    const today = snapshot?.today || snapshot?.sources?.space?.today;
    el('workspace-date').textContent = formatDate(today);
  }

  function beginDrag(event) {
    if (event.button !== 0 || !event.isPrimary || drag) return;
    clearTimeout(hoverTimer);
    clearTimeout(leaveTimer);
    suppressHoverUntil = Infinity;
    if (event.currentTarget === handle) openMode = 'manual';
    const rect = floating.getBoundingClientRect();
    drag = {
      id: event.pointerId,
      target: event.currentTarget,
      x: event.clientX,
      y: event.clientY,
      left: rect.left,
      top: rect.top,
      moved: false,
      previous: { ...preference },
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function moveDrag(event) {
    if (!drag || drag.id !== event.pointerId) return;
    const dx = event.clientX - drag.x, dy = event.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 6) return;
    if (!drag.moved && drag.target === orb && openMode === 'hover') closeMenu(false);
    drag.moved = true;
    floating.dataset.dragging = 'true';
    event.preventDefault();
    placeAt(drag.left + dx, drag.top + dy);
  }

  function finishDrag(cancelled = false) {
    if (!drag) return;
    const completed = drag;
    drag = null;
    suppressHoverUntil = performance.now() + 500;
    hoverNeedsExit = completed.moved && floating.matches(':hover');
    if (completed.moved) {
      suppressClickUntil = performance.now() + 400;
      if (cancelled) preference = completed.previous;
      else {
        const rect = floating.getBoundingClientRect(), size = viewport();
        preference.side = rect.left + floating.offsetWidth / 2 < size.width / 2 ? 'left' : 'right';
        preference.y = clamp(rect.top / size.height, 0, 1);
      }
    }
    floating.dataset.dragging = 'false';
    if (completed.target.hasPointerCapture(completed.id)) completed.target.releasePointerCapture(completed.id);
    place();
    if (completed.moved && !cancelled) remember();
  }

  function keyboardPosition(event) {
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    finishDrag(true);
    if (event.key === 'ArrowLeft' || event.key === 'Home') dock('left');
    else if (event.key === 'ArrowRight' || event.key === 'End') dock('right');
    else {
      const rect = floating.getBoundingClientRect();
      const delta = (event.key === 'ArrowUp' ? -1 : 1) * (event.shiftKey ? 8 : 24);
      preference.y = clamp((rect.top + delta) / viewport().height, 0, 1);
      const point = place();
      preference.y = point.top / viewport().height;
      remember();
    }
  }

  for (const target of [orb, handle]) {
    target.addEventListener('pointerdown', beginDrag);
    target.addEventListener('pointermove', moveDrag);
    target.addEventListener('pointerup', (event) => { if (drag?.id === event.pointerId) finishDrag(); });
    target.addEventListener('pointercancel', (event) => { if (drag?.id === event.pointerId) finishDrag(true); });
    target.addEventListener('lostpointercapture', (event) => { if (drag?.id === event.pointerId) finishDrag(true); });
    target.addEventListener('keydown', keyboardPosition);
  }
  handle.setAttribute('aria-label', '移动目录：方向键左右换边、上下调整，或按住拖动');
  handle.title = '按住拖动 · 方向键也可移动目录';
  floating.addEventListener('click', (event) => {
    if (performance.now() < suppressClickUntil) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }, true);
  orb.addEventListener('click', () => (preference.expanded && openMode === 'manual' ? closeMenu() : openMenu()));
  toggle.addEventListener('click', () => (preference.expanded ? closeMenu() : openMenu()));
  el('nav-close').addEventListener('click', () => closeMenu());
  el('nav-dock-left').addEventListener('click', () => dock('left'));
  el('nav-dock-right').addEventListener('click', () => dock('right'));
  floating.addEventListener('pointerenter', (event) => {
    clearTimeout(leaveTimer);
    if (event.pointerType === 'touch' || !hoverCapable.matches || drag || hoverNeedsExit || preference.expanded) return;
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => {
      if (!drag && !hoverNeedsExit && floating.matches(':hover')) openMenu('hover');
    }, Math.max(110, suppressHoverUntil - performance.now()));
  });
  floating.addEventListener('pointerleave', () => {
    if (!drag) hoverNeedsExit = false;
    clearTimeout(hoverTimer);
    if (openMode !== 'hover' || drag) return;
    leaveTimer = setTimeout(() => {
      if (openMode === 'hover' && !floating.matches(':hover') && (!keyboardInput || !nav.contains(document.activeElement))) closeMenu(false);
    }, 300);
  });
  document.addEventListener('pointerdown', (event) => {
    keyboardInput = false;
    if (!drag && preference.expanded && !floating.contains(event.target) && !toggle.contains(event.target)) closeMenu(false);
  });
  document.addEventListener('keydown', (event) => {
    keyboardInput = true;
    if (event.key !== 'Escape') return;
    if (drag) { event.preventDefault(); finishDrag(true); }
    else if (preference.expanded && !document.querySelector('dialog[open]')) { event.preventDefault(); closeMenu(); }
  });
  nav.addEventListener('focusout', (event) => {
    if (preference.expanded && event.relatedTarget && !floating.contains(event.relatedTarget) && event.relatedTarget !== toggle) closeMenu(false);
  });
  [...links, ...exhibits].forEach((link) => link.addEventListener('click', (event) => {
    event.preventDefault();
    navigate(link.dataset.navSection || link.id, 'push', event.detail === 0);
  }));
  document.querySelector('.skip-link').addEventListener('click', (event) => {
    event.preventDefault();
    navigate(activeSection || `${activePage}-overview`, 'replace', true, true);
  });
  on(EVENTS.TAB_CHANGE, (event) => {
    applyPage(event.detail);
    if (!routing) navigate(entry(event.detail), 'push', false, false, false);
  });
  on(EVENTS.SOURCE_UPDATED, sourceStatus);
  on(EVENTS.NAVIGATE, event => {
    event.preventDefault();
    const { section, day, replace = false } = event.detail;
    navigate(section, replace ? 'replace' : 'push', !replace, true, true, day, replace);
  });
  on(EVENTS.THEME_CHANGE, (event) => {
    requestAnimationFrame(place);
    if (lastTheme === event.detail) return;
    lastTheme = event.detail;
    if (hasExhibit() || routes.get(activeSection)?.exhibit) navigate(entry(activePage), 'replace', false, true);
  });
  window.addEventListener('hashchange', () => fromLocation());
  window.addEventListener('popstate', () => fromLocation(true));
  window.addEventListener('scroll', () => { if (!scrollFrame) scrollFrame = requestAnimationFrame(syncScroll); }, { passive: true });
  for (const event of ['wheel', 'touchstart', 'pointerdown', 'keydown']) {
    window.addEventListener(event, () => { releaseRestoredSection(); scrollLock = 0; }, { passive: true, capture: true });
  }
  window.addEventListener('resize', () => { finishDrag(true); place(); });
  window.addEventListener('blur', () => finishDrag(true));
  if (window.visualViewport) visualViewport.addEventListener('resize', () => { finishDrag(true); place(); });
  const observer = new ResizeObserver(() => place());
  observer.observe(floating);
  observer.observe(nav);
  for (const card of document.querySelectorAll('.summary-panel,.tx-today-card,.ks-key-hero')) {
    let frame = 0;
    card.addEventListener('pointermove', (event) => {
      if (reduced.matches || event.pointerType === 'touch') return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const rect = card.getBoundingClientRect();
        card.style.setProperty('--drift-x', `${((event.clientX - rect.left) / rect.width - 0.5) * 8}px`);
        card.style.setProperty('--drift-y', `${((event.clientY - rect.top) / rect.height - 0.5) * 7}px`);
      });
    }, { passive: true });
    card.addEventListener('pointerleave', () => {
      cancelAnimationFrame(frame);
      card.style.setProperty('--drift-x', '0px');
      card.style.setProperty('--drift-y', '0px');
    });
  }

  menuState();
  sourceStatus();

  // The host selects the tab by a one-use marker. An ordinary activation
  // leaves the route, scroll position and any in-progress edits untouched.
  if (location.origin.startsWith('http://127.0.0.1:') && location.pathname === '/') {
    const post = async path => {
      const response = await request('/api/tab/' + path, { method: 'POST' });
      if (!response.ok) throw Error('迹录窗口连接中断');
      return response.json();
    };
    async function listen() {
      for (;;) {
        try {
          const ticket = await post('wait');
          if (!ticket) continue;
          if (ticket.stop) throw Error('服务重启');
          const { probe, tab } = ticket;
          const original = document.title;
          const marked = original + ' · ' + tab;
          document.title = marked;
          try {
            const section = await post('ready?probe=' + probe + '&tab=' + tab);
            if (section && routes.has(section)) {
              const page = routes.get(section).page;
              // A host shortcut may have just committed data to the visible page.
              // Switching pages already activates (and refreshes) the new view.
              if (page === currentPage()) onReopen?.(page);
              navigate(section, 'push', false, true);
            }
          } finally {
            if (document.title === marked) document.title = original;
          }
        } catch {
          await new Promise(resolve => setTimeout(resolve, 2000));
        }
      }
    }
    void listen();
  }

  return {
    restoreLocation() {
      fromLocation(true);
      const route = routes.get(activeSection);
      if (!route || isExhibit(route) || activeSection === `${route.page}-overview`) return;
      // Earlier sections may grow as their dashboards mount after a reload.
      trackSection(route);
    },
    navigate,
    sourceStatus,
    get current() {
      return { page: activePage, section: activeSection };
    },
  };
}
