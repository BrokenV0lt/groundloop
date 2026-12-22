"""Builds assets/real.pack from FluidR3_GM.sf2 (MIT, Frank Wen): keeps the chosen presets, drops the rest, stores the audio as Ogg Vorbis.
Usage: python3 tools_font.py FluidR3_GM.sf2 assets/real.pack"""
import struct, sys, subprocess, numpy as np
MEL = [0,1,4,5,6,9,11,12,16,19,21,22,24,25,26,27,29,30,32,33,34,35,36,40,42,45,46,47,48,52,55,56,57,60,61,65,66,68,71,73,75,104,105,107,108,114]
KIT = [0,16,25,40]
d = open(sys.argv[1],'rb').read(); ch = {}
def walk(o,e):
    while o < e:
        i = d[o:o+4]; n = struct.unpack('<I',d[o+4:o+8])[0]
        if i in (b'RIFF',b'LIST'): walk(o+12,o+8+n)
        else: ch[i] = d[o+8:o+8+n]
        o += 8+n+(n&1)
walk(0,len(d))
def rec(k,f): s = struct.calcsize(f); return [list(struct.unpack_from(f,ch[k],i*s)) for i in range(len(ch[k])//s)]
ph=rec(b'phdr','<20sHHHIII'); pb=rec(b'pbag','<HH'); pm=rec(b'pmod','<HHhHH'); pg=rec(b'pgen','<HH'); ih=rec(b'inst','<20sH'); ib=rec(b'ibag','<HH'); im=rec(b'imod','<HHhHH'); ig=rec(b'igen','<HH'); sh=rec(b'shdr','<20sIIIIIBbHH')
smp = np.frombuffer(ch[b'smpl'],'<i2')
keep = [i for i,p in enumerate(ph[:-1]) if (p[2]==0 and p[1] in MEL) or (p[2]==128 and p[1] in KIT)]
imap, smap = {}, {}
npg,npm,npb,nph=[],[],[],[]; nig,nim,nib,nih=[],[],[],[]; nsh=[]; audio=[]; pos=0
def sample(i):
    global pos
    if i in smap: return smap[i]
    s=list(sh[i]); k=len(nsh); smap[i]=k; nsh.append(None); a=smp[s[1]:s[2]]; b=pos; audio.append(a); audio.append(np.zeros(48,'<i2')); pos+=len(a)+48
    link=s[8]; ty=s[9]&0x7fff
    s[3]+=b-s[1]; s[4]+=b-s[1]; s[2]=b+len(a); s[1]=b; s[8]=sample(link) if ty in (2,4,8) and link<len(sh)-1 else 0; nsh[k]=s; return k
def inst(i):
    if i in imap: return imap[i]
    k=len(imap); imap[i]=k; bags=[]
    for b in range(ih[i][1],ih[i+1][1]):
        g=[list(x) for x in ig[ib[b][0]:ib[b+1][0]]]; m=im[ib[b][1]:ib[b+1][1]]
        for x in g:
            if x[0]==53: x[1]=sample(x[1])
        bags.append((g,m))
    nih.append((k,ih[i][0],bags)); return k
for i in sorted(keep,key=lambda i:(ph[i][2],ph[i][1])):
    p=list(ph[i]); p[3]=len(npb); print(p[2],p[1],p[0].split(b'\0')[0].decode())
    for b in range(ph[i][3],ph[i+1][3]):
        npb.append([len(npg),len(npm)]); npm+=pm[pb[b][1]:pb[b+1][1]]
        for x in pg[pb[b][0]:pb[b+1][0]]:
            x=list(x)
            if x[0]==41: x[1]=inst(x[1])
            npg.append(x)
    nph.append(p)
nph.append([b'EOP',0,0,len(npb),0,0,0]); npb.append([len(npg),len(npm)]); npg.append([0,0]); npm.append([0,0,0,0,0])
oih=[]
for k,name,bags in sorted(nih):
    oih.append([name,len(nib)])
    for g,m in bags: nib.append([len(nig),len(nim)]); nig+=g; nim+=m
oih.append([b'EOI',len(nib)]); nib.append([len(nig),len(nim)]); nig.append([0,0]); nim.append([0,0,0,0,0]); nsh.append([b'EOS',0,0,0,0,0,0,0,0,0])
c=lambda i,b: (lambda b: i+struct.pack('<I',len(b))+b)(b+(b'\0' if len(b)&1 else b'')); pk=lambda f,r: b''.join(struct.pack(f,*x) for x in r)
info=c(b'LIST',b'INFO'+c(b'ifil',struct.pack('<HH',2,1))+c(b'isng',b'EMU8000\0')+c(b'INAM',b'Groundloop set (from Fluid R3 GM)\0\0')+c(b'ICOP',b'(c) 2000-2002, 2008 Frank Wen, MIT license\0'))
pdta=c(b'LIST',b'pdta'+c(b'phdr',pk('<20sHHHIII',nph))+c(b'pbag',pk('<HH',npb))+c(b'pmod',pk('<HHhHH',npm))+c(b'pgen',pk('<HH',npg))+c(b'inst',pk('<20sH',oih))+c(b'ibag',pk('<HH',nib))+c(b'imod',pk('<HHhHH',nim))+c(b'igen',pk('<HH',nig))+c(b'shdr',pk('<20sIIIIIBbHH',nsh)))
pcm=np.concatenate(audio).astype('<i2'); print('frames',len(pcm),'MB',len(pcm)*2/1e6)
ogg=subprocess.run(['ffmpeg','-v','error','-f','s16le','-ar','44100','-ac','1','-i','-','-c:a','libvorbis','-q:a','5','-serial_offset','1','-f','ogg','-'],input=pcm.tobytes(),stdout=subprocess.PIPE,check=True).stdout
open(sys.argv[2],'wb').write(b'GLP1'+struct.pack('<III',len(pcm),len(info),len(pdta))+info+pdta+ogg); print('pack MB',(len(ogg)+len(info)+len(pdta))/1e6)
