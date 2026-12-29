import * as T from '../../three.module.min.js';
export { T };
export const turn = Math.PI * 2;
export function opticalBench(renderer) {
  const resources = new Set();
  const keep = asset => (resources.add(asset), asset);
  function metal(color, roughness = .29, metalness = .78, extra = {}) {
    return keep(new T.MeshStandardMaterial({ color, roughness, metalness, ...extra }));
  }
  const gold = metal(0xd2a254), lightGold = metal(0xf4d597, .21), bronze = metal(0x85513c, .37);
  const enamel = metal(0x124a58, .19, .50), navy = metal(0x10263c, .26, .38);
  const pearl = metal(0xcaefdb, .19, .36, { emissive: 0x527e73, emissiveIntensity: .31 });
  const unlit = (color, options = {}) => keep(new T.MeshBasicMaterial({ color, ...options }));
  const group = (parent, x = 0, y = 0, z = 0) => {
    const o = new T.Group();
    parent.add(o);
    o.position.set(x, y, z);
    return o;
  };
  const mesh = (parent, geo, material, x = 0, y = 0, z = 0) => {
    const o = new T.Mesh(keep(geo), material);
    o.position.set(x, y, z);
    parent.add(o);
    return o;
  };
  const ring = (parent, r, tube, mat, x = 0, y = 0, z = 0) => mesh(parent, new T.TorusGeometry(r, tube, 9, 96), mat, x, y, z);
  const cylinder = (parent, top, bottom, height, mat, x = 0, y = 0, z = 0) => mesh(parent, new T.CylinderGeometry(top, bottom, height, 48), mat, x, y, z);
  const ball = (parent, radius, mat, x = 0, y = 0, z = 0) => mesh(parent, new T.SphereGeometry(radius, 28, 18), mat, x, y, z);
  const bar = (parent, a, b, r, mat) => {
    const start = new T.Vector3(...a), end = new T.Vector3(...b), direction = end.clone().sub(start);
    const o = cylinder(parent, r, r, direction.length(), mat);
    o.position.copy(start).lerp(end, .5);
    o.quaternion.setFromUnitVectors(new T.Vector3(0, 1, 0), direction.normalize());
    return o;
  };
  const ticks = (parent, radius, count, material, z = 0) => {
    const vertices = [];
    for (let i = 0; i < count; i++) {
      const a = i * turn / count, s = radius - (i % 5 ? .043 : .105);
      vertices.push(Math.cos(a) * s, Math.sin(a) * s, z, Math.cos(a) * radius, Math.sin(a) * radius, z);
    }
    const geo = keep(new T.BufferGeometry());
    geo.setAttribute('position', new T.Float32BufferAttribute(vertices, 3));
    const lines = new T.LineSegments(geo, keep(new T.LineBasicMaterial({ color: material.color })));
    parent.add(lines);
    return lines;
  };
  const texture = canvas => {
    const tx = keep(new T.CanvasTexture(canvas));
    tx.colorSpace = T.SRGBColorSpace;
    tx.anisotropy = Math.min(4, renderer.capabilities.getMaxAnisotropy());
    return tx;
  };
  function turned(parent, profile, mat, x = 0, y = 0, z = 0) {
    return mesh(parent, new T.LatheGeometry(profile.map(([r, h]) => new T.Vector2(r, h)), 64), mat, x, y, z);
  }
  // Cast reflections of the blue room, bright rose window and warm oil lamps into polished metal.
  function environment(world) {
    const env = document.createElement('canvas');
    env.width = 512;
    env.height = 256;
    const c = env.getContext('2d'), wash = c.createLinearGradient(0, 0, 0, 256);
    wash.addColorStop(0, '#415888');
    wash.addColorStop(.48, '#172c49');
    wash.addColorStop(.66, '#34636a');
    wash.addColorStop(1, '#1e2228');
    c.fillStyle = wash;
    c.fillRect(0, 0, 512, 256);
    for (const [x, y, w, h, color] of [[38, 46, 32, 81, '#fff3cb'], [159, 37, 22, 109, '#82d5ce'], [291, 59, 9, 84, '#ffd192'], [365, 17, 60, 20, '#abc9e4'], [458, 99, 15, 87, '#ffd09a']]) {
      c.fillStyle = color;
      c.fillRect(x, y, w, h);
    }
    const source = texture(env);
    source.mapping = T.EquirectangularReflectionMapping;
    const generator = new T.PMREMGenerator(renderer);
    try {
      const buffer = keep(generator.fromEquirectangular(source));
      world.environment = buffer.texture;
    }
    finally {
      generator.dispose();
    }
  }
  return { keep, metal, gold, lightGold, bronze, enamel, navy, pearl, unlit, group, mesh, ring, cylinder, ball, bar, ticks, texture, turned, environment,
    dispose() { for (const r of resources)
      r.dispose(); resources.clear(); } };
}
