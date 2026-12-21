import {createScreen} from "./vault-view.js";

const el=id=>document.getElementById(id);
const buttons=()=>document.querySelectorAll("[data-control]");
const x=p=>Math.floor(p/100000)/1024;
const y=p=>p%100000/1024;
const playerKeys=["w","s","a","d","q","e","arrowup","arrowdown","arrowleft","arrowright"," ","r"];

export function compile(bytes){
  const module=new WebAssembly.Module(bytes);
  const env={print_nl(){},print_i64(){},print_str(){}};
  const {exports:f}=new WebAssembly.Instance(module,{env});
  const api={refill:()=>{f.fuel.value=1000000n;}};
  for (const key of ["walk","tile","ray","spawn","charge","pursue","damage","target","health","collect","remaining","result"]) {
    if(typeof f[key]!=="function") throw Error("Missing PRPL function "+key);
    api[key]=(...args)=>Number(f[key](...args.map(BigInt)));
  }
  return api;
}

export function fresh(api){
  const bots=Array.from({length:7},(_,i)=>({id:i+1,p:api.spawn(i+1),hp:3,hit:0,charge:0}));
  return {p:api.spawn(0),angle:0,hp:100,bots,kits:[api.spawn(8),api.spawn(9)],gate:api.spawn(10),
    ticks:0,walk:0,fire:0,hurt:0,heal:0,alive:bots.length,end:0};
}

function copy(s){
  return {...s,bots:s.bots.map(bot=>({...bot})),kits:s.kits.slice()};
}

function shoot(api,s,dx,dy,tone){
  let nearest=Infinity, victim;
  for(const bot of s.bots){
    if(!bot.hp) continue;
    const distance=api.target(s.p,bot.p,dx,dy);
    if(distance>0 && distance<nearest){nearest=distance;victim=bot;}
  }
  s.fire=11;
  tone(240,36,.14);
  if(!victim) return;
  victim.hp=api.remaining(victim.hp,1,nearest);
  victim.hit=9;
  if(!victim.hp){
    s.alive--;
    victim.hit=22;
    tone(116,19,.32);
  } else tone(970,480,.06);
}

function enemies(api,s,tone){
  let hit=0;
  for(const b of s.bots){
    b.hit=Math.max(0,b.hit-1);
    if(!b.hp) continue;
    b.p=api.pursue(b.p,s.p,b.id,s.ticks);
    b.charge=api.charge(b.id,s.ticks);
    hit+=api.damage(b.p,s.p,b.id,s.ticks);
  }
  if(hit){s.hurt=14;tone(85,28,.26);}
  s.hp=api.health(s.hp,hit,0);
  if(!s.hp) return;
  s.kits=s.kits.filter(p=>{
    if(!api.collect(s.p,p,s.hp)) return true;
    s.hp=api.health(s.hp,0,1);
    s.heal=15;
    tone(300,1200,.34);
    return false;
  });
}

export function advance(api,s,keys,turn,tone){
  const down=(a,b)=>Number(keys.has(a)||keys.has(b));
  const move=down("w","arrowup")-down("s","arrowdown");
  const side=down("d")-down("a");
  s.angle+=turn+.046*(down("e","arrowright")-down("q","arrowleft"));
  const dx=Math.round(1024*Math.cos(s.angle)), dy=Math.round(1024*Math.sin(s.angle));
  const p=api.walk(s.p,dx,dy,move,side);
  if(p!==s.p) s.walk+=.24;
  s.p=p;
  s.ticks++;
  for(const key of ["fire","hurt","heal"]) s[key]=Math.max(0,s[key]-1);
  if(keys.has(" ") && !s.fire) shoot(api,s,dx,dy,tone);
  enemies(api,s,tone);
  s.end=api.result(s.p,s.hp,s.alive);
}

function sound(){
  let audio;
  el("sound").onclick=()=>{
    audio??=new AudioContext();
    const enabled=el("sound").getAttribute("aria-pressed")!=="true";
    el("sound").setAttribute("aria-pressed",enabled);
    el("sound").textContent=enabled?"Sound on":"Sound off";
    if(enabled) audio.resume(); else audio.suspend();
  };
  return (a,b,duration)=>{
    if(audio?.state!=="running") return;
    const osc=audio.createOscillator(), gain=audio.createGain(), now=audio.currentTime;
    osc.type="sawtooth";
    osc.frequency.setValueAtTime(a,now);
    osc.frequency.exponentialRampToValueAtTime(b,now+duration);
    gain.gain.setValueAtTime(.052,now);
    gain.gain.exponentialRampToValueAtTime(.0001,now+duration);
    osc.connect(gain).connect(audio.destination);
    osc.start();osc.stop(now+duration);
  };
}

function controls(canvas,keys,toggle,pause,rotate){
  let drag=null;
  function release(){keys.clear();drag=null;}
  canvas.onkeydown=e=>{
    const key=e.key.toLowerCase();
    if(key==="escape"||key==="p"||key==="enter"){
      e.preventDefault();
      if(!e.repeat) toggle();
    } else if(playerKeys.includes(key)){
      e.preventDefault();keys.add(key);
    }
  };
  canvas.onkeyup=e=>keys.delete(e.key.toLowerCase());
  canvas.onblur=release;
  canvas.onpointerdown=e=>{
    canvas.focus({preventScroll:true});
    canvas.setPointerCapture(e.pointerId);
    drag=e.clientX;
    keys.add(" ");
  };
  canvas.onpointermove=e=>{
    if(drag===null) return;
    rotate((e.clientX-drag)*.006);
    drag=e.clientX;
  };
  canvas.onlostpointercapture=()=>{drag=null;keys.delete(" ");};
  for(const b of buttons()){
    b.onpointerdown=e=>{
      e.preventDefault();b.setPointerCapture(e.pointerId);
      keys.add(b.dataset.control);
    };
    b.onlostpointercapture=()=>keys.delete(b.dataset.control);
  }
  window.addEventListener("blur",()=>{release();pause();});
  document.addEventListener("visibilitychange",()=>{if(document.hidden){release();pause();}});
}

export function vault(run,fail){
  const canvas=el("vault"), screen=createScreen(canvas,x,y), keys=new Set(), tone=sound();
  let api,s,mode="loading",history=[],turn=0,last=0,carry=0,rewind=false;
  function paint(){
    api.refill();
    screen(api,s,rewind,history.length);
    el("arena").dataset.mode=mode;
    el("combat").textContent=s.hp+" HP · "+s.alive+" sentries · "+(history.length/60).toFixed(1)+" s stored";
  }
  function status(next){
    mode=next;
    const labels={start:"Enter vault",paused:"Resume",playing:"Pause",lost:"Retry",won:"Play again",loading:"Compiling…"};
    const messages={start:"ECHO VAULT",paused:"Paused",lost:"Signal lost",won:"Vault breached",loading:""};
    el("engage").textContent=labels[next];
    el("engage").disabled=next==="loading";
    el("banner").hidden=next==="playing"||next==="loading";
    el("banner").textContent=messages[next];
    el("arena").dataset.mode=next;
  }
  function reset(){
    api.refill();s=fresh(api);keys.clear();history=[];turn=0;rewind=false;
    paint();status("start");
  }
  function pause(){
    keys.clear();
    if(mode==="playing") status("paused");
  }
  function toggle(){
    if(!api) return;
    if(mode==="playing") return pause();
    if(s.end) reset();
    status("playing");
    last=performance.now();carry=0;
    canvas.focus({preventScroll:true});
  }
  function tick(){
    if(keys.has("r")){
      if(!rewind) tone(140,920,.45);
      rewind=true;
      if(history.length) s=history.pop();
      if(history.length) s=history.pop();
      turn=0;
      return;
    }
    rewind=false;
    if(history.length===300) history.shift();
    history.push(copy(s));
    advance(api,s,keys,turn,tone);
    turn=0;
    if(s.end) status(s.end===1?"won":"lost");
  }
  function frame(now){
    requestAnimationFrame(frame);
    if(mode!=="playing") return;
    try{
      api.refill();
      carry+=Math.min(.1,Math.max(0,(now-last)/1000));
      last=now;
      while(carry>=1/60 && mode==="playing"){tick();carry-=1/60;}
      paint();
    }catch(error){pause();fail(error.message);}
  }
  el("engage").onclick=toggle;
  el("restart").onclick=()=>{if(api)reset();};
  el("expand").onclick=()=>document.fullscreenElement?document.exitFullscreen():el("arena").requestFullscreen();
  controls(canvas,keys,toggle,pause,delta=>{turn+=delta;});
  requestAnimationFrame(frame);
  return ()=>{
    api=null;
    status("loading");
    run([],bytes=>{api=compile(bytes);reset();});
  };
}
