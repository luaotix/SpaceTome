import * as T from '../../three.module.min.js';
import {level,room} from './floor.js';
import {lighting} from './light.js';
import {pavilion} from './pavilion.js';
import {shoal} from './shoal.js';
import {createCollections} from './collections.js';

function environment(world,renderer) {
  const c=document.createElement('canvas');
  c.width=512;c.height=256;
  const g=c.getContext('2d');
  const sky=g.createLinearGradient(0,0,0,256);
  for(const [t,color] of [[0,'#74bce0'],[.4,'#fffde7'],[.55,'#83ccd0'],[1,'#ccbfa9']]) sky.addColorStop(t,color);
  g.fillStyle=sky;g.fillRect(0,0,512,256);
  for(let i=0;i<7;i++){
    g.fillStyle='#fff';g.fillRect(i*78,58,22,83);
    g.fillStyle='#54777a';g.fillRect(i*78+24,61,8,77);
  }
  const source=new T.CanvasTexture(c);
  source.mapping=T.EquirectangularReflectionMapping;source.colorSpace=T.SRGBColorSpace;
  const gen=new T.PMREMGenerator(renderer);
  const env=gen.fromEquirectangular(source);
  world.environment=env.texture;
  gen.dispose();source.dispose();
  return env;
}

export function createScene(canvas) {
  const renderer=new T.WebGLRenderer({canvas,alpha:false,antialias:true,powerPreference:'high-performance'});
  const world=new T.Scene(),camera=new T.PerspectiveCamera(58,1,.055,380);
  const reflected=new T.PerspectiveCamera(),target=new T.WebGLRenderTarget(768,432);
  const light=lighting(T);
  const sky=new T.Mesh(new T.SphereGeometry(215,48,24),light.sky);
  world.add(sky,new T.HemisphereLight(0xfffbef,0xc6dded,1.7));
  const sun=new T.DirectionalLight(0xffefd8,1.85);
  sun.position.set(.36,1,-.245);world.add(sun);
  const env=environment(world,renderer);
  const pond=pavilion(T,world,light);
  const whale=shoal(T,world,light);
  // Bake a depth atlas once for the sun. The fins, handrails, benches and
  // olives cast shadows without a second shadow pass each animation frame.
  const depth=new T.WebGLRenderTarget(3072,3072);
  depth.depthTexture=new T.DepthTexture(3072,3072,T.UnsignedIntType);
  const source=new T.OrthographicCamera(-38,38,30,-30,.1,123);
  source.position.copy(sun.position).multiplyScalar(55);
  source.lookAt(0,0,0);source.updateMatrixWorld();
  light.uniforms.shadowMatrix.value.multiplyMatrices(source.projectionMatrix,source.matrixWorldInverse);
  const hidden=[];
  world.traverse(node=>{
    if(node.material && node.material!==light.stone) {
      if(node.visible)hidden.push(node);
      node.visible=false;
    }
  });
  world.overrideMaterial=new T.MeshDepthMaterial({side:T.DoubleSide});
  renderer.setRenderTarget(depth);
  renderer.render(world,source);
  renderer.setRenderTarget(null);
  world.overrideMaterial.dispose();world.overrideMaterial=null;
  for(const node of hidden)node.visible=true;
  light.uniforms.occlusion.value=depth.depthTexture;
  const works=createCollections(world,T);
  const frustum=new T.Frustum(), viewProjection=new T.Matrix4();
  const poolBox=new T.Box3(new T.Vector3(-11.6,0,-7.5),new T.Vector3(11.6,.1,7.5));
  const ray=new T.Raycaster(),pointer=new T.Vector2(),look=new T.Vector3();
  let width=0,height=0,quality=1,lag=0,sample=0,last=0,previous='',hall,frame=0;
  function resize() {
    const w=canvas.clientWidth,h=canvas.clientHeight;
    if(!w||!h)return false;
    if(w===width&&h===height)return true;
    width=w;height=h;
    const ratio=Math.min(devicePixelRatio,1.75,Math.sqrt(2480000/(w*h)))*quality;
    renderer.setSize(Math.round(w*ratio),Math.round(h*ratio),false);
    camera.aspect=w/h;
    camera.fov=Math.max(55,Math.min(111,2*Math.atan(.695/camera.aspect)*180/Math.PI));
    camera.updateProjectionMatrix();
    target.setSize(Math.round(794*quality),Math.round(794*quality/camera.aspect));
    previous='';
    return true;
  }
  function mirror() {
    reflected.copy(camera);
    reflected.position.y=.164-camera.position.y;
    camera.getWorldDirection(look);
    look.y*=-1;
    reflected.up.set(0,-1,0);
    reflected.lookAt(look.add(reflected.position));
    reflected.updateMatrixWorld();
    light.uniforms.reflected.value.multiplyMatrices(reflected.projectionMatrix,reflected.matrixWorldInverse);
    light.uniforms.mirror.value=null;
    renderer.setRenderTarget(target);
    pond.visible=false;
    renderer.render(world,reflected);
    pond.visible=true;
    renderer.setRenderTarget(null);
    light.uniforms.mirror.value=target.texture;
  }
  return {
    render(pose,model,selection,time,moving) {
      if(!resize())return;
      const now=performance.now(),ms=now-last;
      last=now;
      if(ms>0&&ms<360&&frame>4){
        lag+=ms;sample++;
        if(sample===45){
          const mean=lag/sample;
          const wanted=mean>37?Math.max(.56,quality-.14):mean<19?Math.min(1,quality+.06):quality;
          if(wanted!==quality){quality=wanted;width=0;}
          sample=lag=0;
        }
      }
      hall=room(pose);
      camera.position.set(pose.x,1.68+level(pose),pose.z);
      camera.rotation.set(pose.pitch,pose.yaw,0,'YXZ');
      camera.updateMatrixWorld();
      light.uniforms.clock.value=time;
      whale.update(model.score);
      // Submit all wing materials while the static opening view is on screen.
      // First movement through a portal must never compile a new program.
      const warm=[];
      works.update(model,selection,time,frame?pose:null);
      if(!frame)world.traverse(node=>{
        if(node.isMesh && node.frustumCulled){warm.push(node);node.frustumCulled=false;}
      });
      const key=[pose.x,pose.z,pose.yaw,pose.pitch,pose.deck,model.date,model.score?.score].join(':');
      viewProjection.multiplyMatrices(camera.projectionMatrix,camera.matrixWorldInverse);
      const looksAtPond=frustum.setFromProjectionMatrix(viewProjection).intersectsBox(poolBox);
      if(previous!==key && looksAtPond && (quality>.78||!moving||frame%2===0||!previous)) {
        mirror();
        previous=key;
      }
      renderer.render(world,camera);
      for(const mesh of warm)mesh.frustumCulled=true;
      frame++;
    },
    pick(u,v) {
      pointer.set(2*u-1,1-2*v);
      ray.setFromCamera(pointer,camera);
      if(hall==='home'){
        // Coarse hull intersection keeps the reticle independent of the number of fish.
        const p=ray.ray.origin.clone().sub(new T.Vector3(0,5.9,0));
        const factor=new T.Vector3(1/9.5,1/2.25,1/2.4);
        if(new T.Ray(p.multiply(factor),ray.ray.direction.clone().multiply(factor).normalize())
            .intersectsSphere(new T.Sphere(new T.Vector3(),1)))return {page:'home',index:0};
        return null;
      }
      const hit=works.pick(ray);
      return hit?.page===hall?hit:null;
    },
    dispose() {
      const objects=new Set([env,depth,target,light.uniforms.colorLight.value,light.uniforms.grain.value]);
      world.traverse(o=>{
        if(o.isInstancedMesh)objects.add(o);
        if(o.geometry)objects.add(o.geometry);
        if(o.material){objects.add(o.material);if(o.material.map)objects.add(o.material.map);}
      });
      for(const o of objects)o?.dispose();
      world.clear();
      // The canvas is reused when returning from another theme. Three's
      // placeholder 3D texture requires the WebGL defaults for both flags.
      const gl=renderer.getContext();
      if(!gl.isContextLost()){
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL,false);
      }
      renderer.dispose();
    }
  };
}
