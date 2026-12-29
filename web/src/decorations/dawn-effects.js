/* A small typesetter's cube and quiet printed responses: purely decorative. */
import { EVENTS, on } from '../shared/events.js';

export function initDawnEffects() {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  const toy = document.getElementById('dawn-toy');
  const canvas = document.getElementById('dawn-toy-canvas');
  if (toy && canvas) {
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    const tones = ['#3157b7', '#b24f40', '#177969', '#9a6b24'];
    let engine = null, loading = false, failed = false, visible = false, suspended = false, disposed = false;
    let frame = 0, turn = null, turns = 0, gesture = null, suppressClickUntil = 0, savedState = null;
    const selected = () => root.dataset.theme === 'light';
    const canDraw = () => selected() && visible && !document.hidden && !suspended && !disposed && !failed;
    toy.dataset.turns = '0';
    toy.dataset.busy = 'false';
    toy.dataset.pattern = '0';
    toy.title = '点按转层 · 拖动转向 · 双击复原；方向键转向，R 复原';
    toy.setAttribute('aria-label', '活字方块：点击或按 Enter、空格转层，拖动或方向键转向，双击或按 R 复原');

    function state() {
      toy.dataset.busy = String(Boolean(turn));
      toy.dataset.turns = String(turns);
      if (failed) { toy.dataset.scene = 'fallback'; canvas.hidden = true; }
      else if (engine) { toy.dataset.scene = 'ready'; canvas.hidden = false; }
    }
    function stop() { cancelAnimationFrame(frame); frame = 0; }
    function completeTurn() {
      if (!turn) return;
      engine?.finishTurn();
      turn = null;
      state();
    }
    function draw(now) {
      frame = 0;
      if (!engine || !canDraw()) { completeTurn(); return; }
      if (turn) {
        const progress = motion.matches ? 1 : Math.min(1, (now - turn.started) / 600);
        const eased = progress < .5 ? 4 * progress ** 3 : 1 - (-2 * progress + 2) ** 3 / 2;
        engine.animateTurn(eased);
        if (progress === 1) completeTurn();
      }
      engine.render();
      if (turn) frame = requestAnimationFrame(draw);
    }
    function requestDraw() { if (!frame && engine && canDraw()) frame = requestAnimationFrame(draw); }
    function refresh() {
      stop();
      if (!canDraw()) { completeTurn(); state(); return; }
      if (engine) { engine.resize(); if (motion.matches) completeTurn(); requestDraw(); }
      else start();
    }
    function fallback() {
      completeTurn();
      savedState = engine?.snapshot() || savedState;
      failed = true;
      stop();
      engine?.dispose();
      engine = null;
      state();
    }
    async function start() {
      if (loading || engine || failed || disposed) return;
      loading = true;
      toy.dataset.scene = 'loading';
      try {
        const THREE = await import('../three.module.min.js');
        if (!canDraw()) return;
        engine = buildCube(THREE);
        if (savedState) engine.restore(savedState);
        state();
        refresh();
      } catch (error) {
        console.warn('活字方块已切换为平面互动。', error);
        fallback();
      } finally { loading = false; }
    }
    function announce(reset = false) {
      document.dispatchEvent(new CustomEvent('dawn-toy-turn', { detail: { tone: reset ? tones[0] : tones[(turns - 1) % tones.length], turns } }));
    }
    function changeLayer(event) {
      if (!selected() || turn || disposed) return;
      if (!engine) {
        if (!failed) return;
        turns++;
        toy.dataset.pattern = String(turns % 4);
        savedState = null;
        state();
        announce();
        return;
      }
      const face = event?.detail ? engine.pick(event.clientX, event.clientY) : null;
      const choice = face || [{ axis: 'z', sign: 1 }, { axis: 'y', sign: 1 }, { axis: 'x', sign: 1 }][turns % 3];
      engine.beginTurn(choice.axis, choice.sign);
      turns++;
      turn = { started: performance.now() };
      state();
      announce();
      if (motion.matches || !canDraw()) completeTurn();
      requestDraw();
    }
    function reset() {
      stop();
      completeTurn();
      engine?.reset();
      savedState = null;
      turns = 0;
      toy.dataset.pattern = '0';
      state();
      announce(true);
      requestDraw();
    }
    toy.addEventListener('click', (event) => {
      if (performance.now() < suppressClickUntil || event.detail > 1) return;
      changeLayer(event);
    });
    toy.addEventListener('dblclick', (event) => { event.preventDefault(); reset(); });
    toy.addEventListener('keydown', (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey) return;
      if (event.key === 'r' || event.key === 'R') { event.preventDefault(); reset(); return; }
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        if (!event.repeat) changeLayer();
        return;
      }
      const directions = { ArrowLeft: [-.22, 0], ArrowRight: [.22, 0], ArrowUp: [0, -.22], ArrowDown: [0, .22] };
      if (!directions[event.key]) return;
      event.preventDefault();
      if (turn) return;
      if (engine) { engine.rotateView(...directions[event.key]); requestDraw(); }
      else if (failed) toy.dataset.pattern = String((Number(toy.dataset.pattern) + 1) % 4);
    });
    toy.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 || !event.isPrimary || turn) return;
      gesture = { id: event.pointerId, x: event.clientX, y: event.clientY, lastX: event.clientX, lastY: event.clientY, touch: event.pointerType === 'touch', moved: false };
      if (!gesture.touch) toy.setPointerCapture(event.pointerId);
    });
    toy.addEventListener('pointermove', (event) => {
      if (!gesture || gesture.id !== event.pointerId) return;
      if (Math.hypot(event.clientX - gesture.x, event.clientY - gesture.y) > 5) gesture.moved = true;
      if (gesture.touch || !gesture.moved || turn || !engine) return;
      event.preventDefault();
      engine.rotateView((event.clientX - gesture.lastX) * .012, (event.clientY - gesture.lastY) * .012);
      gesture.lastX = event.clientX;
      gesture.lastY = event.clientY;
      requestDraw();
    });
    function endGesture(event) {
      if (!gesture || gesture.id !== event.pointerId) return;
      if (gesture.moved || event.type === 'pointercancel') suppressClickUntil = performance.now() + 450;
      gesture = null;
      if (toy.hasPointerCapture(event.pointerId)) toy.releasePointerCapture(event.pointerId);
    }
    toy.addEventListener('pointerup', endGesture);
    toy.addEventListener('pointercancel', endGesture);
    toy.addEventListener('lostpointercapture', endGesture);
    canvas.addEventListener('webglcontextlost', (event) => { event.preventDefault(); fallback(); });
    canvas.addEventListener('webglcontextrestored', () => {
      if (disposed) return;
      failed = false;
      toy.dataset.scene = 'loading';
      refresh();
    });
    on(EVENTS.THEME_CHANGE, refresh);
    on(EVENTS.TAB_CHANGE, refresh);
    document.addEventListener('visibilitychange', refresh);
    motion.addEventListener('change', refresh);
    const intersection = new IntersectionObserver((entries) => { visible = entries[0].isIntersecting; refresh(); }, { threshold: .05 });
    intersection.observe(toy);
    const resize = new ResizeObserver(() => { if (engine && canDraw()) { engine.resize(); requestDraw(); } });
    resize.observe(canvas);
    window.addEventListener('pagehide', (event) => {
      suspended = true;
      stop();
      completeTurn();
      if (!event.persisted) { disposed = true; intersection.disconnect(); resize.disconnect(); engine?.dispose(); engine = null; }
    });
    window.addEventListener('pageshow', () => { suspended = false; if (!disposed) refresh(); });
    state();
    refresh();

    function buildCube(T) {
      const renderer = new T.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: 'low-power' });
      const resources = new Set();
      try {
        renderer.setPixelRatio(Math.min(Math.max(devicePixelRatio || 1, 1.5), 2));
        renderer.setClearColor(0x000000, 0);
        renderer.outputColorSpace = T.SRGBColorSpace;
        renderer.toneMapping = T.ACESFilmicToneMapping;
        renderer.toneMappingExposure = 1.04;
        const own = (value) => { resources.add(value); return value; };
        const world = new T.Scene();
        const camera = new T.OrthographicCamera(-3, 3, 2.65, -2.65, .1, 40);
        camera.position.set(5, 4.1, 7);
        camera.lookAt(0, 0, 0);
        world.add(new T.HemisphereLight(0xfffbf2, 0x6b7986, 2.2));
        const light = new T.DirectionalLight(0xfff0da, 3);
        light.position.set(-4, 7, 6);
        world.add(light);
        const fill = new T.DirectionalLight(0xdce8ff, 1.3);
        fill.position.set(6, 2, -2);
        world.add(fill);
        const cube = new T.Group();
        world.add(cube);
        const base = own(new T.MeshStandardMaterial({ color: 0xd6d6cd, roughness: .61, metalness: .02 }));
        const bodyGeometry = own(new T.BoxGeometry(.92, .92, .92, 5, 5, 5));
        const position = bodyGeometry.attributes.position, normal = bodyGeometry.attributes.normal;
        for (let i = 0; i < position.count; i++) {
          const original = new T.Vector3().fromBufferAttribute(position, i);
          const center = original.clone().clampScalar(-.365, .365);
          const direction = original.clone().sub(center).normalize();
          const rounded = center.addScaledVector(direction, .095);
          position.setXYZ(i, rounded.x, rounded.y, rounded.z);
          normal.setXYZ(i, direction.x, direction.y, direction.z);
        }
        bodyGeometry.computeBoundingSphere();
        const faceShape = new T.Shape(), s = .39, r = .085;
        faceShape.moveTo(-s + r, -s); faceShape.lineTo(s - r, -s); faceShape.quadraticCurveTo(s, -s, s, -s + r);
        faceShape.lineTo(s, s - r); faceShape.quadraticCurveTo(s, s, s - r, s);
        faceShape.lineTo(-s + r, s); faceShape.quadraticCurveTo(-s, s, -s, s - r);
        faceShape.lineTo(-s, -s + r); faceShape.quadraticCurveTo(-s, -s, -s + r, -s);
        const tileGeometry = own(new T.ShapeGeometry(faceShape, 5));
        const glyphGeometry = own(new T.PlaneGeometry(.6, .6));
        const finishes = new Map();
        const finish = (hex) => {
          if (!finishes.has(hex)) finishes.set(hex, own(new T.MeshStandardMaterial({ color: hex, roughness: .54, metalness: .015 })));
          return finishes.get(hex);
        };
        const faces = [
          { axis: 'x', sign: 1, tone: 0x3157b7, rotation: [0, Math.PI / 2, 0] },
          { axis: 'x', sign: -1, tone: 0xb24f40, rotation: [0, -Math.PI / 2, 0] },
          { axis: 'y', sign: 1, tone: 0xfffefa, rotation: [-Math.PI / 2, 0, 0] },
          { axis: 'y', sign: -1, tone: 0x177969, rotation: [Math.PI / 2, 0, 0] },
          { axis: 'z', sign: 1, tone: 0xfffefa, rotation: [0, 0, 0] },
          { axis: 'z', sign: -1, tone: 0x9a6b24, rotation: [0, Math.PI, 0] }
        ];
        const pieces = [], targets = [];
        function marking(face, x, y, z) {
          if (face.axis === 'z' && face.sign === 1) {
            if (x === 0 && y === 0) return ['迹', '#3157b7'];
            if (x === 1 && y === 0) return ['录', '#177969'];
            if (x === -1 && y === 1) return ['·', '#9a6b24'];
            if (x === -1 && y === -1) return ['/', '#b24f40'];
          }
          if (face.axis === 'y' && face.sign === 1 && x === 0 && z === 0) return ['A', '#526071'];
          if (face.axis === 'x' && face.sign === 1 && y === 0 && z === 0) return ['↵', '#ffffff'];
          return null;
        }
        for (let x = -1; x <= 1; x++) for (let y = -1; y <= 1; y++) for (let z = -1; z <= 1; z++) {
          if (!x && !y && !z) continue;
          const piece = new T.Group();
          piece.position.set(x, y, z);
          cube.add(piece);
          piece.userData.grid = new T.Vector3(x, y, z);
          piece.userData.initial = [x, y, z];
          pieces.push(piece);
          const body = new T.Mesh(bodyGeometry, base);
          body.userData.piece = piece;
          piece.add(body);
          targets.push(body);
          for (const face of faces) {
            if (piece.userData.grid[face.axis] !== face.sign) continue;
            const surface = new T.Group();
            surface.position[face.axis] = face.sign * .466;
            surface.rotation.set(...face.rotation);
            piece.add(surface);
            const tile = new T.Mesh(tileGeometry, finish(face.tone));
            tile.userData.piece = piece;
            surface.add(tile);
            targets.push(tile);
            const mark = marking(face, x, y, z);
            if (!mark) continue;
            const bitmap = document.createElement('canvas');
            bitmap.width = 128;
            bitmap.height = 128;
            const context = bitmap.getContext('2d');
            context.fillStyle = mark[1];
            context.textAlign = 'center';
            context.textBaseline = 'middle';
            context.font = '600 90px "Microsoft YaHei","Segoe UI Symbol",sans-serif';
            context.fillText(mark[0], 64, 65);
            const texture = own(new T.CanvasTexture(bitmap));
            texture.colorSpace = T.SRGBColorSpace;
            const printMaterial = own(new T.MeshBasicMaterial({ map: texture, transparent: true, depthWrite: false }));
            const print = new T.Mesh(glyphGeometry, printMaterial);
            print.position.z = .003;
            surface.add(print);
          }
        }
        const ray = new T.Raycaster();
        const viewAxes = [new T.Vector3(0, 1, 0), new T.Vector3(1, 0, 0)];
        let rotating = null, width = 0, height = 0;
        function finishTurn() {
          if (!rotating) return;
          const { pivot, axis, angle, members } = rotating;
          pivot.rotation[axis] = angle;
          world.updateMatrixWorld(true);
          const rotation = new T.Matrix4().makeRotationAxis(new T.Vector3(axis === 'x' ? 1 : 0, axis === 'y' ? 1 : 0, axis === 'z' ? 1 : 0), angle);
          for (const piece of members) {
            cube.attach(piece);
            piece.userData.grid.applyMatrix4(rotation).round();
            piece.position.copy(piece.userData.grid);
            const orientation = new T.Matrix4().makeRotationFromQuaternion(piece.quaternion);
            orientation.elements = orientation.elements.map((value) => Math.round(value));
            piece.quaternion.setFromRotationMatrix(orientation).normalize();
          }
          cube.remove(pivot);
          rotating = null;
        }
        return {
          resize() {
            const w = Math.max(1, Math.round(canvas.clientWidth)), h = Math.max(1, Math.round(canvas.clientHeight));
            if (w === width && h === height) return;
            width = w;
            height = h;
            renderer.setSize(w, h, false);
            const aspect = w / h, half = Math.max(3.05, 3.05 / aspect), offset = 2 * half * Math.min(9, h * .10) / h;
            camera.left = -half * aspect;
            camera.right = half * aspect;
            camera.top = half - offset;
            camera.bottom = -half - offset;
            camera.updateProjectionMatrix();
          },
          render() { renderer.render(world, camera); },
          pick(clientX, clientY) {
            const bounds = canvas.getBoundingClientRect();
            const point = new T.Vector2((clientX - bounds.left) / bounds.width * 2 - 1, 1 - (clientY - bounds.top) / bounds.height * 2);
            world.updateMatrixWorld(true);
            camera.updateMatrixWorld(true);
            ray.setFromCamera(point, camera);
            const hit = ray.intersectObjects(targets, false)[0];
            if (!hit) return null;
            const n = hit.face.normal.clone().transformDirection(hit.object.matrixWorld).applyQuaternion(cube.quaternion.clone().invert());
            const axis = ['x', 'y', 'z'].reduce((best, key) => (Math.abs(n[key]) > Math.abs(n[best]) ? key : best), 'x');
            return { axis, sign: Math.sign(n[axis]) || 1 };
          },
          beginTurn(axis, sign) {
            const members = pieces.filter((piece) => piece.userData.grid[axis] === sign);
            const pivot = new T.Group();
            cube.add(pivot);
            world.updateMatrixWorld(true);
            for (const piece of members) pivot.attach(piece);
            rotating = { pivot, axis, angle: -sign * Math.PI / 2, members };
          },
          animateTurn(progress) { if (rotating) rotating.pivot.rotation[rotating.axis] = rotating.angle * progress; },
          finishTurn,
          rotateView(horizontal, vertical) {
            cube.quaternion.premultiply(new T.Quaternion().setFromAxisAngle(viewAxes[0], horizontal));
            cube.quaternion.premultiply(new T.Quaternion().setFromAxisAngle(viewAxes[1], vertical));
            cube.quaternion.normalize();
          },
          reset() {
            finishTurn();
            cube.quaternion.identity();
            for (const piece of pieces) {
              piece.userData.grid.set(...piece.userData.initial);
              piece.position.copy(piece.userData.grid);
              piece.quaternion.identity();
            }
          },
          snapshot() { return { view: cube.quaternion.toArray(), pieces: pieces.map((piece) => ({ grid: piece.userData.grid.toArray(), orientation: piece.quaternion.toArray() })) }; },
          restore(saved) {
            cube.quaternion.fromArray(saved.view);
            pieces.forEach((piece, i) => {
              piece.userData.grid.fromArray(saved.pieces[i].grid);
              piece.position.copy(piece.userData.grid);
              piece.quaternion.fromArray(saved.pieces[i].orientation);
            });
          },
          dispose() { resources.forEach((resource) => resource.dispose()); renderer.dispose(); }
        };
      } catch (error) { resources.forEach((resource) => resource.dispose()); renderer.dispose(); throw error; }
    }
  }

  const layer = document.getElementById('dawn-responses');
  const signature = document.getElementById('dawn-signature');
  const footer = signature?.closest('.workspace-footer');
  if (!layer && !signature) return;

  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  const lifetime = new AbortController();
  const pigments = ['#3157b7', '#b24f40', '#177969', '#9a6b24'];
  const pages = new Set(['home', 'keyboard', 'space', 'text', 'writing']);
  const seen = new Set(), echoes = new Set();
  let page = document.querySelector('[data-stats-tab][aria-selected="true"]')?.dataset.statsTab || 'home';
  let tone = pigments[0], down = null, candidate = null;
  let stamp = null, footerVisible = false, suspended = false, disposed = false;
  const light = () => root.dataset.theme === 'light';
  const available = () => light() && !document.hidden && !suspended && !disposed;
  const animated = () => available() && !motion.matches;
  const selectedText = () => { const selection = window.getSelection(); return selection && !selection.isCollapsed; };
  const excluded = 'button,a,input,textarea,select,option,label,summary,svg,canvas,dialog,'
    + '[contenteditable]:not([contenteditable="false"]),[role="button"],[role="tab"],[role="slider"],[role="switch"],'
    + '[tabindex]:not([tabindex="-1"]),.chart-panel,.lf-feature,.plot,.ov-chart,.ks-chart-card,'
    + '.ks-trend-plot,.ks-distribution-plot,.tx-trend-plot,.tx-rhythm-plot,.tx-distribution-plot,'
    + '.tx-donut-plot,.tx-source-plot,.tx-calendar-grid,.ks-heatmap,.kb-model,.kh-hands,'
    + '.chart-tooltip,.chart-readout,.floating-nav,.theme-picker,#dawn-signature';
  const blankTags = new Set(['BODY', 'MAIN', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER', 'DIV']);

  function blank(target) {
    if (!(target instanceof Element) || !blankTags.has(target.tagName) || target.closest(excluded)) return false;
    if (target.isContentEditable || document.querySelector('dialog[open]') || selectedText()) return false;
    if ([...target.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && node.textContent.trim())) return false;
    return getComputedStyle(target).cursor !== 'pointer';
  }
  function listen(target, name, action, options = {}) {
    target.addEventListener(name, action, { ...options, signal: lifetime.signal });
  }
  function forgetGesture() { down = null; candidate = null; }
  function removeEcho(item) {
    if (!echoes.delete(item)) return;
    item.animations.forEach((animation) => animation.cancel());
    item.element.remove();
  }
  function clearTemporary() {
    forgetGesture();
    [...echoes].forEach(removeEcho);
    stamp?.cancel();
    stamp = null;
  }
  function echo(x, y) {
    if (!layer || !animated() || typeof Element.prototype.animate !== 'function') return;
    if (echoes.size >= 3) removeEcho(echoes.values().next().value);
    const element = document.createElement('span');
    element.className = 'dawn-echo';
    element.setAttribute('aria-hidden', 'true');
    element.style.setProperty('--x', `${Math.max(32, Math.min(innerWidth - 32, x))}px`);
    element.style.setProperty('--y', `${Math.max(32, Math.min(innerHeight - 32, y))}px`);
    element.style.setProperty('--echo-tone', tone);
    Object.assign(element.style, { position: 'absolute', left: 'var(--x)', top: 'var(--y)', width: '48px', height: '48px', pointerEvents: 'none', color: 'var(--echo-tone)', transform: 'translate(-50%,-50%)' });
    const item = { element, animations: [] };
    echoes.add(item);
    layer.append(element);
    const ring = document.createElement('i');
    ring.className = 'dawn-echo-ring';
    Object.assign(ring.style, { position: 'absolute', inset: '6px', border: '1px solid currentColor', borderRadius: '2px', opacity: '.65' });
    element.append(ring);
    const duration = 650, easing = 'cubic-bezier(.2,.7,.3,1)';
    const play = (target, frames) => { const animation = target.animate(frames, { duration, easing, fill: 'both' }); item.animations.push(animation); return animation; };
    play(ring, [{ transform: 'scale(.76)', opacity: 0 }, { transform: 'scale(1)', opacity: .65, offset: .25 }, { transform: 'scale(1.18)', opacity: 0 }]);
    const first = pigments.indexOf(tone);
    for (let index = 0; index < 4; index++) {
      const tile = document.createElement('i'), dx = index % 2 ? 7 : -7, dy = index < 2 ? -7 : 7;
      tile.className = 'dawn-echo-tile';
      tile.style.setProperty('--dx', `${dx}px`);
      tile.style.setProperty('--dy', `${dy}px`);
      Object.assign(tile.style, { position: 'absolute', left: `${index % 2 ? 27 : 15}px`, top: `${index < 2 ? 15 : 27}px`, width: '6px', height: '6px', borderRadius: '1px', background: pigments[(first + index) % 4] });
      element.append(tile);
      play(tile, [{ transform: 'translate(0,0) scale(.7)', opacity: 0 }, { transform: 'translate(0,0) scale(1)', opacity: .85, offset: .18 }, { transform: `translate(${dx}px,${dy}px) scale(.75)`, opacity: 0 }]);
    }
    const animation = play(element, [{ transform: 'translate(-50%,-50%) scale(.94)' }, { transform: 'translate(-50%,-50%) scale(1)' }]);
    animation.onfinish = () => removeEcho(item);
    animation.oncancel = () => removeEcho(item);
  }
  function signatureState() {
    if (!signature) return;
    const shown = light() && (motion.matches || seen.has(page));
    signature.style.opacity = shown ? '1' : '0';
    signature.dataset.revealed = String(shown);
    signature.style.setProperty('--dawn-art-ink', tone);
    const seal = signature.querySelector('.dawn-seal');
    if (seal) seal.style.color = tone;
  }
  function revealSignature() {
    if (!signature || !footerVisible || !available()) return;
    const fresh = !seen.has(page);
    seen.add(page);
    signatureState();
    if (!fresh || !animated() || typeof signature.animate !== 'function') return;
    stamp?.cancel();
    const target = signature.querySelector('.dawn-seal') || signature;
    stamp = target.animate([
      { transform: 'translateY(-5px) rotate(-6deg) scale(1.1)', opacity: 0 },
      { transform: 'translateY(1px) rotate(-6deg) scale(.97)', opacity: 1, offset: .38 },
      { transform: 'translateY(0) rotate(-6deg) scale(1)', opacity: 1 }
    ], { duration: 580, easing: 'cubic-bezier(.2,.7,.3,1)' });
    const current = stamp;
    current.onfinish = current.oncancel = () => { if (stamp === current) stamp = null; };
  }
  const observer = footer ? new IntersectionObserver((entries) => {
    const entry = entries[entries.length - 1];
    footerVisible = entry.isIntersecting && entry.intersectionRatio >= .65;
    revealSignature();
  }, { threshold: [0, .65] }) : null;
  function inspectFooter() {
    footerVisible = false;
    if (footer && observer && !disposed) { observer.unobserve(footer); observer.observe(footer); }
  }
  listen(document, 'pointerdown', (event) => {
    forgetGesture();
    if (!animated() || event.defaultPrevented || event.isPrimary === false || event.button !== 0 || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey || !blank(event.target)) return;
    down = { id: event.pointerId, x: event.clientX, y: event.clientY, target: event.target, time: performance.now() };
  }, { passive: true });
  listen(document, 'pointermove', (event) => {
    if (down && event.pointerId === down.id && Math.hypot(event.clientX - down.x, event.clientY - down.y) > 6) forgetGesture();
  }, { passive: true });
  listen(document, 'pointerup', (event) => {
    const start = down;
    down = null;
    if (!start || event.pointerId !== start.id || event.target !== start.target || event.defaultPrevented || performance.now() - start.time > 350 || Math.hypot(event.clientX - start.x, event.clientY - start.y) > 6 || !blank(event.target)) return;
    candidate = { x: event.clientX, y: event.clientY, target: event.target, time: performance.now() };
  }, { passive: true });
  listen(document, 'click', (event) => {
    const tap = candidate;
    candidate = null;
    if (!tap || event.defaultPrevented || event.detail !== 1 || event.target !== tap.target || performance.now() - tap.time > 250 || !blank(event.target)) return;
    echo(tap.x, tap.y);
  });
  for (const name of ['pointercancel', 'dragstart', 'contextmenu']) listen(document, name, forgetGesture, { passive: true });
  listen(document, 'scroll', forgetGesture, { capture: true, passive: true });
  listen(window, 'blur', forgetGesture);
  listen(document, 'dawn-toy-turn', (event) => {
    const next = typeof event.detail?.tone === 'string' ? event.detail.tone.toLowerCase() : '';
    if (!pigments.includes(next)) return;
    tone = next;
    root.style.setProperty('--dawn-art-ink', tone);
    signatureState();
  });
  listen(document, EVENTS.TAB_CHANGE, (event) => {
    if (!pages.has(event.detail)) return;
    page = event.detail;
    clearTemporary();
    signatureState();
    inspectFooter();
  });
  function refresh() { clearTemporary(); signatureState(); if (available()) inspectFooter(); }
  listen(document, EVENTS.THEME_CHANGE, refresh);
  listen(document, 'visibilitychange', refresh);
  listen(motion, 'change', refresh);
  listen(window, 'pagehide', (event) => {
    suspended = true;
    clearTemporary();
    if (!event.persisted) { disposed = true; observer?.disconnect(); lifetime.abort(); }
  });
  listen(window, 'pageshow', () => { suspended = false; if (!disposed) refresh(); });
  root.style.setProperty('--dawn-art-ink', tone);
  signatureState();
  inspectFooter();
}
