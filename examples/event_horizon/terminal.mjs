// The host handles keys, resizing and ANSI output. PRPL supplies every scene and color.
import {execFileSync} from "node:child_process";
import {existsSync} from "node:fs";
import {emitKeypressEvents} from "node:readline";
import {fileURLToPath} from "node:url";
import {ansi,designArgs,levels,palette} from "./orbit.mjs";

const {stdin:input,stdout:output} = process;
const root = fileURLToPath(new URL("../../",import.meta.url));
const local = root+"target/release/prpl";
const cli = process.env.PRPL_BIN || (existsSync(local)?local:"prpl");
function execute(folder,args) {
  const source = root+"examples/"+folder+"/main.prpl";
  const result = execFileSync(cli,["run","--vm",source,"--",...args],{encoding:"utf8",stdio:["ignore","pipe","pipe"]});
  return JSON.parse(result);
}

const design = {theme:"dark",contrast:"standard",motion:"full"};
const loadTokens = ()=>execute("design_tokens_tui",designArgs(design)).tokens;
const loadDisk = tilt=>execute("event_horizon",["--json",String(tilt)]);
let tilt=8, disk=loadDisk(tilt), tokens=loadTokens();
let time=0, direction=1, playing=true;

function fit(rows) {
  const scale = Math.min(1,(output.columns-1)/121,(output.rows-3)/41);
  const height = Math.max(1,Math.floor(scale*41)), width = Math.max(1,Math.floor(scale*121));
  return Array.from({length:height},(_,y)=>{
    const row=rows[Math.floor((y+.5)*41/height)];
    return Array.from({length:width},(_,x)=>row[Math.floor((x+.5)*121/width)]);
  });
}

function paint() {
  const rows = levels(disk,time);
  const colors = palette(tokens);
  if (!output.isTTY || !input.isTTY) return output.write(ansi(rows,colors,disk.symbols));
  const title = " PRPL / EVENT HORIZON   tilt "+tilt+"/32   phase "+(time+1)+"/32   "+tokens.theme+" / "+tokens.contrast;
  const keys = " 1–3 tilt   P play/pause   ← → step   R reverse   T theme   C contrast   Q quit";
  const line = text=>text.slice(0,Math.max(0,output.columns-1))+"\x1b[K";
  return output.write("\x1b[H"+line(title)+"\n"+ansi(fit(rows),colors,disk.symbols)+line(keys));
}

function next(delta) {
  time=(time+delta+32)%32;
  paint();
}

function controls(_,key) {
  if (key.name==="q" || (key.ctrl && key.name==="c")) process.exit(0);
  if (["1","2","3"].includes(key.name)) {
    tilt = [3,8,12][Number(key.name)-1];
    disk = loadDisk(tilt);
  }
  if (key.name==="p") playing=!playing;
  if (key.name==="r") direction*=-1;
  if (key.name==="t") design.theme=design.theme==="dark"?"light":"dark";
  if (key.name==="c") design.contrast=design.contrast==="more"?"standard":"more";
  if (["t","c"].includes(key.name)) tokens=loadTokens();
  if (["left","right"].includes(key.name)) {
    playing=false;
    return next(key.name==="left"?-1:1);
  }
  paint();
}

if (input.isTTY && output.isTTY) {
  emitKeypressEvents(input);
  process.on("exit",()=>{
    input.setRawMode(false);
    output.write("\x1b[0m\x1b[?25h\x1b[?1049l");
  });
  for (const signal of ["SIGINT","SIGTERM","SIGHUP"]) process.on(signal,()=>process.exit(0));
  output.write("\x1b[?1049h\x1b[?25l");
  input.setRawMode(true);
  input.on("keypress",controls);
  output.on("resize",()=>{output.write("\x1b[2J");paint();});
  setInterval(()=>{if (playing && !output.writableNeedDrain) next(direction);},tokens.motion_ms/2);
}
paint();
