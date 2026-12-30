"""Run from the 0.5.8 source root with Python 3 and a JDK. No device or network required."""
from pathlib import Path
import subprocess as sp
import sys
import tempfile

source = Path(sys.argv[1] if len(sys.argv) > 1 else "android/RomFolders.java").resolve(strict=True)
work = tempfile.TemporaryDirectory(prefix="romgi-test-")
r = Path(work.name).resolve()
def add(cls, body,ext=''):
    p=r/(cls.replace('.','/')+'.java')
    p.parent.mkdir(parents=True,exist_ok=True)
    p.write_text('package '+cls.rsplit('.',1)[0]+'; import java.io.*; import java.nio.file.*; import java.util.*; import android.net.Uri; import android.content.*; import android.os.*; public class '+cls.rsplit('.',1)[1]+' '+ext+' {'+body+'}')
add("android.app.Activity",'''public static final int RESULT_OK=1;public boolean isFinishing(){return false;}public boolean isDestroyed(){return false;}public static volatile Intent external, internal; public void startActivity(Intent i){internal=i;} public void startActivityForResult(Intent i, int n){external=i;} protected void onCreate(Bundle b){} public void finish(){} protected void onActivityResult(int n,int result, Intent i){} public Intent getIntent(){return internal;}''','extends Context')
add('android.content.Intent','''public Intent(Object obj,Class c){}public Intent(String action){}public int flags;public long token;public String initial;public Uri hint;public static final int FLAG_GRANT_READ_URI_PERMISSION=1,FLAG_GRANT_WRITE_URI_PERMISSION=2,FLAG_GRANT_PERSISTABLE_URI_PERMISSION=4,FLAG_GRANT_PREFIX_URI_PERMISSION=8;public static final String ACTION_OPEN_DOCUMENT_TREE="open", EXTRA_LOCAL_ONLY="local";public Intent putExtra(String k,Object v){if(v instanceof Long)token=(long)v;if(v instanceof String)initial=(String)v;if(v instanceof Uri)hint=(Uri)v;return this;}public Intent addFlags(int f){flags=f;return this;}public String getStringExtra(String k){return initial;}public long getLongExtra(String k,long fallback){return token;}public int getFlags(){return flags;}public Uri getData(){return new Uri("sd");}''')
add('android.net.Uri','''public String path; public Uri(String p){path=p;}public static Uri parse(String p){return new Uri(p);}public String getScheme(){return "content";}public String toString(){return path;} public boolean equals(Object other){return other instanceof Uri && ((Uri)other).path.equals(path);}''')
add('android.os.Environment','public static final String MEDIA_MOUNTED="mounted";')
add('android.os.storage.StorageVolume','public String name;public boolean primary;public String state="mounted";public StorageVolume(String n,boolean main){name=n;primary=main;}public String getState(){return state;}public boolean isPrimary(){return primary;}public boolean isRemovable(){return !primary;}public File getDirectory(){return new File(name);}public String getUuid(){return "13AB-4321";}')
add('android.os.storage.StorageManager','public boolean denied;public List<StorageVolume> volumes=new ArrayList<>();public List<StorageVolume>getStorageVolumes(){if(denied)throw new SecurityException(); return volumes;}')
add('android.os.Bundle','public boolean getBoolean(String k){return false;}public boolean containsKey(String k){return false;}')
add('android.os.Handler','public Handler(Looper l){}public boolean post(Runnable r){r.run();return true;}')
add('android.os.Looper','public static Looper getMainLooper(){return new Looper();}')
add('android.content.Context','public static android.os.storage.StorageManager manager=new android.os.storage.StorageManager(); public <T> T getSystemService(Class<T> c){return c.cast(manager);} public Context getApplicationContext(){return this;}public File getFilesDir(){return new File("app");}public File getExternalFilesDir(String dir){return new File("ext");}public static ContentResolver resolver=new ContentResolver();public ContentResolver getContentResolver(){return resolver;}public static final int MODE_PRIVATE=0;public static SharedPreferences prefs=new SharedPreferences();public SharedPreferences getSharedPreferences(String k,int p){return prefs;}')
add('android.content.SharedPreferences','''Map<String,Object>map=new HashMap<>();public SharedPreferences edit(){return this;}public String getString(String k,String d){return (String)map.getOrDefault(k,d);} public long getLong(String k,long d){return (long)map.getOrDefault(k,d);} public SharedPreferences putLong(String k,long n){map.put(k,n);return this;} public SharedPreferences putString(String k,String s){map.put(k,s);return this;} public SharedPreferences clear(){map.clear();return this;}public boolean commit(){return true;}''')
add('android.content.UriPermission','public String path;public boolean write;public UriPermission(String p, boolean w){path=p;write=w;}public Uri getUri(){return new Uri(path);}public boolean isReadPermission(){return true;}public boolean isWritePermission(){return write;}')
add('android.content.ContentResolver','''public boolean access,corrupt,extra,otherReleased; public Runnable onWrite;public void takePersistableUriPermission(Uri tree,int flags){access=true;} public void releasePersistableUriPermission(Uri tree,int flags){if(tree.path.equals("sd"))access=false;else if(tree.path.equals("extra"))extra=false;else otherReleased=true;} public List<UriPermission> getPersistedUriPermissions(){List<UriPermission> list=new ArrayList<>();if(access)list.add(new UriPermission("sd",true));if(extra)list.add(new UriPermission("extra",true));list.add(new UriPermission("document",true));list.add(new UriPermission("read-only",false));list.add(new UriPermission("tree-only/document/other",true));return list;}
public android.database.Cursor query(Uri uri,String[] fields,Object a,Object b,Object c){return new android.database.Cursor(uri);}
public InputStream openInputStream(Uri uri)throws Exception{return new FileInputStream(uri.path);}
public OutputStream openOutputStream(Uri uri,String mode)throws Exception{
return new FilterOutputStream(new FileOutputStream(uri.path)){public void write(byte[]b,int off,int n)throws IOException{out.write(b,off,n);if(corrupt)out.write(42);if(onWrite!=null)onWrite.run();}};
}''')
add('android.database.Cursor','''File[] rows;int at=-1;
public Cursor(Uri u){rows=u.path.startsWith("@") ? new File(u.path.substring(1)).listFiles() : new File[]{new File(u.path)};}
public boolean moveToFirst(){at=0;return at<rows.length;}
public boolean moveToNext(){return ++at<rows.length;}
public Bundle getExtras(){return new Bundle();}
public String getString(int n){return n==0?rows[at].getPath():n==1?rows[at].getName():rows[at].isDirectory()?"dir":"file";}public int getInt(int n){return 7;}public void close(){}''','implements AutoCloseable')
add("android.provider.DocumentsContract",'''public static final String EXTRA_LOADING="loading",EXTRA_ERROR="error",EXTRA_INITIAL_URI="start";
public static class Document{public static final String COLUMN_DOCUMENT_ID="id",COLUMN_DISPLAY_NAME="name",COLUMN_MIME_TYPE="type",COLUMN_FLAGS="flags",MIME_TYPE_DIR="dir";public static final int FLAG_SUPPORTS_WRITE=1, FLAG_SUPPORTS_RENAME=2, FLAG_SUPPORTS_DELETE=4;}
public static boolean isTreeUri(Uri u){return !u.path.equals("document");}public static String getDocumentId(Uri uri){return uri.path;}public static String getTreeDocumentId(Uri uri){return "sd";}
public static Uri buildDocumentUri(String auth,String id){return new Uri(id);}
public static Uri buildDocumentUriUsingTree(Uri t,String id){return new Uri(id);}
public static Uri buildChildDocumentsUriUsingTree(Uri t,String id){return new Uri("@"+id);}
public static Uri createDocument(ContentResolver r,Uri parent,String mime,String name)throws IOException{Path p=Path.of(parent.path,name);if(mime.equals("dir"))Files.createDirectory(p);else Files.createFile(p);return new Uri(p.toString());}
public static Uri renameDocument(ContentResolver r,Uri from,String name)throws IOException{return new Uri(Files.move(Path.of(from.path),Path.of(from.path).resolveSibling(name)).toString());}
public static boolean deleteDocument(ContentResolver r,Uri u)throws IOException{return Files.deleteIfExists(Path.of(u.path));}''')
add('dev.fatechopper.romgi.StorageTest','''
static android.app.Activity a=new android.app.Activity();
static String call(int op){return RomFolders.action(a,op);}
static String await(String prefix)throws Exception{for(int j=0;j<600;j++){String s=call(0);if(s.startsWith(prefix))return s;Thread.sleep(4);}throw new Error(prefix+" got "+call(0));}
static void open()throws Exception{
android.app.Activity.internal=null; assert call(1).startsWith("busy|");
for(int i=0;i<500&&android.app.Activity.internal==null;i++)Thread.sleep(4);
assert android.app.Activity.internal!=null;
}
static long choose(boolean accept)throws Exception{
open();RomFolders.Picker p=new RomFolders.Picker();p.onCreate(null);p.onActivityResult(1,accept?1:0,android.app.Activity.external);
if(!accept){await("off|");return 0;} String result=await("ready|");return Long.parseLong(result.split("[|]")[1]);}
static String copy(String sys,String name,long id)throws Exception{
Path file=Path.of("app","Roms",sys.trim(),"1",name);Files.createDirectories(file.getParent());Files.writeString(file,"ROM");return RomFolders.copy(a,file.toString(),3,sys,id);}
static void restart()throws Exception{
for (String key : new String[]{"generation","state","selected"}) {
java.lang.reflect.Field field=RomFolders.class.getDeclaredField(key);field.setAccessible(true);
if(key.equals("generation")) field.setLong(null,0);else field.set(null,null);
}}
public static void main(String[] args)throws Exception{try{
Files.createDirectories(Path.of("sd"));
android.os.storage.StorageVolume primary=new android.os.storage.StorageVolume("main",true);
android.os.storage.StorageVolume card=new android.os.storage.StorageVolume("card",false);
a.manager.volumes.add(primary);a.manager.volumes.add(card);
assert RomFolders.suggest(a).equals("primary:Download/Roms");
Files.createDirectories(Path.of("main/ROMs"));assert RomFolders.suggest(a).equals("primary:ROMs");
Files.createDirectories(Path.of("card/Download/roms"));assert RomFolders.suggest(a).equals("primary:Download/Roms");
primary.state="unmounted";assert RomFolders.suggest(a).equals("13AB-4321:Download/roms");
a.manager.denied=true;assert RomFolders.suggest(a).equals("primary:Download/Roms");a.manager.denied=false;
System.out.println("PASS: missing, primary, ambiguous, SD only, unmounted, denied access");
a.resolver.access=true; await("off|");
boolean orphan=a.resolver.access;
System.out.println("Orphan persisted tree retained: "+orphan);
a.resolver.access=false;
open();RomFolders.Picker stale=new RomFolders.Picker();stale.onCreate(null);Intent old=android.app.Activity.external;assert old.hint.toString().equals("13AB-4321:Download/roms");assert !a.resolver.access;long token=android.app.Activity.internal.token;
restart();await("off|");open();RomFolders.Picker fresh=new RomFolders.Picker();fresh.onCreate(null);long next=android.app.Activity.internal.token;
stale.onActivityResult(1,1,old);Thread.sleep(150);
System.out.println("Token reused: "+(token==next)+" stale picker accepted: "+a.resolver.access+" current state: "+call(0));
assert !orphan && !a.resolver.otherReleased && token!=next && !a.resolver.access && call(0).startsWith("busy|");
fresh.onActivityResult(1,0,null);await("off|");
assert call(5).equals("tested|OK");await("off|");Files.createDirectories(Path.of("sd","Game Boy Advance"));
choose(false);assert !a.resolver.access;
long id=choose(true);assert id>0 && a.resolver.access;assert call(1).startsWith("ready|");
a.resolver.extra=true;restart();assert await("ready|").startsWith("ready|"+id+"|");
assert !a.resolver.extra&&a.resolver.access&&!a.resolver.otherReleased;
System.out.println("PASS: preserved selected tree and unrelated documents/read-only grants, released stale tree.");
assert copy("gba","Demo.gba",id-1).startsWith("off|");
assert copy("gba","Demo.gba",id).startsWith("saved|");
Path file=Path.of("sd","Game Boy Advance","Demo.gba");assert Files.readString(file).equals("ROM");
assert copy("gba","Demo.gba",id).equals("saved|Already filed");
Files.writeString(file,"NEW");assert copy("gba","Demo.gba",id).startsWith("error|");assert Files.readString(file).equals("NEW");
assert copy("n64","Demo.z64",id).startsWith("saved|");assert Files.readString(Path.of("sd/n64/Demo.z64")).equals("ROM");
Files.createDirectories(Path.of("sd/PS1"));Files.createDirectories(Path.of("sd/PlayStation"));assert copy("psx","Demo.bin",id).startsWith("error|Multiple");
assert copy("  NX ","Launch.xci",id).startsWith("saved|");
assert copy("NSW","Launch.xci",id).equals("saved|Already filed");
assert Files.readString(Path.of("sd/switch/Launch.xci")).equals("ROM");
assert copy("TorBox","Demo.zip",id).startsWith("skipped|");
a.resolver.corrupt=true;assert copy("n64","Wrong.n64",id).startsWith("error|");a.resolver.corrupt=false;
a.resolver.onWrite=()->call(2);assert copy("n64","Cancelled.n64",id).startsWith("off|");await("off|");assert !a.resolver.access;
assert new File("sd/n64").list().length==1;
a.resolver.onWrite=null;long second=choose(true);assert second!=id && copy("n64","Demo.z64",id).startsWith("off|");
System.out.println("PASS: SAF stubs picker cancel, grant, stale ID, alias incl NX/NSW and trimmed paths, idempotent retry, conflicting same-size name, create, ambiguous, unknown, readback mismatch, disconnect while writing, cleanup, change ID.");
System.exit(0);}catch(Throwable e){e.printStackTrace();System.exit(1);}}
''')

stub_files = sorted(str(p.relative_to(r)) for p in r.rglob("*.java"))
sp.run([
    "java", "-m", "jdk.compiler/com.sun.tools.javac.Main", "-source", "11", "-target", "11", "-Xlint:-options",
    "-d", "classes", str(source), *stub_files
], cwd=r, check=True)
with tempfile.TemporaryDirectory(dir=r) as d:
    sp.run(["java", "-ea", "-cp", str(r / "classes"), "dev.fatechopper.romgi.StorageTest"],
           cwd=d, check=True, timeout=60)

work.cleanup()
