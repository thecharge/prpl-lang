// Run after rebuilding the site. Capture at fixed simulation times, independent of GPU speed.
import {execFileSync} from "node:child_process";
import {mkdtemp, rm} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {preview} from "./preview_server.mjs";

const {server,browser,baseUrl} = await preview();
const dir = await mkdtemp(join(tmpdir(),"prpl-film-"));
const output = fileURLToPath(new URL("../scripts/pages_assets/",import.meta.url));
const encode = (...args)=>execFileSync("ffmpeg",["-loglevel","error","-y",...args]);
try {
  const page = await browser.newPage({reducedMotion:"reduce",viewport:{width:1440,height:810}});
  await page.goto(baseUrl+"/bloody-good.html");
  await page.waitForSelector("#play:enabled");
  await page.locator(".blood-stage").evaluate(stage=>{
    document.body.appendChild(stage);
    Object.assign(stage.style,{position:"fixed",inset:"0",zIndex:"100000"});
  });
  const time = page.locator("#time");
  for (let frame=0;frame<=117;frame++) {
    await time.evaluate((slider,n)=>{
      slider.value = Math.round(n*1000/117);
      slider.dispatchEvent(new Event("input"));
    },frame);
    await page.screenshot({path:join(dir,frame+".png")});
  }
  encode("-framerate","30","-i",join(dir,"%d.png"),"-vf","tpad=stop_mode=clone:stop=92",
    "-c:v","libx264","-crf","17","-pix_fmt","yuv420p","-movflags","+faststart",join(output,"bloody-good.mp4"));
  encode("-i",join(dir,"117.png"),"-vf","scale=800:450",join(output,"bloody-good.webp"));
  await page.goto(baseUrl+"/event-horizon.html");
  await page.waitForSelector("[data-key=s]:enabled");
  await page.locator("#horizon").screenshot({path:join(dir,"disk.png")});
  encode("-i",join(dir,"disk.png"),"-vf","scale=800:-2",join(output,"event-horizon.webp"));
  await page.goto(baseUrl+"/echo-vault.html");
  await page.waitForSelector("#engage:enabled");
  await page.locator("#vault").screenshot({path:join(dir,"vault.png")});
  encode("-i",join(dir,"vault.png"),"-vf","scale=800:450","-quality","91",join(output,"echo-vault.webp"));
} finally {
  await browser.close();
  server.close();
  await rm(dir,{recursive:true});
}
