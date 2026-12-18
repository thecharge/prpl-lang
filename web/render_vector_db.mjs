// Capture the exact user-controlled replay. Each frame corresponds to a recorded visit.
import {spawn} from "node:child_process";
import {once} from "node:events";
import {mkdir} from "node:fs/promises";
import {preview} from "./preview_server.mjs";

const directory = "benchmarks/vector_db/media";
await mkdir(directory, {recursive:true});
const {browser, server, baseUrl} = await preview();
try {
  const page = await browser.newPage({viewport:{width:1440,height:1000}, deviceScaleFactor:1});
  await page.goto(baseUrl + "/benchmarks.html#vector-search");
  await page.waitForSelector("#graph-map circle", {timeout:8000});
  const stage = page.locator("#graph-stage");
  const count = await page.locator("#graph-seek").evaluate(input => Number(input.max) + 1);
  const encode = spawn("ffmpeg", ["-v","error","-y","-f","image2pipe","-framerate","2","-i","-",
    "-vf","scale=1600:900:force_original_aspect_ratio=decrease,pad=1600:900:(ow-iw)/2:(oh-ih)/2:color=0x242424,fps=24",
    "-pix_fmt","yuv420p","-c:v","libx264","-crf","17","-movflags","+faststart", directory + "/hnsw.mp4"],
    {stdio:["pipe","ignore","inherit"]});
  const done = once(encode,"exit");
  try {
    for (let i=0; i<count; i++) {
      if (i) await page.locator("#graph-next").click();
      const image = await stage.screenshot({animations:"disabled"});
      const repeat = i === count - 1 ? 6 : i === 0 ? 3 : 1;
      for (let j=0; j<repeat; j++) if (!encode.stdin.write(image)) await once(encode.stdin,"drain");
    }
  } finally {
    encode.stdin.end();
  }
  if ((await done)[0] !== 0) throw new Error("Video encoding failed");
  console.log("Rendered " + count + " recorded steps.");
} finally {
  await browser.close();
  server.close();
}
