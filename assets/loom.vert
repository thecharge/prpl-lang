#version 300 es
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec3 dye;
layout(location=3) in float phase;
uniform vec4 camera;
uniform vec2 rotor;
out vec3 N, P, tint;
out float offset;
void main(){
  float a=camera.x,b=camera.y;
  mat3 yaw=mat3(cos(a),sin(a),0.,-sin(a),cos(a),0.,0.,0.,1.);
  mat3 tilt=mat3(1.,0.,0.,0.,sin(b),-cos(b),0.,cos(b),sin(b));
  // Lift to S³, rotate in the XW plane, then project back. Carry the
  // denominator into clip space to avoid folding triangles at infinity.
  float k=2./(1.+dot(position,position));
  vec4 q=vec4(position*k,1.-k);
  float h=k*dot(position,normal);
  vec4 dn=vec4(normal-position*h,h);
  mat2 spin=mat2(rotor.x,rotor.y,-rotor.y,rotor.x);
  q.xw=spin*q.xw;
  dn.xw=spin*dn.xw;
  float weight=max(1.-q.w,.000001);
  P=tilt*yaw*q.xyz/camera.z;
  N=tilt*yaw*(dn.xyz+q.xyz*dn.w/weight);
  tint=dye;
  offset=phase;
  vec2 aspect=vec2(min(1.,1./camera.w),min(1.,camera.w));
  gl_Position=vec4(P.xy*aspect*.96,-P.z*.35,weight-P.z*.23);
  P=clamp(P/weight,-1.5,1.5);
}
