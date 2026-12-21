// Run on a machine with physical WebGPU. Reject software adapters and blank frames.
import assert from "node:assert/strict";
import {chromium} from "playwright-core";

const browser=await chromium.launch({executablePath:process.env.CHROME_PATH||"/usr/bin/google-chrome",
  args:["--enable-unsafe-webgpu","--enable-features=Vulkan","--use-angle=vulkan"]});
try {
  const page=await browser.newPage({reducedMotion:"reduce"});
  page.on("console",e=>console.log(e.text().slice(0,200)));
  await page.addInitScript(()=>{
    const request=GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice=async function(...args){
      window.adapterInfo=this.info;
      window.testDevice=await request.apply(this,args);
      window.testDevice.addEventListener("uncapturederror",e=>console.log(e.error.message));
      window.testDevice.lost.then(e=>console.log(e.reason,e.message));
      return window.testDevice;
    };
  });
  const url="http://127.0.0.1:8081/bloody-good.html";
  await page.goto(url);
  await page.waitForSelector("#play:enabled");
  await page.waitForFunction(()=>document.querySelector("#blood-mode").textContent.length>0);
  console.log("Active renderer",await page.textContent("#blood-mode"));
  const info=await page.evaluate(()=>{
    const a=window.adapterInfo;
    return a && [a.vendor,a.architecture,a.description,a.isFallbackAdapter];
  });
  console.log("WebGPU adapter",info);
  assert.ok(info && !info[3] && !/swiftshader|llvmpipe|lavapipe|software/i.test(info.join(" ")));
  await page.waitForFunction(()=>document.querySelector("#blood-mode").textContent==="WebGPU",null,{timeout:5000});
  const stage=page.locator(".blood-stage");
  async function capture(){
    const frames=[];
    for (const t of [0,400,1000]) {
      await page.locator("#time").evaluate((el,n)=>{el.value=n;el.dispatchEvent(new Event("input"));},t);
      const frame=await stage.screenshot();
      assert.ok(frame.length>30000,"empty rendering");
      frames.push(frame);
    }
    assert.notDeepEqual(frames[0],frames[1]);
    return frames.map(f=>f.length);
  }
  async function pacing(){
    return page.evaluate(async()=>{
      const play=document.querySelector("#play");
      const samples=[];
      for(let i=0;i<4;i++){
        play.click();
        let before=performance.now();
        while(play.textContent==="Pause"){
          await new Promise(requestAnimationFrame);
          const now=performance.now();
          samples.push(now-before);
          before=now;
        }
      }
      samples.sort((a,b)=>a-b);
      return {frames:samples.length, fps:samples.length*1000/samples.reduce((a,b)=>a+b),p95:samples[Math.floor(.95*samples.length)]};
    });
  }
  console.log("WebGPU frames and pacing",await capture(),await pacing());
  await page.click("#play");
  await page.waitForFunction(()=>Number(document.querySelector("#time").value)>250);
  await page.evaluate(()=>window.testDevice.destroy());
  await page.waitForFunction(()=>document.querySelector("#blood-mode").textContent==="CPU");
  await page.waitForFunction(()=>document.querySelector("#play").textContent==="Replay");
  console.log("CPU after device loss",await capture(),await pacing());
} finally {
  await browser.close();
}
