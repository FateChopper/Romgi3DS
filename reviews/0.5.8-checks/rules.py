"""Run from the 0.5.8 source root with Python 3 and a JDK. No device or network required."""
from pathlib import Path
import subprocess as sp
import sys
import tempfile

source = Path(sys.argv[1] if len(sys.argv) > 1 else "android/RomFolders.java").resolve(strict=True)
work = tempfile.TemporaryDirectory(prefix="romgi-test-")
r = Path(work.name).resolve()
full=source.read_text()
rules=full[full.index("    static final class Rules"):full.index("    private static final String[] COLUMNS")]
src='import java.util.*; public class RulesTest {\n'+rules+'''
  public static void main(String[] args) {
    if(!Rules.test())throw new AssertionError("op5 false");
    int n = 0;
    for(String aliases: Rules.GROUPS) for (String id : aliases.split(" ")) {
        if (!Rules.group(Rules.key(id)).equals(aliases)) throw new AssertionError("Duplicate or unknown "+id);
        n++;
    }
    Rules.Match match = new Rules.Match("gba",true);
    assert match.take("Nintendo Game Boy Advance");
    assert !match.take("Game Boy Advance") && match.ambiguous;
    assert match.take("GBA") && !match.ambiguous;
    assert !match.take("gba") && match.ambiguous;
    assert !match.take("Nintendo 3DS") && match.ambiguous;
    for (String s: new String[]{"..", "other", "", "Android/data", "abc", "/", "N64\\n", "TorBox"}) assert Rules.group(Rules.key(s)).isEmpty();
    System.out.println("PASS: op5, "+n+" unique canonical/alias identifiers, exact precedence, ambiguity and unsafe input rejection.");
  }
}'''
(r/'RulesTest.java').write_text(src)
sp.run(['java','-ea','RulesTest.java'],cwd=r,check=True)

work.cleanup()
