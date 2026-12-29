import { el, node } from '../shared/dom.js';

// Requests belong to one published summary. A control that moves to another
// date or application stops listening to its old request, even if it fails.
export function createKeyboardDetails(loadDays) {
  const requests = new Map(), controls = new Map();
  let sourceDays = [], scoped = false;

  function cancel(id) {
    const control = controls.get(id);
    if (!control) return;
    control.notice?.remove();
    controls.delete(id);
  }

  function reset(days, useRanges) {
    if (days === sourceDays && scoped === useRanges) return;
    for (const id of controls.keys()) cancel(id);
    requests.clear();
    sourceDays = days;
    scoped = useRanges;
  }

  function read(period, appId, id, redraw, fullDay = false) {
    const { start, end } = period;
    const selected = sourceDays.filter(row => row.date >= start && row.date <= end);
    if (!scoped || !selected.length || (!appId && !fullDay)) {
      cancel(id);
      return selected;
    }
    // A single day also serves the other application controls on that date.
    const target = start === end ? '' : appId;
    const key = JSON.stringify([start, end, target]);
    let entry = requests.get(key);
    if (!entry) {
      entry = { rows: null, error: null };
      requests.set(key, entry);
      Promise.resolve().then(() => loadDays(start, end, target)).then(rows => {
        entry.rows = rows;
      }, error => {
        entry.error = error;
      }).then(() => {
        if (requests.get(key) !== entry) return;
        for (const [slot, listener] of [...controls]) {
          if (listener.key === key && controls.get(slot) === listener) listener.redraw();
        }
      });
    }
    if (entry.rows) {
      cancel(id);
      return entry.rows;
    }
    if (controls.get(id)?.key !== key) cancel(id);
    const control = controls.get(id) || { key, redraw, notice: null };
    controls.set(id, control);
    control.redraw = redraw;
    if (entry.error || !fullDay) {
      if (!control.notice) {
        control.notice = node('p', '', 'notice');
        control.notice.setAttribute('role', 'status');
        el(id).after(control.notice);
      }
      control.notice.textContent = entry.error ? '键鼠明细加载失败。' + entry.error.message + ' ' : '正在读取所选范围的按键明细…';
      if (entry.error) {
        const retry = node('button', '重试', 'quiet-button');
        retry.type = 'button';
        retry.addEventListener('click', () => {
          if (requests.get(key) === entry) requests.delete(key);
          redraw();
        });
        control.notice.append(retry);
      }
    } else if (control.notice) {
      control.notice.remove();
      control.notice = null;
    }
    // Missing key maps must stay unknown while scalar readings remain usable.
    return selected;
  }

  function pending(id) {
    const request = requests.get(controls.get(id)?.key);
    return Boolean(request && !request.rows && !request.error);
  }

  return { read, reset, cancel, pending };
}
