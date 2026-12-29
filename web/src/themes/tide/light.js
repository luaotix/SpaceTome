// Architectural finishes. A single tile carries pores, fine aggregate and two
// frequencies of limestone. World-space UVs keep the grain continuous at corners.
export function seed(value) {
  return () => ((value = (Math.imul(1664525,value)+1013904223)>>>0)/4294967296);
}
function stoneTile(T) {
  const w=512, rand=seed(47), rgba=new Uint8Array(w*w*4);
  function lattice(m) {
    const samples=Float32Array.from({length:m*m},rand);
    return (x,y)=>{
      const a=x*m/w,b=y*m/w,i=Math.floor(a),j=Math.floor(b),u=a-i,v=b-j;
      const line=r=>samples[(r%m)*m+i]*(1-u)+samples[(r%m)*m+(i+1)%m]*u;
      return (1-v)*line(j)+v*line(j+1);
    };
  }
  const fields=[4,8,16,32,64,128,256].map(lattice);
  for(let y=0,i=0;y<w;y++)for(let x=0;x<w;x++){
    const grain=rand(), cloud=fields.reduce((s,f,k)=>s+f(x,y)/(k+1),0)/2.593;
    rgba[i++]=Math.floor(255*grain);
    rgba[i++]=Math.floor(255*cloud);
    rgba[i++]=Math.floor(255*(.42*fields[4](x,y)+.35*fields[5](x,y)+.23*grain));
    rgba[i++]=255;
  }
  const t=new T.DataTexture(rgba,w,w);
  t.wrapS=t.wrapT=T.RepeatWrapping;
  t.magFilter=T.LinearFilter;t.generateMipmaps=true;t.minFilter=T.LinearMipmapLinearFilter;
  t.needsUpdate=true;
  return t;
}
const vertex=`
varying vec3 p;
varying vec3 n;
void main(){
  p=(modelMatrix*vec4(position,1.)).xyz;
  n=mat3(modelMatrix)*normal;
  gl_Position=projectionMatrix*viewMatrix*vec4(p,1.);
}`;
const base=`
varying vec3 p;
varying vec3 n;
uniform sampler2D grain;
uniform float clock;
float sat(float f){return clamp(f,0.,1.);}
float cloud(vec2 uv){return texture2D(grain,uv).g;}
float waves(vec2 uv){
  float a=cloud(uv*.021+vec2(.007,.008)*clock);
  float b=cloud(uv*vec2(.047,.09)-vec2(.009,.003)*clock);
  return (a+b-1.);
}
float caustic(vec2 uv){
  float q=waves(uv+vec2(waves(uv),waves(uv+.41))*.68);
  return .24 + .65*exp(-abs(q)*24.) + .45*exp(-abs(q+.115)*24.);
}
`;
// Baked visibility masks for the elliptical skylight reveal, gallery reveals,
// ceiling fins and the applied shadow just below each plinth.
const stone=base+`
varying vec2 finish;
uniform mat4 shadowMatrix;
uniform sampler2D occlusion;
float sunlight(vec3 position,vec3 normal) {
  vec3 uv=(shadowMatrix*vec4(position+.033*normal,1.)).xyz*.5+.5;
  if(max(abs(uv.x-.5),abs(uv.y-.5))>.499)return 1.;
  float sun=0.;
  for(int i=-1;i<=1;i++)for(int j=-1;j<=1;j++){
    float d=textureLod(occlusion,uv.xy+vec2(float(i),float(j))*.00047,0.).x;
    sun+=smoothstep(-.0005,.0007,d-uv.z+.00056);
  }
  return sun/9.;
}
float seam(vec2 uv){
  vec2 e=abs(fract(uv+.5)-.5);
  vec2 w=clamp(fwidth(uv),.0001,.1);
  vec2 f=1.-smoothstep(vec2(.00065),vec2(.0015)+w,e);
  return max(f.x/(1.+180.*w.x),f.y/(1.+180.*w.y));
}
float reveal(vec3 at){
  vec2 v=at.xz+vec2(.36,-.245)*(12.6-at.y);
  float oval=length(v/vec2(12.85,10.55));
  float main=1.-smoothstep(.985,1.012,oval);
  float edge=length((v+vec2(.45,-.31))/vec2(13.12,10.9));
  main*=1.-smoothstep(.985,1.012,edge);
  float slats=abs(fract(v.x*.59)-.5);
  main*=.80+.20*smoothstep(.024,.04,slats);
  float side=abs(at.x+.36*(8.4-at.y))-25.;
  float window=(1.-smoothstep(3.4,3.52,abs(side)))*smoothstep(.055,.083,abs(fract(side*.64)-.5));
  return mix(max(main,smoothstep(11.,13.,-at.z+.56*(9.-at.y))*.92),window,step(17.6,abs(at.x)));
}
void main(){
  if(cameraPosition.y<0. && p.y<.08)discard;
  vec3 N=normalize(n);
  vec3 V=normalize(cameraPosition-p);
  if(dot(N,V)<0.)N=-N;
  float kind=finish.x;
  vec2 uv=abs(N.y)>.76?p.xz:vec2(abs(N.x)>.73?p.z:p.x,p.y);
  vec3 g=texture2D(grain,uv*vec2(.145,.21)).rgb;
  vec3 f=texture2D(grain,uv*.49).rgb;
  float bed=cloud(uv*vec2(.036,.215)+.03*g.g);
  float grainy=(g.r-.5)*.052+(g.g-.5)*.12+(bed-.5)*.085+(f.r-.5)*.04;
  grainy-=.16*smoothstep(.76,.96,f.b);
  float direct=sunlight(p,N);
  float key=direct*(.62+.38*reveal(p));
  float up=sat(N.y);
  float facing=sat(dot(N,normalize(vec3(.36,1.,-.245))));
  float ao=.955;
  float h=p.y;
  float xx=abs(p.x);
  float edge=length(p.xz/vec2(11.6,7.5));
  if(h<.32) {
    ao-=.11*smoothstep(9.,17.,xx)*(1.-smoothstep(17.,22.,xx));
    ao-=.16*smoothstep(8.,15.,-p.z)*(1.-smoothstep(15.,18.,xx));
    ao-=.19*exp(-max(0.,edge-1.)*33.);
    ao-=.16*exp(-abs(xx-17.6)*1.7)+.15*exp(-abs(xx-32.8)*2.);
    if(xx>18.)ao-=.11*exp(-abs(p.z)*2.)+.14*exp(-abs(20.-abs(p.z))*2.);
    float ramp=smoothstep(13.4,14.45,xx)*(1.-smoothstep(16.8,17.8,xx));
    ao-=.21*ramp;
    key*=1.-.96*ramp;
    if(xx<17.5&&p.z< -12.95)key*=.32;
  }else{
    ao-=.21*exp(-abs(h)*1.48)+.17*(1.-up)*smoothstep(7.,13.,h);
    if(xx<17.41&&p.z< -12.9)ao-=.135*(1.-smoothstep(6.5,7.8,h));
    ao-=.15*exp(-abs(h-12.4)*2.);
  }
  vec3 cool=vec3(.785,.825,.818);
  vec3 c=cool*(.91+.085*N.y+.07*N.x-.055*N.z);
  c+=vec3(.13,.09,.045)*(.58+.38*N.y);
  if(up>.6)c-=vec3(.095,.096,.083);
  float arch=sat(1.-(xx-11.)*.18);
  c+=vec3(.02,.045,.05)*arch*(1.-key);
  if(kind<.5){
    c+=grainy;
    c-=.085*seam(uv/vec2(2.8,1.4));
    c+=.034*cos(uv.y*4.48)*(.35+bed);
    if(abs(N.x)>.97 && h>1.55 && h<7.65 && abs(p.x)>32.35) {
      float a=h-4.6-.72*sin(uv.x*.56)-.32*sin(uv.x*1.1);
      float contour=a*15.+2.8*sin(a*1.4+uv.x*.91);
      float relief=1.-smoothstep(.2,2.81,abs(a));
      c+=vec3(.083,.109,.121)*sin(contour)*relief;
      c=mix(c,vec3(.42,.63,.646),.31*relief);
      c=mix(c,vec3(.70,.54,.28),.87*(1.-smoothstep(.008,.027,abs(a))));
    }
  }else if(kind<1.5){
    c=vec3(.721,.756,.751)+grainy*.76;
    c-=.13*seam(uv/vec2(2.35,2.35));
    float shadow=exp(-pow(abs(xx-8.)*.53,4.)-pow(abs(p.z-(p.z>0.?13.2:-10.8))*1.7,2.));
    ao-=shadow*.32;
    ao-=.3*exp(-pow(length(vec2(xx,p.z)-(p.z>0.?vec2(11.4,12.):vec2(12.,-10.))),2.));
    float shore=smoothstep(.55,1.,1.-abs(edge-1.));
    c=mix(c,vec3(.59,.77,.765),shore*.47);
    c+=vec3(.03,.063,.06)*shore*caustic(uv);
    c+=.095*pow(1.-abs(dot(V,N)),3.);
  }else if(kind<2.5){
    c=vec3(.745,.69,.576)+grainy*.33+.07*cos(uv.x*12.);
    c-=.085*seam(vec2(uv.x/.24,uv.y/8.));
  }else if(kind<3.5){
    c=vec3(.24,.34,.34)+.045*g.g;
  }else if(kind<4.5){
    c=vec3(.70,.56,.36)+.13*vec3(1.,.96,.8)*cos(10.*reflect(-V,N).y);
    c+=.08*grainy;
  }else if(kind<5.5){
    c=vec3(1.,.962,.814);key=0.;ao=1.;
  }else if(kind<6.5) {
    c=vec3(.93,.92,.879)+.3*grainy;
  }else {
    c=vec3(.115,.317,.277)+grainy+vec3(.16,.18,.04)*finish.y;
  }
  if(kind<4.5||kind>5.5) {
    float d=sat(.46+facing*.61);
    c=c*ao*(.951+.055*finish.y)+key*d*vec3(.228,.188,.129);
    c+=vec3(.036,.046,.035)*max(N.x,0.);
    c-=vec3(.055,.042,.015)*(1.-key);
    c+=.022*cos(p.y*.33);
    if(kind<2. && abs(N.y)<.5 && xx<18. && h<6.) {
      float band=exp(-pow((h-1.75)*.65,2.));
      c+=vec3(.011,.073,.093)*band*caustic(uv*vec2(.94,1.33));
    }
    c=mix(c,vec3(.895,.94,.929),smoothstep(8.,57.,length(p-cameraPosition))*.34);
  }
  gl_FragColor=vec4(c,1.);
}`;
const sky=base+`
void main(){
  vec3 d=normalize(p-cameraPosition);
  float v=max(.0,d.y);
  vec2 co=d.xz/(.09+v)*.115;
  float mist=cloud(co)+.34*cloud(co*3.2)+.15*cloud(co*7.3);
  vec3 color=mix(vec3(.983,.95,.85),vec3(.48,.759,.88),smoothstep(-.02,.24,v));
  color=mix(color,vec3(.063,.41,.686),sqrt(v)*.93);
  color=mix(color,vec3(1.,.985,.932),smoothstep(.78,.995,mist)*.76);
  color+=vec3(1.,.935,.79)*pow(sat(dot(d,normalize(vec3(.53,.44,-1.)))),14.)*.46;
  float az=atan(d.z,d.x);
  float horizon=.047*(.14+.41*sin(az*17.)+.48*sin(az*32.)+.33*cos(az*44.)+cloud(d.xz*1.97)+.37*cloud(d.xz*7.));
  if(d.y<horizon&&d.y>-.02)color=mix(color,vec3(.49,.685,.755)+.17*cloud(d.xz*4.+d.y*2.),smoothstep(.0,.003,horizon-d.y));
  float headland=max(0.,.016*sin(az*15.)+.041*cos(az*9.)+.021*cloud(d.xz*2.));
  if(d.y<headland&&d.y>-.02)color=mix(color,vec3(.28,.49,.59)+.14*cloud(d.xz*4.-d.y*2.),smoothstep(0.,.004,headland-d.y));
  if(d.y<0.) {
    vec2 pos=cameraPosition.xz-d.xz/d.y*(cameraPosition.y+2.);
    float dist=length(pos-cameraPosition.xz);
    float ripple=waves(pos*vec2(1.38,3.6));
    color=mix(vec3(.036,.70,.702),vec3(.07,.42,.619),smoothstep(13.,91.,dist));
    color+=ripple*.23+.108*caustic(pos*.22);
    float glint=pow(sat(dot(normalize(d.xz),normalize(vec2(.36,-.9)))),28.);
    color+=vec3(1.,.97,.76)*smoothstep(.046,.23,ripple)*glint*.71;
    color=mix(color,vec3(.813,.904,.94),smoothstep(130.,1290.,dist));
  }
  gl_FragColor=vec4(color,1.);
}`;
const water=base+`
uniform sampler2D mirror;
uniform mat4 reflected;
uniform sampler2D colorLight;
void main(){
  vec2 uv=p.xz;
  float dist=length(uv/vec2(11.6,7.5));
  vec3 eye=normalize(cameraPosition-p);
  vec4 proj=reflected*vec4(p,1.);
  vec2 tex=proj.xy/proj.w*.5+.5;
  vec2 ripple=vec2(waves(uv*vec2(2.,5.)),waves(uv*vec2(3.,7.)+3.));
  vec3 object=texture2D(mirror,tex+ripple*vec2(.012,.033)).rgb;
  float lens=caustic(uv*1.5);
  vec2 prism=(uv-vec2(-1.7,1.3))/vec2(23.,13.)+.5+ripple*.02;
  vec3 color=texture2D(colorLight,prism).rgb;
  vec3 c=mix(vec3(.255,.648,.662),vec3(.39,.785,.758),cloud(uv*.17));
  c*=1.-.34*smoothstep(.94,1.,dist);
  c+=vec3(.08,.183,.154)*lens+color*(.11+lens)*.32;
  c=mix(c,object,.39+.45*pow(1.-abs(eye.y),2.));
  c+=.043*color+.088*ripple.x;
  c+=.28*pow(sat(2.55*ripple.y),6.);
  gl_FragColor=vec4(c,1.);
}`;
export function lighting(T) {
  const grain=stoneTile(T);
  const uniforms={occlusion:{value:null},shadowMatrix:{value:new T.Matrix4()},grain:{value:grain},clock:{value:0},mirror:{value:null},reflected:{value:new T.Matrix4()},colorLight:{value:null}};
  function material(frag,head='',side=T.DoubleSide){
    return new T.ShaderMaterial({uniforms,vertexShader:head+vertex.replace('p=(modelMatrix','finish_init p=(modelMatrix').replace('finish_init',head?'finish=surface;':''),fragmentShader:frag,side});
  }
  return {uniforms, stone:material(stone,'attribute vec2 surface; varying vec2 finish;\n'),sky:material(sky,'',T.BackSide),water:material(water)};
}
