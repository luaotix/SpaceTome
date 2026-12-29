/* A quiet, miniature typewriter: its fixed greeting is a toy, never input data.
 * No frame is requested while the machine is idle. */
import { EVENTS, on } from '../shared/events.js';

export function initForestTypewriter() {
  if (typeof document === 'undefined') return;
  const root = document.documentElement, toy = document.getElementById('forest-toy');
  const canvas = document.getElementById('forest-toy-canvas');
  const hint = toy?.querySelector('.forest-toy-hint');
  const flat = document.getElementById('forest-toy-fallback');
  if (!toy || !canvas) return;
  const motion = matchMedia('(prefers-reduced-motion: reduce)'), phrase = '森屿来信';
  let engine = null, loading = false, failed = false, visible = false, suspended = false, disposed = false;
  let frame = 0, action = null, strokes = 0, line = 0, gesture = null, suppressClickUntil = 0, savedView = null;
  const selected = () => root.dataset.theme === 'forest';
  const canDraw = () => selected() && visible && !document.hidden && !suspended && !disposed;
  toy.title = '点按敲一字 · 四字后回车进纸 · 拖动微调视角 · 双击或 R 复原';

  function state() {
    toy.dataset.busy = String(Boolean(action));
    toy.dataset.strokes = String(strokes);
    toy.dataset.line = String(line);
    const printed = action && !action.inked ? action.previous : strokes;
    if (hint) hint.textContent = printed ? phrase.slice(0, printed) + (printed === phrase.length ? ' ↵' : '') : '敲一字';
    const copy = document.getElementById('forest-paper-copy');
    if (copy) copy.textContent = phrase.slice(0, printed);
    toy.setAttribute('aria-label', `机械打字机：${strokes === 4 ? '点击或按 Enter、空格回车进纸' : `点击或按 Enter、空格键入“${phrase[strokes]}”`}；拖动或方向键微调视角，双击或按 R 复原`);
    if (failed) { toy.dataset.scene = 'fallback'; canvas.hidden = true; }
    else if (engine) { toy.dataset.scene = 'ready'; canvas.hidden = false; }
  }
  function stop() { cancelAnimationFrame(frame); frame = 0; }
  function complete() { if (action) { engine?.finish(); action = null; state(); } }
  function draw(now) {
    frame = 0;
    if (!engine || !canDraw()) { complete(); return; }
    if (action) {
      const progress = motion.matches ? 1 : Math.max(0, Math.min(1, (now - action.started) / action.duration));
      const ease = t => t * t * (3 - 2 * t);
      const part = (start, end) => ease(Math.max(0, Math.min(1, (progress - start) / (end - start))));
      // The key starts moving first. The ribbon lifts just before the slug
      // strikes, and the escapement advances only after the impression.
      const returning = action.previous === phrase.length;
      const travel = returning ? part(.08, .93) : part(.38, .9);
      const strike = returning ? 0 : part(.09, .36) * (1 - part(.36, .64));
      const depth = returning ? 0 : part(0, .26) * (1 - part(.42, .79));
      const feed = returning ? part(.15, .77) : 0;
      if (!action.inked && progress >= (returning ? .55 : .36)) {
        action.inked = true;
        engine.printPage(strokes, line);
        state();
      }
      engine.animate({ previous: action.previous, travel, depth, strike, feed, returning });
      if (progress === 1) complete();
    }
    engine.render();
    if (action) frame = requestAnimationFrame(draw);
  }
  function requestDraw() { if (!frame && engine && canDraw()) frame = requestAnimationFrame(draw); }
  function refresh() {
    stop();
    if (!canDraw()) { complete(); state(); return; }
    if (engine) { engine.resize(); if (motion.matches) complete(); requestDraw(); }
    else start();
  }
  function fallback() {
    complete();
    savedView = engine?.snapshot() || savedView;
    failed = true;
    stop();
    engine?.dispose();
    engine = buildFlatMachine();
    if (savedView) engine.restore(savedView);
    engine.setPage(strokes, line);
    state();
    requestDraw();
  }
  async function start() {
    if (loading || engine || failed || disposed) return;
    loading = true;
    toy.dataset.scene = 'loading';
    try {
      const THREE = await import('../three.module.min.js');
      if (!canDraw()) return;
      const context = canvas.getContext('webgl2', { alpha: true, antialias: true, powerPreference: 'low-power' });
      if (!context) { fallback(); return; }
      engine = buildTypewriter(THREE, context);
      if (savedView) engine.restore(savedView);
      engine.setPage(strokes, line);
      state();
      refresh();
    } catch (error) {
      console.warn('森屿打字机已切换为平面互动。', error);
      fallback();
    } finally { loading = false; }
  }
  function strike() {
    // The first tap may arrive before Three.js. The inline paper already
    // accepts ink, and setPage() restores that line once the scene is ready.
    if (!selected() || action || disposed) return;
    const previous = strokes, returning = strokes === phrase.length;
    if (returning) { strokes = 0; line++; } else strokes++;
    if (engine) {
      action = { started: performance.now(), duration: returning ? 580 : 430, previous, inked: false };
      if (motion.matches || !canDraw()) complete();
      requestDraw();
    }
    state();
  }
  function reset() {
    stop();
    complete();
    strokes = 0;
    line = 0;
    savedView = null;
    engine?.reset();
    state();
    requestDraw();
  }
  toy.addEventListener('click', (event) => { if (performance.now() >= suppressClickUntil && event.detail < 2) strike(); });
  toy.addEventListener('dblclick', (event) => { event.preventDefault(); reset(); });
  toy.addEventListener('keydown', (event) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === 'r' || event.key === 'R') { event.preventDefault(); reset(); return; }
    if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); if (!event.repeat) strike(); return; }
    const direction = { ArrowLeft: [-.09, 0], ArrowRight: [.09, 0], ArrowUp: [0, -.06], ArrowDown: [0, .06] }[event.key];
    if (direction) { event.preventDefault(); if (!action && engine) { engine.rotateView(...direction); requestDraw(); } }
  });
  toy.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || !event.isPrimary || action) return;
    gesture = { id: event.pointerId, x: event.clientX, y: event.clientY, lastX: event.clientX, lastY: event.clientY, touch: event.pointerType === 'touch', moved: false };
    if (!gesture.touch) toy.setPointerCapture(event.pointerId);
  });
  toy.addEventListener('pointermove', (event) => {
    if (!gesture || gesture.id !== event.pointerId) return;
    if (Math.hypot(event.clientX - gesture.x, event.clientY - gesture.y) > 5) gesture.moved = true;
    if (gesture.touch || !gesture.moved || action || !engine) return;
    event.preventDefault();
    engine.rotateView((event.clientX - gesture.lastX) * .008, (event.clientY - gesture.lastY) * .006);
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
  for (const name of ['pointerup', 'pointercancel', 'lostpointercapture']) toy.addEventListener(name, endGesture);
  canvas.addEventListener('webglcontextlost', (event) => { event.preventDefault(); fallback(); });
  canvas.addEventListener('webglcontextrestored', () => {
    if (disposed || !failed) return;
    complete();
    savedView = engine.snapshot();
    engine.dispose();
    engine = null;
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
    complete();
    if (!event.persisted) { disposed = true; intersection.disconnect(); resize.disconnect(); engine?.dispose(); engine = null; }
  });
  window.addEventListener('pageshow', () => { suspended = false; if (!disposed) refresh(); });
  state();
  refresh();

  function orientation(apply) {
    let yaw = 0, pitch = 0;
    function restore(view) {
      yaw = Math.max(-.28, Math.min(.28, view.yaw));
      pitch = Math.max(-.11, Math.min(.11, view.pitch));
      apply(yaw, pitch);
    }
    return {
      rotateView(horizontal, vertical) { restore({ yaw: yaw + horizontal, pitch: pitch + vertical }); },
      snapshot: () => ({ yaw, pitch }),
      restore,
      reset() { restore({ yaw: 0, pitch: 0 }); this.setPage(0, 0); }
    };
  }

  // Keep the illustrated version fully operable even when the graphics
  // context is lost mid-stroke. Its four keys share the same timing as WebGL.
  function buildFlatMachine() {
    const keys = [7, 8, 8, 7].map((size, row) => Array.from({ length: size }, (_, i) =>
      `<ellipse cx="${56 + (i - (size - 1) / 2) * (7.6 + row * .4)}" cy="${53 + row * 6}" rx="3.1" ry="2.18"/>`
    ).join('')).join('');
    flat.innerHTML = `<svg viewBox="0 0 112 96">
      <defs>
        <linearGradient id="typist-enamel" x2=".25" y2="1">
          <stop stop-color="#77a48b"/><stop offset=".22" stop-color="#36755b"/>
          <stop offset=".9" stop-color="#20563f"/><stop offset="1" stop-color="#10382f"/>
        </linearGradient>
        <linearGradient id="typist-brass"><stop stop-color="#b89452"/><stop offset=".48" stop-color="#f3d99f"/><stop offset="1" stop-color="#a18142"/></linearGradient>
      </defs>
      <g class="type-body" stroke-linejoin="round">
        <g class="type-carriage">
          <path d="M31 36Q33 22 29 4Q55 6 83 4Q79 20 81 36" fill="#fff9e8" stroke="#b6b69c" stroke-width=".8"/>
          <path d="M36 10H76M36 21H76M36 31H76" stroke="#aebbaf" stroke-width=".6"/>
          <g text-anchor="middle" font-family="Microsoft YaHei, sans-serif" font-size="9">
            <text class="type-previous" x="56" y="19.5" fill="#7d887f"></text>
            <text id="forest-paper-copy" x="56" y="30" fill="#22523e"></text>
          </g>
          <path d="M16 38H96" stroke="#7e9489" stroke-width="3"/>
          <rect x="23" y="34" width="66" height="9" rx="4.5" fill="#20312c"/>
          <path d="M21 33V43M91 33V43M26 35V41M86 35V41" stroke="#526a5c" stroke-width="5"/>
          <path d="M22 32V39M90 32V39" stroke="#b7bda6" stroke-width=".8"/>
          <path d="M86 36H26L13 32" fill="none" stroke="#b7bbaa" stroke-width="1.8"/>
          <path d="M37 33V39M75 33V39M11 32H17" stroke="url(#typist-brass)" stroke-width="3"/>
        </g>
        <path d="M23 42Q23 40 27 40H85Q88 40 89 42L101 75Q102 83 96 83H16Q10 83 11 75Z" fill="url(#typist-enamel)" stroke="#22503f"/>
        <path d="M16 76L27 46H85L96 76Z" fill="#162e29" stroke="#86a38c"/>
        <g fill="#19312a" stroke="#ddc488"><ellipse cx="35" cy="43" rx="7" ry="3.4"/><ellipse cx="77" cy="43" rx="7" ry="3.4"/></g>
        <g class="type-ribbon"><path d="M34 44H78" stroke="#213c30" stroke-width="4"/><path d="M34 45H78" stroke="#b74366" stroke-width="2.7"/><path d="M44 42V47M68 42V47" stroke="#c8bb96" stroke-width="1.5"/></g>
        <path class="type-hammer" d="M56 49V44H54H58" stroke="#e5d5b3" stroke-width="1.5"/>
        <g class="type-keys" fill="#fff1ce" stroke="#b5b39f" stroke-width=".9">${keys}</g>
        <rect x="36" y="74.5" width="40" height="3.4" rx="1.7" fill="#f5e3bf"/>
        <rect x="48" y="79.2" width="16" height="2.8" rx="1.2" fill="url(#typist-brass)"/>
        <path d="M51 80.6H61" stroke="#42715b" stroke-width="1.2"/>
      </g></svg>`;
    const body = flat.querySelector('.type-body'), carriage = flat.querySelector('.type-carriage');
    const ribbon = flat.querySelector('.type-ribbon'), hammer = flat.querySelector('.type-hammer');
    const previous = flat.querySelector('.type-previous'), copy = flat.querySelector('#forest-paper-copy');
    const caps = flat.querySelectorAll('.type-keys ellipse');
    function translate(element, x, y) { element.setAttribute('transform', `translate(${x} ${y})`); }
    function printPage(count, completed) {
      previous.textContent = completed ? phrase : '';
      copy.textContent = phrase.slice(0, count);
    }
    function setPage(count, completed) {
      printPage(count, completed);
      translate(carriage, -count * 1.8, 0);
      translate(ribbon, 0, 0);
      translate(hammer, 0, 0);
      for (const cap of caps) cap.removeAttribute('transform');
    }
    return {
      ...orientation((yaw, pitch) => {
        body.setAttribute('transform', `translate(56 45) skewX(${yaw * 24}) scale(1 ${1 - pitch * .55}) translate(-56 -45)`);
      }),
      setPage, printPage,
      animate({ previous, travel, depth, strike, feed, returning }) {
        translate(carriage, -1.8 * (returning ? previous * (1 - travel) : previous + travel), -Math.sin(feed * Math.PI) * 2.7);
        translate(ribbon, 0, -strike * 3);
        translate(hammer, 0, -strike * 5);
        if (!returning) translate(caps[[15, 10, 23, 6][previous]], 0, depth * 2);
      },
      finish() { setPage(strokes, line); },
      resize() {}, render() {}, dispose() {}
    };
  }

  function buildTypewriter(T, context) {
    const renderer = new T.WebGLRenderer({ canvas, context, alpha: true });
    const resources = new Set();
    try {
      renderer.setPixelRatio(Math.min(Math.max(devicePixelRatio || 1, 1.5), 2));
      renderer.setClearColor(0x000000, 0);
      renderer.outputColorSpace = T.SRGBColorSpace;
      renderer.toneMapping = T.ACESFilmicToneMapping;
      renderer.toneMappingExposure = 1.06;
      const own = (value) => { resources.add(value); return value; };
      const world = new T.Scene(), machine = new T.Group();
      world.add(machine);
      const camera = new T.OrthographicCamera(-3.2, 3.2, 2.8, -2.8, .1, 40);
      camera.position.set(3.05, 4.8, 7.6);
      camera.lookAt(0, 1.36, 0);
      world.add(new T.HemisphereLight(0xfffae8, 0x456451, 2.2));
      const keyLight = new T.DirectionalLight(0xffefcf, 3.4);
      keyLight.position.set(-4, 7, 6);
      world.add(keyLight);
      const fill = new T.DirectionalLight(0xe2edee, 1.5);
      fill.position.set(5, 3, -4);
      world.add(fill);
      const material = (color, roughness = .45, metalness = .08) => own(new T.MeshStandardMaterial({ color, roughness, metalness }));
      const enamel = material(0x18503c, .27, .16), sage = material(0x49755e, .36, .16), cream = material(0xffebc2, .43, .04);
      const steel = material(0xc3c9c1, .31, .42), dark = material(0x14211f, .73, .03), berry = material(0xac284a, .65, .02), brass = material(0xddab56, .32, .42);
      const glint = material(0x91b09b, .3, .36), shadow = material(0x0b2a22, .48, .14);
      function mesh(geometry, finish, parent = machine) { own(geometry); const object = new T.Mesh(geometry, finish); parent.add(object); return object; }
      function roundedBox(w, h, d, r, finish, parent = machine) {
        // Sample each bevel separately. With uniform subdivisions the bevel
        // of a long, low part would otherwise span a quarter of the case.
        r = Math.min(w / 2, h / 2, d / 2, r);
        const geometry = new T.BoxGeometry(w, h, d, 5, 5, 5), position = geometry.attributes.position, normal = geometry.attributes.normal;
        const edge = (v, size) => Math.sign(v) * (size / 2 - r * Math.min(1, Math.round((.5 - Math.abs(v) / size) * 5) / 2));
        for (let i = 0; i < position.count; i++) {
          const point = new T.Vector3(edge(position.getX(i), w), edge(position.getY(i), h), edge(position.getZ(i), d));
          const center = new T.Vector3(T.MathUtils.clamp(point.x, -w / 2 + r, w / 2 - r), T.MathUtils.clamp(point.y, -h / 2 + r, h / 2 - r), T.MathUtils.clamp(point.z, -d / 2 + r, d / 2 - r));
          const direction = point.clone().sub(center).normalize();
          center.addScaledVector(direction, r);
          position.setXYZ(i, center.x, center.y, center.z);
          normal.setXYZ(i, direction.x, direction.y, direction.z);
        }
        geometry.computeBoundingSphere();
        return mesh(geometry, finish, parent);
      }
      function beam(a, b, r, finish, parent = machine) {
        const start = new T.Vector3(...a), end = new T.Vector3(...b), delta = end.clone().sub(start);
        const object = mesh(new T.CylinderGeometry(r, r, delta.length(), 10), finish, parent);
        object.position.copy(start.add(end).multiplyScalar(.5));
        object.quaternion.setFromUnitVectors(new T.Vector3(0, 1, 0), delta.normalize());
        return object;
      }
      roundedBox(3.96, .22, 2.36, .098, shadow).position.set(0, .17, .12);
      roundedBox(4.05, .45, 2.45, .15, enamel).position.set(0, .38, .12);
      roundedBox(3.52, .56, .84, .17, sage).position.set(0, .78, -.68);
      roundedBox(3.73, .035, .035, .017, glint).position.set(0, .542, 1.312);
      const deck = roundedBox(3.42, .12, 1.66, .05, dark);
      deck.position.set(0, .63, .37);
      deck.rotation.x = .16;
      for (const side of [-1, 1]) {
        const rail = roundedBox(.39, .41, 2.31, .14, enamel);
        rail.position.set(side * 1.79, .62, .1);
        rail.rotation.x = .11;
        beam([side * 1.703, .74, 1.1], [side * 1.703, .953, -.86], .019, glint);
        roundedBox(.3, .12, .48, .05, dark).position.set(side * 1.46, .035, .73);
        beam([side * .332, .363, 1.368], [side * .332, .363, 1.394], .025, shadow);
        beam([side * 1.72, .36, 1.337], [side * 1.72, .36, 1.356], .052, brass);
        beam([side * 1.72, .36, 1.356], [side * 1.72, .36, 1.366], .023, shadow);
      }
      roundedBox(.8, .18, .04, .02, brass).position.set(0, .363, 1.36);
      roundedBox(.48, .073, .018, .009, enamel).position.set(0, .363, 1.384);

      const keyPositions = [];
      [7, 8, 8, 7].forEach((count, row) => {
        for (let column = 0; column < count; column++) keyPositions.push(new T.Vector3((column - (count - 1) / 2) * .374, .698 + row * .078, .94 - row * .356));
      });
      const turned = profile => own(new T.LatheGeometry(profile.map(([r, y]) => new T.Vector2(r, y)), 20));
      const keyGeometry = turned([[.132, -.027], [.125, .028], [.111, .047], [.089, .048], [.054, .038], [0, .029]]);
      const rimGeometry = turned([[.13, -.069], [.154, -.047], [.154, .012], [.146, .027], [.13, .028], [.121, .018]]);
      const keys = own(new T.InstancedMesh(keyGeometry, cream, keyPositions.length));
      const rims = own(new T.InstancedMesh(rimGeometry, steel, keyPositions.length));
      machine.add(keys, rims);
      const transform = new T.Object3D();
      keyPositions.forEach((_, index) => keyDepth(index, 0));
      const space = roundedBox(1.78, .09, .18, .04, cream);
      space.position.set(0, .61, 1.18);
      const reels = [], ribbon = new T.Group();
      machine.add(ribbon);
      for (const side of [-1, 1]) {
        const reel = new T.Group();
        reel.position.set(side * 1.19, 1.081, -.47);
        machine.add(reel);
        reels.push(reel);
        mesh(new T.CylinderGeometry(.295, .295, .119, 28), dark, reel);
        mesh(new T.CylinderGeometry(.078, .086, .165, 16), brass, reel);
        mesh(new T.TorusGeometry(.26, .015, 6, 28).rotateX(Math.PI / 2), steel, reel).position.y = .063;
        for (let i = 0; i < 3; i++) {
          const angle = i * Math.PI * 2 / 3;
          beam([0, .065, 0], [.25 * Math.cos(angle), .065, .25 * Math.sin(angle)], .022, sage, reel);
        }
        beam([side * .39, 1.06, -.595], [side * .39, 1.314, -.595], .033, steel, ribbon);
        beam([side * 1.03, 1.126, -.27], [side * .393, 1.208, -.625], .032, berry);
      }
      roundedBox(.82, .072, .04, .012, dark, ribbon).position.set(0, 1.24, -.62);
      roundedBox(.82, .088, .04, .012, berry, ribbon).position.set(0, 1.165, -.62);
      const basket = mesh(new T.TorusGeometry(.67, .025, 8, 36, Math.PI), steel);
      basket.rotation.x = Math.PI / 2;
      basket.position.set(0, .95, -.29);
      const armPivot = new T.Group();
      machine.add(armPivot);
      armPivot.position.set(0, .68, -.22);
      armPivot.rotation.x = -1.45;
      const arm = roundedBox(.048, .78, .05, .015, steel, armPivot);
      arm.position.y = .39;
      const typeSlug = roundedBox(.13, .11, .09, .018, dark, armPivot);
      typeSlug.position.y = .79;

      const carriage = new T.Group();
      machine.add(carriage);
      const roller = new T.Group();
      carriage.add(roller);
      roller.position.set(0, 1.255, -.88);
      mesh(new T.CylinderGeometry(.19, .19, 3.17, 32).rotateZ(Math.PI / 2), dark, roller);
      const rollerStripe = mesh(new T.BoxGeometry(2.95, .023, .031), sage, roller);
      rollerStripe.position.set(0, .18, .02);
      beam([-1.57, 1.475, -.819], [1.57, 1.475, -.819], .035, steel, carriage);
      for (const side of [-1, 1]) {
        beam([side * 1.52, 0, 0], [side * 1.94, 0, 0], .082, steel, roller);
        beam([side * 1.58, 1.23, -.831], [side * 1.58, 1.465, -.82], .049, steel, carriage);
        roundedBox(.12, .261, .093, .044, brass, carriage).position.set(side * 1.07, 1.505, -.836);
        const grip = new T.CylinderGeometry(.243, .243, .201, 36);
        const gripPosition = grip.attributes.position;
        for (let i = 0; i < gripPosition.count; i++) {
          const phase = Math.atan2(gripPosition.getX(i), gripPosition.getZ(i));
          if (Math.cos(phase * 18) < 0) gripPosition.setXYZ(i, gripPosition.getX(i) * .86, gripPosition.getY(i), gripPosition.getZ(i) * .86);
        }
        grip.computeVertexNormals();
        mesh(grip.rotateZ(Math.PI / 2), shadow, roller).position.x = side * 1.815;
        mesh(new T.CylinderGeometry(.159, .159, .025, 22).rotateZ(Math.PI / 2), brass, roller).position.x = side * 1.916;
        mesh(new T.CylinderGeometry(.113, .113, .025, 22).rotateZ(Math.PI / 2), dark, roller).position.x = side * 1.931;
      }
      beam([-1.51, 1.31, -.84], [-1.94, 1.4, -.41], .035, steel, carriage);
      roundedBox(.3, .08, .14, .035, cream, carriage).position.set(-1.96, 1.41, -.38);
      beam([-1.64, 1.02, -1.05], [1.64, 1.02, -1.05], .032, steel, carriage);

      const paperCanvas = document.createElement('canvas');
      paperCanvas.width = 512;
      paperCanvas.height = 384;
      const paperContext = paperCanvas.getContext('2d'), paperTexture = own(new T.CanvasTexture(paperCanvas));
      paperTexture.colorSpace = T.SRGBColorSpace;
      const paperMaterial = own(new T.MeshBasicMaterial({ map: paperTexture, toneMapped: false, side: T.DoubleSide }));
      const paperGeometry = new T.PlaneGeometry(2.82, 1.74, 16, 16), paperVertices = paperGeometry.attributes.position;
      for (let i = 0; i < paperVertices.count; i++) {
        const x = paperVertices.getX(i), y = paperVertices.getY(i);
        paperVertices.setZ(i, Math.sin((y + .87) / 1.74 * Math.PI) * .14 + x * x * .044);
      }
      paperGeometry.computeVertexNormals();
      const paper = mesh(paperGeometry, paperMaterial, carriage);
      paper.position.set(0, 2.065, -1.127);
      paper.rotation.x = -.12;
      function printPage(count, completed) {
        const sheet = paperContext.createLinearGradient(0, 0, 24, 384);
        sheet.addColorStop(0, '#eee7d4');
        sheet.addColorStop(.14, '#fffcef');
        sheet.addColorStop(.66, '#fff7e3');
        sheet.addColorStop(1, '#ada990');
        paperContext.fillStyle = sheet; paperContext.fillRect(0, 0, 512, 384);
        paperContext.strokeStyle = '#938e74'; paperContext.lineWidth = 8;
        paperContext.strokeRect(2, 2, 508, 380);
        paperContext.fillStyle = '#9ba996';
        for (const y of [65, 168, 272]) paperContext.fillRect(48, y, 416, 4);
        paperContext.fillStyle = '#ae5165'; paperContext.fillRect(48, 64, 72, 6);
        paperContext.font = 'bold 89px "Microsoft YaHei","Segoe UI",sans-serif';
        paperContext.textAlign = 'left'; paperContext.textBaseline = 'middle';
        if (completed) { paperContext.fillStyle = '#778178'; paperContext.fillText(phrase, 78, 119); }
        paperContext.fillStyle = '#143f33'; paperContext.fillText(phrase.slice(0, count), 78, 222);
        paperTexture.needsUpdate = true;
      }
      let width = 0, height = 0, pressed = null;
      const keySequence = [15, 10, 23, 6];
      function keyDepth(index, depth) {
        transform.position.copy(keyPositions[index]); transform.position.y -= depth; transform.rotation.set(.16, 0, 0); transform.updateMatrix();
        keys.setMatrixAt(index, transform.matrix); keys.instanceMatrix.needsUpdate = true;
        rims.setMatrixAt(index, transform.matrix); rims.instanceMatrix.needsUpdate = true;
      }
      function setPage(count, completed) {
        carriage.position.x = -count * .13;
        paper.position.y = 2.065;
        roller.rotation.x = completed * 1.16;
        for (const reel of reels) reel.rotation.y = (completed * phrase.length + count) * .42;
        armPivot.rotation.x = -1.45;
        ribbon.position.y = 0;
        if (pressed !== null) keyDepth(pressed, 0);
        pressed = null;
        printPage(count, completed);
      }
      return {
        ...orientation((yaw, pitch) => machine.rotation.set(pitch, yaw, 0)),
        resize() {
          const w = Math.max(1, Math.round(canvas.clientWidth)), h = Math.max(1, Math.round(canvas.clientHeight));
          if (w === width && h === height) return;
          width = w; height = h; renderer.setSize(w, h, false);
          const aspect = w / h, half = Math.max(2.38, 2.7 / aspect);
          camera.left = -half * aspect; camera.right = half * aspect; camera.top = half; camera.bottom = -half; camera.updateProjectionMatrix();
        },
        setPage, printPage,
        animate({ previous, travel, depth, strike, feed, returning }) {
          if (returning) {
            carriage.position.x = -previous * .13 * (1 - travel);
            paper.position.y = 2.065 + Math.sin(feed * Math.PI) * .13;
            roller.rotation.x = (line - 1 + feed) * 1.16;
          } else {
            pressed = keySequence[previous];
            keyDepth(pressed, depth * .106);
            armPivot.rotation.x = -1.45 + strike * .91;
            ribbon.position.y = strike * .162;
            for (const reel of reels) reel.rotation.y = (line * phrase.length + previous + travel) * .42;
            carriage.position.x = -(previous + travel) * .13;
          }
        },
        finish() { setPage(strokes, line); },
        render() { renderer.render(world, camera); },
        dispose() { resources.forEach((resource) => resource.dispose()); renderer.dispose(); }
      };
    } catch (error) { resources.forEach((resource) => resource.dispose()); renderer.dispose(); throw error; }
  }
}
