import {seed} from './light.js';
// The suspended installation is built as schools flowing along transverse
// sections of the body, flukes and pectorals. No camera-facing sprites.
const profile = [
  // x, crown, belly, half beam
  [-8.86,5.96,5.93,.05],[-8.62,6.33,5.53,.58],[-7.6,6.76,4.91,1.28],
  [-6.3,7.15,4.25,1.77],[-4.5,7.53,3.84,1.98],[-2.9,7.69,3.73,2.05],
  [-1.5,7.72,3.78,2],[.6,7.53,4,1.8],[2.7,7.04,4.5,1.36],
  [4.1,6.65,4.92,.96],[5.4,6.51,5.33,.65],[6.36,6.74,5.83,.47],
  [7.33,7.44,6.6,.39],[7.95,7.99,7.21,.34],[8.23,8.22,7.76,.28]
];
function sample(x) {
  const k=Math.max(1,profile.findIndex(a=>a[0]>=x)),a=profile[k-1],b=profile[k];
  return a.map((v,i)=>v+(b[i]-v)*(x-a[0])/(b[0]-a[0]));
}
function fishShape(T) {
  // Hand-built cut-glass herring, with a forked tail and a bevelled bronze eye.
  const pts=[],tag=[];
  function triangle(a,b,c,t=0) {
    pts.push(...a,...b,...c);tag.push(t,t,t);
  }
  const stations=[[-.48,.006,.008],[-.388,.097,.054],[-.235,.146,.082],[-.03,.131,.073],[.147,.081,.052],[.314,.031,.024]];
  const loop=stations.map(([x,r,h])=>Array.from({length:8},(_,j)=>[x,r*Math.sin(j*Math.PI/4),h*Math.cos(j*Math.PI/4)]));
  for(let i=1;i<loop.length;i++)for(let j=0;j<8;j++) {
    const k=(j+1)%8,a=loop[i-1],b=loop[i];
    triangle(a[j],b[j],b[k]);triangle(a[j],b[k],a[k]);
  }
  for(const s of [-1,1]){
    triangle([.27,.015*s,.024],[.516,.159*s,0],[.407,0,.017],1);
    triangle([.27,.015*s,-.024],[.516,.159*s,0],[.407,0,-.017],1);
    triangle([-.21,.13,0],[-.031,.198,.01],[.07,.084,0],1);
    triangle([-.232,0,.083*s],[.02,-.134,.121*s],[-.127,-.046,.085*s],1);
    triangle([-.389,.017,.064*s],[-.35,.034,.075*s],[-.355,-.016,.075*s],2);
  }
  const geo=new T.BufferGeometry();
  geo.setAttribute('position',new T.Float32BufferAttribute(pts,3));
  geo.setAttribute('detail',new T.Float32BufferAttribute(tag,1));
  geo.computeVertexNormals();
  return geo;
}
const vs=`
attribute float detail;
varying float edge;
varying vec3 vN;
varying vec3 vp;
varying vec3 tint;
void main(){
  edge=detail;
  vp=(instanceMatrix*vec4(position,1.)).xyz;
  tint=instanceColor;
  vN=normalize(mat3(instanceMatrix)*normal);
  gl_Position=projectionMatrix*viewMatrix*vec4(vp,1.);
}`;
const fs=`
varying float edge;
varying vec3 vN;
varying vec3 vp;
varying vec3 tint;
void main(){
  vec3 V=normalize(cameraPosition-vp);
  vec3 N=normalize(vN);
  N=dot(N,V)<0.?-N:N;
  vec3 r=reflect(-V,N);
  float fresnel=pow(1.-abs(dot(N,V)),2.5);
  float sun=pow(max(0.,dot(r,normalize(vec3(.36,1.,-.245)))),27.);
  float win=smoothstep(.1,.17,r.y)*(1.-smoothstep(.32,.38,r.y));
  float light=.86+.19*N.y-.105*N.x+.06*sin(vp.x*17.+vp.z*9.);
  vec3 c=tint*(light-.13+.19*max(0.,N.y))+.09*max(0.,r.y)*vec3(.54,.97,1.);
  c+=vec3(.76,.945,1.)*(.41*fresnel+.175*win)+vec3(1.,.85,.58)*sun*.97;
  if(edge>.5)c=mix(c,edge>1.5?vec3(.98,.77,.33):vec3(.60,.94,.944),edge>1.5?.85:.23);
  gl_FragColor=vec4(c,.77+.21*fresnel);
}`;
export function shoal(T,world,light) {
  const random=seed(132), pieces=[],lines=[];
  const jitter=()=>random()-.5;
  function suspend(x,y,z,length,az=0,ay=0,bank=0,group=0) {
    const s=random();
    const a=length*(1+jitter()*.24);
    pieces.push({x,y,z,a,s,ay,az,bank,group,hue:random()});
    if(random()<.043&&Math.abs(z)<3.8) {
      const top=12.64;
      lines.push(x,y,z,Math.round(x/2)*2,top,z);
    }
  }
  for(let x=-8.72;x<8.18;x+=.445+random()*.055) {
    const [,hi,lo,half]=sample(x),mid=(hi+lo)/2,height=(hi-lo)*.5;
    const [,h2,l2]=sample(x+.18);
    const count=Math.ceil(2*Math.PI*(height+half)*.5/.207);
    for(let j=0;j<count;j++){
      const t=Math.PI*2*(j+random()*.36)/count;
      const dy=Math.sin(t),dz=Math.cos(t);
      const y=mid+height*dy;
      const flow=Math.atan2((h2-hi)*(1+dy)+(l2-lo)*(1-dy),.36);
      const shade=dy<-.35?1:0;
      const scatter=x>2?.34:.16;
      suspend(x+.24*jitter(),y+scatter*jitter(),half*dz+.63*jitter(),.88+.13*jitter(),flow+.17*jitter(),.44*jitter(),-t+.28*jitter(),shade);
    }
  }
  // Flukes twist out of the horizontal plane to reveal the two tapered lobes.
  for(const sign of [-1,1]){
    for(let i=0;i<17;i++){
      const u=i/16, bend=Math.sin(u*Math.PI);
      const rows=Math.round(1+6*Math.pow(1-u,.63)+3*bend);
      for(let j=0;j<rows;j++){
        const w=(j/rows-.5)*(1.27+.88*bend)*(1-.71*u);
        const x=8.03+sign*2.57*u+w*.61;
        const y=7.77+u*(sign<0?2.51:1.16)+w+.34*bend;
        const z=sign*(.2+2.6*u)+w*.56;
        suspend(x+.13*jitter(),y+.15*jitter(),z+.31*jitter(),.57+.12*random(),sign<0?-.72:.41,-.62,jitter()*.75,2);
      }
    }
    // Long, arced humpback pectorals.
    for(let i=0;i<19;i++) {
      const u=i/18, bend=Math.sin(u*Math.PI),rows=Math.round(1+(5+3*bend)*(1-u*u));
      for(let j=0;j<rows;j++){
        const v=(j/rows-.5)*(1.11+.3*bend)*(1-.48*u);
        const x=-3.46+(sign>0?4.05:1.9)*u+.66*v;
        const y=5.15-(sign>0?2.79:3.14)*u+v-.49*bend;
        const z=sign*(1.56+2.76*u)+.25*jitter();
        suspend(x+.19*jitter(),y+.13*jitter(),z,.7,-.85+.68*u,-sign*.65,.25*jitter(),2);
      }
    }
  }
  for(let i=0;i<21;i++){
    const x=2.04+random()*1.18;
    suspend(x,7.02+random()*.49,.11*jitter(),.45,.43,.35*jitter(),.2);
  }
  // A few strays at the tail allow one to see an individual piece from the deck.
  for(let i=0;i<43;i++) {
    const t=random();
    suspend(3.85+t*6.5,4.6+.87*Math.sin(t*6.5)+1.44*jitter(),2.4*jitter(),.35+.31*random(),.17*Math.sin(t*7),jitter(),jitter(),2);
  }
  // The loosest school is aligned to the original entrance eye point.
  // Its silhouette stays inside the whale at that one view. On the return
  // walk the pieces separate by parallax, up to 5 metres behind the body.
  for(let i=0;i<164;i++){
    const lane=i%3;
    const x=-5.4+random()*11.3;
    const [,a,b]=sample(x);
    const z=-2.8-random()*3.13;
    const k=(17.25-z)/17.25;
    const y=b+(a-b)*(.31+lane*.167+.15*Math.sin(.78*x+lane)+.21*jitter());
    suspend(.55+(x-.55)*k,1.68+(y-1.68)*k,z,.5+.34*random(),.21*Math.cos(.78*x+lane),jitter(),.48*jitter(),lane);
  }
  const mat=new T.ShaderMaterial({vertexShader:vs,fragmentShader:fs,transparent:true,side:T.DoubleSide,forceSinglePass:true,depthWrite:true});
  const mesh=new T.InstancedMesh(fishShape(T),mat,pieces.length), m=new T.Object3D();
  for(const [i,a] of pieces.entries()){
    m.position.set(a.x,a.y,a.z);m.scale.setScalar(a.a);
    m.rotation.set(a.bank,a.ay,a.az,'ZYX');m.updateMatrix();
    mesh.setMatrixAt(i,m.matrix);
  }
  const thread=new T.BufferGeometry();
  thread.setAttribute('position',new T.Float32BufferAttribute(lines,3));
  const rig=new T.LineSegments(thread,new T.LineBasicMaterial({color:0x365965,transparent:true,opacity:.19}));
  world.add(mesh,rig);
  // The eyes and mouth are made of separate strings of enamel beads.
  const eye=new T.SphereGeometry(1,24,16);
  const metal=new T.MeshBasicMaterial({color:0xf4c573});
  for(const sign of [-1,1]) {
    for(const [r,dx,material] of [[.166,0,metal],[.126,.074,new T.MeshBasicMaterial({color:0x092b40})],[.037,.124,new T.MeshBasicMaterial({color:0xe8faff})]]){
      const o=new T.Mesh(eye,material);
      o.scale.set(r,r,r*.5);o.position.set(-5.43+(r<.1?-.04:0),5.59+(r<.1?.04:0),sign*(2.095+dx));world.add(o);
    }
    const path=new T.CatmullRomCurve3([[-8.8,5.92,.18],[-8.35,5.65,.99],[-7.45,5.39,1.59],[-6.46,5.31,1.92],[-5.72,5.39,2.1]].map(([x,y,z])=>new T.Vector3(x,y,z*sign)));
    world.add(new T.Mesh(new T.TubeGeometry(path,32,.036,5,false),metal));
  }
  const prism=document.createElement('canvas');prism.width=512;prism.height=256;
  const context=prism.getContext('2d'),texture=new T.CanvasTexture(prism);
  light.uniforms.colorLight.value=texture;
  const rgb=hex=>new T.Color(hex).convertLinearToSRGB();
  const palette=['#034761','#00859b','#139d9e','#5fcace','#a9e6da','#fbca74','#ed7666','#6076ab','#fff2cf'].map(rgb);
  let previous;
  function update(score){
    if(previous===score&&mesh.instanceColor)return;
    previous=score;
    const k=score?.baseScore||0,w=score?.writingPoints||0,s=score?.scrollPoints||0;
    const total=k+w+s||1,empty=score?.score==null;
    context.fillStyle='#000';context.fillRect(0,0,512,256);
    for(const [i,a] of pieces.entries()) {
      const warm=.065+.185*w/total, pink=.03+.135*s/total;
      let col=a.hue<warm?5:a.hue<warm+pink?6:a.hue<warm+pink+.062?7:Math.floor(a.s*4);
      if(a.group===1)col=a.hue<.24?8:a.s<.45?4:3;
      else if(a.group===2 && a.hue<.28)col=a.hue<.16?5:6;
      const c=palette[col].clone().multiplyScalar(.82+.24*a.s);
      c.multiplyScalar(.89+.11*k/total+.13*Math.min(1,(score?.score||0)/120));
      if(empty)c.lerp(palette[4],.41);
      mesh.setColorAt(i,c);
      context.fillStyle=c.clone().convertSRGBToLinear().getStyle();
      context.beginPath();context.ellipse(256+a.x*20,128+a.z*18+a.y*3,4+a.s*6,1.8+a.s*3,a.az,0,Math.PI*2);
      context.fill();
    }
    texture.needsUpdate=true;mesh.instanceColor.needsUpdate=true;
  }
  return {mesh,update};
}
