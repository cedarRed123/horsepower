# Builds horsepower.svg, .png and .ico. Needs Microsoft Edge for rasterising.
#
# Borrowed artwork (both are trademarks of their owners, whatever the copyright licence):
# - h, p and circle: the paths and transforms of "HP logo 2012.svg", by HP Inc., listed as public domain.
#   https://commons.wikimedia.org/wiki/File:HP_logo_2012.svg
# - gear: "Rust programming language black logo.svg" without the R, by the Rust Foundation, CC BY 4.0
#   (https://creativecommons.org/licenses/by/4.0/). Changed here: R removed, recoloured, given depth.
#   https://commons.wikimedia.org/wiki/File:Rust_programming_language_black_logo.svg
# The horse is drawn for this project.
import struct,subprocess,pathlib,zlib
HP_A='m 0,0 c 0,14.524 -11.773,26.297 -26.297,26.297 -0.396,0 -0.79,-0.01 -1.182,-0.028 l -5.379,-14.784 4.685,0 c 2.787,0 4.289,-2.146 3.335,-4.767 l -6.635,-18.234 -5.571,10e-4 7.12,19.544 -4.189,0 -7.12,-19.544 -5.573,0 8.372,23 10e-4,0 5.036,13.841 C -44.471,22.228 -52.594,12.063 -52.594,0 c 0,-12.421 8.613,-22.83 20.192,-25.583 l 4.88,13.411 0.004,0 8.609,23.657 10.261,0 c 2.79,0 4.291,-2.146 3.337,-4.767 l -5.83,-16.015 c -0.444,-1.22 -1.869,-2.218 -3.167,-2.218 l -7.396,0 -5.374,-14.77 c 0.259,-0.007 0.52,-0.012 0.781,-0.012 C -11.773,-26.297 0,-14.523 0,0'
HP_B='m 0,0 -4.187,0 -5.864,-16.089 4.187,0 L 0,0'

def hp(fill,dx=0,dy=0):
    """The HP circle with h and p cut out of it, 100 x 100, centre (50,50)."""
    return (f'<g transform="translate({dx} {dy})" fill="{fill}"><g transform="matrix(1.25,0,0,-1.25,-67.822513,702.43127)">'
            '<g transform="matrix(1.5180439,0,0,1.5180439,-28.149474,-249.71011)">'
            f'<path transform="translate(106.93201,508.32201)" d="{HP_A}"/><path transform="translate(96.546997,516.36501)" d="{HP_B}"/></g></g></g>')

# Horse head and arched neck in profile, facing right.
horse=('M96 520 C92 390 104 270 162 180 C188 140 218 116 252 102 C250 76 256 50 274 26 C292 46 302 68 302 92 '
       'C310 74 324 60 342 52 C348 76 344 100 332 118 C366 142 384 174 398 208 C416 248 450 276 470 306 '
       'C488 334 480 366 452 374 C436 379 424 372 410 376 C390 386 366 378 362 358 C340 338 312 340 288 324 '
       'C268 310 260 292 258 270 C276 338 312 372 350 410 C380 442 394 478 398 520 Z')
# Wind-blown mane, streaming back from the crest.
mane=('M264 98 C200 92 138 112 92 162 C122 152 144 152 162 156 C106 186 66 236 48 300 C76 272 100 260 122 256 '
      'C80 300 56 362 56 430 C74 392 94 372 114 362 C96 408 94 462 108 520 L150 520 C132 400 140 290 182 208 '
      'C204 164 232 128 264 98 Z')
# Rust gear: 32 teeth, ring, five bolt mounts with holes.
TEETH=''.join(f'<polygon points="46,3 51,0 46,-3" stroke-width="3" transform="rotate({i*11.25})"/>' for i in range(32))
MOUNTS=''.join(f'<polygon points="-7,-42 0,-35 7,-42" stroke-width="6" transform="rotate({i*72})"/>' for i in range(5))
HOLES=''.join(f'<circle cy="-40" r="3" transform="rotate({i*72})"/>' for i in range(5))
def gear(colour,dy=0):
    return (f'<g transform="translate(0 {dy})"><g mask="url(#holes)" fill="{colour}" stroke="{colour}" stroke-linejoin="round">'
            f'<circle r="43" fill="none" stroke-width="9"/>{TEETH}{MOUNTS}</g></g>')

DISC='translate(-39 -39) scale(0.78)'   # HP circle filling the gear
HORSE='translate(50 56) scale(0.205) translate(-270 -262)'   # in HP circle units
# Palette: rust #c8420a, shadow #7a2200, sand #ffd089, horse #33130a, mane #94360f.
# Flat layers only: depth comes from hard-edged offset copies, like stacked cut card.
SVG=f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="-54.5 -53.5 109 109" width="512" height="512">
  <mask id="holes" maskUnits="userSpaceOnUse" x="-60" y="-60" width="120" height="120">
    <rect x="-60" y="-60" width="120" height="120" fill="#fff"/><g fill="#000">{HOLES}</g>
  </mask>
  <!-- sand sheet with the horse cut through it: floor below, hard shadow along the cut edge -->
  <g mask="url(#holes)"><g transform="{DISC}">
    <circle cx="50" cy="50" r="50" fill="#ffd089"/>
    <clipPath id="round"><circle cx="50" cy="50" r="50"/></clipPath>
    <g clip-path="url(#round)">
    <clipPath id="cut"><path transform="{HORSE}" d="{horse}"/><path transform="{HORSE}" d="{mane}"/></clipPath>
    <g transform="{HORSE}" fill="#7a2200"><path d="{horse}"/><path d="{mane}"/></g>
    <g clip-path="url(#cut)"><g transform="translate(1.4 2)"><g transform="{HORSE}">
      <path fill="#33130a" d="{horse}"/>
      <path fill="#94360f" d="{mane}"/>
    </g></g></g>
    <g transform="{HORSE}" fill="#ffd089">
      <path d="M306 170 C324 148 356 154 368 186 C340 198 318 192 306 170 Z"/>
      <path d="M446 318 C462 320 468 334 464 348 C450 344 444 332 446 318 Z"/>
    </g>
    </g>
  </g></g>
  <!-- gear, one thick sheet -->
  {gear('#7a2200',1.8)}{gear('#c8420a')}
  <!-- h and p: flat, the gear's own colour, exactly the gaps of the HP circle; on top so they run into the ring -->
  <g mask="url(#holes)"><g transform="{DISC}">
    <mask id="letters" maskUnits="userSpaceOnUse" x="0" y="0" width="100" height="100">
      <circle cx="50" cy="50" r="50" fill="#fff"/>{hp('#000')}
    </mask>
    <rect width="100" height="100" fill="#c8420a" mask="url(#letters)"/>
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
