import {loadShader} from "./shader.js";
// Each instance projects one elliptical kernel. Accumulate in floating point
// so tightly packed drops keep their curvature under the studio lights.

// A device can accept commands even if the browser cannot present its texture.
// Check the dim burgundy background once, before the first frame is discarded.
function visible(canvas) {
  const test=document.createElement("canvas");
  test.width=test.height=1;
  const ctx=test.getContext("2d");
  ctx.drawImage(canvas,720,8,1,1,0,0,1,1);
  const [red,green,,alpha]=ctx.getImageData(0,0,1,1).data;
  return alpha===255 && red>green;
}

export async function gpuRenderer(canvas,fallback) {
  const adapter = await navigator.gpu?.requestAdapter();
  if (!adapter) return null;
  const requested=new URLSearchParams(location.search).get("renderer");
  if (adapter.info?.isFallbackAdapter && requested!=="webgpu") return null;
  const fluid = await loadShader("blood.wgsl");
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const module = device.createShaderModule({code:fluid});
  const blend = {operation:"add",srcFactor:"one",dstFactor:"one"};
  const field = device.createTexture({size:[1440,810],format:"rgba16float",
    usage:GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING});
  const view = field.createView();
  const buffer = device.createBuffer({size:4096*24,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST});
  const draw = await device.createRenderPipelineAsync({
    layout:"auto",primitive:{topology:"triangle-strip"},
    vertex:{module,entryPoint:"splat",buffers:[{arrayStride:24,stepMode:"instance",attributes:[
      {shaderLocation:0,offset:0,format:"float32x4"},{shaderLocation:1,offset:16,format:"float32x2"}
    ]}]},
    fragment:{module,entryPoint:"height",targets:[{format:"rgba16float",blend:{color:blend,alpha:blend}}]}
  });
  const shade = await device.createRenderPipelineAsync({layout:"auto",vertex:{module,entryPoint:"quad"},
    fragment:{module,entryPoint:"light",targets:[{format}]}});
  const group = device.createBindGroup({layout:shade.getBindGroupLayout(0),entries:[{binding:0,resource:view}]});
  const ctx=canvas.getContext("webgpu");
  ctx.configure({device,format,alphaMode:"opaque"});
  device.lost.then(fallback);
  device.addEventListener("uncapturederror",fallback,{once:true});
  let first=true;
  return (data,count)=>{
    device.queue.writeBuffer(buffer,0,data,0,count*6);
    const encoder=device.createCommandEncoder();
    const pass = target=>encoder.beginRenderPass({colorAttachments:[
      {view:target,loadOp:"clear",clearValue:[0,0,0,0],storeOp:"store"}
    ]});
    const drops=pass(view);
    drops.setPipeline(draw);
    drops.setVertexBuffer(0,buffer);
    drops.draw(4,count);
    drops.end();
    const lights=pass(ctx.getCurrentTexture().createView());
    lights.setPipeline(shade);
    lights.setBindGroup(0,group);
    lights.draw(3);
    lights.end();
    device.queue.submit([encoder.finish()]);
    if(first){
      first=false;
      if(!visible(canvas)) fallback();
    }
  };
}
