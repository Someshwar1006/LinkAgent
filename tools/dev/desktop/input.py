#!/usr/bin/env python3
# input.py action...   pretend mouse and keyboard for the private desktop: move:x,y click wheel:n key:code wait:ms
import os,socket,struct,sys,time
s=socket.socket(socket.AF_UNIX); s.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'],os.environ.get('WAYLAND_DISPLAY','wayland-0')))
def send(o,op,b=b''): s.sendall(struct.pack('<II',o,((8+len(b))<<16)|op)+b)
def st(t): b=t.encode()+b'\0'; return struct.pack('<I',len(b))+b+b'\0'*(-len(b)%4)
def fx(v): return struct.pack('<i',int(v*256))
send(1,1,struct.pack('<I',2)); send(1,0,struct.pack('<I',3))
buf=b''; found=None; done=False; names=[]
while not done:
    buf+=s.recv(65536)
    while len(buf)>=8:
        o,x=struct.unpack('<II',buf[:8]); n=x>>16
        if len(buf)<n: break
        b=buf[8:n]; buf=buf[n:]
        if o==2 and x&0xffff==0:
            i,l=struct.unpack('<II',b[:8]); name=b[8:8+l-1].decode(); v=struct.unpack('<I',b[-4:])[0]; names.append((name,v))
            if name=='org_kde_kwin_fake_input': found=(i,name,v)
        if o==3: done=True
        if o==1 and x&0xffff==0: print('error',b); sys.exit(1)
if not found: print('no fake input here;',len(names),'globals'); sys.exit(2)
i,name,v=found; print('fake input version',v)
send(2,0,struct.pack('<I',i)+st(name)+struct.pack('<II',min(v,4),4)); send(4,0,st('test')+st('test'))
for a in sys.argv[1:]:
    k,_,p=a.partition(':')
    if k=='move': x,y=map(float,p.split(',')); send(4,9,fx(x)+fx(y))
    elif k=='click':
        send(4,2,struct.pack('<II',0x110,1)); time.sleep(.05); send(4,2,struct.pack('<II',0x110,0))
    elif k=='wheel': send(4,3,struct.pack('<I',0)+fx(float(p)))
    elif k=='key': send(4,10,struct.pack('<II',int(p),1)); send(4,10,struct.pack('<II',int(p),0))
    elif k in('down','up'): send(4,10,struct.pack('<II',int(p),k=='down'))
    elif k=='wait': time.sleep(int(p)/1000)
    time.sleep(.03)
send(1,0,struct.pack('<I',5)); s.settimeout(1)
try: s.recv(4096)
except OSError: pass
