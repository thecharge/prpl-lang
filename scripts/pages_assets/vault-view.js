import {skyline,textures,sentinel,cannon} from "./vault-art.js";

const width=512,mid=144,lens=300;
const cyan="#68fff4",gold="#ffbe67",ink="#080b1d";
function rect(ctx,color,x,y,w,h){
  ctx.fillStyle=color;
  ctx.fillRect(Math.floor(x),Math.floor(y),Math.ceil(w),Math.ceil(h));
}

function deck(ctx,x,y,c,s){
  const image=ctx.createImageData(width,mid);
  const bytes=new Uint32Array(image.data.buffer);
  for(let row=0;row<mid;row++){
    const d=lens/(2*row+1);
    let u=x+d*(c+s*256/lens), v=y+d*(s-c*256/lens);
    const du=-s*d/lens,dv=c*d/lens;
    for(let i=0;i<width;i++,u+=du,v+=dv){
      const a=Math.abs(u-Math.round(u)),b=Math.abs(v-Math.round(v));
      const seam=a<.012||b<.012;
      const shade=seam?3:14+Math.floor((a+b)*11)+((Math.floor(u*32)^Math.floor(v*32))&3);
      let color=0xff000000|(shade*2+9)<<16|shade<<8|shade+6;
      if(Math.abs(b-.42)<.025 && a<.29) color=0xff384b90;
      if(Math.abs(a-.12)<.014 && b<.37) color=0xff704728;
      bytes[row*width+i]=color;
    }
  }
  ctx.putImageData(image,0,mid);
}

function walls(ctx,api,s,c,sin,maps,depth){
  for(let col=0;col<width;col++){
    const plane=(col-256)/lens;
    const value=api.ray(s.p,Math.round((c-plane*sin)*1024),Math.round((sin+plane*c)*1024));
    const dist=Math.max(.05,Math.floor(value/100000)/1024);
    const mat=Math.floor(value/10000)%10;
    const u=Math.floor(value%2000/16);
    const h=Math.round(lens/dist),top=mid-Math.floor(h/2);
    depth[col]=dist;
    ctx.drawImage(maps[mat],u,0,1,64,col,top,1,h);
    const shade=Math.min(.81,dist*.063+(value%10000>=2000?.17:0));
    ctx.globalAlpha=shade;
    rect(ctx,"#221337",col,top,1,h);
    ctx.globalAlpha=1;
    const base=top+h;
    ctx.globalAlpha=.38;
    rect(ctx,mat===3?cyan:"#ff4b3b",col,base,1,h*.07);
    ctx.globalAlpha=1;
  }
}

function kit(ctx,x,y,size){
  rect(ctx,ink,x-size*.25,y-size*.17,size*.5,size*.35);
  rect(ctx,"#14ad95",x-size*.22,y-size*.14,size*.44,size*.29);
  rect(ctx,"white",x-size*.12,y-size*.035,size*.24,size*.07);
  rect(ctx,"white",x-size*.035,y-size*.12,size*.07,size*.24);
}

function sparks(ctx,b,x,y,h){
  const t=(22-b.hit)/22;
  for(let i=0;i<28;i++){
    const v=i*27.4,d=h*t*(.45+(i%6)*.12);
    rect(ctx,i%3?"#ff5521":"#fff691",x+Math.cos(v)*d,y+Math.sin(v)*d+h*t*t*.4,2+h*.07*(1-t),3+h*.05*(1-t));
  }
}

function sprites(ctx,s,c,sin,x,y,depth,drones){
  const objects=[...s.bots.filter(b=>b.hp||b.hit),...s.kits.map(p=>({p,kit:true}))];
  const visible=objects.map(b=>{
    const a=x(b.p)-x(s.p),d=y(b.p)-y(s.p);
    return {b,z:a*c+d*sin,offset:d*c-a*sin};
  }).filter(v=>v.z>.12).sort((a,b)=>b.z-a.z);
  for(const {b,z,offset} of visible){
    const cx=Math.round(256+lens*offset/z);
    const size=Math.round(lens/z);
    const left=Math.round(cx-size/2);
    if(left>width||left+size<0)continue;
    const y0=mid-size*.5+Math.sin(s.ticks*.095+(b.id||0))*size*.045;
    if(b.kit){
      if(z<depth[cx]) kit(ctx,cx,mid+size*.28,size);
      continue;
    }
    if(!b.hp){
      if(z<depth[cx])sparks(ctx,b,cx,mid,size);
      continue;
    }
    const drone=drones[Number(b.charge>99)];
    ctx.filter=b.hit?"brightness(2.6)":"none";
    for(let col=Math.max(0,left);col<Math.min(width,left+size);col++){
      if(z<depth[col])ctx.drawImage(drone,Math.floor((col-left)*64/size),0,1,64,col,Math.floor(y0),1,size);
    }
    ctx.filter="none";
    if(z<depth[cx] && b.hp<3){
      rect(ctx,ink,cx-13,y0-4,26,4);rect(ctx,gold,cx-12,y0-3,b.hp*8,2);
    }
  }
}

function radar(ctx,api,s,x,y){
  rect(ctx,"#060922ba",449,8,56,56);
  for(let row=0;row<17;row++)for(let col=0;col<17;col++){
    const wall=api.tile(col,row);
    if(wall)rect(ctx,wall===4?"#50ff9f":"#726684",452+col*3,11+row*3,3,3);
  }
  const dot=(p,color)=>rect(ctx,color,451+x(p)*3,10+y(p)*3,3,3);
  for(const b of s.bots)if(b.hp)dot(b.p,"#ff6a49");
  for(const p of s.kits)dot(p,"#57ff96");
  dot(s.p,cyan);
  ctx.strokeStyle=cyan;
  ctx.beginPath();
  const a=452+x(s.p)*3,b=11+y(s.p)*3;
  ctx.moveTo(a,b);ctx.lineTo(a+6*Math.cos(s.angle),b+6*Math.sin(s.angle));ctx.stroke();
}

function weapon(ctx,s,gun){
  const kick=Math.max(0,s.fire-6);
  if(kick){
    for(let i=0;i<24;i++){
      const d=(i%7)*4;
      rect(ctx,i%2?gold:"#fff",251+d*Math.cos(i*13),191+d*Math.sin(i*13),kick*2,kick*2);
    }
  }
  ctx.drawImage(gun,172+Math.round(4*Math.sin(s.walk)),185+kick*3+Math.round(3*Math.cos(s.walk*2)),168,104);
}

function hud(ctx,s,gun,reverse,stored){
  weapon(ctx,s,gun);
  const tint=reverse?"#00dfff37":s.hurt?"#ff102b4c":s.heal?"#00ffa631":null;
  if(tint)rect(ctx,tint,0,0,width,288);
  for(let i=-1;i<=1;i+=2){
    rect(ctx,cyan,254+i*9,143,5,2);
    rect(ctx,cyan,255,142+i*9,2,5);
  }
  rect(ctx,"#fff",255,143,2,2);
  ctx.font="bold 11px monospace";
  rect(ctx,"#080921eb",8,8,157,21);
  ctx.fillStyle=gold;
  ctx.fillText(s.alive?"SENTRIES  0"+s.alive+" / 07":"EXIT OPEN   → EAST",15,22);
  rect(ctx,ink,8,255,126,25);
  rect(ctx,ink,378,255,126,25);
  ctx.fillStyle="#fff";ctx.fillText("HP "+s.hp,14,271);
  ctx.fillStyle=cyan;ctx.fillText(reverse?"◀◀ TIME":"REWIND",384,271);
  for(let i=0;i<10;i++){
    rect(ctx,i*10<s.hp?"#ff664a":"#422336",61+i*7,262,5,11);
    rect(ctx,i*30<stored?cyan:"#283349",431+i*7,262,5,11);
  }
  if(reverse)for(let y=0;y<288;y+=4)rect(ctx,"#00143e42",0,y,width,1);
}

export function createScreen(canvas,x,y){
  const ctx=canvas.getContext("2d",{alpha:false});
  const sky=skyline(),maps=textures(),gun=cannon(),drones=[sentinel(false),sentinel(true)];
  const depth=new Float32Array(width);
  ctx.imageSmoothingEnabled=false;
  return (api,s,reverse,stored)=>{
    const c=Math.cos(s.angle),sin=Math.sin(s.angle);
    const pan=Math.floor((s.angle*1024/Math.PI%2048+2048)%2048);
    ctx.drawImage(sky,-pan,0);ctx.drawImage(sky,2048-pan,0);
    deck(ctx,x(s.p),y(s.p),c,sin);
    walls(ctx,api,s,c,sin,maps,depth);
    sprites(ctx,s,c,sin,x,y,depth,drones);
    radar(ctx,api,s,x,y);
    hud(ctx,s,gun,reverse,stored);
  };
}
