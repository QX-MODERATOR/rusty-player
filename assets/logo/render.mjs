// Renders the logo with a path tracer on the graphics card: node render.mjs 2048 1600 0 large, then python finish.py large.
// The third number is 1 for the simpler one of small icons. Results stay in the folder this is run from.
import {spawn} from 'node:child_process'; import fs from 'node:fs'; import path from 'node:path'; import os from 'node:os';
const [,,size,spp,tiny,out]=process.argv;
const p=spawn('C:/Program Files/Google/Chrome/Application/chrome.exe',['--headless=new','--remote-debugging-port=9391','--user-data-dir='+path.join(os.tmpdir(),'logo-chrome'),'--use-angle=d3d11','--ignore-gpu-blocklist','--no-first-run','about:blank'],{stdio:'ignore'});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
try{ let page; for(let i=0;i<60&&!page;i++){await sleep(200);try{page=(await(await fetch('http://127.0.0.1:9391/json')).json()).find(t=>t.type==='page')}catch{}}
 const ws=new WebSocket(page.webSocketDebuggerUrl); await new Promise(r=>ws.onopen=r); let n=0;const w={};ws.onmessage=m=>{const d=JSON.parse(m.data);w[d.id]?.(d)};
 const ev=e=>new Promise(r=>{w[++n]=r;ws.send(JSON.stringify({id:n,method:'Runtime.evaluate',params:{expression:e,returnByValue:true,awaitPromise:true}}))}).then(d=>{if(d.result?.exceptionDetails)throw Error(JSON.stringify(d.result.exceptionDetails.exception?.description).slice(0,1500));return d.result.result.value});
 console.log(await ev(`(()=>{const S=${size};const c=document.createElement('canvas');c.width=c.height=S;const g=window.g=c.getContext('webgl2');g.getExtension('EXT_color_buffer_float');
  const sh=(t,s)=>{const x=g.createShader(t);g.shaderSource(x,s);g.compileShader(x);if(!g.getShaderParameter(x,g.COMPILE_STATUS))throw Error(g.getShaderInfoLog(x));return x};
  const P=window.P=g.createProgram();g.attachShader(P,sh(g.VERTEX_SHADER,'#version 300 es\\nvoid main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}'));g.attachShader(P,sh(g.FRAGMENT_SHADER,${JSON.stringify(fs.readFileSync(new URL('logo.frag',import.meta.url),'utf8'))}));g.linkProgram(P);if(!g.getProgramParameter(P,g.LINK_STATUS))throw Error(g.getProgramInfoLog(P));g.useProgram(P);
  window.T=[0,1].map(()=>{const t=g.createTexture();g.bindTexture(g.TEXTURE_2D,t);g.texStorage2D(g.TEXTURE_2D,1,g.RGBA32F,S,S);g.texParameteri(g.TEXTURE_2D,g.TEXTURE_MIN_FILTER,g.NEAREST);g.texParameteri(g.TEXTURE_2D,g.TEXTURE_MAG_FILTER,g.NEAREST);const f=g.createFramebuffer();g.bindFramebuffer(g.FRAMEBUFFER,f);g.framebufferTexture2D(g.FRAMEBUFFER,g.COLOR_ATTACHMENT0,g.TEXTURE_2D,t,0);return{t,f}});
  g.viewport(0,0,S,S);const u=n=>g.getUniformLocation(P,n);g.uniform2f(u('res'),S,S);g.uniform1f(u('tiny'),${tiny});g.enable(g.SCISSOR_TEST);
  window.step=(k)=>{g.bindFramebuffer(g.FRAMEBUFFER,T[1-k%2].f);g.bindTexture(g.TEXTURE_2D,T[k%2].t);g.uniform1f(u('frame'),k);const N=4;for(let i=0;i<N;i++){g.scissor(0,i*S/N,S,S/N);g.drawArrays(g.TRIANGLES,0,3);g.flush()}g.readPixels(0,0,1,1,g.RGBA,g.FLOAT,new Float32Array(4))};
  const d=g.getExtension('WEBGL_debug_renderer_info');return g.getParameter(d.UNMASKED_RENDERER_WEBGL)})()`));
 const t0=Date.now(); let k=0; while(k<spp&&Date.now()-t0<70000){ await ev(`(()=>{for(let i=0;i<4;i++)step(${k}+i);return 0})()`); k+=4; await sleep(3) }
 console.log(out,k,'samples in',((Date.now()-t0)/1000).toFixed(1),'s');
 const b=await ev(`(()=>{const S=${size};g.bindFramebuffer(g.FRAMEBUFFER,T[${k}%2].f);const a=new Float32Array(S*S*4);g.readPixels(0,0,S,S,g.RGBA,g.FLOAT,a);const h=new Uint16Array(S*S*3);for(let i=0,j=0;i<a.length;i+=4)for(let c=0;c<3;c++)h[j++]=Math.min(65535,a[i+c]/${k}*4000);const u=new Uint8Array(h.buffer);let s='';for(let i=0;i<u.length;i+=32768)s+=String.fromCharCode(...u.subarray(i,i+32768));return btoa(s)})()`);
 fs.writeFileSync(out+'.raw',Buffer.from(b,'base64')); ws.close();
}catch(e){console.log('failed',e.message)}finally{p.kill()}
