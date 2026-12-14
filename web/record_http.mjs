// Render the same data and controls as the portal, including an offline review copy.
import {spawn, execFileSync} from "node:child_process";
import {once} from "node:events";
import fs from "node:fs";
import {createHash} from "node:crypto";
import path from "node:path";
import {pathToFileURL} from "node:url";
import {preview, SITE_DIR} from "./preview_server.mjs";

const root = path.dirname(SITE_DIR);
const posterOnly = process.argv.includes("--poster");
const out = path.join(root, "dist/alpha3-review", posterOnly ? "posters" : "");
fs.mkdirSync(out, {recursive:true});
execFileSync("python3", ["-B", "benchmarks/http_ping/verify_report.py"], {cwd:root});
const read = file => fs.readFileSync(path.join(root, file),"utf8");
const asset = ext => read("scripts/pages_assets/http_ping." + ext);
const report = read("benchmarks/http_ping/report.json");
const css = execFileSync("python3", ["-B", "-c", "from build_pages import SITE_CSS; print(SITE_CSS)"],
  {cwd:path.join(root, "scripts"), encoding:"utf8"});
const card = asset("html").replace('<a href="ide/index.html#example=http_ping">Try the route in the IDE</a>','<a href="main.prpl" download>Save the IDE example</a>')
  .replace("benchmarks/http_ping.json", "report.json").replace(' · <a href="examples/http_ping/main.prpl">PRPL source</a>',"");
const replay = asset("js").replace('fetch("benchmarks/http_ping.json")',
  'new Response(document.getElementById("receipt").textContent)');
const html = path.join(out, "http-ping.html");
fs.writeFileSync(path.join(out, "report.json"),report);
fs.writeFileSync(path.join(out, "main.prpl"),read("examples/http_ping/main.prpl"));
fs.writeFileSync(html, `<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PRPL · HTTP ping → pong</title><style>

${css}
${asset("css")}
body {margin:0 auto; max-width:1100px; padding:0 12px}
</style><main>${card}</main>
<script type="application/json" id="receipt">${report.replaceAll("<","\\u003c")}</script>
<script>${replay}</script></html>`);

const {server,browser} = await preview();
try {
  const page = await browser.newPage({viewport:{width:1280,height:720},reducedMotion:"reduce"});
  await page.goto(pathToFileURL(html).href);
  await page.waitForSelector("#ping-bars i");
  await page.addStyleTag({content:`
    body {max-width:1180px; font-size:17px}
    #http-ping {margin:20px auto}
    #http-ping h2 {margin:0; font-size:2rem; padding:0; border:0}
    #http-ping h2::before {content:"PRPL   /   ";color:var(--c-accent)}
    #http-ping > p {margin:.3rem 0}
    #ping-data > :is(details,pre,h3,p), #ping-play, #ping-seek {display:none}
    #ping-data::after {content:"PRPL uses a fixed C11 handler. Go runs a general HTTP handler.";color:var(--c-muted);font-size:1rem}
    #ping-data .bench-kpis, #ping-data .bench-panel {margin:12px 0}
    #ping-data .bench-panel, .kpi-card {padding:10px 18px}
    #ping-data .kpi-sub, .kpi-label {font-size:14px}
    #ping-data .kpi-value {font-size:25px;line-height:1.2}
    #ping-data h3, #ping-data .timeline-controls {margin:0}
    .ping-plot {height:133px;margin-top:8px}
    #ping-readout, #ping-results {font-size:17px}
    #ping-controls, #ping-ratio, .ping-lane small, .ping-track i, .ping-track::before {display:none}
    #ping-results {margin:6px 0;padding:0;background:none}
    #ping-results .ping-lane {display:grid;grid-template-columns:12ch 1fr 14ch;align-items:center;padding:0;margin:6px 0;border:none}
    .ping-lane span {text-align:right}
    .ping-track {grid-area:1 / 2;height:.75rem;background:var(--team);width:var(--rate);margin:0;border:none}
    @media (orientation:portrait) {
      body {font-size:21px;padding:0 28px}
      #http-ping {margin:36px auto}
      #http-ping h2 {font-size:43px}
      #ping-data .bench-kpis, #ping-data .bench-panel {margin:26px 0}
      #ping-data .bench-panel {padding:22px}
      #ping-data .kpi-card {padding:18px 10px}
      #ping-data .kpi-sub, .kpi-label {font-size:16px}
      #ping-data .kpi-value {font-size:27px}
      #ping-data h3 {font-size:21px}
      .ping-plot {height:307px;margin-top:24px}
      #ping-readout {margin-top:16px}
      #ping-readout, #ping-results {font-size:20px}
      #ping-results .ping-lane {margin:17px 0}
      #http-ping button {font-size:16px}
      #ping-data .kpi-sub {margin-top:10px}
    }
  `});
  const frame = async second => page.evaluate(sec => {
    const slider = document.querySelector("#ping-seek");
    slider.value = sec;
    slider.dispatchEvent(new Event("input"));
    document.querySelector('[data-depth="' + (sec <= 10 ? 1 : 32) + '"]').click();
    document.querySelector("#ping-heading").textContent = "Verified replies per second · pipeline ×32 · replay at 2×";
  },second);
  for (const [name,width,height] of [["http-ping",1280,720], ["http-ping-vertical",720,1280]]) {
    await page.setViewportSize({width,height});
    await frame(30);
    const fits = await page.evaluate(() => {
      const section = document.querySelector("#http-ping");
      return section.scrollWidth <= section.clientWidth && section.getBoundingClientRect().bottom <= innerHeight;
    });
    if (!fits) throw new Error("Recording exceeds the " + width + "×" + height + " frame");
    await page.screenshot({path:path.join(out,name+".png")});
    if (!posterOnly) {
      const encoder = spawn(process.env.FFMPEG || "ffmpeg", [
        "-v","error","-f","image2pipe","-framerate","12","-vcodec","png","-i","pipe:0",
        "-c:v","libx264","-crf","16","-pix_fmt","yuv420p","-movflags","+faststart",
        "-y",path.join(out,name+".mp4")
      ], {stdio:["pipe","inherit","inherit"]});
      const closed = once(encoder,"close");
      for (let second=1; second<=30; second++) {
        await frame(second);
        const png = await page.screenshot();
        for (let i=0; i<(second===30?36:6); i++) {
          if (!encoder.stdin.write(png)) await once(encoder.stdin,"drain");
        }
      }
      encoder.stdin.end();
      if ((await closed)[0] !== 0) throw new Error("encoding failed");
    }
  }
  if (!posterOnly) {
    const files = ["report.json", "http-ping.png", "http-ping.mp4", "http-ping-vertical.mp4"];
    const hashes = Object.fromEntries(files.map(name => [
      name, createHash("sha256").update(fs.readFileSync(path.join(out,name))).digest("hex")
    ]));
    fs.writeFileSync(path.join(out,"media.json"),JSON.stringify(hashes,null,2)+"\n");
  }
  console.log("Review files in",out);
} finally {
  await browser.close();
  server.close();
}
