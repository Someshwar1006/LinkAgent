import dbus,os,sys,threading
from PIL import Image
b=dbus.SessionBus(); i=dbus.Interface(b.get_object('org.kde.KWin','/org/kde/KWin/ScreenShot2'),'org.kde.KWin.ScreenShot2')
r,w=os.pipe(); buf=bytearray()
def rd():
    while True:
        c=os.read(r,1<<20)
        if not c: break
        buf.extend(c)
t=threading.Thread(target=rd); t.start()
m=i.CaptureWorkspace({'native-resolution':dbus.Boolean(True)},dbus.types.UnixFd(w)); os.close(w); t.join()
W,H,st,f=int(m['width']),int(m['height']),int(m['stride']),int(m['format'])
Image.frombytes('RGBA',(W,H),bytes(buf),'raw','RGBA',st).convert('RGB').save(sys.argv[1]); print('picture',W,H,f)
