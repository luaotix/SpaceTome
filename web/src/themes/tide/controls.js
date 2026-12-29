/* The museum owns controls only while its canvas is on stage. All travel,
 * including touch and keyboard, uses the same floor collision model. */
import { move } from './floor.js';

const travel = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'ShiftRight',
  'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown']);

export function controls(canvas, pad, host) {
  const pressed = new Set();
  const locked = () => document.pointerLockElement === canvas;
  const blocked = () => !host.active() || document.hidden || document.querySelector('dialog[open]');
  const focus = () => canvas.focus({ preventScroll: true });
  let pointer, stickId, sideways = 0, forward = 0, vx = 0, vz = 0;

  function stick(x, y) {
    const length = Math.max(1, Math.hypot(x, y));
    sideways = x / length;
    forward = -y / length;
    pad.firstElementChild.style.transform = 'translate(' + sideways * 25 + 'px,' + -forward * 25 + 'px)';
  }
  function clear() {
    pressed.clear();
    pointer = stickId = null;
    vx = vz = 0;
    stick(0, 0);
  }
  function release() {
    clear();
    if (locked()) document.exitPointerLock();
  }
  function lock() {
    if (blocked()) return;
    focus();
    if (!canvas.requestPointerLock) return host.lockError();
    try {
      canvas.requestPointerLock()?.catch(host.lockError);
    } catch { host.lockError(); }
  }
  document.addEventListener('pointerlockchange', () => {
    if (locked() && blocked()) return release();
    clear();
    host.lockChange(locked());
  });
  document.addEventListener('pointerlockerror', () => { if (host.active()) host.lockError(); });
  document.addEventListener('mousemove', e => {
    if (locked() && !blocked()) host.turn(-e.movementX * .002, -e.movementY * .002);
  });
  canvas.addEventListener('pointerdown', e => {
    if (blocked() || e.button !== 0 || pointer) return;
    focus();
    if (locked()) return host.inspect(.5, .5);
    canvas.setPointerCapture(e.pointerId);
    pointer = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
  });
  canvas.addEventListener('pointermove', e => {
    if (pointer?.id !== e.pointerId) return;
    const dx = e.clientX - pointer.x, dy = e.clientY - pointer.y;
    if (!pointer.moved && Math.hypot(dx, dy) < 4) return;
    pointer.moved = true;
    pointer.x = e.clientX;
    pointer.y = e.clientY;
    const scale = 2.3 / Math.max(320, Math.min(canvas.clientWidth, canvas.clientHeight));
    host.turn(dx * scale, dy * scale);
  });
  canvas.addEventListener('pointerup', e => {
    if (pointer?.id !== e.pointerId) return;
    const tap = !pointer.moved;
    pointer = null;
    if (tap) {
      const rect = canvas.getBoundingClientRect();
      host.inspect((e.clientX - rect.left) / rect.width, (e.clientY - rect.top) / rect.height);
    }
  });
  function steer(e) {
    if (stickId !== e.pointerId) return;
    const rect = pad.getBoundingClientRect();
    stick((e.clientX - rect.left - rect.width / 2) / 32, (e.clientY - rect.top - rect.height / 2) / 32);
    host.wake();
  }
  pad.addEventListener('pointerdown', e => {
    if (blocked() || stickId != null) return;
    stickId = e.pointerId;
    pad.setPointerCapture(stickId);
    steer(e);
  });
  pad.addEventListener('pointermove', steer);
  for (const type of ['pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(type, e => { if (pointer?.id === e.pointerId) pointer = null; });
    pad.addEventListener(type, e => {
      if (stickId === e.pointerId) { stickId = null; stick(0, 0); }
    });
  }
  window.addEventListener('blur', release);
  document.addEventListener('focusin', e => {
    if (host.active() && e.target !== canvas && e.target !== pad) clear();
  });
  document.addEventListener('keydown', e => {
    if (blocked() || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.isComposing) return;
    if (e.key === 'Escape') { host.escape(); return; }
    if (e.target.closest('input,select,textarea,[contenteditable],.theme-picker,#dashboard-nav')) return;
    if (['KeyE', 'KeyM', 'KeyH'].includes(e.code)) {
      if (!e.repeat) host.shortcut(e.code);
      e.preventDefault();
    } else if (travel.has(e.code) && host.canWalk()) {
      if (e.code.startsWith('Arrow') && e.target.closest('a,button')) return;
      if (!e.code.startsWith('Shift')) {
        e.preventDefault();
        if (document.activeElement !== canvas) focus();
      }
      pressed.add(e.code);
      host.wake();
    }
  });
  document.addEventListener('keyup', e => pressed.delete(e.code));
  const axis = (positive, negative) => Number(pressed.has(positive)) - Number(pressed.has(negative));
  function step(pose, dt) {
    if (!host.canWalk()) return pose;
    const turn = axis('ArrowLeft', 'ArrowRight'), tilt = axis('ArrowUp', 'ArrowDown');
    const side = axis('KeyD', 'KeyA') + sideways, ahead = axis('KeyW', 'KeyS') + forward;
    const speed = (pressed.has('ShiftLeft') || pressed.has('ShiftRight') ? 7.6 : 4.2) / Math.max(1, Math.hypot(side, ahead));
    const soft = 1 - Math.exp(-dt * 19);
    const c = Math.cos(pose.yaw), s = Math.sin(pose.yaw);
    vx += ((side * c - ahead * s) * speed - vx) * soft;
    vz += ((-side * s - ahead * c) * speed - vz) * soft;
    if (!turn && !tilt && !side && !ahead && Math.hypot(vx, vz) < .025) return pose;
    const next = move(pose, vx * dt, vz * dt);
    return rotate(next, turn * dt * 1.75, tilt * dt * 1.4);
  }
  return { step, focus, release, lock, locked };
}

export function rotate(pose, yaw, pitch) {
  return { ...pose, yaw: (pose.yaw + yaw) % (Math.PI * 2), pitch: Math.max(-1.4, Math.min(1.4, pose.pitch + pitch)) };
}
