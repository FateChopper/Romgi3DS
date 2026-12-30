"""Read-only comparison of both Android bridges and the Rust JNI descriptors."""
import zipfile, struct, io,sys
with zipfile.ZipFile(sys.argv[1]) as outer:
    with zipfile.ZipFile(io.BytesIO(outer.read('Romgi3Ds-arm64.unsigned'))) as apk:
        b=apk.read('classes.dex')
        so=apk.read('lib/arm64-v8a/libromgi.so')
for url in (b'https://raw.githubusercontent.com/blawar/titledb/master/US.en.json', b'https://raw.githubusercontent.com/blawar/titledb/master/GB.en.json', b'https://switch.cdn.fortheusers.org/repo.json'):
    assert url in so
def u4(p):return struct.unpack_from('<I',b,p)[0]
def u2(p):return struct.unpack_from('<H',b,p)[0]
def leb(p):
    v=0
    for i in range(5):
        d=b[p];p+=1;v|=(d&127)<<(7*i)
        if d<128:return v,p
    raise ValueError()
def ids(p,w):
    n=u4(p);start=u4(p+4)
    return range(start,start+n*w,w)
def string(p):
    pos=leb(u4(p))[1];return b[pos:b.index(b'\0',pos)].decode('utf8','replace')
names=[string(p) for p in ids(56,4)]
types=[names[u4(p)] for p in ids(64,4)]
def sig(p):
    h=u4(p+8)
    args=''.join(types[u2(h+4+2*i)] for i in range(u4(h))) if h else ''
    return '('+args+')'+types[u4(p+4)]
protos=[sig(p) for p in ids(72,12)]
methods=[(types[u2(p)],names[u4(p+4)],protos[u2(p+2)]) for p in ids(88,8)]
wanted=set()
for owner,name,descriptor in [
 ('RomFolders','action','(Landroid/app/Activity;I)Ljava/lang/String;'),
 ('RomFolders','copy','(Landroid/content/Context;Ljava/lang/String;JLjava/lang/String;J)Ljava/lang/String;'),
 ('AppUpdate','action','(Landroid/app/Activity;I)Ljava/lang/String;')]:
    assert descriptor.encode() in so and ('dev.fatechopper.romgi.'+owner).encode() in so
    wanted.add(('Ldev/fatechopper/romgi/'+owner+';',name,descriptor))
for p in ids(96,32):
    h=u4(p+24)
    if not h:continue
    sizes=[]
    for i in range(4):v,h=leb(h);sizes.append(v)
    for i in range(2*sum(sizes[:2])):_,h=leb(h)
    for count in sizes[2:]:
        idx=0
        for i in range(count):
            diff,h=leb(h);flags,h=leb(h);code,h=leb(h);idx+=diff
            if methods[idx] in wanted:
                assert flags&9==9 and code>0
                print('Confirmed',*methods[idx])
                wanted.remove(methods[idx])
assert not wanted,wanted
print('Three catalog URLs present. Packaged Java entry points match the native ARM64 calls.')
