import { T, opticalBench } from './optics.js';
import { armillary, armillaryScale } from './armillary-art.js';
import { buildInstrument } from './instruments.js';

export function createRenderer(canvas) {
  const renderer = new T.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: 'low-power' });
  const kit = opticalBench(renderer);
  const world = new T.Scene(), camera = new T.OrthographicCamera(-3, 3, 2, -2, .1, 36);
  camera.position.set(0, 0, 12);
  renderer.setClearColor(0x000000, 0);
  renderer.outputColorSpace = T.SRGBColorSpace;
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.13;
  world.add(new T.HemisphereLight(0xd9f3ff, 0x615341, 1.48));
  const key = new T.DirectionalLight(0xffe2b3, 2.5);
  key.position.set(-4, 5, 5);
  world.add(key);
  const rim = new T.DirectionalLight(0x73d5dc, 2.1);
  rim.position.set(3, 2, -2);
  world.add(rim);
  kit.environment(world);
  const stage = kit.group(world), instruments = new Map(), ray = new T.Raycaster(), pointer = new T.Vector2();
  const rainGeo = new T.BufferGeometry(), rainVertices = [];
  for (let i = 0; i < 42; i++) {
    const x = 2.22 + (i * 39 % 90) / 58, y = -2.4 + (i * 73 % 120) / 21;
    rainVertices.push(x, y, -1.95, x - .014, y - .094, -1.95);
  }
  rainGeo.setAttribute('position', new T.Float32BufferAttribute(rainVertices, 3));
  const rain = new T.LineSegments(kit.keep(rainGeo), kit.keep(new T.LineBasicMaterial({ color: 0xbcdaf4, transparent: true, opacity: .26 })));
  world.add(rain);
  let active = null, width = 0, height = 0, density = 0, homeFraming = null;
  function resize(home) {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w || !h)
      return;
    const d = Math.min(devicePixelRatio || 1, 1.55, Math.sqrt(1450000 / (w * h)));
    if (w === width && h === height && d === density && homeFraming === home)
      return;
    homeFraming = home;
    width = w;
    height = h;
    density = d;
    renderer.setPixelRatio(d);
    renderer.setSize(w, h, false);
    const aspect = w / h, half = home ? h / (2 * armillaryScale(w, h)) : Math.max(1.96, 2.87 / aspect);
    const centre = home ? armillary.viewY : 0;
    camera.left = -half * aspect;
    camera.right = half * aspect;
    camera.top = centre + half;
    camera.bottom = centre - half;
    camera.updateProjectionMatrix();
  }
  function select(page) {
    if (active?.page === page)
      return;
    if (active)
      active.group.visible = false;
    if (!instruments.has(page)) {
      const group = kit.group(stage);
      instruments.set(page, { page, group, model: buildInstrument(kit, group, page) });
    }
    active = instruments.get(page);
    active.group.visible = true;
  }
  return {
    render(frame) {
      resize(frame.data.page === 'home');
      select(frame.data.page);
      const p = frame.intro;
      stage.position.set((1 - p) * .46, armillary.restY - (1 - p) * .19, 0);
      const scale = 1 - (1 - p) * .23;
      stage.scale.setScalar(scale);
      stage.rotation.y = (1 - p) * -.26;
      rain.visible = active.page === 'home' || active.page === 'keyboard';
      rain.position.y = .65 - (frame.t * .49 % 1.3);
      active.model.frame(frame, width);
      renderer.render(world, camera);
    },
    pick(x, y, data) {
      if (active?.page !== data.page || !active.model.surface || !width || !height)
        return null;
      pointer.set(x * 2 - 1, 1 - y * 2);
      ray.setFromCamera(pointer, camera);
      const hit = ray.intersectObject(active.model.surface, false)[0];
      return hit ? active.model.pick(hit.uv, data) : null;
    },
    dispose() { kit.dispose(); renderer.dispose(); }
  };
}
