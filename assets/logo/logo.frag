#version 300 es
precision highp float; precision highp int;
uniform sampler2D prev; uniform float frame; uniform vec2 res; uniform float tiny; out vec4 o;
uint s; float R(){ s=s*747796405u+2891336453u; uint w=((s>>((s>>28u)+4u))^s)*277803737u; w=(w>>22u)^w; return float(w)/4294967296.; }
vec2 G(){ float a=6.2831853*R(), r=sqrt(-2.*log(max(R(),1e-6))); return r*vec2(cos(a),sin(a)); }
mat3 tilt; const float T=.05;
float h2(vec2 p){ return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453); }
float ns(vec2 p){ vec2 i=floor(p),f=fract(p); f=f*f*(3.-2.*f); return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+1.),f.x),f.y); }
float fbm(vec2 p){ float v=0.,a=.5; for(int i=0;i<6;i++){ v+=a*ns(p); p=p*2.03+17.; a*=.5; } return v; }
float disc(vec3 p,float r,float h,float e){ vec2 d=vec2(length(p.xy)-r,abs(p.z)-h)+e; return min(max(d.x,d.y),0.)+length(max(d,0.))-e; }
float tri(vec3 p,float r,float h,float e){ vec2 q=vec2(p.y,p.x); const float k=1.7320508; q.x=abs(q.x)-r; q.y=q.y+r/k; if(q.x+k*q.y>0.) q=vec2(q.x-k*q.y,-k*q.x-q.y)/2.; q.x-=clamp(q.x,-2.*r,0.); float d=-length(q)*sign(q.y); vec2 w=vec2(d,abs(p.z)-h); return min(max(w.x,w.y),0.)+length(max(w,0.))-e; }
int mat; 
float map(vec3 w){ vec3 p=tilt*w; float k=mix(1.,1.32,tiny);
 float d=disc(p,1.,T,.022); float r=length(p.xy);
 d=max(d,-(disc(p-vec3(0,0,T+.012),.43*k,.03,.01)));          // the label lies a little deeper
 float t=tri(p-vec3(.02*k,0,T+.03),.165*k*mix(1.,1.18,tiny),.045,.045*k); float f=w.z+.62; mat=1;
 if(t<d){d=t;mat=3;} if(f<d){d=f;mat=4;} if(mat==1&&r<.425*k&&p.z>0.) mat=2; return d; }
vec3 nrm(vec3 p){ vec2 e=vec2(.0008,0); return normalize(vec3(map(p+e.xyy)-map(p-e.xyy),map(p+e.yxy)-map(p-e.yxy),map(p+e.yyx)-map(p-e.yyx))); }
float box(vec3 d,vec3 c,vec3 u,vec2 z,float soft){ c=normalize(c); vec3 x=normalize(cross(u,c)),y=cross(c,x); float k=dot(d,c); if(k<=0.) return 0.; vec2 q=abs(vec2(dot(d,x),dot(d,y))/k)-z; return smoothstep(soft,-soft,q.x)*smoothstep(soft,-soft,q.y); }
vec3 env(vec3 d){ vec3 c=mix(vec3(.035,.018,.05),vec3(.09,.06,.10),.5+.5*d.y);
 c+=vec3(1.,.86,.70)*8.*box(d,vec3(-.55,.85,.75),vec3(0,1,0),vec2(.55,.32),.12);
 c+=vec3(.25,.75,1.)*6.5*box(d,vec3(1.,-.25,.42),vec3(0,1,0),vec2(.22,.8),.1);
 c+=vec3(1.,.22,.42)*4.5*box(d,vec3(-.35,-1.,.35),vec3(1,0,0),vec2(.7,.2),.1);
 c+=vec3(1.,.95,.9)*5.*box(d,vec3(.35,.5,1.),vec3(0,1,0),vec2(.09,.55),.05); return c; }
vec3 cosd(vec3 n){ float u=R()*2.-1.,a=6.2831853*R(); return normalize(n+vec3(sqrt(1.-u*u)*vec2(cos(a),sin(a)),u)*.999); }
vec3 trace(vec3 ro,vec3 rd){ vec3 L=vec3(0),b=vec3(1);
 for(int k=0;k<6;k++){ float t=0.; bool hit=false; for(int i=0;i<150;i++){ float d=map(ro+rd*t); if(d<.0003*(1.+t)){hit=true;break;} t+=d*.9; if(t>14.)break; }
  if(!hit){ vec3 e=env(rd); L+=b*(k==0?e:min(e,vec3(14.))); break; }
  vec3 p=ro+rd*t; map(p); int m=mat; vec3 n=nrm(p),q=tilt*p; float r=length(q.xy); vec3 rad=normalize(vec3(q.xy,0)+1e-5)*tilt; // to the world: the transpose
  vec3 ax=normalize(vec3(0,0,1)*tilt), tan_=normalize(cross(ax,rad)); bool top=dot(n,ax)>.9;
  if(m==3){ // molten: hot in the middle, a shell like glass
    float f=pow(1.-max(dot(-rd,n),0.),5.); if(R()<.05+.95*f){ ro=p+n*.002; rd=reflect(rd,n); continue; }
    float c=smoothstep(.26,.0,length(q.xy-vec2(.02,0.))); L+=b*mix(vec3(2.9,.26,.02),vec3(5.0,1.15,.10),c); break; }
  if(m==4){ if(R()<.012){ vec2 g=G()*.22; rd=reflect(rd,normalize(n+vec3(g,0))); ro=p+n*.002; if(rd.z<0.)break; continue; } b*=mix(vec3(.040,.012,.042),vec3(.012,.006,.022),smoothstep(1.2,-1.2,p.y)); ro=p+n*.002; rd=cosd(n); continue; }
  if(m==2){ if(R()<mix(.06,.015,tiny)){ vec2 g=G()*.05; rd=reflect(rd,normalize(n+rad*g.x+tan_*g.y)); ro=p+n*.002; continue; } float ring=smoothstep(.008,.0,abs(r-.385*mix(1.,1.32,tiny))-.004); if(R()<ring){ b*=vec3(1.,.62,.36); rd=reflect(rd,normalize(n+cosd(n)*.15)); ro=p+n*.002; continue;} b*=vec3(.014,.007,.017); ro=p+n*.002; rd=cosd(n); continue; }
  // copper, turned on a lathe
  float a=atan(q.y,q.x), old=fbm(q.xy*3.1+4.)+.35*fbm(q.xy*19.)-.18; float edge=smoothstep(.62,1.02,r);
  float pat=smoothstep(.60,.80,old*(.60+.58*edge)+.05*sin(r*150.)); pat*=top?1.:.7; pat*=mix(1.,.55,tiny);
  float rough=.05; vec3 alb=mix(vec3(1.,.42,.19),vec3(.95,.29,.10),fbm(q.xy*5.));
  if(top){ float lines=mix(300.,95.,tiny); float gap=smoothstep(.006,.0,abs(r-.66)-.007)+smoothstep(.006,.0,abs(r-.83)-.007)+smoothstep(.0,.02,r-.955)+smoothstep(.02,.0,r-.462);
    float w=clamp(1.-gap,0.,1.); float loud=.55+.45*ns(vec2(r*46.,3.)); n=normalize(n+rad*(sin(r*lines)*.21*loud*w)+rad*(G().x*mix(.03,.14,w))+tan_*(G().y*.022)); }
  else n=normalize(n+vec3(G(),G().x)*.06);
  if(R()<pat){ if(R()<.04){ rd=reflect(rd,n); ro=p+n*.003; continue; } b*=mix(vec3(.02,.17,.16),vec3(.08,.36,.31),fbm(q.xy*31.)); ro=p+n*.003; rd=cosd(n); continue; }
  float c=max(dot(-rd,n),0.); if(dot(rd,n)>0.) n=normalize(n-2.*dot(rd,n)*rd); b*=alb+(1.-alb)*pow(1.-c,5.); rd=reflect(rd,n); ro=p+ax*.003; if(dot(rd,ax)<0.&&top) rd=reflect(rd,ax);
  if(max(b.x,max(b.y,b.z))<.02)break; }
 return min(L,vec3(16.)); }
void main(){ s=uint(gl_FragCoord.x)*1973u+uint(gl_FragCoord.y)*9277u+uint(frame)*26699u+1u; R();R();
 float a=-.40,c=.33; mat3 X=mat3(1,0,0, 0,cos(a),-sin(a), 0,sin(a),cos(a)), Y=mat3(cos(c),0,sin(c), 0,1,0, -sin(c),0,cos(c)); tilt=X*Y; if(tiny>.5){ a=-.32;c=.26; X=mat3(1,0,0, 0,cos(a),-sin(a), 0,sin(a),cos(a)); Y=mat3(cos(c),0,sin(c), 0,1,0, -sin(c),0,cos(c)); tilt=X*Y; }
 vec2 uv=((gl_FragCoord.xy+vec2(R(),R()))/res*2.-1.); vec3 ro=vec3(0,0,5.2), rd=normalize(vec3(uv*mix(1.19,1.10,tiny)-vec2(0.,0.),-5.2)); 
 vec3 c3=trace(ro,rd); if(any(isnan(c3))||any(isinf(c3))) c3=vec3(0); o=vec4(texelFetch(prev,ivec2(gl_FragCoord.xy),0).rgb+c3,1.); }
