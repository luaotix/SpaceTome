import { surface } from './surfaces.js';

const { PI, sin, cos, sqrt, max, min } = Math;
const mix = (a, b, t) => a + (b - a) * t;
const places = { keyboard: [-25, 10], space: [25, 10], text: [-25, -10], writing: [25, -10] };

// One batch per finish. The first attribute of every triangle names its
// physical key, shortcut, hour or day for both picking and highlighting.
class Batch {
  points = [];
  params = [];
  items = [];
  triangles = [];

  patch(columns, rows, item, sample) {
    const start = this.points.length / 3;
    for (let j = 0; j <= rows; j++) for (let i = 0; i <= columns; i++) {
      const u = i / columns, v = j / rows;
      const [x,y,z,s = u,t = v] = sample(u, v, i, j);
      this.points.push(x,y,z);
      this.params.push(s,t);
      this.items.push(...item);
      if (i && j) {
        const d = start + j * (columns+1) + i, a = d-columns-2;
        this.triangles.push(a,a+1,d,a,d,d-1);
      }
    }
  }
  geometry(T) {
    const g = new T.BufferGeometry();
    g.setAttribute('position', new T.Float32BufferAttribute(this.points,3));
    g.setAttribute('item', new T.Float32BufferAttribute(this.items,3));
    g.setAttribute('uv', new T.Float32BufferAttribute(this.params,2));
    g.setIndex(this.triangles);
    g.computeVertexNormals();
    return g;
  }
}

function fittings(T, group, page, uniforms) {
  const box = new T.BoxGeometry(1,1,1);
  const stone = new T.MeshStandardMaterial({color:0xd5d2c5,roughness:.64});
  const trim = new T.MeshStandardMaterial({color:0xc3a36f,roughness:.34,metalness:.62});
  const plinth = new T.MeshStandardMaterial({color:0x23454b,roughness:.43,metalness:.24});
  function slab(x,y,z,w,h,d,material) {
    const mesh = new T.Mesh(box,material);
    mesh.position.set(x,y,z);
    mesh.scale.set(w,h,d);
    group.add(mesh);
  }
  if (page === 'text' || page === 'space') {
    const text = page === 'text', w = text ? 1.68 : 2.68;
    const d = text ? 10.1 : 8.6, x = 2.16+w/2, z = -.9;
    for (const side of [-1,1]) {
      slab(side*x,.04,z,w,.08,d,plinth);
      slab(side*x,.094,z,w-.14,.03,d-.16,stone);
      slab(side*(x-w/2+.14),.112,z,.022,.012,d-.19,trim);
    }
  } else {
    const z = -2.3;
    slab(0,.044,z,10.96,.088,6.84,plinth);
    slab(0,.121,z,11.1,.072,7,stone);
    for (const side of [-1,1]) {
      slab(0,.176,z+side*3.41,11.1,.04,.18,stone);
      slab(0,.198,z+side*3.35,11,.011,.021,trim);
      slab(side*5.46,.176,z,.18,.04,6.66,stone);
      slab(side*5.4,.198,z,.02,.011,6.7,trim);
    }
    const pool = new Batch();
    pool.patch(1,1,[0,0,0],(u,v) => [(u-.5)*10.75,.175,z+(.5-v)*6.68]);
    group.add(new T.Mesh(pool.geometry(T),surface(T,uniforms,'water')));
  }
}

// A prismatic habit with an off-centre apex and a broken shoulder.
// Separate vertices at each facet keep the polished edges crisp.
function contact(shadow,x,y,z,w,d) {
  shadow.patch(1,1,[-1,0,0],(u,v) => [x+(u-.5)*w,y,z+(v-.5)*d]);
}

function reef(model, batch, centers) {
  const gems = batch('quartz'), shadow = batch('shadow'), mirror = batch('mirror');
  const maximum = max(1,...model.keys.map(k => k.value));
  model.keys.forEach((key,index) => {
    const x = (key.x-.5)*10.45, z = (key.y-.5)*6.07-2.3;
    centers.push([x,z]);
    const strength = key.value === null ? -1 : sqrt(key.value/maximum);
    const w = key.width*10.45, d = key.height*6.07;
    const h = .36+max(0,strength)*2.25;
    contact(shadow,x,.177,z,w*1.58,d*1.25);
    mirror.patch(2,18,[index,strength,0], (u,v) => [x+w*(u-.5)*(1.-.4*v),.175+v*v*h,z+.012,u,v*v]);
    function spire(cx,cz,rx,rz,high,k,tilt=0) {
      const count = k ? 5 : 7, angle = sin(index*8.42+k*14)*.4;
      const skew = sin(index*7.1+k*4.5)*.49;
      const corners = [];
      for (let i = 0; i < count; i++) {
        const a = i*2*PI/count+angle;
        const p = cos(a), q = sin(a);
        const top = .77+.09*sin(3*a+index);
        corners.push([
          [p*.93,0,q*.94], [p,top,q], [p*.29+skew*.63,.95+q*.037,q*.38], [skew,1,0]
        ]);
      }
      for (let i = 0; i < count; i++) for (let j = 0; j < 3; j++) {
        gems.patch(1,1,[index,strength,k],(u,v) => {
          const [p,f,q] = corners[(i+u)%count][j+v];
          return [cx+p*rx+tilt*f,.17+f*high,cz+q*rz,i+u,f];
        });
      }
    }
    spire(x,z,min(.417,w*.435),d*.35,h,0);
    spire(x-w*.26,z+d*.24,w*.20,d*.18,h*(.43+.16*sin(index*8)),1,-w*.075);
    spire(x+w*.26,z+d*.21,w*.19,d*.19,h*(.49+.17*cos(index*4)),2,w*.06);
    if (w>.78) {
      spire(x-w*.29,z-d*.13,w*.16,d*.28,h*(.82+.08*sin(index)),3,-w*.11);
      spire(x+w*.29,z-d*.22,w*.15,d*.24,h*(.62+.1*cos(index)),4,w*.06);
    }
  });
}

// In the quiet gallery each side still has a fine selvedge. The paired
// thread widths above that baseline encode the two actual trigger counts.
function weave(model, batch) {
  const silk = batch('silk'), rows = model.actions, shadow = batch('shadow');
  const layers = max(9,rows.length);
  const peak = max(1,...rows.flatMap(a => [a.left,a.right]));
  const density = min(1,14/layers);
  for (let i=0;i<layers;i++) {
    const index = i%rows.length, row = rows[index], f = i/(layers-1);
    const z = mix(-4.58,2.72,f);
    for (const side of [-1,1]) {
      const signal = sqrt((side<0 ? row.left : row.right)/peak);
      const breadth = (.19+.44*signal+.13*(layers>rows.length))*density;
      const angle = PI*f+side*.85, a = sin(angle), b = cos(angle*1.74);
      const foot = 3.06+.58*a;
      contact(shadow,side*foot,.114,z,1.5,1.03);
      // The two colours cross like brush strokes. Each curls back upon
      // itself near the skylight and tapers to a free end above the walkway.
      const path = [
        [foot,.115], [3.83+.36*a,1.4], [3.26+.55*a,2.53+.34*b],
        [1.38+.38*b,3.02+.41*a], [-1.18+.6*a,3.4+.68*b],
        [-3.22+.48*b,3.87+.62*a], [-3.91+.41*b,5.14+.62*b],
        [-3.22+.42*a,6.25+.4*b], [-1.56+.67*a,6.3+.52*a], [.6+b,5.65+.82*b]
      ];
      function curve(u) {
        const r = min(.999999,u)*(path.length-1), j = Math.floor(r), t = r-j;
        const [p,q,r1,s] = [path[max(j-1,0)],path[j],path[j+1],path[min(path.length-1,j+2)]];
        return [0,1].map(k => q[k]+.5*t*((r1[k]-p[k])+t*((2*p[k]-5*q[k]+4*r1[k]-s[k])
          +t*(-p[k]+3*q[k]-3*r1[k]+s[k]))));
      }
      const knots = Array.from({length:91},(_,j)=>curve(j/90));
      silk.patch(90,6,[index,signal,side], (u,v,j) => {
        const [x,y] = knots[j], [px,py] = knots[max(0,j-1)], [nx,ny] = knots[min(90,j+1)];
        const twist = 7.4*u+3.5*f+side*.43;
        const span = breadth*(.41+1.26*sin(PI*u)**.66)*(1-u**16);
        const fold = span*(v-.5)*cos(twist)/Math.hypot(ny-py,nx-px);
        const depth = .26*sin(2*PI*u+side*1.54+f*3.7)*sin(PI*u);
        return [side*(x+fold*(ny-py)),y+fold*(px-nx),z*(1.-.64*u)+depth+span*((v-.5)*sin(twist)+.12*sin(v*PI))];
      });
    }
  }
}

function tide(model, batch) {
  const glass = batch('glass'), lights = batch('light'), shadow = batch('shadow');
  // Build back-to-front from the principal viewpoint; one pair of meshes
  // carries all 24 sheets and their three independently scaled bands.
  for (let i=23;i>=0;i--) {
    const z = 4.02-i*.423, phase = i/24*PI*2;
    function arch(u,radius,offset) {
      const a = u*PI, h = sin(a);
      const undulation = sin(phase*2+3*a+.4);
      const width = 2.66+.29*undulation+radius;
      const y = .112+h*(4.83+.70*cos(phase*2+2*a)+.40*sin(5*a-phase*2)+radius);
      const bend = min(1,max(0,(y-1.95)/1.65));
      const x = mix(u<.5 ? -width : width, -width*cos(a)+.66*h*cos(phase*1.8),bend*bend*(3-2*bend));
      return [x,y,z+offset+.055*cos(phase+3*a)];
    }
    const span = .72+.12*sin(phase*3.1);
    for (const side of [0,1]) contact(shadow,arch(side,.5*span,0)[0],.114,z,1.46,.53);
    // The broad face refracts daylight, the narrow return marks the cut edge.
    glass.patch(64,3,[i,0,0],(u,v) => arch(u,v*span,0));
    glass.patch(64,1,[i,0,0],(u,v) => arch(u,0,-v*.086));
    const sample = model.hours[i];
    for (let channel=0;channel<3;channel++) {
      const count = [sample.value,sample.keys,sample.clicks][channel];
      if (count === null) continue;
      const level = sqrt(sample.shares[channel] ?? 0);
      const line = (.014+.153*level)*span;
      lights.patch(64,1,[i,level,channel],(u,v) =>
        arch(u,(.14+.31*channel)*span+(v-.5)*line,.012));
    }
  }
}

// The frame always exists. A known zero has white cloth. Missing days have
// the mast, luff, foot and an unfilled rig, all of which can still be picked.
function sails(model,batch,centers) {
  const rig = batch('metal'), cloth = batch('sail'), mirror = batch('mirror'), shadow = batch('shadow');
  const largest = max(1,...model.week.map(day => day.value));
  model.week.forEach((day,index) => {
    const f = index/6, x = mix(-4.52,3.56,f), z = -3.26+1.42*f+.43*sin(2*PI*f);
    const height = 3.54+1.54*sin(f*PI)+.48*cos(f*PI*3.45+.34);
    const rake = .46-.43*f, foot = .54+.42*sin(f*PI);
    const power = sqrt(day.value/largest);
    const datum = [index,power,1];
    centers.push([x+.46,z]);
    contact(shadow,x,.177,z,1.2,1.02);
    function edge(u,v) {
      const width = .065+(1.01+.34*power)*(1-v**1.55);
      return [x+rake*v+u*width-.16*sin(PI*v), foot+v*height + .29*u*(1-v)-.16*sin(u*PI)*(1-v),
        z-.32*u-.21*v+(.31+.26*power)*sin(PI*u)*sin(PI*(.18+.82*v))+.07*sin(PI*v)];
    }
    if (day.value !== null) mirror.patch(6,54,datum,(u,v)=>[...edge(u,v*v),u,v*v]);
    mirror.patch(1,12,[index,0,0],(u,v) => [x+(u-.5)*.066,.175+(foot-.175)*v,z]);
    if (day.value !== null) cloth.patch(26,37,datum, (u,v) => {
      const p = edge(u,v);
      p[2] += .031*sin(27*u+7*v+sin(3*v))*sin(PI*u)*(.45+.55*v);
      return p;
    });
    const tube = (count,radius,curve,horizontal=false) => rig.patch(count,8,datum,(u,v) => {
      const [a,b,c] = curve(u), s = radius*sin(v*2*PI), r = radius*cos(v*2*PI);
      return [a+(horizontal?0:s),b+(horizontal?s:0),c+r];
    });
    tube(1,.042,u => [x,.175+u*(foot-.175),z]);
    tube(1,.16,u => [x,.17+u*.057,z]);
    tube(1,.018,u => [x,.225,z+u*.245],true);
    tube(36,.027,v => edge(0,v));
    tube(36,.013,v => edge(1,v));
    tube(22,.022,u => edge(u,0),true);
    tube(1,.021,u => [x+rake,foot+height+.19*u,z-.21]);
    tube(1,.045,u => [x+rake,foot+height+.175+.035*u,z-.21]);
    if(day.source==='weekly-peak') {
      // A small pennant identifies the single date certified by the week.
      rig.patch(8,1,datum,(u,v) => [x+rake-.51*u,foot+height+.14-.19*v*(1-u),z-.21+.042*sin(PI*u)]);
    }
    // The three fastenings stay just outside the hem.
    for (const v of [.09,.41,.78]) {
      tube(2,.042,u => edge(0,v+.008*u));
    }
  });
}

const sculpt = { keyboard:reef, space:weave, text:tide, writing:sails };

export function createCollections(world,T) {
  const rooms = Object.entries(places).map(([page,[x,z]]) => {
    const group = new T.Group();
    group.position.set(x,0,z);
    group.name = 'tide-' + page;
    world.add(group);
    const uniforms = { clock:{value:0}, selected:{value:-1}, focus:{value:new T.Vector2()} };
    fittings(T,group,page,uniforms);
    const meshes = new Map(), centers = [];
    let shown;
    function rebuild(model) {
      const batches = new Map();
      centers.length = 0;
      sculpt[page](model,name => {
        const batch = new Batch();
        batches.set(name,batch);
        return batch;
      },centers);
      for (const [name,batch] of batches) {
        const geometry = batch.geometry(T);
        const existing = meshes.get(name);
        if (existing) {
          existing.geometry.dispose();
          existing.geometry = geometry;
        } else {
          const material = name === 'metal'
            ? new T.MeshStandardMaterial({ color:0xa18156, metalness:.71, roughness:.34, side:T.DoubleSide })
            : surface(T,uniforms,name);
          const mesh = new T.Mesh(geometry,material);
          if (name === 'shadow' || name === 'mirror') mesh.renderOrder = -1;
          else mesh.userData.gallery = page;
          meshes.set(name,mesh);
          group.add(mesh);
        }
      }
      shown = model;
    }
    function update(model,selection,time,pose) {
      // Both side wings can be seen through the openings of the atrium.
      group.visible = !pose || Math.hypot(pose.x-x,pose.z-z)<33;
      if (!group.visible) return;
      if (model !== shown) rebuild(model);
      uniforms.clock.value = time;
      uniforms.selected.value = selection[page];
      if (centers.length) uniforms.focus.value.set(...(centers[selection[page]] || centers[0]));
    }
    return { update, group, meshes };
  });
  return {
    update(...args) { for (const hall of rooms) hall.update(...args); },
    pick(raycaster) {
      const targets = [];
      for (const {group,meshes} of rooms) if (group.visible) {
        for (const mesh of meshes.values()) if (mesh.userData.gallery) targets.push(mesh);
      }
      const hit = raycaster.intersectObjects(targets,false)[0];
      if (!hit) return null;
      const { object, face, distance } = hit;
      return { page:object.userData.gallery, index:object.geometry.attributes.item.getX(face.a), distance };
    }
  };
}
