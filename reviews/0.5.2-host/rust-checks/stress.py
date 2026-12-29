from pathlib import Path
src=Path("../romgi/src")
a=(src/'android.rs').read_text()
h=Path('harness.rs').read_text()
def seg(t,l,r):
    i=t.index(l)
    return t[i:t.index(r,i)]
h=h.replace("    exit: bool,","    exit: bool,\n    reconnect: bool,")
s=seg(a,'        let mut launch = false;', '        let launch_id = data.panels[&id].activity_launch;')
h+='\nuse display::GRACE;\n'+seg(a,"fn next_id()", "static SESSION")
h+="""
use display::Retry;
struct Probe {next:Option<Route>, retry: Retry, probe:Instant}
impl Probe {
    fn new() -> Self {
        for _ in 0..512 {next_id();}
        Self {next:None,retry:Retry::Detect,probe:Instant::now()}
    }
    fn tick(&mut self, manual:bool, elapsed:bool, result:Option<Route>)->(bool,bool,bool,Option<usize>){
        session(|data| {
            let id=OWNER;
            let companion=false;
            data.model.reconnect=manual;
            let (tx,result_rx)=channel::<(usize,String,Option<Route>)>();
            if result.is_some() {tx.send((data.panels[&id].activity_launch.unwrap_or_default(),String::new(),result)).unwrap()}
            let mut probe=if elapsed {Instant::now()-GRACE} else {self.probe};
            let mut retry=self.retry;
"""+s+"""
            self.retry=retry;
            self.next=if launch {next} else {retry.next(false)};
            self.probe=probe;
            (launch,replacing,close,token)
        })
    }
}
"""
Path("stress.rs").write_text(h+Path('additional.rs').read_text())
Path('router.rs').write_text(seg(a,'fn open_other(', 'fn paste('))
Path('stress.rs').write_text(Path('stress.rs').read_text()+"\nmod router_test;\n")
