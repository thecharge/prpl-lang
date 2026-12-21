// Software height buffer. Keep the studio lighting in a cached normal map.
function studio() {
  const image = new Uint8ClampedArray(256*256*4);
  const box = (x,y,w,h)=>Math.max(0,Math.min(1,2.4-2*Math.max(Math.abs(x/w),Math.abs(y/h))));
  for (let i=0;i<65536;i++) {
    const x=(i%256-128)/128, y=((i>>8)-128)/128;
    const z=Math.sqrt(Math.max(0,1-x*x-y*y));
    const spec=box(x+.25,y+.55,.31,.06)+.74*box(x-.68,y+.18,.05,.27)+.6*box(x+.68,y+.27,.06,.16);
    const fresnel=.026+.974*(1-z)**5;
    const below=Math.exp(-22*((x-.13)**2+(y-.5)**2));
    const sun=255*(spec*(.76+fresnel*5)+.18*Math.exp(-20*((x+.34)**2+(y+.34)**2))+fresnel);
    const diffuse=Math.max(0,Math.min(1,.24-.51*y-.19*x+.54*z));
    image[4*i]=24+212*diffuse*diffuse+191*below+80*(1-z)+sun;
    image[4*i+1]=1+9*below+.96*sun;
    image[4*i+2]=5+5*diffuse+.89*sun;
    image[4*i+3]=255;
  }
  return new Uint32Array(image.buffer);
}

function kernel(map,w,h,data,i) {
  const scale=w/1440;
  const x=data[i]*scale,y=data[i+1]*scale;
  const a=data[i+2]*scale,b=data[i+3]*scale;
  const c=data[i+4],s=data[i+5];
  const r=Math.max(a,b);
  const left=Math.max(0,Math.floor(x-r)),right=Math.min(w,x+r+1);
  const bottom=Math.min(h,y+r+1),du=c/a,dv=-s/b;
  for(let row=Math.max(0,Math.floor(y-r));row<bottom;row++){
    let u=((left-x)*c+(row-y)*s)/a, v=(-(left-x)*s+(row-y)*c)/b;
    let at=row*w+left;
    for(let col=left;col<right;col++,at++,u+=du,v+=dv){
      const f=1-u*u-v*v;
      if(f>0) map[at]+=f*f*f;
    }
  }
}

function backdrop(w,h) {
  const bg=new Uint32Array(w*h);
  for(let i=0;i<bg.length;i++){
    const x=(i%w)/w-.5,y=Math.floor(i/w)/h-.5;
    const v=Math.exp(-5*(x*x+y*y))+.48*Math.exp(-80*(y-.29)**2);
    bg[i]=0xff000000|((5+13*v)<<16)|((2+10*v)<<8)|(3+27*v);
  }
  return bg;
}

export function cpuRenderer(canvas) {
  const w=canvas.width=960,h=canvas.height=540;
  const ctx=canvas.getContext("2d",{alpha:false});
  const image=ctx.createImageData(w,h);
  const pixels=new Uint32Array(image.data.buffer);
  const bg=backdrop(w,h), light=studio(), field=new Float32Array(w*h);
  return (data,count)=>{
    field.fill(0);
    for(let j=0;j<count;j++) kernel(field,w,h,data,j*6);
    pixels.set(bg);
    for(let y=420;y<h;y++){
      const fade=74*Math.exp(-.021*(y-420));
      for(let x=0;x<w;x++){
        pixels[y*w+x]+=Math.floor(fade*Math.min(1,field[(840-y)*w+x]*1.85));
      }
    }
    for(let i=w;i<field.length-w;i++){
      const f=field[i];
      if(f<.18){
        if(field[i-w*6-2]>.32) pixels[i]=0xff050207;
        continue;
      }
      const dx=field[i-1]-field[i+1], dy=field[i-w]-field[i+w], dz=.105+.322*f;
      const scale=126/Math.sqrt(dx*dx+dy*dy+dz*dz);
      const color=light[((128+dy*scale)<<8)|((128+dx*scale)|0)];
      if(f>=.27) pixels[i]=color;
      else {
        const a=Math.round((f-.18)*256/.09);
        pixels[i]=0xff000000|((((color&0xff00ff)*a)>>>8)&0xff00ff)|((((color&0xff00)*a)>>>8)&0xff00);
      }
    }
    ctx.putImageData(image,0,0);
  };
}
