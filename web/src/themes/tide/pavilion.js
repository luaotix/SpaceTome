import {pool,seats,trees} from './floor.js';
import {seed} from './light.js';

const TAU=Math.PI*2;
// Merge the fixed architecture by zone. All finishes share one material.
export function pavilion(T,world,light) {
  const rand=seed(359);
  let positions=[],normals=[],surfaces=[],indices=[];
  const vec=(...xyz)=>new T.Vector3(...xyz);
  const unit=new T.BoxGeometry(), unitPost=new T.CylinderGeometry(1,1,1,12);
  function append(geometry,kind,matrix) {
    const {position,normal}=geometry.attributes, pt=vec(), start=positions.length/3;
    const nmat=new T.Matrix3().getNormalMatrix(matrix), val=rand();
    for(let i=0;i<position.count;i++){
      pt.fromBufferAttribute(position,i).applyMatrix4(matrix);
      positions.push(pt.x,pt.y,pt.z);
      pt.fromBufferAttribute(normal,i).applyMatrix3(nmat).normalize();
      normals.push(pt.x,pt.y,pt.z);
      surfaces.push(kind,val);
    }
    const idx=geometry.index;
    for(let i=0;i<(idx?.count||position.count);i++)indices.push(start+(idx?idx.getX(i):i));
  }
  function flush(name) {
    const geo=new T.BufferGeometry();
    geo.setAttribute('position',new T.Float32BufferAttribute(positions,3));
    geo.setAttribute('normal',new T.Float32BufferAttribute(normals,3));
    geo.setAttribute('surface',new T.Float32BufferAttribute(surfaces,2));
    geo.setIndex(indices);
    const mesh=new T.Mesh(geo,light.stone);mesh.name=name;
    world.add(mesh);
    positions=[]; normals=[]; surfaces=[]; indices=[];
  }
  function box(x,y,z,w,h,d,kind=0,ry=0,rx=0,rz=0){
    const rotation=new T.Quaternion().setFromEuler(new T.Euler(rx,ry,rz,'YXZ'));
    append(unit,kind,new T.Matrix4().compose(vec(x,y,z),rotation,vec(w,h,d)));
  }
  function rod(a,b,r,k=4) {
    const u=vec(...a),v=vec(...b),delta=v.clone().sub(u);
    const rotation=new T.Quaternion().setFromUnitVectors(vec(0,1,0),delta.clone().normalize());
    append(unitPost,k,new T.Matrix4().compose(u.lerp(v,.5),rotation,vec(r,delta.length(),r)));
  }
  function strip(a,b,k){
    for(let i=1;i<a.length;i++){
      const origin=positions.length/3;
      const A=vec(...a[i-1]), B=vec(...b[i-1]), C=vec(...a[i]);
      const n=B.clone().sub(A).cross(C.clone().sub(A)).normalize();
      positions.push(...a[i-1],...b[i-1],...a[i],...b[i]);
      for(let j=0;j<4;j++){normals.push(n.x,n.y,n.z);surfaces.push(k,.5);}
      indices.push(origin,origin+1,origin+2,origin+2,origin+1,origin+3);
    }
  }
  const arc=(w,d,y,from=0,to=TAU,x=0,z=0,N=144)=>Array.from({length:N+1},(_,i)=>{
    const a=from+(to-from)*i/N;
    return [x+w*Math.cos(a),y,z+d*Math.sin(a)];
  });
  function ring(w,d,y,t,h,k=6){
    strip(arc(w,d,y),arc(w+t,d+t,y),k);
    strip(arc(w,d,y),arc(w,d,y+h),k);
    strip(arc(w+t,d+t,y),arc(w+t,d+t,y+h),k);
    strip(arc(w,d,y+h),arc(w+t,d+t,y+h),k);
  }
  // Handrail posts and stainless inlays on both faces of the ramp.
  function rail(from,to) {
    const at=(p,y)=>p.map((v,i)=>i===1?v+y:v);
    const length=Math.hypot(...to.map((v,i)=>v-from[i]));
    for(const h of [.08,.19,.7,1.01])rod(at(from,h),at(to,h),h===1.01?.031:.01,h===1.01?4:3);
    const count=Math.ceil(length/1.9);
    for(let i=0;i<=count;i++) {
      const p=from.map((v,j)=>v+(to[j]-v)*i/count);
      rod(p,at(p,1.02),.021,3);
    }
  }
  function label(text,en,x,y,z,direction,width=3.1) {
    const c=document.createElement('canvas');c.width=768;c.height=220;
    const g=c.getContext('2d');
    g.textBaseline='middle';g.textAlign='center';
    g.fillStyle='#916432';g.font='500 28px Georgia';g.letterSpacing='6px';g.fillText(en,384,48);
    g.fillStyle='#19454d';g.font='bold 72px SimSun,serif';g.letterSpacing='11px';g.fillText(text,384,134);
    const tx=new T.CanvasTexture(c);tx.colorSpace=T.SRGBColorSpace;tx.anisotropy=4;
    const m=new T.Mesh(new T.PlaneGeometry(width,width*220/768),new T.MeshBasicMaterial({map:tx,transparent:true,depthWrite:false}));
    m.position.set(x,y,z);m.rotation.y=direction;world.add(m);
  }
  // Pool, underwater light shelf and stone coping.
  box(0,-.17,0,66,.34,40,1);
  ring(...pool,.014,.29,.145,6);
  ring(11.94,7.84,.011,.028,.01,4);
  ring(12.1,8,.011,.013,.01,4);
  ring(11.55,7.45,.051,.05,.053,3);
  for(let i=0;i<180;i++){
    const t=i*TAU/180, len=i%5?.085:.19;
    const a=[11.62*Math.cos(t),.162,7.52*Math.sin(t)];
    rod(a,[a[0]+len*Math.cos(t),.162,a[2]+len*Math.sin(t)],.006,4);
  }
  const poolMesh=new T.Mesh(new T.CircleGeometry(1,144),light.water);
  poolMesh.scale.set(...pool,1);poolMesh.rotation.x=-Math.PI/2;poolMesh.position.y=.082;
  world.add(poolMesh);
  flush('Water court');
  // A flared skylight reveal, elliptical soffit, bronze seams and radial ribs.
  const circle=arc(12.85,10.55,12.6);
  const perimeter=circle.map(([x,y,z])=>{
    const k=Math.max(Math.abs(x)/17.8,Math.abs(z)/20.1);
    return [x/k,y,z/k];
  });
  strip(circle,perimeter,6);
  strip(circle,arc(13.36,11.06,13.85),0);
  ring(12.82,10.52,12.52,.16,.095,4);
  ring(13.04,10.74,12.48,.08,.13,5);
  ring(13.23,10.93,12.45,.21,.16);
  ring(13.7,11.4,12.39,.042,.16,4);
  ring(13.85,11.55,12.36,.35,.28);
  for(let i=0;i<144;i++)rod(circle[i],perimeter[i],.034,2);
  for(let u=-10;u<=10;u+=2){
    const d=Math.sqrt(1-(u/12.85)**2)*10.57;
    rod([u,12.64,-d],[u,12.64,d],.014,3);
  }
  // Sculpted collar above the lower viewing corridor.
  for(const s of [-1,1]){
    box(17.68*s,11.05,0,.5,3.1,40,6);
    for(const [a,b] of [[-20,-17],[-10,-1.25],[4.8,16],[19.9,20]]) {
      box(17.68*s,4.9,(a+b)/2,.48,9.8,b-a);
      box(17.42*s,.15,(a+b)/2,.08,.3,b-a,3);
    }
    for(const [a,b] of [[-17,-10],[-1.25,4.8],[16,20]])box(s*17.68,7.48,(a+b)/2,.48,4.25,b-a);
    for(const z of [-17,-10,-1.25,4.8,16]){
      rod([s*17.41,0,z],[s*17.41,5.36,z],.041,4);
    }
    // Elliptical side fins around the ring.
    for(const south of [-1,1]) {
      const start=s<0?Math.PI:0;
      const end=start+s*south*(south>0?.80:.67);
      const angles=[start+s*south*.14,end];
      const a=arc(14.1,12,9.65,...angles), b=arc(14.1,12,12.57,...angles);
      strip(a,b,0);
      strip(a,arc(15.3,13.2,9.65,...angles),6);
      for(let j=0;j<144;j+=3)rod(a[j],b[j],.052,2);
      for(const h of [9.68,9.87,12.41]) {
        const points=arc(14.07,11.97,h,...angles);
        for(let i=0;i<144;i+=3)rod(points[i],points[i+3],.029,h===9.87?5:4);
      }
    }
    // Keep a broad uninterrupted view out to sea.
    for(const z of [-18.9,18.9]){
      box(11.91*s,6.3,z,11,12.6,.36);
      for(let i=0;i<22;i++)box((6.55+.24*i)*s,6.3,z-Math.sign(z)*.24,.08,12.6,.18,2);
    }
    // Mezzanine. Clear headroom is preserved below both landings.
    const h=7.6, slope=Math.atan(h/29), L=Math.hypot(29,h);
    box(15.65*s,3.615,1.5,2.7,.36,L,6,0,slope);
    strip([[14.32*s,.0,5],[17*s,.0,5]],[[14.32*s,2.78,5],[17*s,2.78,5]],0);
    for(const u of [14.32,16.98])strip([[u*s,0,5],[u*s,0,16]],[[u*s,2.73,5],[u*s,0,16]],0);
    label('观海回廊','↑    /    TERRACE',17.39*s,2.15,8.05,-s*Math.PI/2,2.25);
    for(let i=0;i<44;i++){
      const z=5.04+i*.25;
      box(14.29*s,(16-z)*h/58,z,.044,(16-z)*h/29,.033,2);
    }
    for(const u of [14.34,16.96]){
      rail([u*s,0,16],[u*s,h,-13]);
      rod([u*s,-.27,16],[u*s,h-.27,-13],.046,4);
    }
    rail([16.96*s,h,-13],[16.96*s,h,-19.8]);
    for(const x of [8.6,14.6]){
      box(s*x,3.61,-15,.56,7.22,.83,6);
      box(s*x,3.61,-14.57,.12,7.22,.035,4);
    }
    // Short return wall and shade fins at entrance.
    box(12.15*s,2.45,19.8,9.6,4.9,.38);
    label(s<0?'潮 间 带':'合 流',s<0?'02   /   KEYBOARD':'03   /   SHORTCUTS',17.4*s,2.17,13.24,-s*Math.PI/2);
    label(s<0?'昼夜潮汐':'七日风帆',s<0?'04   /   HOURS':'05   /   WRITING',17.4*s,2.17,-7.46,-s*Math.PI/2);
  }
  box(0,7.37,-16.5,34,.46,7,6);
  box(0,7.31,-12.99,34,.055,.037,4);
  box(0,7.21,-12.99,34,.043,.038,5);
  rail([-14.34,7.6,-13],[14.34,7.6,-13]);
  rail([-16.96,7.6,-19.8],[16.96,7.6,-19.8]);
  rail([-17.5,0,-19.52],[17.5,0,-19.52]);
  box(0,4.8,18.67,13,.52,2.66,6);
  box(0,8.73,19.46,13,7.81,.63);
  label('潮汐美术馆','M U S E U M    /    T I D E',0,7,19.1,Math.PI,5.9);
  flush('Gallery and lantern');
  for(const s of [-1,1]){
    for(const t of [-1,1]){
      const x=25*s,z=10*t;
      box(x+s*7.85,4.3,z,.3,8.6,20);
      for(const offset of [-1,1]){
        box(x+offset*5.65,8.43,z,4,.42,20,6);
        for(let j=0;j<6;j++)box(x+offset*(3.79+j*.26),8.17,z,.086,.17,20,2);
        box(x+offset*5.76,4.21,0,3.82,8.42,.32);
        box(x+offset*6.38,4.21,19.85*t,2.5,8.42,.3);
        box(x+offset*5.08,4.2,19.78*t,.067,8.4,.083,4);
      }
      box(x,7.31,0,7.76,2.25,.32);
      for(let i=-2;i<=2;i++)box(x+1.56*i,8.42,z,.159,.48,20);
      for(let i=0;i<20;i++){
        const u=19.83*t;
        if(i%4===0)box(x+(i-8)*.51,4.25,u,.045,8.5,.05,3);
        box(32.63*s,4.18,z-9.65+i*.23,.18,8.36,.08,2);
      }
      rail([x-5.1,0,19.62*t],[x+5.1,0,19.62*t]);
      if(t<0) label(s<0?'昼夜潮汐':'七日风帆',s<0?'04   /   HOURS':'05   /   WRITING',x,7,.18,0,4.3);
      else label(s<0?'潮间带':'合流',s<0?'02   /   KEYBOARD':'03   /   SHORTCUTS',x,7,-.18,Math.PI,4.3);
      flush('Wing '+x+' '+z);
    }
  }
  for(const [x,z] of seats) {
    box(x,.43,z,3.3,.14,.66,2);
    for(let j=-1;j<=1;j++)box(x,.506,z+j*.16,3.3,.015,.009,3);
    for(const d of [-1,1])box(x+d*1.29,.21,z,.18,.42,.56,0);
  }
  for(const s of [-1,1])for(const a of [-1,1]){
    const x=s*7,z=a*6.25;
    rod([x,.06,z],[x,.83,z],.028,4);
    box(x,.93,z,.93,.35,.06,6,s*a*.52);
    const angle=(a<0?Math.PI:0)+s*a*.52;
    label('洄游','01    /    SHOAL',x+.032*Math.sin(angle),.93,z+.032*Math.cos(angle),angle,1.04);
  }
  // Planters of silver-leaved coastal olives.
  for(const [x,z] of trees) {
    rod([x,.02,z],[x,.71,z],.72,6);
    rod([x,.71,z],[x,.73,z],.67,3);
    rod([x,.73,z],[x+.12,2.24,z],.082,2);
    for(let i=0;i<18;i++){
      const t=i*2.4, y=2.27+rand()*1.35;
      const u=x+Math.cos(t)*(.41+rand()*.79),v=z+Math.sin(t)*(.41+rand()*.79);
      rod([x+.12,1.36+.72*rand(),z],[u,y,v],.024,2);
      for(let j=0;j<32;j++){
        const a=rand()*TAU,r=rand()*.54;
        const c=[u+Math.cos(a)*r,y+rand()*.58-.21,v+Math.sin(a)*r];
        if(j%4===0)rod([u,y,v],c,.007,2);
        const b=vec(...c),tip=vec(.15,.09,.04).applyAxisAngle(vec(0,1,0),a);
        const w=vec(-tip.z,.04,tip.x).multiplyScalar(.28);
        const vtx=k=>b.clone().addScaledVector(w,k).toArray();
        strip([b.clone().sub(tip).toArray(),vtx(1)],[vtx(-1),b.clone().add(tip).toArray()],7);
      }
    }
  }
  flush('Furniture and olives');
  // The coastline can be seen through the glazing from every level.
  for(const [x,z,scale] of [[-36,-89,1.05],[15,-128,.83],[32,-95,1.21],[54,-113,.63],[-75,98,.75],[9,110,.82]]) {
    const sail=(u,v)=>[x+u*scale,-2+v*scale,z+.31*u*scale];
    rod(sail(-3,0),sail(2.8,0),.21*scale,3);
    rod(sail(0,0),sail(0,8),.036*scale,3);
    strip([sail(-.12,.46),sail(-.12,8)],[sail(-3.1,.59),sail(-.12,8)],6);
    strip([sail(.24,.88),sail(.24,7.24)],[sail(2.05,1.2),sail(.24,7.24)],5);
  }
  flush('Sailing dinghies');
  unit.dispose();unitPost.dispose();
  return poolMesh;
}
