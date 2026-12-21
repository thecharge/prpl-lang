import {ansi,levels,palette} from "../examples/event_horizon/orbit.mjs";

const el = id => document.getElementById(id);
const button = key => document.querySelector('[data-key="'+key+'"]');

function saveAnsi(rows,colors,symbols) {
  const lines = ansi(rows,colors,symbols);
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([lines],{type:"text/plain"}));
  a.download = "event-horizon.ans";
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),1000);
}

function display(scene,tokens) {
  const {symbols} = scene;
  if (symbols.length!==12 || !symbols.every(s=>/^[ -~]$/.test(s))) {
    throw Error("Use twelve single printable ASCII characters.");
  }
  const term = el("terminal");
  const ctx = el("horizon").getContext("2d");
  const colors = palette(tokens);
  const css = colors.map(c=>"rgb("+c.join(",")+")");
  for (const key of ["surface","text","accent","ok"]) term.style.setProperty("--"+key,tokens[key].hex);
  el("palette").textContent = [tokens.theme,tokens.contrast,"AA "+tokens.text_ratio.toFixed(1)+"∶1"].join(" / ");
  ctx.font = "bold 20px monospace";
  let rows;
  function paint(time) {
    rows = levels(scene,time);
    ctx.fillStyle = css[0];
    ctx.fillRect(0,0,1452,820);
    rows.forEach((row,y)=>row.forEach((level,x)=>{
      if (!level) return;
      ctx.fillStyle = css[level];
      ctx.fillText(symbols[level],x*12,y*20+16);
    }));
    const signal = rows[20].filter((_,i)=>i%4===0).map(v=>" ▁▂▃▄▅▆▇█"[Math.round(v*8/11)]);
    el("signal").textContent = "Y20 ┤"+signal.join("")+"├";
    el("cycle").textContent = "φ "+String(time+1).padStart(2,"0")+"/32";
  }
  return {paint,save:()=>saveAnsi(rows,colors,symbols)};
}

export function horizon(run) {
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const design = {theme:"dark",contrast:"standard",motion:reduce?"reduced":"full"};
  let playing = !reduce, direction = 1, tilt = 8, time = 0, view, timer;
  function step(delta) {
    time = (time+delta+32)%32;
    view?.paint(time);
  }
  function status() {
    button("p").textContent = playing?"[P] Pause":"[P] Play";
    button("r").setAttribute("aria-pressed",direction===-1);
    el("scope").textContent = "TILT "+tilt+"/32  "+(playing?(direction===1?"▶ PROGRADE":"◀ RETROGRADE"):"Ⅱ HOLD");
  }
  function compute() {
    clearInterval(timer);
    button("s").disabled = true;
    el("scope").textContent = "ACQUIRING…";
    run(["--json",String(tilt)],(scene,{tokens})=>{
      view = display(scene,tokens);
      step(0);
      status();
      [3,8,12].forEach((value,i)=>button(i+1).setAttribute("aria-pressed",tilt===value));
      button("c").setAttribute("aria-pressed",tokens.contrast==="more");
      button("s").disabled = false;
      timer = setInterval(()=>{
        if (playing && !document.hidden) step(direction);
      },Math.max(60,tokens.motion_ms/2));
    },design);
  }
  const actions = {
    "1":()=>{tilt=3;compute();},
    "2":()=>{tilt=8;compute();},
    "3":()=>{tilt=12;compute();},
    r:()=>{direction*=-1;status();},
    t:()=>{design.theme=design.theme==="dark"?"light":"dark";compute();},
    c:()=>{design.contrast=design.contrast==="standard"?"more":"standard";compute();},
    p:()=>{playing=!playing;status();},
    s:()=>{if (!button("s").disabled) view.save();},
    arrowleft:()=>{playing=false;step(-1);status();},
    arrowright:()=>{playing=false;step(1);status();},
  };
  for (const btn of document.querySelectorAll("#keys button")) btn.onclick=actions[btn.dataset.key];
  el("terminal").onkeydown = event=>{
    const key = event.key.toLowerCase();
    if (event.ctrlKey || event.altKey || event.metaKey || !Object.hasOwn(actions,key)) return;
    event.preventDefault();
    actions[key]();
  };
  return compute;
}
