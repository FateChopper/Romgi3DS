use super::*;
use display::{destinations,Display};
type Displays=Vec<(i32,i32,i32,i32)>;
type Attempts=Vec<(&'static str,i32)>;
struct State { screens: Displays, calls:Attempts, present:bool, allowed:bool, selected:i32 }
#[derive(Clone)]
struct AndroidApp(Arc<Mutex<State>>);
impl AndroidApp {fn run_on_java_main_thread(&self,task:Box<dyn FnOnce()+Send>){task()}}
struct Env<'a>(&'a mut State);
#[derive(Clone,Copy)] struct Obj(i32);
struct JObjectArray;
impl From<Obj> for JObjectArray {fn from(_:Obj)->Self{Self}}
enum JValue {Int(i32), Bool(u8), Long(i64), Ref}
impl From<&Obj> for JValue {fn from(_:&Obj)->Self{Self::Ref}}
impl From<i32> for JValue {fn from(x:i32)->Self{Self::Int(x)}}
impl From<&Obj> for Obj {fn from(x:&Obj)->Self{*x}}
impl Obj {
 fn l(self)->Result<Obj,()>{Ok(self)}
 fn i(self)->Result<i32,()>{Ok(self.0)}
 fn z(self)->Result<bool,()>{Ok(self.0!=0)}
}
fn with_activity<F,T>(app:&AndroidApp,f:F)->Option<T> where F:FnOnce(&mut Env,&Obj)->Result<T,()>{
 f(&mut Env(&mut app.0.lock().unwrap()),&Obj(0)).ok()
}
mod presentation {
 use super::*;
 pub(super) fn close(app: &AndroidApp){app.0.lock().unwrap().selected=-99;}
 pub(super) fn open(env:&mut Env,_:&Obj,dest:i32,token:usize)->Result<bool,()>{
    assert_ne!(token,0);
    env.0.calls.push(("presentation",dest));Ok(env.0.present)
 }
}
impl Env<'_> {
 fn new_string(&self,_:&str)->Result<Obj,()>{Ok(Obj(0))}
 fn new_object(&self,_:&str,_:&str,_:&[JValue])->Result<Obj,()>{Ok(Obj(0))}
 fn get_object_class(&self,_:&Obj)->Result<Obj,()>{Ok(Obj(0))}
 fn get_array_length(&self,_:&JObjectArray)->Result<i32,()>{Ok(self.0.screens.len() as i32)}
 fn get_object_array_element(&self,_:&JObjectArray,i:i32)->Result<Obj,()>{Ok(Obj(i))}
 fn auto_local(&self,o:Obj)->Obj{o}
 fn call_static_method(&self,_:&str,_:&str,_:&str,_:&[JValue])->Result<Obj,()>{Ok(Obj(0))}
 fn call_method(&mut self, o:impl Into<Obj>, method:&str,_:&str,args:&[JValue])->Result<Obj,()> {
    let o=o.into();
    let i=o.0 as usize;
    let r=match method{
      "getDisplayId"=>self.0.screens[i].0,
      "getPhysicalWidth"=>self.0.screens[i].1,
      "getPhysicalHeight"=>self.0.screens[i].2,
      "getMode"=>o.0,
      "getState"=>self.0.screens[i].3,
      "isActivityStartAllowedOnDisplay"=>self.0.allowed as i32,
      "setLaunchDisplayId"=>{let JValue::Int(dest)=args[0]else{panic!()}; self.0.selected=dest;0},
      "startActivity"=>{self.0.calls.push(("activity",self.0.selected));0},
      "putExtra"=>{assert!(matches!(args[1],JValue::Bool(1) | JValue::Long(1..)));0},
      "getSystemService"|"getDisplays"|"setClassName"|"addFlags"|"toBundle"=>0,
      _=>panic!("unsupported {method}"),
    };
    Ok(Obj(r))
 }
}
include!("router.rs");
pub(super) fn route(here:i32,screens:Displays, token:Option<usize>,auto:bool,present:bool,allowed:bool)->(Option<Route>,Attempts){
 let app=AndroidApp(Arc::new(Mutex::new(State{screens,calls:vec![],present,allowed,selected:-1})));
 let (tx,rx)=channel();
 let generation=session(|s|s.panels[&OWNER].activity_launch.unwrap());
 open_other(&app,here,token,generation,auto,false,tx);
 let (returned,_,attempted)=rx.recv().unwrap();
 assert_eq!(returned,generation);
 let calls=app.0.lock().unwrap().calls.clone();
 (attempted,calls)
}
#[test]
fn automatic_cold_start_both_orientations_with_hdmi_and_rejection(){
 let _guard=TEST_LOCK.lock().unwrap();
 for (w,h) in [(1240,1080),(1080,1240)]{
    let _r=Rig::setup(false);
    let mut probe=Probe::new();
    let (launch,replacing,_,token)=probe.tick(false,true,None);
    assert!(launch && !replacing && token.is_some() && probe.next.is_none());
    let screens=vec![(0,1920,1080,2),(4,1920,1080,2),(9,w,h,2)];
    assert_eq!(route(0,screens.clone(),token,probe.next.is_none(),true,false),(Some(Route::Presentation),vec![("presentation",9)]));
    assert_eq!(route(0,screens,token,probe.next.is_none(),false,true),(Some(Route::Activity),vec![("presentation",9),("activity",9)]));
    let (launch,_,_,token)=probe.tick(false,true,Some(Route::Presentation));
    assert!(launch && token.is_none() && probe.next==Some(Route::Activity));
    assert_eq!(route(0,vec![(9,w,h,2)],token,probe.next.is_none(),true,true),(Some(Route::Activity),vec![("activity",9)]));
 }
}
#[test]
fn cold_start_non_thor_uses_activity_then_manual_override_and_screen_sleep(){
 let _guard=TEST_LOCK.lock().unwrap();
 let _r=Rig::setup(false);
 let mut probe=Probe::new();
 let (launch,_,_,token)=probe.tick(false,true,None);
 assert!(launch && token.is_some() && probe.next.is_none());
 assert_eq!(route(0,vec![(9,744,648,2)],token,true,true,true),(Some(Route::Activity),vec![("activity",9)]));
 assert_eq!(route(0,vec![(9,1240,1080,1)],token,true,true,true),(None,vec![]));
 assert_eq!(route(0,vec![(9,1240,1080,0)],token,true,true,true),(Some(Route::Presentation),vec![("presentation",9)]));
 begin_activity(2,9,true);
 let (launch,replacing,_,manual)=probe.tick(true,false,Some(Route::Activity));
 assert!(launch && replacing && manual.is_some() && probe.next==Some(Route::Presentation));
 assert_eq!(route(0,vec![(9,744,648,2)],manual,probe.next.is_none(),true,true),(Some(Route::Presentation),vec![("presentation",9)]));
}

#[test]
fn queued_stale_work_skips_all_java_side_effects(){
 let _guard=TEST_LOCK.lock().unwrap();
 let _r=Rig::setup(false);
 let mut probe=Probe::new();
 let (_,_,_,old)=probe.tick(false,true,None);
 let old=old.unwrap();
 let (_,_,_,new)=probe.tick(true,false,None);
 let new=new.unwrap();
 assert_ne!(old,new);
 let app=AndroidApp(Arc::new(Mutex::new(State{screens:vec![(0,1920,1080,2),(4,1080,1240,2)],calls:vec![],present:true,allowed:true,selected:-1})));
 for token in [Some(old),None] {
  let (tx,rx)=channel();
  open_other(&app,0,token,old,false,false,tx);
  assert!(rx.try_recv().is_err());
  assert_eq!(app.0.lock().unwrap().selected,-1);
  assert!(app.0.lock().unwrap().calls.is_empty());
 }
 let (tx,rx)=channel();
 open_other(&app,0,Some(new),new,false,false,tx);
 assert_eq!(rx.recv().unwrap().2,Some(Route::Presentation));
 assert_eq!(app.0.lock().unwrap().selected,-99);
 assert_eq!(app.0.lock().unwrap().calls,vec![("presentation",4)]);
}
