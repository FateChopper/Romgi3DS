"""Usage: python3 migration/check-package.py path/to/artifact.zip (ARM64 unsigned input)."""
import zipfile, struct, hashlib, io, sys

if not __debug__:
    raise SystemExit("Run without Python optimization to enforce verification")
if len(sys.argv) != 2:
    raise SystemExit(__doc__)
art=zipfile.ZipFile(sys.argv[1])
fn='Romgi3Ds-arm64.unsigned'
assert sorted(art.namelist()) == [fn,fn+'.sha256'], 'Unexpected signing artifact entries'
assert 0 < art.getinfo(fn).file_size <= 64 * 1024**2
assert art.getinfo(fn+'.sha256').file_size <= 1024
b=art.read(fn)
digest=hashlib.sha256(b).hexdigest()
assert art.read(fn+'.sha256') == f'{digest}  {fn}\n'.encode(), 'Unsigned SHA-256 mismatch'
z=zipfile.ZipFile(io.BytesIO(b))
assert b[z.start_dir-16:z.start_dir] != b'APK Sig Block 42', 'Already signed'
assert not any(n.upper().startswith('META-INF/') for n in z.namelist()), 'Unexpected META-INF data'
assert [n for n in z.namelist() if n.endswith('.dex')] == ['classes.dex']
assert z.testzip()==None and len(set(z.namelist()))==len(z.namelist())
assert [n for n in z.namelist() if n.startswith('lib/')]==['lib/arm64-v8a/libromgi.so']
i=z.getinfo('lib/arm64-v8a/libromgi.so')
o=i.header_offset
offset=o+30+sum(struct.unpack_from('<HH',b,o+26))
assert i.compress_type==0 and offset%16384==0
so=z.read(i)
assert so[:6]==b'\x7fELF\x02\x01' and struct.unpack_from('<H',so,16)[0]==3 and struct.unpack_from('<H',so,18)[0]==183
ph=struct.unpack_from('<Q',so,32)[0]
step,n=struct.unpack_from('<HH',so,54)
loads=[]
for k in range(n):
    typ,_,off,addr,_,_,_,align=struct.unpack_from('<IIQQQQQQ',so,ph+k*step)
    if typ==1:
        assert align>=16384 and (addr-off)%16384==0
        loads.append(align)
assert loads and b'Panel timing role=' not in so
# Check actual dynamic exports, excluding undefined and hidden symbols.
sh=struct.unpack_from('<Q',so,40)[0]
step,n=struct.unpack_from('<HH',so,58)
sections=[struct.unpack_from('<IIQQQQIIQQ',so,sh+k*step) for k in range(n)]
exports=set()
for section in sections:
    if section[1]!=11:
        continue
    base=sections[section[6]][4]
    for pos in range(section[4],section[4]+section[5],section[9]):
        index,info,visibility,defined=struct.unpack_from('<IBBH',so,pos)
        if defined and info>>4==1 and visibility&3==0:
            exports.add(so[base+index:so.index(b'\0',base+index)])
assert b'ANativeActivity_onCreate' in exports
for method in ('attach','detach','gesture'):
    assert ('Java_dev_fatechopper_romgi_PanelPresentation_'+method).encode() in exports, method
dex=z.read('classes.dex')
assert dex[:4]==b'dex\n'
def dex32(offset):
    return struct.unpack_from('<I',dex,offset)[0]
def class_name(idx):
    s=dex32(dex32(60)+dex32(dex32(68)+idx*4)*4)
    while dex[s]&128:s+=1
    return dex[s+1:dex.index(b'\0',s+1)]
classes={class_name(dex32(dex32(100)+i*32)) for i in range(dex32(96))}
assert not any(b'ReleaseFeedTest' in c for c in classes)
pkg='dev.fatechopper.romgi3ds'
java='dev.fatechopper.romgi'
required=['AppUpdate','AppUpdate$Result','Companion','PanelPresentation','ReleaseFeed','ReleaseFeed$Release',
          'RomFolders','RomFolders$Picker','RomFolders$Rules','RomFolders$Rules$Match','RomFolders$Target','RomFolders$Entry','RomFolders$Conflict']
for name in required:
    assert ('L'+java.replace('.','/')+'/'+name+';').encode() in classes, name
m=z.read('AndroidManifest.xml')
def unpack(fmt,p):return struct.unpack_from('<'+fmt,m,p)
p=8
def string(pos,utf):
    if utf:
        pos+=1+(m[pos]>>7)
        pos+=1+(m[pos]>>7)
        return m[pos:m.index(b'\0',pos)].decode()
    count=unpack('H',pos)[0]
    return m[pos+2:pos+2+2*count].decode('utf-16le')
nodes=[]
while p<len(m):
    kind,h,size=unpack('HHI',p)
    assert size>=8
    if kind==1:
        count,_,flags,start=unpack('IIII',p+8)
        strings=[string(p+start+unpack('I',p+h+k*4)[0],flags&256) for k in range(count)]
    if kind==258:
        node=strings[unpack('I',p+h+4)[0]]
        start,step,n=unpack('HHH',p+h+8)
        attrs={}
        for k in range(n):
            _,name,_,_,_,typ,val=unpack('IIIHBBI',p+h+start+k*step)
            attrs[strings[name]]=strings[val] if typ==3 else val
        nodes.append((node,attrs))
    p+=size
a=dict(nodes)['manifest']
assert (a['package'],a['versionName'],a['versionCode'])==(pkg,'0.5.8',14), a
app=dict(nodes)['application']
assert app['label']=='Romgi3Ds' and app['hasCode'] and app['extractNativeLibs']==app['allowBackup']==0
sdk=dict(nodes)['uses-sdk']
assert (sdk['minSdkVersion'],sdk['targetSdkVersion'])==(30,36)
assert sorted(v['name'] for n,v in nodes if n.startswith('uses-permission'))==[
    'android.permission.INTERNET','android.permission.REQUEST_INSTALL_PACKAGES']
# The application ID changed. Relative names would resolve into the wrong
# namespace and the lower display, picker or installer callback would fail.
activities=[v for n,v in nodes if n=='activity']
expected={'android.app.NativeActivity':True,java+'.Companion':False,java+'.RomFolders$Picker':False}
assert len(activities)==len(expected) and {v['name']:bool(v['exported']) for v in activities}==expected, activities
companion=next(v for v in activities if v['name']==java+'.Companion')
assert companion['taskAffinity']==pkg+'.lower', companion
assert [(v['name'],v['exported']) for n,v in nodes if n=='receiver']==[(java+'.AppUpdate$Result',0)]
assert [v['value'] for n,v in nodes if n=='meta-data' and v['name']=='android.app.lib_name']==['romgi','romgi']
assert any(n=='action' and v['name']=='android.intent.action.MAIN' for n,v in nodes)
assert any(n=='category' and v['name']=='android.intent.category.LAUNCHER' for n,v in nodes)
print(f"Verified {pkg} {a['versionName']} code {a['versionCode']}, {len(required)} required DEX classes, "
      f"private components, arm64-v8a ELF exports, offset {offset}, PT_LOAD alignments {loads}")
print(f"Verified {pkg}/{companion['name']} with task affinity {companion['taskAffinity']}")
print(f"{digest}  {fn}")
