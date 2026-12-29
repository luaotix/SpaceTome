// Metres, south = +Z. The ramps are also roofs over the lateral passages.
const view = (x, z, yaw = 0, pitch = 0) => ({x,z,yaw,pitch});
export const spots = Object.freeze({
  home: view(.55, 17.25, .006, .215),
  keyboard: view(-22,18.55,.255,-.07),
  space: view(25,18.87,0,.218),
  text: view(-25,-1.09,0,.18),
  writing: view(25,-2.7,0,.115),
  bridge: view(.5,-13.43,Math.PI+.028,-.31),
  terrace: view(0,-18,0,-.08)
});
export const ramp = {inside:14.3,outside:17,foot:16,top:-13,deck:7.6};
export const pool = [11.6,7.5];
export const seats = [[-8,13.2,1],[8,13.2,1],[-8,-10.8,1],[8,-10.8,1]];
export const trees = [[-11.4,12],[11.4,12],[-12,-10],[12,-10]];
const strip = x => Math.abs(x)>=ramp.inside && Math.abs(x)<=ramp.outside;
const onDeck = p => p.deck === true || p.deck === undefined && p.z<=ramp.top && Math.abs(p.x)<=17;
export function level(p) {
  if(!onDeck(p))return 0;
  return Math.max(0, Math.min(1,(16-p.z)/29))*7.6;
}
export function room({x,z}) {
  if(Math.abs(x)<17.6)return 'home';
  return x<0 ? z>0?'keyboard':'text' : z>0?'space':'writing';
}
const pad=.32;
function ground(x,z) {
  const a=Math.abs(x);
  if((x/12)**2+(z/7.9)**2<1) return false;
  // Underpass has at least 2.4m clearance. The last part of both ramps is closed.
  if(a>=13.98 && a<=17.32 && z>4.9 && z<16.3)return false;
  if(a>=17.32 && a<=18.08 && !(z>16.4||z>-.8 && z<4.35 || z< -10.35 && z> -16.6))return false;
  if(a>17.7 && Math.abs(z)<.55 && Math.abs(a-25)>3.45)return false;
  if(a<17.6 && z< -19.05)return false;
  if(a<17.6 && a>6.06 && Math.abs(z)>18.15)return false;
  if(z< -14.25&&z> -15.75&&(Math.abs(a-8.6)<.62||Math.abs(a-14.6)<.62))return false;
  if(z>18.98 && a<17.5 && a>6)return false;
  for(const [u,v] of seats)if(Math.abs(x-u)<1.99&&Math.abs(z-v)<.68)return false;
  for(const [u,v] of trees)if((x-u)**2+(z-v)**2<1.2)return false;
  if(a>18) {
    const i=Math.abs(a-25), k=z-(z>0?10:-10);
    if((x<0)===(z>0))return !(i<5.88 && k> -6.12 && k<1.52);
    if(x<0 && i>1.86&&i<4.15&&k> -6.2&&k<4.5)return false;
    if(x>0 && i>1.86&&i<5.18&&k> -5.5&&k<3.7)return false;
  }
  return true;
}
export function safe(p) {
  if(!p || ![p.x,p.z,p.yaw,p.pitch].every(Number.isFinite)||Math.abs(p.pitch)>1.571)return false;
  const a=Math.abs(p.x), z=p.z;
  if(a>32.43||Math.abs(z)>19.45)return false;
  if(onDeck(p))return !(a>6.06&&z< -18.15)&&a<=17-pad && (z<=-13-pad || a>=14.3+pad&&z<=16.35);
  return ground(p.x,z);
}
function step(pos,dx,dz) {
  const next = {...pos,x:pos.x+dx,z:pos.z+dz,deck:onDeck(pos)};
  if(next.z>16.3)next.deck=false;
  else if(!next.deck && pos.z>=16.3 && strip(next.x))next.deck=true;
  return safe(next)?next:pos;
}
export function move(pose,dx,dz) {
  const n=Math.max(1,Math.ceil(Math.hypot(dx,dz)/.12));
  let p=pose;
  for(let i=0;i<n;i++)p=step(step(p,dx/n,0),0,dz/n);
  return p;
}
