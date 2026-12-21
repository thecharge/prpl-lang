// Original indexed-color artwork drawn at the game's pixel scale.
function art(w,h){
  const c=document.createElement("canvas");
  c.width=w;c.height=h;
  const g=c.getContext("2d");
  g.imageSmoothingEnabled=false;
  return g;
}

function rect(g,color,x,y,w,h){
  g.fillStyle=color;
  g.fillRect(x,y,w,h);
}

function poly(g,color,...p){
  g.fillStyle=color;
  g.beginPath();
  for(let i=0;i<p.length;i+=2)g.lineTo(p[i],p[i+1]);
  g.closePath();g.fill();
}

function bloom(g,x,y,r,color){
  const fade=g.createRadialGradient(x,y,0,x,y,r);
  fade.addColorStop(0,color);fade.addColorStop(1,color.slice(0,7)+"00");
  rect(g,fade,x-r,y-r,2*r,2*r);
}

function stars(g){
  let seed=487;
  const random=()=>{seed=seed*16807%2147483647;return seed/2147483647;};
  for(let i=0;i<740;i++){
    const x=Math.floor(random()*2048),y=Math.floor(random()*110);
    rect(g,i%6?"#ae94d3":"#fff7dd",x,y,1,1);
    if(i%23===0) bloom(g,x,y,4,"#9ddefb88");
  }
}

export function skyline(){
  const g=art(2048,146);
  const sky=g.createLinearGradient(0,0,0,145);
  ["#060b22","#2a174f","#962761","#fa574b","#ffc66a"].forEach((c,i)=>sky.addColorStop(i/4,c));
  rect(g,sky,0,0,2048,146);
  stars(g);
  for(let offset=0;offset<2048;offset+=512){
    const x=offset+148;
    bloom(g,x,62,99,"#ff4e45");
    for(let i=-49;i<=49;i++){
      const span=Math.round(Math.sqrt(49*49-i*i));
      rect(g,i>8?"#ff8550":"#ffe1a0",x-span,62+i,span*2,1);
      const inner=Math.floor(Math.sqrt(Math.max(0,45*45-i*i)));
      rect(g,i>19?"#5c1743":"#200e36",x-inner+2,61+i,inner*2,1);
    }
    for(let i=0;i<26;i++){
      const dx=(i*293)%501;
      rect(g,"#f9526b47",offset+dx,65+(i*29)%40,18+i*2,1+(i%2));
    }
  }
  for(let layer=0;layer<2;layer++){
    for(let x=0;x<2048;x+=7){
      const h=12+Math.floor((1+Math.sin(x*5.73))*16)+((x*13)%21)-layer*18;
      const color=layer?"#180f2d":"#622146";
      rect(g,color,x,145-h,8,h+1);
      if(x%4===0) rect(g,color,x+2,134-h,2,12);
      for(let j=3;j<h;j+=5) rect(g,"#fe876d",x+2,145-h+j,2,1);
    }
  }
  return g.canvas;
}

function panel(g,kind){
  const light=["","#ff5a37","#ed468d","#4ffff7","#67ff98"][kind];
  rect(g,"#111328",0,0,64,64);
  for(let i=0;i<4;i++){
    rect(g,"#4f4568",i*16+1,3,14,57);
    rect(g,"#25243e",i*16+2,5,13,55);
    rect(g,"#34304e",i*16+3,8,11,45);
    for(let j=0;j<7;j++)rect(g,"#14152a",i*16+5,38+j*2,7,1);
  }
  rect(g,"#837a96",0,1,64,2);
  rect(g,"#131226",0,11,64,2);
  rect(g,"#832947",0,54,64,2);
  if(kind===3){
    for(let i=0;i<4;i++){
      rect(g,"#0b1329",i*16+4,10,9,38);
      rect(g,light,i*16+6,12,4,34);
      rect(g,"#ddffff",i*16+7,12,2,34);
      bloom(g,i*16+8,28,21,"#20eae477");
    }
  }else{
    poly(g,"#18172e",4,18,14,9,49,9,59,18,59,43,51,51,12,51,4,43);
    poly(g,"#383049",6,19,15,12,48,12,57,19,57,42,50,48,14,48,6,42);
    for(let i=0;i<5;i++){
      rect(g,"#1b1a33",13,19+i*5,38,4);
      rect(g,"#635572",13,19+i*5,38,1);
    }
    if(kind===4){
      rect(g,"#10192a",7,8,50,53);
      rect(g,light,9,10,46,3);
      rect(g,light,9,11,3,50);rect(g,light,52,11,3,50);
      g.fillStyle=light;g.font="bold 14px monospace";g.fillText("EXIT",15,37);
    }
  }
  for(let x=0;x<64;x+=8)poly(g,"#d9834d",x,57,x+4,57,x+1,61,x-3,61);
  rect(g,light,3,5,58,2);
  rect(g,"#fff6d5",6,5,52,1);
  rect(g,light,0,62,64,2);
}

export function textures(){
  const artSet=[];
  for(let kind=1;kind<=4;kind++){
    const g=art(64,64);panel(g,kind);
    artSet[kind]=g.canvas;
  }
  return artSet;
}

export function sentinel(alert){
  const g=art(64,64);
  const ink="#0a0a21",steel="#605c88",edge="#e0bcd5",hot=alert?"#ff2828":"#ff8b38";
  for(let i=0;i<2;i++){
    g.save();
    if(i){g.translate(64,0);g.scale(-1,1);}
    poly(g,ink,2,6,16,19,27,13,33,12,33,50,25,48,17,40,9,45,2,35,7,23);
    poly(g,steel,4,11,16,22,8,24);
    poly(g,edge,5,12,16,20,16,22);
    poly(g,"#292549",4,33,8,23,19,22,15,37,8,42);
    poly(g,steel,6,30,9,24,16,24,13,30);
    rect(g,hot,7,32,6,3);rect(g,"#fff3b9",8,33,4,1);
    poly(g,"#9b4865",13,26,24,16,33,15,33,29,25,36,17,31);
    poly(g,"#ff6944",14,25,24,16,33,15,33,21,24,21,19,27);
    poly(g,"#ffcea0",15,24,24,16,32,15,25,18);
    poly(g,steel,15,30,24,36,31,37,31,48,23,43);
    poly(g,ink,19,34,27,38,29,46,24,42);
    rect(g,ink,10,42,5,8);rect(g,"#9bfaff",11,44,3,4);
    bloom(g,13,49,9,"#39eaffbd");
    g.restore();
  }
  rect(g,ink,21,23,22,11);
  rect(g,hot,23,25,18,6);
  rect(g,"#fff9e5",28,24,8,9);
  bloom(g,32,28,alert?28:15,alert?"#ff2424dd":"#ff4726a8");
  rect(g,"#fff",30,26,4,5);
  return g.canvas;
}

export function cannon(){
  const g=art(124,76);
  for(let i=0;i<2;i++){
    g.save();if(i){g.translate(124,0);g.scale(-1,1);}
    poly(g,"#070b1a",0,76,15,52,39,45,46,10,54,3,63,3,63,76);
    poly(g,"#473756",4,76,18,54,39,47,37,76);
    poly(g,"#ed6a3d",9,76,18,56,30,52,23,76);
    poly(g,"#ffb25d",17,56,32,50,30,54,15,62);
    poly(g,"#484669",27,76,44,22,54,10,62,10,62,76);
    poly(g,"#aba6cc",28,71,44,22,48,19,35,66);
    poly(g,"#15162f",36,76,47,21,54,18,58,76);
    poly(g,"#ff633f",40,62,49,22,51,22,46,62);
    for(let j=0;j<5;j++)rect(g,"#0b0d1d",40-j*2,42+j*6,10,3);
    rect(g,"#16162c",49,8,14,12);
    rect(g,"#8e83a8",51,9,12,4);
    rect(g,"#71fffa",54,14,4,3);
    rect(g,"#0d0e23",54,37,9,38);
    rect(g,"#48cdd4",57,41,6,12);
    g.restore();
  }
  bloom(g,62,47,16,"#39fefa94");
  return g.canvas;
}
