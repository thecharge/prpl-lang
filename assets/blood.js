import {cpuRenderer} from "./blood-cpu.js";
import {gpuRenderer} from "./blood-gpu.js";

const el=id=>document.getElementById(id);
const clamp=x=>Math.max(0,Math.min(1,x));

function unpack(track) {
  const frames=track.frames.map(v=>[(Math.floor(v/10000)-10000)/10,(v%10000)/10]);
  return {...track,frames};
}

// Cubic Hermite interpolation with tangents clamped at local extrema so drops
// cannot tunnel below a sampled bounce or drift after reaching the lettering.
function sample(a,b,c,d,t) {
  const m=(b-a)*(c-b)>0 ? (c-a)*.5 : 0;
  const n=(d-c)*(c-b)>0 ? (d-b)*.5 : 0;
  return b+t*(m+t*(3*(c-b)-2*m-n+t*(2*(b-c)+m+n)));
}

function emitDrop(add,track,t) {
  const {frames,radius,drip}=track;
  const i=Math.min(frames.length-2,Math.floor(t)), f=t-i;
  const a=frames[Math.max(0,i-1)], b=frames[i], c=frames[i+1], d=frames[Math.min(frames.length-1,i+2)];
  const x=sample(a[0],b[0],c[0],d[0],f), y=sample(a[1],b[1],c[1],d[1],f);
  const vx=(c[0]-a[0])*(1-f)+(d[0]-b[0])*f, vy=(c[1]-a[1])*(1-f)+(d[1]-b[1])*f;
  const speed=Math.sqrt(vx*vx+vy*vy);
  const pool=clamp((y-555)/65);
  const cx=speed>.01?vx/speed:1, cy=speed>.01?vy/speed:0;
  const motion=clamp(speed/142)*(1-pool);
  const k=1+motion*.77;
  const r=radius*(1.9-.76*clamp(speed/75))*(1+.12*pool);
  const angle=Math.atan2(cy,cx)*(1-pool);
  add(x,y,r*k*(1+pool*.65),r/Math.sqrt(k)*(1-.55*pool),Math.cos(angle),Math.sin(angle));
  // A thinning ligament pinches off into two small satellite beads.
  if(motion>.04){
    const trail=r*(.86+1.87*motion);
    add(x+cx*trail,y+cy*trail,r*.47*motion,r*.4*motion,1,0);
    if (radius>12) add(x+cx*trail*1.6,y+cy*trail*1.6,r*.23*motion,r*.23*motion,1,0);
  }
  const length=drip*clamp(1-t/9);
  if(length>0){
    add(x,y+length*.48,r*.46,r+.6*length,1,0);
    add(x,y+length,r*.54,r*.64,1,0);
  }
}

function stream() {
  const data=new Float32Array(4096*6);
  let at=0;
  function add(x,y,w,h,c,s) {
    data[at++]=x;data[at++]=y;data[at++]=w;data[at++]=h;
    data[at++]=c;data[at++]=s;
  }
  return (draw,tracks,time)=>{
    at=0;
    for(const track of tracks) emitDrop(add,track,time);
    draw(data,at/6);
  };
}

function engine(update) {
  const canvas=el("blood");
  function cpu(){
    if (!canvas.isConnected) return;
    const next=canvas.cloneNode();
    canvas.replaceWith(next);
    update(cpuRenderer(next),"CPU");
  }
  if (new URLSearchParams(location.search).get("renderer")==="cpu") return cpu();
  gpuRenderer(canvas,cpu).then(draw=>{
    if (canvas.isConnected && draw) update(draw,"WebGPU");
    else cpu();
  }).catch(cpu);
}

export function blood(run) {
  const slider = el("time"), play = el("play");
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const render=stream();
  let seed = 42, draw, tracks, duration, request, last, progress;
  function paint(value) {
    progress = Math.min(1,value);
    slider.value = Math.round(progress*1000);
    el("position").textContent = Math.round(progress*100)+"%";
    el("caption").style.opacity = Math.max(0,(progress-.8)*5);
    // Speed through the slow slide, then linger on the airborne drops.
    const remaining = 1-progress;
    if (draw) render(draw,tracks,duration*(.74*remaining+.26*Math.pow(remaining,10)));
  }
  function stop() {
    cancelAnimationFrame(request);
    request = null;
    play.textContent = progress===1 ? "Replay" : "Play";
  }
  function advance(now) {
    paint(progress+Math.min(100,Math.max(0,now-last))/3900);
    last = now;
    if (progress>=1) stop();
    else request = requestAnimationFrame(advance);
  }
  function start() {
    if (progress===1) paint(0);
    play.textContent = "Pause";
    last = performance.now();
    request = requestAnimationFrame(advance);
  }
  slider.oninput = () => { paint(slider.valueAsNumber/1000); stop(); };
  play.onclick = () => request ? stop() : start();
  function compute() {
    stop();
    run([String(seed)],movie=>{
      const samples = movie.duration*movie.rate;
      if (!movie.tracks.length || movie.tracks.length>800 || !movie.tracks.every(t=>t.frames.length===samples+1)) {
        throw Error("Expected one track per drop with both endpoints.");
      }
      tracks = movie.tracks.map(unpack);
      duration = samples;
      el("caption").textContent = movie.caption;
      el("drops").textContent = tracks.length+" drops · seed "+seed;
      play.disabled = slider.disabled = false;
      paint(reduce?1:0);
      if (reduce) stop();
      else start();
    });
  }
  engine((renderer,label)=>{
    draw=renderer;
    el("blood-mode").textContent=label;
    if (tracks) paint(progress);
  });
  el("splash").onclick = () => { seed=(seed+1)%1000; compute(); };
  return compute;
}
