import numpy as np,sys
from PIL import Image,ImageFilter
name=sys.argv[1]
a=np.fromfile(name+'.raw',np.uint16).astype(np.float32)/4000; S=int((a.size/3)**.5); a=a.reshape(S,S,3)[::-1]
def blur(x,r):
    f=np.fft.rfftfreq(S)[None,:]**2+np.fft.fftfreq(S)[:,None]**2; k=np.exp(-2*np.pi**2*r*r*f)
    return np.stack([np.fft.irfft2(np.fft.rfft2(x[...,c])*k,(S,S)) for c in range(3)],-1)
hot=np.clip(a-1.3,0,6); a=a+.10*blur(hot,S*.012)+.10*blur(hot,S*.045)
x=a*.86; x=np.clip((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0,1)**(1/2.2)
g=(x*[.3,.59,.11]).sum(-1,keepdims=True); x=np.clip(g+(x-g)*1.16,0,1); x=x*x*(3-2*x)*.35+x*.65
y,z=np.mgrid[0:S,0:S]; u=np.abs((z+.5)/S*2-1)/.985; v=np.abs((y+.5)/S*2-1)/.985
f=(u**5+v**5)**.2; m=np.clip((1-f)*S*.5,0,1)
edge=np.clip(1-np.abs((1-f)*S*.5-S*.004)/(S*.004),0,1); up=np.clip(1-(y/S)*1.15,.12,1)
x=x+(edge*up*.42)[...,None]*np.array([1,.86,.80])*(1-x)
Image.fromarray((np.dstack([np.clip(x,0,1),m])*255+.5).astype(np.uint8),'RGBA').save(name+'.png')
