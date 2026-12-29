import { getTheme } from './registry.js';
import { EVENTS, emit, on } from '../shared/events.js';

interface Exhibit { enter(): void; leave(): void }
interface ExhibitModule { createExhibit(): Exhibit }

// Only the active gallery owns a renderer. Loading a new gallery invalidates
// any pending import before its DOM listeners can be attached.
const modules = import.meta.glob<ExhibitModule>(['./*/observatory.js', './*/museum.js']);
const root = document.documentElement;
const instances = new Map<string, Exhibit>();
let request = 0;
let active: Exhibit | undefined;

function leave() {
  const previous = active;
  active = undefined;
  try { previous?.leave(); }
  catch (error) { console.warn('展览关闭异常', error); }
}

async function followTheme() {
  const ticket = ++request;
  const theme = getTheme(root.dataset.theme) as { id: string; exhibit?: string };
  const key = theme.exhibit;
  delete root.dataset.exhibitFailed;
  try {
    if (active && key && active === instances.get(key)) return;
    leave();
    if (!key) return;
    let next = instances.get(key);
    if (!next) {
      const entry = await modules[key]();
      if (ticket !== request) return;
      next = entry.createExhibit();
      instances.set(key, next);
    }
    active = next;
    active.enter();
  } catch (error) {
    if (ticket !== request) return;
    leave();
    delete root.dataset.exhibitView;
    root.dataset.exhibitFailed = theme.id;
    const page = document.getElementById(location.hash.slice(1))?.dataset.exhibitPage;
    if (page) emit(EVENTS.NAVIGATE, { section: page + '-overview', day: history.state?.observationDay, replace: true });
    console.warn('无法打开展览，保留统计明细', error);
  } finally {
    if (ticket === request) delete root.dataset.exhibitPending;
  }
}
on(EVENTS.THEME_CHANGE, followTheme);
void followTheme();
