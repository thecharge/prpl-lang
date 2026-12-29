import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import { readFile } from "node:fs/promises";
import { preview } from "./preview_server.mjs";

const {server,browser,baseUrl} = await preview();
const failures = [];
const page = await browser.newPage({reducedMotion:"reduce",viewport:{width:1440,height:940}});
page.on("pageerror",error=>failures.push(error.message));
page.on("response",response=>{if(response.status()>=400) failures.push(response.url());});
const click = selector => page.locator(selector).click();
const text = selector => page.textContent(selector);

async function ready() {
  await page.waitForFunction(()=>document.querySelector("#runtime").textContent.startsWith("WASM") ||
    !document.querySelector("#failure").hidden);
  assert.equal(await page.locator("#failure").isVisible(),false,await text("#failure"));
}

const brand = JSON.parse(await readFile(new URL("../examples/design_tokens_tui/brand.tokens.json",import.meta.url)));
const rgb = value => "rgb(" + value.match(/../g).map(pair=>parseInt(pair,16)).join(", ") + ")";

async function checkControls() {
  const button = page.locator("#run-source");
  const expected = brand.color.accent.dark.$value.hex.slice(1);
  assert.equal(await button.evaluate(el=>getComputedStyle(el).backgroundColor),rgb(expected));
  assert.equal(await button.evaluate(el=>getComputedStyle(el).color),rgb(brand.color.surface.dark.$value.hex.slice(1)));
  const fast = brand.motion.duration.fast.$value;
  assert.equal(await button.evaluate(el=>getComputedStyle(el).getPropertyValue("--duration-fast").trim()),fast.value+fast.unit);
  // The portal uses a 0.001 ms transition for reduced motion to preserve transitionend.
  assert.equal(await button.evaluate(el=>parseFloat(getComputedStyle(el).transitionDuration)),0.000001);
  await page.emulateMedia({reducedMotion:"no-preference"});
  assert.equal(await button.evaluate(el=>parseFloat(getComputedStyle(el).transitionDuration)),fast.value/1000);
  await page.emulateMedia({reducedMotion:"reduce"});
  assert.equal(await page.locator(".lab-status a[href='design-system.html']").count(),1);
}

async function sourceMatches(folder) {
  await checkControls();
  const local = await readFile(new URL("../examples/"+folder+"/main.prpl",import.meta.url),"utf8");
  assert.equal(await page.inputValue("#program"),local);
  assert.equal(await (await page.request.get(baseUrl+"/examples/"+folder+"/main.prpl")).text(),local);
}

async function widths() {
  for (const width of [320,390,1440]) {
    await page.setViewportSize({width,height:940});
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width);
  }
}

async function checkBrowserArithmetic() {
  const result = await page.evaluate(async () => {
    const compiler = await import("./ide/pkg/prpl_wasm_web.js");
    await compiler.default();
    const flags = JSON.stringify({args:[],stdin:[],environment:{}});
    const run = source => JSON.parse(compiler.prpl_run_vm_with_flags(source,"main.prpl",2,"{}",flags,"",0));
    const source = document.querySelector("#program").value;
    const scalar = source.replace("6.283185307179586<rad>","6.283185307179586");
    const fault = run("let mut a = [9223372036854775807]\na[0] += 1");
    const recovered = run("let mut a = [1]\na[0] += 2\nprint(a[0])");
    const typed = run(source);
    const plain = run(scalar);
    return {changed:source !== scalar, fault, recovered, typed, plain};
  });
  assert.equal(result.changed, true);
  assert.match(result.fault.stderr, /F002/);
  assert.equal(result.recovered.stdout, "3\n");
  for (const run of [result.typed,result.plain]) assert.equal(run.exit_code,0,run.stderr);
  assert.ok(result.typed.stdout === result.plain.stdout, "Typed and scalar coordinates differ");
  const points = JSON.parse(result.typed.stdout).paths.flat();
  assert.equal(points.length,48*128);
  assert.ok(points.every(({x,y,z})=>[x,y,z].every(Number.isFinite)));
}

async function sculpture() {
  await page.goto(baseUrl);
  await click(".lab-feature a[href='hopf-loom.html']");
  await ready();
  await sourceMatches("hopf_loom");
  await checkBrowserArithmetic();
  assert.equal(await text("#links"),"1,128");
  assert.equal(await text("#motion"),"Play");
  assert.equal(await text("#fps"),"Paused");
  assert.equal(await text("#mesh-size"),"6.00 MiB");
  assert.match(await text("#vm-peak"),/^[1-9][0-9,]* B$/);
  await click("#motion");
  await page.waitForFunction(()=>Number(document.querySelector("#fps").textContent)>0);
  await click("#motion");
  assert.equal(await text("#fps"),"Paused");
  await widths();
  const canvas = page.locator("#sculpture");
  const original = await canvas.screenshot();
  await click("#invert");
  assert.notDeepEqual(await canvas.screenshot(),original);
  await click("#reset-view");
  await canvas.press("ArrowRight");
  assert.notDeepEqual(await canvas.screenshot(),original);
  await click("[data-loom='48,5,80,500']");
  await ready();
  assert.equal(await text("#links"),"552");
  const script = page.waitForEvent("download");
  await click("#cad");
  const cad = JSON.parse(await readFile(await (await script).path(),"utf8"));
  assert.equal(cad.commands.length,97);
  assert.equal(cad.commands[0].params.name,"wire");
  assert.equal(cad.commands[2].params.translate[2],50);
  assert.equal(cad.commands[4].params.translate[2],-50);
  await click("#isolate");
  assert.equal(await text("#mesh-size"),"0.25 MiB");
  const receipt = page.waitForEvent("download");
  await click("#stl");
  const download = await receipt;
  assert.equal(download.suggestedFilename(),"hopf-loom.stl");
  const bytes = await readFile(await download.path());
  const faces = 2*128*16*2;
  assert.equal(bytes.readUInt32LE(80),faces);
  assert.equal(bytes.length,84+50*faces);
  const video = page.locator("video");
  await video.evaluate(el=>el.play());
  await page.waitForFunction(()=>document.querySelector("video").currentTime>0);
  assert.equal(await video.evaluate(el=>el.duration),6);
}

async function editAndRecover() {
  await click("#source summary");
  const src = await page.inputValue("#program");
  await page.fill("#program","fn broken(");
  await click("#run-source");
  await page.locator("#failure").waitFor({state:"visible"});
  await page.fill("#program",src.replace("float(spec.split) * 0.005","float(spec.split) * 0.0"));
  await click("#run-source");
  await ready();
  assert.equal(await text("#links"),"1,128");
  await click("#restore");
  await ready();
  assert.equal(await text("#links"),"552");
}

async function life() {
  await page.goto(baseUrl+"/examples/README.html");
  await page.locator(".ex-select button[aria-controls='view-yesterday']").click();
  await click("#view-yesterday .btn-primary[href='../yesterday.html']");
  await ready();
  await sourceMatches("yesterday");
  await widths();
  assert.equal(await text("#edits"),"4");
  assert.equal(await text("#ways"),"3");
  assert.equal(await text("#fixed"),"58");
  assert.equal(await page.locator("#image .changed").count(),4);
  assert.equal(await text("#shared"),"??");
  await click("#reverse");
  await ready();
  assert.equal(await text("#edits"),"0");
  assert.equal(await text("#ways"),"1");
  assert.equal(await text("#fixed"),"60");
  await click("#clear");
  await click("#pixels button:first-child");
  assert.equal(await page.locator("#pixels button[aria-pressed=true]").count(),1);
  await click("#clear");
  await click("#solve");
  await ready();
  assert.equal(await text("#ways"),"10,986,933,580");
}

async function splash() {
  await page.goto(baseUrl);
  await click(".lab-feature a[href='bloody-good.html']");
  await ready();
  await sourceMatches("bloody_good");
  await widths();
  assert.equal(await text("#drops"),"616 drops · seed 42");
  assert.equal(await text("#caption"),"bloody good");
  assert.equal(await text("#play"),"Replay");
  const stage = page.locator(".blood-stage");
  const logo = await stage.screenshot();
  await page.locator("#time").press("Home");
  assert.equal(await text("#position"),"0%");
  assert.equal(await page.locator("#caption").evaluate(el=>el.style.opacity),"0");
  const start = await stage.screenshot();
  assert.notDeepEqual(start,logo);
  await click("#play");
  await page.waitForFunction(()=>Number(document.querySelector("#time").value)>350);
  await click("#play");
  assert.equal(await text("#play"),"Play");
  assert.notDeepEqual(await stage.screenshot(),start);
  await page.locator("#time").press("End");
  assert.deepEqual(await stage.screenshot(),logo);
  await click("#splash");
  await ready();
  assert.equal(await text("#drops"),"616 drops · seed 43");
  assert.notDeepEqual(await stage.screenshot(),logo);
  const receipt = page.waitForEvent("download");
  await click("a[href='assets/bloody-good.mp4']");
  const movie = await receipt;
  assert.equal(movie.suggestedFilename(),"bloody-good.mp4");
}

async function terminal() {
  await page.goto(baseUrl+"/design-system.html");
  await click("main a[href='event-horizon.html']");
  await ready();
  await sourceMatches("event_horizon");
  await widths();
  const term = page.locator("#terminal");
  const download = page.waitForEvent("download");
  await click("[data-key=s]");
  const file = await readFile(await (await download).path(),"utf8");
  const runner = fileURLToPath(new URL("../examples/event_horizon/terminal.mjs",import.meta.url));
  assert.equal(file,execFileSync(process.execPath,[runner],{encoding:"utf8"}));
  const lines = file.replace(/\x1b\[[\d;]+m/g,"").slice(0,-1).split("\n");
  assert.equal(lines.length,41);
  assert.equal(lines[20].length,121);
  assert.equal(lines[20].slice(50,71)," ".repeat(21));
  await term.press("ArrowLeft");
  assert.equal(await text("#cycle"),"φ 32/32");
  await term.press("ArrowRight");
  assert.equal(await text("#cycle"),"φ 01/32");
  await term.press("3");
  await ready();
  assert.match(await text("#scope"),/TILT 12/);
  await term.press("t");
  await ready();
  await term.press("c");
  await ready();
  assert.match(await text("#palette"),/^light \/ more/);
  await term.press("r");
  await term.press("p");
  assert.match(await text("#scope"),/RETROGRADE/);
  await page.waitForFunction(()=>document.querySelector("#cycle").textContent!=="φ 01/32");
  await term.press("p");
  assert.match(await text("#scope"),/HOLD/);
}

// Run a deterministic route with the production tick, real compiled source
// and perfect aim. No direct writes to player, gate or sentry state.
async function clearVault() {
  const game=await import("./assets/vault.js");
  const compiler=await import("./ide/pkg/prpl_wasm_web.js");
  await compiler.default();
  const source=document.querySelector("#program").value;
  const built=JSON.parse(compiler.prpl_compile_wasm_lite(source,"main.prpl",2,"{}",false,false));
  const api=game.compile(new Uint8Array(built.wasm_bytes));
  const s=game.fresh(api);
  const route=[[2,2],[2,14],[2,8],[14.5,8],[14.5,2],[14.5,14],[14.5,8],[15.5,8.5]];
  const x=p=>Math.floor(p/100000)/1024;
  const y=p=>p%100000/1024;
  const aim=(u,v)=>Math.atan2(v-y(s.p),u-x(s.p));
  function visible(b) {
    const theta=aim(x(b.p),y(b.p));
    return b.hp && api.target(s.p,b.p,Math.round(Math.cos(theta)*1024),Math.round(Math.sin(theta)*1024));
  }
  while(!s.end && s.ticks<2000 && route.length){
    api.refill();
    const victim=s.bots.find(visible);
    let [u,v]=route[0];
    if(victim){u=x(victim.p);v=y(victim.p);}
    else if(Math.hypot(u-x(s.p),v-y(s.p))<.1){route.shift();continue;}
    game.advance(api,s,new Set([victim?" ":"w"]),aim(u,v)-s.angle,()=>{});
  }
  return [s.end,s.alive,s.hp];
}

async function vault() {
  await page.goto(baseUrl);
  await click(".lab-feature a[href='echo-vault.html']");
  await ready();
  await widths();
  await sourceMatches("echo_vault");
  assert.match(await text("#runtime"),/bytes · compiled/);
  assert.deepEqual(await page.evaluate(clearVault),[1,0,79]);
  await click("#engage");
  await page.keyboard.down("Space");
  await page.waitForFunction(()=>document.querySelector("#combat").textContent.includes("6 sentries"));
  await page.keyboard.up("Space");
  await page.keyboard.down("r");
  await page.waitForFunction(()=>document.querySelector("#combat").textContent.includes("7 sentries · 0.0"));
  await page.keyboard.up("r");
  await page.keyboard.press("p");
  assert.equal(await text("#engage"),"Resume");
  await click("#restart");
  assert.equal(await text("#combat"),"100 HP · 7 sentries · 0.0 s stored");
  await click("#source summary");
  const src=await page.inputValue("#program");
  await page.fill("#program",src.replace("b > 1","b > 3"));
  const original=await page.locator("#vault").screenshot();
  await click("#run-source");
  await ready();
  assert.notDeepEqual(await page.locator("#vault").screenshot(),original);
  await click("#restore");
  await ready();
  assert.deepEqual(await page.locator("#vault").screenshot(),original);
}

try {
  await sculpture();
  await editAndRecover();
  await life();
  await splash();
  await terminal();
  await vault();
  assert.deepEqual(failures,[]);
  console.log("Five examples passed geometry, telemetry, playback, ANSI parity, combat, rewind, victory, editing and responsive checks.");
} finally {
  await browser.close();
  server.close();
}
