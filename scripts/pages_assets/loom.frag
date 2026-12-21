#version 300 es
precision highp float;
in vec3 N, P, tint;
in float offset;
uniform float time;
out vec4 color;
void main() {
  vec3 n=normalize(N), v=normalize(vec3(0.,0.,4.35)-P);
  vec3 r=reflect(-v,n);
  float edge=pow(max(0.,1.-abs(dot(n,v))),3.);
  float key=max(0.,dot(n,normalize(vec3(-.6,.9,.45))));
  float band=smoothstep(.6,.92,r.y)+.65*smoothstep(.8,.96,-r.x);
  float stripe=exp(-85.*pow(abs(r.x*.75+r.z*.62-.15),2.));
  float spark=pow(max(0.,cos(6.283185*(offset-time*.16))),170.);
  vec3 metal=tint*(.29+key*.52+band*.45)+vec3(.92,.98,1.)*(stripe*.52+edge*.24+band*.24);
  color=vec4(metal*(.88+.23*P.z)+spark*vec3(.82,.71,.44),1.);
}
