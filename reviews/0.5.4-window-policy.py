"""Run with python3 window-policy.py <0.5.4 source dir> <0.5.3 source dir> and a JDK. Tests the eligibility policy only."""
from pathlib import Path
import subprocess as sp,re,tempfile,sys
path=Path('android/PanelPresentation.java')
base=Path(sys.argv[1])
before=(Path(sys.argv[2])/path).read_text()
after=(base/path).read_text()
orig=re.search(r'\|\| (\(target.getFlags\(\).*?Display.FLAG_PRESENTATION)\) return false;',before,re.S)[1].replace('target.getFlags()','flags')
predicate=after[after.index('    static boolean canTryWindow'):after.index('    public static boolean open')]
tests=(base/'tests/ReleaseFeedTest.java').read_text()
cases=tests[tests.index('        require(PanelPresentation.canTryWindow'):tests.index('        JSONArray releases = new JSONArray()')]
src="""class PanelPresentation{
 static class Display {static final int FLAG_PRIVATE=4,FLAG_PRESENTATION=8;}
 static boolean old(int flags) {return !("""+orig+""");}
 static void require(boolean good) {if(!good)throw new AssertionError();}
"""+predicate+"""
 public static void main(String[] args) {
 require(!old(0));
 System.out.println("0.5.3 public missing flag eligible="+old(0));
"""+cases+"""
 int n=0,expanded=0;
 for(int f=0;f<1024;f++){
   for(int w:new int[]{1080,1240,1241,1079,1920,744,0}){
     for(int h:new int[]{1080,1240,1081,1239,648,0}){
      boolean v=canTryWindow(f,w,h);
      boolean special=(w==1240 && h==1080)||(w==1080 && h==1240);
      if ((f&4)!=0)require(!v);
      if (v!=old(f)){
        require(special&&(f&12)==0&&v);
        expanded++;
      }
      require(v==(old(f)||((f&4)==0&&special)));
      n++;
     }
   }
 }
 System.out.println("TH54 passed 7 smoke assertions and "+n+" flag/size cases, "+expanded+" newly eligible.");
 }
}
"""
with tempfile.TemporaryDirectory() as work:
    (Path(work) / 'PanelPresentation.java').write_text(src)
    sp.run(['java','-m','jdk.compiler/com.sun.tools.javac.Main','-source','11','-target','11','-Xlint:-options','PanelPresentation.java'],cwd=work,check=True)
    sp.run(['java','-cp',work,'PanelPresentation'],check=True)
