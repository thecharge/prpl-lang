struct Splat {
  @builtin(position) pos: vec4f,
  @location(0) local: vec2f
}
@vertex fn splat(@builtin(vertex_index) i:u32, @location(0) drop:vec4f, @location(1) axis:vec2f) -> Splat {
  let q=vec2f(f32(i&1u),f32(i>>1u))*2.-1.;
  let v=q*drop.zw;
  let p=drop.xy+v.x*axis+v.y*vec2f(-axis.y,axis.x);
  return Splat(vec4f(p/vec2f(720.,-405.)+vec2f(-1.,1.),0.,1.),q);
}
@fragment fn height(d:Splat) -> @location(0) vec4f {
  let h=max(0.,1.-dot(d.local,d.local));
  return vec4f(h*h*h,0.,0.,1.);
}
@vertex fn quad(@builtin(vertex_index) i:u32) -> @builtin(position) vec4f {
  return vec4f(vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.,0.,1.);
}
@group(0) @binding(0) var field:texture_2d<f32>;
fn sampleAt(p:vec2i) -> f32 { return textureLoad(field,p,0).r; }
fn softbox(p:vec2f,size:vec2f) -> f32 {
  let q=abs(p/size);
  return 1.-smoothstep(.65,1.15,max(q.x,q.y));
}
@fragment fn light(@builtin(position) coord:vec4f) -> @location(0) vec4f {
  let p=vec2i(coord.xy);
  let uv=coord.xy/vec2f(1440.,810.);
  let delta=uv-.5;
  let glow=exp(-5.*dot(delta,delta));
  let spot=exp(-80.*(uv.y-.79)*(uv.y-.79));
  let h=sampleAt(p);
  let shadow=sampleAt(p-vec2i(3,10));
  var bg=vec3f(.013,.009,.017)+vec3f(.104,.035,.045)*glow+spot*vec3f(.056,.026,.032);
  if(p.y>630){
    let reflection=sampleAt(vec2i(p.x,1260-p.y));
    bg+=vec3f(.29,.012,.02)*smoothstep(.0,.54,reflection)*exp(-.014*f32(p.y-630));
  }
  bg*=1.-.86*smoothstep(0.,.65,shadow);
  if(h<.13){return vec4f(bg,1.);}
  let dx=vec2i(2,0);
  let slope=vec2f(sampleAt(p-dx)-sampleAt(p+dx),sampleAt(p-dx.yx)-sampleAt(p+dx.yx));
  let n=normalize(vec3f(slope,.14+.43*h));
  let rim=1.-n.z;
  let r=n.xy+delta*.22;
  let spec=softbox(r+vec2f(.25,.55),vec2f(.31,.059))+
    .74*softbox(r-vec2f(.68,-.18),vec2f(.046,.27))+
    .6*softbox(r+vec2f(.68,.27),vec2f(.059,.16));
  let fresnel=.026+.974*pow(rim,5.);
  let edge=smoothstep(.15,.43,h);
  let below=exp(-22.*dot(r-vec2f(.13,.5),r-vec2f(.13,.5)));
  let diffuse=clamp(.24-.51*n.y-.19*n.x+.54*n.z,0.,1.);
  var red=vec3f(.095,.001,.012)+vec3f(.83,.005,.018)*diffuse*diffuse*edge;
  red+=vec3f(.76,.034,.008)*below+vec3f(.41,.013,.008)*rim;
  red+=vec3f(1.,.96,.89)*(spec*(.76+fresnel*5.)+.18*exp(-20.*dot(r+.34,r+.34))+fresnel);
  return vec4f(mix(bg,red,smoothstep(.13,.23,h)),1.);
}
