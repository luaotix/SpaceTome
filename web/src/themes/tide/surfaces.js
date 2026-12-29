/* The glass, silk and ink use art-directed sRGB swatches. Convert through
 * Three's working space so offscreen targets and the display agree. */
const vertex = `
  attribute vec3 item;
  uniform float clock;
  varying vec2 st;
  varying vec3 point, axis, eye, data;
  void main() {
    vec3 p = position;
    st = uv;
    data = item;
    #ifdef CLOTH
      float flutter = sin(clock * 1.25 - st.x * 4. - st.y * 3.3 + item.x);
      p.z += .12 * flutter * st.x * (1. - st.y);
      p.x += .033 * flutter * st.x * sin(st.y * 3.14159);
    #endif
    #ifdef MIRROR
      // Intersect each reflected sightline with the shallow water. A small
      // lateral displacement lets the painted silhouettes trail across ripples.
      vec3 origin = (inverse(modelMatrix)*vec4(cameraPosition,1.)).xyz;
      float height = max(.0,p.y-.175);
      p.y = .175-height;
      p = mix(origin,p,clamp((origin.y-.175)/max(.01,origin.y-p.y),0.,1.));
      p.y = .178;
      p.x += (.065*sin(p.z*38.+clock)+.045*sin(p.z*13.-clock*.7))*min(1.,height*3.);
    #endif
    point = p;
    axis = mat3(modelMatrix) * normal;
    eye = cameraPosition - (modelMatrix * vec4(p, 1.)).xyz;
    gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.);
  }
`;

const common = `
  uniform float clock, selected;
  uniform vec2 focus;
  varying vec2 st;
  varying vec3 point, axis, eye, data;
  const vec3 gold = vec3(1.,.79,.39);
  const vec3 peach = vec3(1.,.44,.30);
  const vec3 aqua = vec3(.05,.84,.86);
  const vec3 snow = vec3(.96,.995,1.);
  const vec3 ocean = vec3(.015,.21,.35);
  const float pi = 3.141593;
  float hash(vec2 p) {
    vec3 a = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973));
    a += dot(a, a.yzx + 33.33);
    return fract((a.x + a.y) * a.z);
  }
  float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f*f*(3.-2.*f);
    return mix(mix(hash(i), hash(i + vec2(1,0)), f.x),
               mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x), f.y);
  }
  float thread(float t, float r) {
    float fw = max(.0001, fwidth(t));
    return (1.-smoothstep(r, r+fw, abs(t))) * min(1.,r*2./fw);
  }
  void main() {
    float hot = 1.-step(.4, abs(data.x-selected));
    float u = st.x, v = st.y, t = clock;
    vec3 n = normalize(axis), sight = normalize(eye);
    float rim = pow(1.-min(1.,abs(dot(n,sight))), 3.);
    vec3 rgb;
    float alpha = 1.;
`;
const finish = `
    gl_FragColor = sRGBTransferEOTF(vec4(clamp(rgb,0.,1.), alpha));
    #include <colorspace_fragment>
  }
`;

export function surface(T, uniforms, name) {
  const transparent = ['silk','glass','sail','mirror','shadow'].includes(name);
  const mat = new T.ShaderMaterial({
    uniforms, vertexShader: vertex, fragmentShader: common + fragments[name] + finish,
    defines: name === 'sail' ? { CLOTH: 1 } : name === 'mirror' ? { MIRROR: 1 } : {},
    side: T.DoubleSide, transparent, depthWrite: !transparent, forceSinglePass: true
  });
  mat.name = 'tide-' + name;
  return mat;
}

const fragments = {
  shadow: `
    float d = length(st*2.-1.);
    rgb = vec3(.01,.20,.25);
    alpha = .54*(1.-smoothstep(.0,1.,d));
  `,
  mirror: `
    vec2 border = vec2(5.35,3.31)-abs(point.xz+vec2(.0,2.3));
    float mask = smoothstep(0.,.09,min(border.x,border.y));
    float wave = noise(point.xz*vec2(3.,22.)-vec2(t*.2,t*.51));
    float ink = data.y;
    rgb = mix(ocean,aqua,.24*wave);
    if (data.z>.5) rgb = mix(rgb,snow,smoothstep(.0,.32, v-.5*ink+.18*wave+.16));
    else rgb = mix(rgb,peach,hot);
    alpha = (.16+.38*wave+.15*cos(66.*point.z+t*1.4+wave*5.))*(1.-.81*v)*mask;
  `,
  water: `
    vec2 p = point.xz;
    float d = length(p-focus);
    vec2 w = p*2. + vec2(.2*t,0.);
    float b = noise(w) + .4*noise(w*2.2 - t*.25);
    float a = noise(p*4.5+vec2(.2*t,b)) + .45*noise(w*3. - .15*t);
    float glint = pow(1.-abs(sin(7.*a+2.*b)), 7.);
    float shore = smoothstep(0.,.13,min(min(u,1.-u),min(v,1.-v)));
    vec3 tint = mix(vec3(.12,.49,.54),vec3(.52,.81,.79), b*.78);
    float wave = .5+.5*cos(37.*d - t*2.5 + a);
    rgb = mix(tint,snow,.37*rim) + .18*glint + .08*noise(p*vec2(2.,10.)+b);
    rgb *= .73+.27*shore;
    rgb = mix(rgb,gold,.82*pow(wave,5.)*exp(-2.*d));
    rgb += .20*pow(.5+.5*cos(27.*d-t*1.8+.3*b),9.)*exp(-.6*d);
  `,
  quartz: `
    vec3 r = reflect(-sight,n);
    float q = data.y;
    float upper = smoothstep(.38,.92,v);
    float mineral = hash(floor(vec2(u,data.x+.5)) + floor(data.z+.5)*7.);
    vec3 tint = mix(vec3(.01,.32,.47),vec3(.06,.79,.72),.65*min(1.,q)+.35*mineral);
    if(q<0.) tint = vec3(.48,.63,.71);
    tint = mix(tint,vec3(.98,.44,.20),hot);
    vec3 base = mix(ocean,tint,.22+.74*v);
    vec3 cap = mix(tint, snow, .26 + .38*upper);
    float horizon = smoothstep(-.40,.66,r.y+.19*cos(r.x*8.));
    float caustic = pow(.5+.5*sin(13.*point.y + 3.*r.x + 6.*sin(2.*point.x+point.z+t*.23)),12.);
    float windowLight = pow(max(0.,.5+.5*cos(13.*r.z+5.*r.y+point.x*.55)),8.);
    rgb = mix(base,cap,horizon*.66+upper*.18) * (.68+.40*mineral);
    rgb += .32*rim + windowLight*(.16+.16*v) + .17*caustic*(1.-v);
    rgb += .38*thread(min(fract(u),1.-fract(u)),.004);
    rgb += .16*thread(v-.78,.006);
    rgb += .085*pow(.5+.5*cos(6.*r.z+11.*u+6.*v),14.);
    rgb = mix(rgb,vec3(.94,1.,1.),.12*(1.-smoothstep(.05,.46,v)));
    rgb += .55*smoothstep(.968,1.,v) + .14*hot*gold;
    rgb = mix(rgb,vec3(.67,.95,.94),.21*exp(-13.*v));
  `,
  silk: `
    float lane = data.z;
    // One woven selvage on either side, many individual warp threads inside.
    float edge = min(v,1.-v);
    float dye = .5+.5*sin(lane*2. + u*10. + data.x*1.8);
    vec3 deep = lane<0. ? vec3(.01,.21,.32) : vec3(.58,.085,.11);
    vec3 light = lane<0. ? vec3(.04,.91,.86) : vec3(1.,.58,.32);
    vec3 tint = mix(deep,light,.40+.32*dye+.28*data.y);
    float scroll = 1.25*t + data.x*1.2;
    float spec = .5+.5*cos(24.*u - 5.*v + sin(8.*u + v*4.) + lane*2. + data.x*.7);
    float flow = .5+.5*cos(34.*u - scroll + lane*3.*v + cos(v*13.));
    float threads = (sin(160.*v)*.08+sin(380.*v)*.04)*(1.-smoothstep(.004,.035,fwidth(v)));
    rgb = tint*(.73+.26*spec) + threads + .15*rim + .20*pow(flow,9.) + .2*hot;
    rgb = mix(rgb, mix(light,snow,.75), .38*pow(spec,4.));
    rgb = mix(rgb,mix(snow,gold,.28+.60*hot),.91*thread(edge,.014)+.44*thread(edge-.048,.006));
    alpha = min(.98,.45+.13*spec+.14*data.y+.18*rim+.24*hot+.35*thread(edge,.05));
  `,
  glass: `
    float hr = data.x;
    float noon = smoothstep(-.5,.9,-cos(hr*pi/12.));
    float dawn = pow(abs(sin(hr*pi/12.)), 10.);
    float edge = min(v,1.-v);
    vec3 tint = mix(vec3(.09,.20,.42),vec3(.12,.76,.81),noon);
    tint = mix(tint,vec3(1.,.58,.36),dawn*.68);
    float reflection = pow(.5+.5*sin(u*43.+data.x*1.02+v*2.),5.);
    rgb = mix(tint,snow,reflection*.32+rim*.34+.18*v);
    rgb = mix(rgb,vec3(.95,.61,.22),hot*.7);
    rgb += .35*thread(edge,.023) + .10*thread(edge-.085,.012);
    alpha = min(.95,.31 + .27*rim + .2*reflection + .19*hot + .36*thread(edge,.04));
  `,
  light: `
    float lane = data.z;
    vec3 ink = lane<.5 ? vec3(.02,.56,.54) : lane<1.5 ? vec3(.88,.37,.22) : vec3(.07,.26,.60);
    float spark = pow(.5+.5*sin(u*28.-t*1.5-lane*6. + data.x),13.);
    rgb = mix(ink,snow,.18+(.30+.15*spark)*data.y + .28*thread(v-.5,.15));
    rgb = mix(rgb,gold,hot*.7);
  `,
  sail: `
    // A single landscape runs across all seven hanging panels. Its watermark
    // is set by the recorded words. A recorded zero keeps only the linen.
    float k = (data.x + u) * .82;
    float edge = min(min(u,1.-u),min(v,1.-v));
    float weave = hash(floor(vec2(u*110.,v*310.)));
    float crease = sin(u*32. + 6.*v + 1.2*sin(4.*v + data.x) + .34*sin(t*.9+u*7.));
    float shade = dot(n,normalize(vec3(.8,.4,1.)));
    float fibre = (weave-.5)*.054;
    vec3 linen = mix(vec3(.65,.78,.81),vec3(1.,.98,.89),.49+.34*shade+.17*crease);
    rgb = linen + fibre + .085*rim;
    float ink = data.y;
    if (ink>0.) {
      float h = v/(.24+.66*ink);
      float rough = noise(vec2(k*12.,v*41.))*.1 + noise(vec2(k*30.,v*130.))*.037;
      float m = .65+.16*sin(3.*k)+.11*sin(7.2*k)+.095*sin(13.*k+1.)+rough;
      float b = .46+.14*sin(6.*k+.7)+.1*sin(9.*k+2.)+.048*sin(18.*k)+rough;
      float c = .22+.11*sin(3.*k+3.)+.04*cos(22.*k)+rough;
      float strokes = noise(vec2(k*55.,v*6.));
      rgb = mix(rgb,vec3(.21,.59,.65),(.35+.17*strokes)*(1.-smoothstep(m-.14,m,h)));
      rgb = mix(rgb,vec3(.01,.34,.45),(.54+.32*strokes)*(1.-smoothstep(b-.18,b,h)));
      rgb = mix(rgb,vec3(.015,.16,.28),(.59+.30*strokes)*(1.-smoothstep(c-.12,c,h)));
      rgb += .10*crease + fibre*2.;
      rgb = mix(rgb,gold,.77*thread(h-b-.017,.004));
      // The chosen sail carries a vermilion sun above the indigo landscape.
      float sun = length(vec2((u-.43)*.78,(v-.69)*4.66));
      rgb = mix(rgb,vec3(.94,.34,.20)+fibre,.96*hot*(1.-smoothstep(.13,.14,sun)));
      rgb = mix(rgb,gold,hot*.92*thread(sun-.155,.006));
    }
    rgb = mix(rgb,mix(vec3(.78,.71,.58),gold,hot),.77*thread(edge,.004));
    rgb += hot*vec3(.08,.038,-.04);
    alpha = .85+.11*rim;
  `
};
