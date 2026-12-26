# Builds horsepower.svg, .png and .ico. Needs Microsoft Edge for rasterising.
import math,struct,subprocess,pathlib,zlib,sys
teeth=24; pts=[]
for i in range(teeth):
    for f,r in ((0,238),(0.15,254),(0.47,254),(0.62,238)):
        a=(i+f)/teeth*2*math.pi
        pts.append(f'{256+r*math.cos(a):.1f},{256+r*math.sin(a):.1f}')
horse='M262 82 L286 128 C292 130 298 133 303 136 L330 94 L338 156 C378 196 398 256 392 322 C388 368 372 410 352 432 L218 440 C226 402 250 372 262 338 C268 318 262 304 246 302 C222 300 204 318 176 338 C158 351 132 350 122 332 C112 314 118 296 130 282 C160 246 188 204 206 170 C218 148 234 136 254 130 Z'
mane='M330 150 C388 176 430 236 430 306 C414 280 398 268 386 264 C408 300 414 346 398 390 C392 364 382 350 372 342 C380 376 374 412 352 434 C372 396 386 352 388 318 C392 256 370 196 330 150 Z'
SVG=f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
  <polygon points="{' '.join(pts)}" fill="#8d8f94"/>
  <circle cx="256" cy="256" r="224" fill="#b7410e"/>
  <clipPath id="disc"><circle cx="256" cy="256" r="224"/></clipPath>
  <!-- slanted h and p running to the edge of the disc -->
  <g clip-path="url(#disc)"><g transform="translate(30 0) skewX(-17)" fill="none" stroke="#f4f4f5" stroke-width="42" stroke-linejoin="miter">
    <path d="M170 0 V340 M170 150 H246 V340"/>
    <path d="M308 130 V530 M308 150 H384 V294 H308"/>
  </g></g>
  <!-- horse head laid over the letters -->
  <g clip-path="url(#disc)"><g transform="translate(188 224) scale(0.63)">
    <path fill="#2b2b2e" stroke="#f4f4f5" stroke-width="22" paint-order="stroke" stroke-linejoin="round" d="{horse}"/>
    <path fill="#e8702a" d="{mane}"/>
    <path fill="#e8702a" d="M226 196 q17 -16 36 -5 q-13 18 -36 5z"/>
    <ellipse cx="146" cy="315" rx="9" ry="13" transform="rotate(38 146 315)" fill="#e8702a"/>
  </g></g>
</svg>'''
here=pathlib.Path(__file__).resolve().parent
(here/'horsepower.svg').write_text(SVG)
EDGE=r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
def render(size):
    src=here/'tmp.svg'; src.write_text(SVG.replace('width="512" height="512"',f'width="{size}" height="{size}"'))
    out=here/f'tmp{size}.png'
    subprocess.run([EDGE,'--headless','--disable-gpu','--default-background-color=00000000',f'--window-size={max(size,512)},{max(size,512)}',f'--screenshot={out}',src.as_uri()],capture_output=True,check=True)
    return out.read_bytes()
def chunk(t,c): return struct.pack('>I',len(c))+t+c+struct.pack('>I',zlib.crc32(t+c))
def crop(png,size):
    """Top-left size x size of an 8-bit RGBA PNG."""
    i=8; data=b''
    while i<len(png):
        n=struct.unpack('>I',png[i:i+4])[0]; t=png[i+4:i+8]; c=png[i+8:i+8+n]; i+=12+n
        if t==b'IHDR': w,h,d,ct=struct.unpack('>IIBB',c[:10]); assert d==8 and ct==6
        if t==b'IDAT': data+=c
    raw=zlib.decompress(data); st=w*4; prev=bytearray(st); rows=[]; p=0
    for _ in range(h):
        f=raw[p]; line=bytearray(raw[p+1:p+1+st]); p+=1+st
        for x in range(st):
            l=line[x-4] if x>=4 else 0; u=prev[x]; ul=prev[x-4] if x>=4 else 0
            if f==1: line[x]=(line[x]+l)&255
            elif f==2: line[x]=(line[x]+u)&255
            elif f==3: line[x]=(line[x]+(l+u)//2)&255
            elif f==4:
                q=l+u-ul; a,b,c=abs(q-l),abs(q-u),abs(q-ul)
                line[x]=(line[x]+(l if a<=b and a<=c else u if b<=c else ul))&255
        rows.append(bytes(line)); prev=line
    body=b''.join(b'\0'+r[:size*4] for r in rows[:size])
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',size,size,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(body,9))+chunk(b'IEND',b'')
sizes=[16,24,32,48,64,128,256]
images=[crop(render(n),n) for n in sizes]
(here/'horsepower.png').write_bytes(images[-1])
offset=6+16*len(sizes); head=struct.pack('<HHH',0,1,len(sizes)); body=b''
for n,d in zip(sizes,images):
    head+=struct.pack('<BBBBHHII',n%256,n%256,0,0,1,32,len(d),offset); offset+=len(d); body+=d
(here/'horsepower.ico').write_bytes(head+body)
for f in here.glob('tmp*'): f.unlink()
