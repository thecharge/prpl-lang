import {loadShader} from "./shader.js";
// PRPL supplies the paths, local frames and cross-section samples.
const get = id => document.getElementById(id);
const xyz = v => [v.x,v.y,v.z];
const colors = [[0.04,0.84,0.84],[0.12,0.43,0.89],[1,0.36,0.16],[1,0.78,0.39]];
const sides = 16;

function tubes(scene, pair) {
  const {rings,paths,sweep} = scene;
  if (rings.length < 2 || rings.length > 80 || paths.length !== rings.length || sweep.length !== 128)
    throw Error("Expected 2–80 rings with a 128-point profile.");
  const data = [], indices = [];
  let extent = 0;
  paths.forEach((path,i) => {
    if (path.length !== 128) throw Error("Expected 128 points per ring.");
    if (pair && i !== 0 && i !== (Math.floor(rings.length/2-1) | 1)) return;
    const ring = rings[i], center = xyz(ring.center);
    const axis = xyz(ring.normal).map(n => n/ring.radius);
    const color = colors[pair ? (i ? 2 : 0) : Math.floor(i/3)%4];
    const base = data.length/10;
    path.forEach((pt,j) => {
      const p = xyz(pt);
      extent = Math.max(extent,Math.hypot(...p));
      const radial = p.map((v,k) => (v-center[k])/ring.radius);
      for (let k=0;k<sides;k++) {
        const [c,s] = sweep[k*8];
        const normal = radial.map((v,d) => v*c + axis[d]*s);
        const point = p.map((v,d) => v + normal[d]*(pair ? .085 : .044));
        data.push(...point,...normal,...color,j/128+i*.03125);
        const a = base+j*sides, b = base+((j+1)%128)*sides, q = (k+1)%sides;
        indices.push(a+k,b+k,b+q,a+k,b+q,a+q);
      }
    });
  });
  const vertices = new Float32Array(data);
  if (!vertices.every(Number.isFinite) || !(extent>0)) throw Error("Invalid coordinates.");
  return {vertices, indices:new Uint32Array(indices), extent};
}

function exportMesh({vertices,indices}) {
  const bytes = new DataView(new ArrayBuffer(84 + indices.length/3*50));
  bytes.setUint32(80,indices.length/3,true);
  let at=84;
  function put(n) { bytes.setFloat32(at,n,true); at+=4; }
  for (let i=0;i<indices.length;i+=3) {
    const [a,b,c] = [0,1,2].map(j => vertices.subarray(indices[i+j]*10,indices[i+j]*10+3));
    const u=b.map((v,j)=>v-a[j]), v=c.map((n,j)=>n-a[j]);
    const n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
    const length=Math.hypot(...n);
    n.forEach(x=>put(x/length));
    for (const point of [a,b,c]) point.forEach(put);
    at+=2;
  }
  const link=document.createElement("a");
  link.href=URL.createObjectURL(new Blob([bytes],{type:"model/stl"}));
  link.download="hopf-loom.stl";
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),1000);
}


async function renderer(canvas) {
  const gl=canvas.getContext("webgl2",{antialias:true,alpha:true});
  if (!gl) return sketch(canvas);
  const [vertex,fragment]=await Promise.all([loadShader("loom.vert"),loadShader("loom.frag")]);
  const program=gl.createProgram();
  for (const [type,src] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]]) {
    const shader=gl.createShader(type);
    gl.shaderSource(shader,src);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader,gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program,shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program,gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,gl.createBuffer());
  [3,3,3,1].forEach((size,i)=>{
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i,size,gl.FLOAT,false,40,i*12);
  });
  gl.enable(gl.DEPTH_TEST);
  const camera=gl.getUniformLocation(program,"camera"), time=gl.getUniformLocation(program,"time");
  const rotor=gl.getUniformLocation(program,"rotor");
  get("render-mode").textContent="· WebGL 2";
  return {
    upload(mesh){
      gl.bufferData(gl.ARRAY_BUFFER,mesh.vertices,gl.STATIC_DRAW);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,mesh.indices,gl.STATIC_DRAW);
    },
    draw(mesh,yaw,pitch,t,turn){
      gl.viewport(0,0,canvas.width,canvas.height);
      gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
      gl.uniform4f(camera,yaw,pitch,mesh.extent,canvas.width/canvas.height);
      gl.uniform1f(time,t);
      gl.uniform2f(rotor,Math.cos(turn),Math.sin(turn));
      gl.drawElements(gl.TRIANGLES,mesh.indices.length,gl.UNSIGNED_INT,0);
    }
  };
}

// A depth-sorted line view keeps the geometry accessible without a GPU.
function sketch(canvas) {
  const ctx=canvas.getContext("2d");
  get("invert").hidden=true;
  get("render-mode").textContent="· wire view";
  return {upload(){},draw({vertices:v,extent},a,b){
    const w=canvas.width,h=canvas.height,scale=Math.min(w,h)*.45/extent;
    const lines=[];
    let prev;
    for(let i=0;i<v.length;i+=10*sides){
      const x=v[i]*Math.cos(a)-v[i+1]*Math.sin(a), y=v[i]*Math.sin(a)+v[i+1]*Math.cos(a);
      const next=[w/2+x*scale,h/2-(y*Math.sin(b)+v[i+2]*Math.cos(b))*scale];
      if(i%(10*sides*128)) lines.push([v[i+2]*Math.sin(b)-y*Math.cos(b),prev,next,i]);
      prev=next;
    }
    ctx.clearRect(0,0,w,h);
    ctx.lineWidth=Math.max(2,scale*.075);
    ctx.lineCap="round";
    for(const [,p,q,i] of lines.sort((u,v)=>u[0]-v[0])){
      ctx.strokeStyle="rgb("+v.slice(i+6,i+9).map(n=>n*255).join(",")+")";
      ctx.beginPath();ctx.moveTo(...p);ctx.lineTo(...q);ctx.stroke();
    }
  }};
}

export async function createView(canvas) {
  const engine=await renderer(canvas);
  let scene,mesh,drag,solo=false,yaw=.35,pitch=.72,t=0,last=0,turn=0,invert=false;
  let playing=!matchMedia("(prefers-reduced-motion: reduce)").matches;
  let draws=0, since=performance.now();
  function resetSample(){
    draws=0;
    since=performance.now();
    get("fps").textContent=playing?"…":"Paused";
  }
  document.addEventListener("visibilitychange",resetSample);
  function paint(){
    if(mesh){
      engine.draw(mesh,yaw,pitch,t,turn);
      draws++;
    }
    get("motion").textContent=playing?"Pause":"Play";
  }
  function resize(){
    const dpr=Math.min(devicePixelRatio,2);
    canvas.width=Math.round(canvas.clientWidth*dpr);
    canvas.height=Math.round(canvas.clientHeight*dpr);
    paint();
  }
  new ResizeObserver(resize).observe(canvas);
  function update(data){
    mesh=tubes(data,solo);
    scene=data;
    engine.upload(mesh);
    const bytes=mesh.vertices.byteLength+mesh.indices.byteLength;
    get("mesh-size").textContent=(bytes/1048576).toFixed(2)+" MiB";
    resetSample();
    paint();
  }
  function tick(now){
    const dt=Math.min(.05,(now-last)/1000);
    last=now;
    if(playing && mesh && now-since>=1000){
      get("fps").textContent=(draws*1000/(now-since)).toFixed(1);
      draws=0;
      since=now;
    }
    if(playing && !drag && mesh){
      yaw+=dt*.21;
      if(invert) turn+=dt*.45;
      t+=dt; paint();
    }
    requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
  canvas.onpointerdown=e=>{canvas.setPointerCapture(e.pointerId);drag=e;};
  canvas.onlostpointercapture=()=>{drag=null;};
  canvas.onpointermove=e=>{
    if(!drag) return;
    yaw+=(e.clientX-drag.clientX)*.009;
    pitch+=(e.clientY-drag.clientY)*.009;
    drag=e;paint();
  };
  canvas.onkeydown=e=>{
    if(!e.key.startsWith("Arrow"))return;
    e.preventDefault();
    yaw+=(Number(e.key==="ArrowRight")-Number(e.key==="ArrowLeft"))*.15;
    pitch+=(Number(e.key==="ArrowUp")-Number(e.key==="ArrowDown"))*.15;
    paint();
  };
  get("isolate").onclick=e=>{
    solo=!solo;
    e.currentTarget.setAttribute("aria-pressed",solo);
    e.currentTarget.textContent=solo?"Show all":"Isolate two";
    if(scene) update(scene);
  };
  get("motion").onclick=()=>{playing=!playing;resetSample();paint();};
  function orbit(enabled){
    invert=enabled;
    turn=enabled ? .38 : 0;
    get("invert").setAttribute("aria-pressed",enabled);
    paint();
  }
  get("invert").onclick=()=>orbit(!invert);
  get("reset-view").onclick=()=>{yaw=.35;pitch=.72;t=0;orbit(false);};
  return {update,download:()=>exportMesh(mesh)};
}
