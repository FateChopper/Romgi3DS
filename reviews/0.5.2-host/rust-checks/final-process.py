from pathlib import Path
import subprocess as sp,fnmatch,re
for folder in ['peer/beta','romgi']:
    patterns=re.findall(r"^\s+- '([^']+)'",Path(folder+'/.github/workflows/device.yml').read_text().split("permissions:")[0],re.M)
    for target in ['src/android/presentation.rs','src/model.rs','src/art.rs','src/grid_ui.rs','src/audio.rs']:
        matched=any(fnmatch.fnmatchcase(target,pattern) for pattern in patterns)
        print(folder,target,'triggers',matched)
        assert matched==(folder=='romgi')
    src=Path(folder+'/src/android.rs').read_text()
    seed=src[src.index('fn next_id()'):src.index('static SESSION:')]
    body='''#![allow(dead_code)]
use std::{time::Instant,sync::Mutex,collections::HashMap};
#[path="__DISPLAY__"] mod display;
use display::Panel;
__SEED__
fn main(){
 let lead=next_id();
 let fresh=next_id();
 assert_eq!(fresh,lead+1);
 let mut panels=HashMap::new();
 let mut owner=Panel::attach_activity(&mut panels,0,None,true,false);
 owner.activity_launch=Some(fresh);
 owner.request=Some(fresh);
 owner.resumed=true;
 panels.insert(lead,owner);
 let Some(prior)=std::env::args().nth(1) else {println!("{fresh}");return};
 let replay=Panel::attach_activity(&mut panels,4,Some(prior.parse().unwrap()),true,false);
 let ignored=replay.retired;
 panels.insert(next_id(),replay);
 let presentation=Panel::attach(&mut panels,4,true,true,false);
 println!("{} {}",ignored,!presentation.retired);
}'''.replace('__SEED__',seed).replace('__DISPLAY__',str(Path(folder+'/src/display.rs').resolve()))
    exe='rust-checks/final-epoch'
    sp.run(['rustc','--edition=2021','-Aunused_imports','-','-o',exe],input=body,text=True,check=True)
    successes=0
    for _ in range(100):
        generation=sp.check_output([exe],text=True).strip()
        results=sp.check_output([exe,generation],text=True).strip()
        assert results in ['true true','false false']
        successes+=results=='true true'
    print(folder,'process pairs rejecting stale intents and retaining Presentation:',successes,'/ 100')
    assert successes==(100 if folder=='romgi' else 0)
