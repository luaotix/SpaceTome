import { T, turn } from './optics.js';
import { armillary as dimensions, armillaryFloorRadius, guide, guideHeading, spokeBearings, faceCorners, floorArtwork, pedestalFace } from './armillary-art.js';
import { paintFace, locationOnPlate, nearestKey } from './instrument-face.js';
import { slit, incidentSlope, beamDepth, field, fieldWidth, fieldHeight, glassSectionAt, createSpectrumLight, hourAtLight } from './spectral-light.js';

function engravedRing(k, parent, r, gem, count) {
  const hoop = k.group(parent);
  const band = k.mesh(hoop, new T.RingGeometry(r - .11, r + .012, 112), k.metal(0x946d41, .32, .72, { side: T.DoubleSide }));
  k.ring(band, r, .025, k.lightGold);
  k.ring(band, r - .105, .019, gem);
  k.ticks(hoop, r - .012, count, k.lightGold, .018);
  for (let i = 0; i < 8; i++) {
    const a = i * turn / 8;
    k.ball(hoop, .040, i % 2 ? k.gold : gem, (r - .052) * Math.cos(a), (r - .052) * Math.sin(a), .038);
  }
  return hoop;
}

function enamelRegister(k, parent) {
  const { faceWidth: w, faceHeight: h, faceY: y, faceZ: z } = dimensions;
  const outline = new T.Shape(faceCorners.map(([u, v]) => new T.Vector2((u - .5) * w, (.5 - v) * h)));
  const housing = new T.ExtrudeGeometry(outline, { depth: .295, bevelEnabled: true, bevelSize: .020, bevelThickness: .017, bevelSegments: 3 });
  for (const side of [-1, 1])
    k.bar(parent, [side * .49, y - .065, .39], [side * .78, y, z - .24], .10, k.bronze);
  k.mesh(parent, housing, k.bronze, 0, y, z - .318);
  const map = k.texture(pedestalFace('', null));
  const dial = k.mesh(parent, new T.PlaneGeometry(w, h), k.unlit(0xffffff, { map, alphaTest: .25, toneMapped: false }), 0, y, z);
  dial.name = 'armillary-enamel-face';
  let printedDate, printedScore;
  return ({ date, score }) => {
    if (printedDate !== date || printedScore !== score) {
      map.image = pedestalFace(date, score);
      map.needsUpdate = true;
      printedDate = date;
      printedScore = score;
    }
  };
}

function starFloor(k, parent) {
  const { floorY, floorTilt, floorRadius: r } = dimensions;
  const deck = k.group(parent, 0, floorY, -.15);
  deck.rotation.x = -Math.acos(floorTilt);
  const rotor = k.group(deck), geometry = new T.PlaneGeometry(2 * r, 2 * r);
  const { rim, chart, glint } = floorArtwork();
  const layer = (host, art, height) => k.mesh(host, geometry, k.unlit(0xffffff, {
    map: k.texture(art), transparent: true, depthWrite: false, toneMapped: false
  }), 0, 0, height);
  const track = layer(deck, rim, 0), projection = layer(rotor, chart, .006);
  const glimmer = new T.Sprite(k.keep(new T.SpriteMaterial({ map: k.texture(glint), transparent: true, depthWrite: false, toneMapped: false })));
  rotor.add(glimmer);
  glimmer.position.set(guide.x * r, -guide.y * r, .014);
  glimmer.scale.set(.36, .27, 1);
  track.renderOrder = 1;
  projection.renderOrder = 2;
  glimmer.renderOrder = 3;
  return (angle, light, width) => {
    deck.scale.setScalar(armillaryFloorRadius(width) / r);
    rotor.rotation.z = -angle;
    track.material.opacity = .54 + .46 * light;
    projection.material.opacity = .20 + .80 * light;
    glimmer.material.opacity = light;
  };
}

function armillary(k, parent) {
  const base = k.group(parent, 0, dimensions.floorY);
  k.turned(base, [[.02, 0], [1.08, 0], [1.17, .033], [1.19, .066], [1.16, .096], [1.06, .115], [.94, .15], [.80, .23], [.64, .29], [.56, .34], [.32, .40], [.24, .50], [.16, .69]], k.bronze);
  for (const [r, y] of [[1.17, .064], [1.08, .110], [.56, .337]]) {
    const rim = k.ring(base, r, .024, k.lightGold, 0, y);
    rim.rotation.x = Math.PI / 2;
  }
  for (const sign of [-1, 1]) {
    const points = [[sign * .28, -1.29, 0], [sign * .72, -1.15, 0], [sign * 1.13, -.68, 0], [sign * 1.34, .07, 0]];
    k.mesh(parent, new T.TubeGeometry(new T.CatmullRomCurve3(points.map(p => new T.Vector3(...p))), 42, .045, 8, false), k.gold);
    k.ball(parent, .095, k.lightGold, sign * 1.34, .07, 0);
  }
  const mechanism = k.group(parent, 0, dimensions.ringY);
  const fixed = engravedRing(k, mechanism, 1.26, k.pearl, 144);
  const outer = engravedRing(k, mechanism, dimensions.ringRadius, k.enamel, 180);
  for (const a of spokeBearings) {
    const x = Math.cos(a), y = -Math.sin(a);
    k.bar(outer, [x * .63, y * .63, -.032], [x * 1.32, y * 1.32, -.032], .015, k.gold);
  }
  const crest = k.group(outer, 1.32 * Math.cos(guideHeading), -1.32 * Math.sin(guideHeading), .062);
  k.ring(crest, .089, .018, k.lightGold);
  const stone = k.ball(crest, .077, k.metal(0xfcbd57, .18, .28, { emissive: 0xe78627, emissiveIntensity: .47 }));
  stone.scale.z = .57;
  const middle = engravedRing(k, mechanism, 1.09, k.enamel, 120);
  const inner = engravedRing(k, mechanism, .89, k.pearl, 96);
  const globe = k.ball(mechanism, .48, k.metal(0x226977, .22, .54, { emissive: 0x0c393f, emissiveIntensity: .43 }));
  for (let i = 0; i < 6; i++) {
    const line = k.ring(globe, .486, .009, k.gold);
    line.rotation.y = i * Math.PI / 6;
  }
  for (const lat of [-.58, 0, .58]) {
    const line = k.ring(globe, .483 * Math.cos(lat), .009, k.lightGold, 0, .48 * Math.sin(lat));
    line.rotation.x = Math.PI / 2;
  }
  k.bar(mechanism, [0, -1.48, 0], [0, 1.49, 0], .032, k.gold);
  k.ball(mechanism, .075, k.pearl, 0, 1.53, 0);
  const markDial = enamelRegister(k, parent), illuminate = starFloor(k, parent);
  // Overlapping curved copper ribs withdraw along opposite halves of the dome.
  const shutters = [-1, 1].map(sign => {
    const leaf = k.group(parent, 0, .20, -.8);
    const skin = k.mesh(leaf, new T.SphereGeometry(2.42, 42, 20, sign < 0 ? Math.PI : 0, Math.PI, 0, 1.23), k.metal(0x123146, .43, .64, { side: T.DoubleSide, transparent: true }));
    for (let i = 0; i < 5; i++) {
      const az = (sign < 0 ? Math.PI : 0) + (i + .25) * Math.PI / 5;
      const pts = Array.from({ length: 16 }, (_, j) => { const a = .06 + j * 1.16 / 15; return new T.Vector3(-2.43 * Math.cos(az) * Math.sin(a), 2.43 * Math.cos(a), 2.43 * Math.sin(az) * Math.sin(a)); });
      k.mesh(leaf, new T.TubeGeometry(new T.CatmullRomCurve3(pts), 20, .018, 6, false), k.bronze);
    }
    return { leaf, skin, sign };
  });
  return { frame({ data, index, t, intro, opening }, width) {
      markDial(data);
      const angle = index * Math.PI / 180;
      const reveal = T.MathUtils.smoothstep(intro, 0, .65);
      const outerOpen = T.MathUtils.smoothstep(intro, .12, .64);
      const middleOpen = T.MathUtils.smoothstep(intro, .24, .83);
      const innerOpen = T.MathUtils.smoothstep(intro, .41, 1);
      const bearing = angle + (1 - outerOpen) * .78;
      fixed.rotation.set(.32, -.62, .16);
      outer.rotation.set(.14, -.20 + (1 - outerOpen) * 1.33, -bearing);
      middle.rotation.set(.98 + (1 - middleOpen) * 1.45, -.56, .28 + .42 * Math.sin(angle));
      inner.rotation.set(-.86, .40 + .47 * Math.sin(angle), -.61 + (1 - innerOpen) * 1.65);
      globe.rotation.y = angle + t * .075;
      illuminate(bearing, reveal, width);
      shutters.forEach(({ leaf, skin, sign }) => {
        leaf.visible = opening && intro < .985;
        leaf.position.x = sign * reveal * 2.2;
        leaf.rotation.z = -sign * reveal * .62;
        skin.material.opacity = 1 - reveal * .66;
      });
    } };
}

function opticalPlate(k, parent, page) {
  const writing = page === 'writing', w = 4.85, h = 2.60;
  const assembly = k.group(parent, 0, writing ? -.08 : .06);
  assembly.rotation.set(writing ? -.29 : .055, writing ? -.10 : .12, writing ? .035 : -.028);
  const body = writing ? assembly : k.mesh(assembly, new T.BoxGeometry(w + .13, h + .13, .14), k.enamel);
  const canvas = document.createElement('canvas'), tx = k.texture(canvas);
  const material = k.unlit(0xffffff, { map: tx, transparent: writing, depthWrite: !writing });
  const plate = k.mesh(body, new T.PlaneGeometry(w, h), material, 0, 0, .092);
  if (!writing)
    for (const sign of [-1, 1]) {
      k.bar(body, [-w / 2, sign * h / 2, .11], [w / 2, sign * h / 2, .11], .023, k.lightGold);
      k.bar(body, [sign * w / 2, -h / 2, .11], [sign * w / 2, h / 2, .11], .023, k.gold);
      for (const side of [-1, 1])
        k.ball(body, .047, k.lightGold, sign * (w / 2 - .08), side * (h / 2 - .08), .13);
    }
  const lens = k.group(assembly, 0, 0, .26);
  if (!writing) {
    for (const [r, z] of [[.31, 0], [.35, .10], [.34, .20]])
      k.ring(lens, r, .027, k.gold, 0, 0, z);
    const glass = k.mesh(lens, new T.CircleGeometry(.30, 48), k.unlit(0x7bdbdf, { transparent: true, opacity: .14, depthWrite: false, side: T.DoubleSide }), 0, 0, .16);
    k.ticks(glass, .275, 36, k.lightGold, .02);
    k.bar(lens, [.23, -.21, .12], [.48, -.53, .12], .051, k.bronze);
    const cradle = k.group(assembly, 0, -h / 2 - .08, -.12);
    k.turned(cradle, [[.59, -.18], [.60, -.12], [.42, -.07], [.22, .02], [.18, .24]], k.bronze);
    for (const side of [-1, 1])
      k.bar(cradle, [side * .40, -.10, -.02], [side * 1.22, .16, -.05], .043, k.gold);
  }
  const fixed = [2.24, 1.33], arm = k.group(assembly, 0, 0, .24), joints = [];
  if (writing) {
    for (let i = 0; i < 2; i++) {
      const rod = k.group(arm);
      const beam = k.mesh(rod, new T.BoxGeometry(1, .083, .085), i ? k.gold : k.bronze);
      beam.position.x = .5;
      for (const offset of [-.060, .060])
        k.bar(rod, [0, offset, .022], [1, offset, .022], .014, k.lightGold);
      joints.push({ rod, beam, pin: k.ball(arm, .10, k.gold) });
    }
    const mount = k.group(arm, ...fixed, .04);
    for (const [r, z] of [[.21, 0], [.166, .05], [.115, .11]])
      k.ring(mount, r, .031, k.gold, 0, 0, z);
    k.ball(mount, .125, k.enamel, 0, 0, .07);
  }
  const nib = writing ? k.mesh(arm, new T.ConeGeometry(.055, .22, 12), k.lightGold) : null;
  let progress = 1, stamp = '', lastIndex = -1, lastData = null;
  return { surface: plate,
    pick(uv, data) { return writing ? Math.max(0, Math.min(6, Math.round((uv.x - .115) / .77 * 6))) : nearestKey(data, uv.x, 1 - uv.y); },
    frame({ data, index, dt, elapsed, instant, interacted }) {
      progress = writing && !interacted && !instant ? Math.min(1, elapsed / 2.7) : 1;
      const sample = Math.round(progress * 76);
      if (lastData !== data || lastIndex !== index || stamp !== sample) {
        paintFace(canvas, data, index, sample / 76);
        tx.needsUpdate = true;
        lastData = data;
        lastIndex = index;
        stamp = sample;
      }
      let point = locationOnPlate(data, index);
      if (writing && progress < 1) {
        const p = progress * 6, a = Math.floor(p), f = p - a, u = locationOnPlate(data, a), v = locationOnPlate(data, Math.min(6, a + 1));
        point = [u[0] + (v[0] - u[0]) * f, u[1] + (v[1] - u[1]) * f];
      }
      const x = (point[0] - .5) * w, y = (.5 - point[1]) * h;
      if (!writing) {
        const travel = Math.hypot(lens.position.x - x, lens.position.y - y);
        lens.position.x = instant ? x : T.MathUtils.damp(lens.position.x, x, 22, dt);
        lens.position.y = instant ? y : T.MathUtils.damp(lens.position.y, y, 22, dt);
        lens.position.z = .26 + (instant ? 0 : Math.min(.12, travel * .11));
        return;
      }
      const dx = x - fixed[0], dy = y - fixed[1], dist = Math.max(.01, Math.hypot(dx, dy));
      const reach = 2.48, lift = Math.sqrt(Math.max(.02, reach ** 2 - (dist / 2) ** 2));
      const elbow = [fixed[0] + dx / 2 + dy / dist * lift, fixed[1] + dy / 2 - dx / dist * lift];
      // Keep the linkage above the paper but inside the instrument bay.
      elbow[1] = Math.min(1.79, elbow[1]);
      const pts = [fixed, elbow, [x, y]];
      joints.forEach(({ rod, pin }, i) => {
        const [a, b] = [pts[i], pts[i + 1]];
        rod.position.set(...a, .09);
        rod.rotation.z = Math.atan2(b[1] - a[1], b[0] - a[0]);
        rod.scale.x = Math.hypot(b[0] - a[0], b[1] - a[1]);
        pin.position.set(...b, .1);
      });
      const traversingGap = progress < 1 && (data.week[Math.floor(progress * 6)].value == null ||
        data.week[Math.ceil(progress * 6)].value == null);
      const raised = traversingGap || (progress === 1 && data.week[index].value == null);
      nib.position.set(x, y + (raised ? .22 : .09), raised ? .19 : .06);
      nib.rotation.set(raised ? -.95 : -.36, 0, Math.PI);
    } };
}

function cog(k, parent, x, y, r, teeth, mat) {
  const shape = new T.Shape(), hole = new T.Path();
  for (let n = 0; n < teeth; n++)
    for (const [phase, ratio] of [[0, .88], [.15, .88], [.27, 1], [.64, 1], [.77, .88]]) {
      const a = (n + phase) * turn / teeth, px = r * ratio * Math.cos(a), py = r * ratio * Math.sin(a);
      if (n === 0 && phase === 0)
        shape.moveTo(px, py);
      else
        shape.lineTo(px, py);
    }
  shape.closePath();
  hole.absarc(0, 0, r * .69, 0, turn, true);
  shape.holes.push(hole);
  const wheel = k.group(parent, x, y);
  k.mesh(wheel, new T.ExtrudeGeometry(shape, { depth: .09, bevelEnabled: true, bevelSegments: 1, steps: 1, bevelSize: .012, bevelThickness: .014 }), mat);
  for (let j = 0; j < 6; j++) {
    const a = turn * j / 6;
    k.bar(wheel, [0, 0, .045], [r * .77 * Math.cos(a), r * .77 * Math.sin(a), .045], .034, mat);
  }
  k.ball(wheel, .093, k.lightGold, 0, 0, .08);
  return wheel;
}

function equatorial(k, parent) {
  const rig = k.group(parent, 0, .06);
  rig.rotation.set(.11, .09, -.012);
  const bed = k.turned(rig, [[.90, -1.50], [.97, -1.43], [.95, -1.38], [.81, -1.31], [.76, -1.27]], k.bronze);
  bed.scale.x = 2.45;
  bed.scale.z = .8;
  const lip = k.ring(rig, .95, .016, k.gold, 0, -1.44);
  lip.rotation.x = Math.PI / 2;
  lip.scale.set(2.45, .8, 1);
  for (const sign of [-1, 1]) {
    const x = sign * 1.24;
    k.turned(rig, [[.14, -1.59], [.17, -1.54], [.14, -1.46]], k.bronze, sign * 1.55);
    k.turned(rig, [[.34, -1.32], [.36, -1.26], [.23, -1.18], [.13, -.93], [.14, -.44], [.21, -.3]], k.enamel, x, 0, -.15);
    k.bar(rig, [sign * .22, -1.27, -.14], [x, -.42, -.14], .061, k.gold);
    const face = k.cylinder(rig, .92, .93, .086, k.enamel, x, 0, -.19);
    face.rotation.x = Math.PI / 2;
    k.ring(rig, .95, .039, k.lightGold, x, 0, -.13);
  }
  k.bar(rig, [-1.32, 0, -.12], [1.32, 0, -.12], .085, k.gold);
  const parts = [-1, 1].map((sign, i) => {
    const x = sign * 1.24, hand = cog(k, rig, x, 0, .83, 32, k.gold);
    k.ring(hand, .68, .041, k.bronze, 0, 0, .13);
    k.ball(hand, .11, k.pearl, .57, .06, .19);
    const small = cog(k, rig, x - sign * 1.03, -.11, .30, 12, k.bronze);
    const gauge = engravedRing(k, rig, .98, k.enamel, 100);
    gauge.position.set(x, 0, -.12);
    const gaugeArc = k.mesh(rig, new T.RingGeometry(.83, .88, 64, 1, -.40, Math.PI * 1.24), k.unlit(i ? 0x77c6bb : 0xe6b774, { side: T.DoubleSide }), x, 0, -.056);
    gaugeArc.rotation.z = .08;
    for (let n = 0; n < 9; n++) {
      const a = .18 + n * .37;
      k.ball(rig, .021, k.pearl, x + .90 * Math.cos(a), .90 * Math.sin(a), -.06);
    }
    const needle = k.group(rig, x, 0, .28);
    k.bar(needle, [0, -.14, 0], [0, .81, 0], .024, i ? k.pearl : k.lightGold);
    k.ball(needle, .071, k.enamel);
    return { hand, small, needle, spin: 0 };
  });
  k.turned(rig, [[.33, -1.35], [.35, -1.27], [.18, -1.05], [.14, -.58], [.09, -.22]], k.bronze);
  let previous = -1, stroke = 0;
  return { frame({ data, index, dt, instant, impulse }) {
      if (previous !== index || impulse > stroke) {
        parts[index].spin += .52;
        previous = index;
        stroke = impulse;
      }
      parts.forEach((p, i) => {
        const next = p.spin * (i ? -1 : 1);
        p.hand.rotation.z = instant ? next : T.MathUtils.damp(p.hand.rotation.z, next, 6, dt);
        const driven = -p.hand.rotation.z * 32 / 12;
        p.small.rotation.z = instant ? driven : T.MathUtils.damp(p.small.rotation.z, driven, 18, dt);
        const target = 1.9 - 3.8 * (data.sides[i] || 0) / Math.max(1, ...data.sides);
        const recoil = T.MathUtils.clamp((driven - p.small.rotation.z) * 1.35, -.34, .34);
        p.needle.rotation.z = instant ? target : T.MathUtils.damp(p.needle.rotation.z, target + recoil, 7, dt);
      });
    } };
}

function cutGlass(k, rig) {
  const back = glassSectionAt(-.23), front = glassSectionAt(.55);
  function facet(points, material, order) {
    const vertices = points.flatMap(p => [p.x, p.y, p.z]);
    const geo = new T.BufferGeometry();
    geo.setAttribute('position', new T.Float32BufferAttribute(vertices, 3));
    geo.setIndex(points.length === 3 ? [0, 2, 1] : [0, 1, 2, 0, 2, 3]);
    geo.computeVertexNormals();
    const pane = k.mesh(rig, geo, material);
    pane.renderOrder = order;
  }
  function tint(colour, opacity) {
    return k.metal(colour, .13, .06, { transparent: true, opacity, side: T.DoubleSide, depthWrite: false });
  }
  facet(back, tint(0x265775, .14), 1);
  [0x719da6, 0x5b979a, 0x988361].forEach((colour, i) => {
    const j = (i + 1) % 3;
    facet([back[i], back[j], front[j], front[i]], tint(colour, i === 2 ? .24 : .20), 2);
  });
  facet(front, tint(0x99c8c9, .11), 4);
  // A polished bevel catches the window at grazing angles. Leave the optical faces clear.
  const lines = [], colours = [];
  function edge(a, b, c1, c2) {
    lines.push(a.x, a.y, a.z, b.x, b.y, b.z);
    colours.push(...new T.Color(c1).toArray(), ...new T.Color(c2).toArray());
  }
  for (let i = 0; i < 3; i++) {
    const j = (i + 1) % 3;
    edge(back[i], back[j], 0x2d4b57, 0x48656c);
    edge(back[i], front[i], 0x597c89, 0xc5c6a6);
    edge(front[i], front[j], i === 0 ? 0x608f9b : 0xc7d9ca, i === 0 ? 0xd9e7da : 0x72959e);
  }
  const rim = new T.BufferGeometry();
  rim.setAttribute('position', new T.Float32BufferAttribute(lines, 3));
  rim.setAttribute('color', new T.Float32BufferAttribute(colours, 3));
  const bevels = new T.LineSegments(k.keep(rim), k.keep(new T.LineBasicMaterial({
    vertexColors: true, transparent: true, opacity: .70, depthWrite: false
  })));
  bevels.renderOrder = 5;
  rig.add(bevels);
}

function spectrograph(k, parent) {
  const rig = k.group(parent);
  rig.rotation.z = -.016;
  cutGlass(k, rig);
  k.turned(rig, [[.63,-1.08],[.66,-1.03],[.51,-.96],[.25,-.89],[.22,-.65]], k.bronze, -.46);
  for (const sign of [-1, 1]) {
    const x = -.46 + sign * .42;
    k.bar(rig, [x,-.84,.16], [x,-.62,.22], .035, k.gold);
    k.ball(rig, .052, k.lightGold, x, -.62, .22);
  }

  // In local coordinates the collimator opens at y=0. Both its bore and the incident ray share this axis.
  const axis = new T.Vector3(1, incidentSlope, .19).normalize();
  const tube = k.group(rig, slit.x, slit.y, beamDepth(slit.x));
  tube.quaternion.setFromUnitVectors(new T.Vector3(0, 1, 0), axis);
  k.cylinder(tube, .157, .175, 1.03, k.enamel, 0, -.585);
  for (const y of [-1.10, -1.03, -.82, -.29]) k.cylinder(tube, .184, .184, .032, k.bronze, 0, y);
  const drum = k.group(tube, 0, -.55);
  k.cylinder(drum, .185, .185, .35, k.navy);
  for (const y of [-.16, -.13, .13, .16]) k.cylinder(drum, .194, .194, .014, k.gold, 0, y);
  const knurls = [];
  for (let n = 0; n < 32; n++) {
    const a = n * turn / 32;
    knurls.push(.186 * Math.cos(a), -.12, .186 * Math.sin(a),
      .186 * Math.cos(a + .09), .12, .186 * Math.sin(a + .09));
  }
  const grooves = new T.BufferGeometry();
  grooves.setAttribute('position', new T.Float32BufferAttribute(knurls, 3));
  drum.add(new T.LineSegments(k.keep(grooves), k.keep(new T.LineBasicMaterial({ color: 0x7a795f }))));
  k.turned(tube, [[.157,-.22],[.20,-.19],[.20,-.10],[.216,-.082],[.216,-.028],[.204,-.012],
    [.142,-.012],[.136,-.03],[.136,-.07]], k.gold);
  k.cylinder(tube, .14, .14, .014, k.navy, 0, -.061);
  const lens = k.mesh(tube, new T.CircleGeometry(.124, 48), k.metal(0x306575, .10, .33));
  lens.rotation.x = -Math.PI / 2;
  lens.position.y = -.025;
  const slitFace = k.mesh(tube, new T.PlaneGeometry(.014, .112), k.unlit(0xffefc4, { side: T.DoubleSide }));
  slitFace.rotation.x = -Math.PI / 2;
  slitFace.position.y = -.002;
  const mountX = slit.x - .64;
  const bench = k.mesh(rig, new T.BoxGeometry(2.32, .050, .22), k.bronze, -1.33, -1.11, -.08);
  k.bar(bench, [-1.14, .026, .105], [1.14, .026, .105], .008, k.gold);
  k.cylinder(rig, .19, .21, .085, k.navy, mountX, -1.043, -.04);
  k.bar(rig, [mountX,-.92,-.04], [mountX,-.39,-.04], .055, k.gold);
  k.turned(rig, [[.31,-1.00],[.34,-.96],[.26,-.91],[.12,-.89]], k.bronze, mountX);

  const light = createSpectrumLight(), texture = k.texture(light.canvas);
  texture.generateMipmaps = false;
  texture.minFilter = T.LinearFilter;
  const geo = new T.BufferGeometry(), vertices = [], uv = [], faces = [];
  // Tilt the optical sheet towards the mouth, then away towards the projection wall.
  [field.left, .18, field.right].forEach((x, i) => {
    vertices.push(x, field.bottom, beamDepth(x), x, field.top, beamDepth(x));
    const u = (x - field.left) / fieldWidth;
    uv.push(u, 0, u, 1);
    if (i) faces.push(i * 2 - 2, i * 2, i * 2 + 1, i * 2 - 2, i * 2 + 1, i * 2 - 1);
  });
  geo.setAttribute('position', new T.Float32BufferAttribute(vertices, 3));
  geo.setAttribute('uv', new T.Float32BufferAttribute(uv, 2));
  geo.setIndex(faces);
  const sheet = k.mesh(rig, geo, k.unlit(0xffffff, {
    map: texture, side: T.DoubleSide, transparent: true, depthWrite: false, toneMapped: false
  }));
  sheet.renderOrder = 3;
  let focus = null;
  return {
    surface: sheet,
    pick(uv) { return hourAtLight(field.left + uv.x * fieldWidth, field.bottom + uv.y * fieldHeight); },
    frame({ data, index, dt, instant }) {
      focus = instant || focus === null ? index : T.MathUtils.damp(focus, index, 12, dt);
      drum.rotation.y = focus * .16;
      drum.position.y = -.55 + .038 * Math.sin(focus * .12);
      if (light.update(data.hours, focus)) texture.needsUpdate = true;
    }
  };
}

export function buildInstrument(k, parent, page) {
  if (page === 'home')
    return armillary(k, parent);
  if (page === 'space')
    return equatorial(k, parent);
  if (page === 'text')
    return spectrograph(k, parent);
  return opticalPlate(k, parent, page);
}
