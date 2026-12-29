fn begin_activity(id:usize, target:i32, visible:bool) {
  session(|s| {
    let mut p=Panel::attach(&mut s.panels,target,true,true,false);
    assert!(!p.retired && p.companion);
    p.resumed=true;
    if visible {p.frames.presented(Instant::now());}
    s.panels.insert(id,p);
  });
}
#[test]
fn lower_launch_targets_default_when_present_and_keeps_controls_on_lower_panel(){
 let _guard=TEST_LOCK.lock().unwrap();
 let rig=Rig::setup(false);
 let mut probe=Probe::new();
 session(|s|{
    s.panels.get_mut(&OWNER).unwrap().display=LOWER;
    s.panels.get_mut(&OWNER).unwrap().request=None;
    let mut displays=vec![display::Display{id:LOWER,width:1240,height:1080},display::Display{id:3,width:1920,height:1080},display::Display{id:0,width:1920,height:1080}];
    display::destinations(LOWER,&mut displays);
    assert_eq!(displays.iter().map(|d|d.id).collect::<Vec<_>>(),[0]);
 });
 let (launch,replacing,_,token)=probe.tick(false,true,None);
 assert!(launch && !replacing && probe.next.is_none() && token.is_some());
 let outcome=router_test::route(LOWER,vec![(0,1920,1080,2)],token,probe.next.is_none(),true,true);
 assert_eq!(outcome,(Some(Route::Activity),vec![("activity",0)]));
 begin_activity(2,0,true);
 assert_eq!(probe.tick(false,false,Some(Route::Activity)),(false,false,true,None));
 session(|s|{assert_eq!(s.role(OWNER),Role::Controls);assert_eq!(s.role(2),Role::Hero);});
 // A non-presentable default display rejects the overlay so the same probe falls back to Activity.
 let (launch,replacing,_,token)=probe.tick(true,false,None);
 assert!(launch && replacing && token.is_some());
 begin_activity(3,0,true);
 assert_eq!(probe.tick(false,false,Some(Route::Activity)),(false,false,true,None));
 session(|s|{assert_eq!(s.role(OWNER),Role::Controls);assert_eq!(s.role(3),Role::Hero);});
 // Also cover a firmware which accepts Presentation on display zero.
 let (_,_,_,token)=probe.tick(true,false,None);
 let token=token.unwrap();
 *rig.driver.size.lock().unwrap()=[1920,1080];
 attach(JNIEnv(0),0,token as i64,0,JObject(1));
 rig.expect(Event::New([1920,1080]));
 rig.expect(Event::Drawn(Role::Solo,vec![],[1920,1080]));
 rig.step();
 rig.expect(Event::Drawn(Role::Hero,vec![],[1920,1080]));
 session(|s|{assert_eq!(s.role(OWNER),Role::Controls);});
 probe.tick(false,false,Some(Route::Presentation));
 let (launch,_,_,next_token)=probe.tick(true,false,None);
 assert!(launch && next_token.is_none());
 rig.step(); rig.expect(Event::DroppedSurface);rig.expect(Event::DroppedWindow);
 detach(JNIEnv(0),0,token as i64);
 begin_activity(4,0,true);
 session(|s|{assert_eq!(s.role(OWNER),Role::Controls);assert_eq!(s.role(4),Role::Hero);});
}
#[test]
fn repeat_256_alternating_reconnects_with_late_callbacks(){
 let _guard=TEST_LOCK.lock().unwrap();
 let r=Rig::setup(false);
 let mut probe=Probe::new();
 session(|s|s.panels.get_mut(&OWNER).unwrap().request=None);
 let mut activity_id=next_id();
 begin_activity(activity_id,LOWER,true);
 probe.tick(false,true,Some(Route::Activity));
 for n in 0..256 {
    let (launch,replacing,_,token)=probe.tick(true,false,None);
    assert!(launch && replacing);
    let token=token.unwrap();
    session(|s|{assert!(s.panels.remove(&activity_id).unwrap().retired);});
    attach(JNIEnv(0),0,token as i64,LOWER,JObject(1));
    r.expect(Event::New([1240,1080]));
    r.expect(Event::Drawn(Role::Solo,vec![],[1240,1080]));
    detach(JNIEnv(0),0,token as i64-1);
    touch(JNIEnv(0),0,token as i64-1,15.,20.,20.,20.);
    r.step();
    r.expect(Event::Drawn(Role::Controls,vec![],[1240,1080]));
    assert_eq!(probe.tick(false,false,Some(Route::Presentation)), (false,false,false,Some(token)));
    session(|s|{assert_eq!(s.role(OWNER),Role::Hero);});
    assert_eq!(probe.tick(true,false,None),(true,false,false,None));
    if n%2==0 { r.step(); } else {r.permits.send(Err("late swap failure".to_owned())).unwrap();}
    r.expect(Event::DroppedSurface);r.expect(Event::DroppedWindow);
    detach(JNIEnv(0),0,token as i64);
    activity_id=next_id();
    begin_activity(activity_id,LOWER,true);
    assert_eq!(probe.tick(false,false,Some(Route::Activity)),(false,false,false,None));
    session(|s| {assert_eq!(s.panels.len(),2);assert_eq!(s.role(OWNER),Role::Hero);assert_eq!(s.role(activity_id),Role::Controls);});
 }
}
#[test]
fn stall_disarms_controls_and_failed_restart_uses_activity(){
 let _guard=TEST_LOCK.lock().unwrap();
 let r=Rig::setup(false);
 let mut probe=Probe::new();
 r.linked();
 assert_eq!(probe.tick(false,true,Some(Route::Presentation)),(false,false,false,Some(TOKEN)));
 session(|s|{
    s.panels.get_mut(&TOKEN).unwrap().frames.presented(Instant::now()-GRACE-Duration::from_millis(5));
    assert_eq!(s.role(OWNER),Role::Solo);
 });
 let (launch,_,_,token)=probe.tick(false,true,None);
 let token=token.unwrap();
 assert!(launch && token!=TOKEN);
 r.step(); r.end();
 attach(JNIEnv(0),0,token as i64,LOWER,JObject(1));
 r.expect(Event::New([1240,1080]));r.expect(Event::Drawn(Role::Solo,vec![],[1240,1080]));
 r.permits.send(Err("rollback".into())).unwrap();
 r.expect(Event::DroppedSurface);r.expect(Event::DroppedWindow);
 detach(JNIEnv(0),0,token as i64);
 assert_eq!(probe.tick(false,true,Some(Route::Presentation)),(true,false,false,None));
 begin_activity(2,LOWER,true);
 session(|s|{ assert_eq!(s.role(OWNER),Role::Hero);assert_eq!(s.role(2),Role::Controls);});
}
#[test]
fn same_token_128_surface_recreations_release_prior_window_before_restart(){
 let _guard=TEST_LOCK.lock().unwrap();
 let r=Rig::setup(false);
 for n in 0..128 {
    r.linked();
    if n%2==0{r.permits.send(Err("abandoned".into())).unwrap();}
    else {session(|s|{s.panels.get_mut(&OWNER).unwrap().request=None;});r.step();}
    r.end();
    session(|s|{s.panels.get_mut(&OWNER).unwrap().request=Some(TOKEN);assert_eq!(s.panels.len(),1);});
 }
}
fn set_fresh_host_04()->(Rig,Probe){
 let r = Rig::setup(false);
 session(|s|s.panels.get_mut(&OWNER).unwrap().request=None);
 (r,Probe::new())
}
fn launch_04(probe:&mut Probe,manual:bool,w:i32,h:i32)->usize{
 let (launch,_,_,token)=probe.tick(manual,!manual,None);
 assert!(launch && probe.next.is_none()==!manual && token.is_some());
 let displays=vec![(0,1920,1080,2),(4,w,h,2)];
 let result=router_test::route(0,displays.clone(),token,probe.next.is_none(),true,true);
 assert_eq!(result,(Some(Route::Presentation),vec![("presentation",4)]));
 let result=router_test::route(0,displays,token,probe.next.is_none(),false,true);
 assert_eq!(result,(Some(Route::Activity),vec![("presentation",4),("activity",4)]));
 token.unwrap()
}
fn frame_04(r:&Rig,probe:&mut Probe,t:usize,w:i32,h:i32){
 *r.driver.size.lock().unwrap()=[w,h];
 let size=[w as u32,h as u32];
 attach(JNIEnv(0),0,t as i64,4,JObject(1));
 r.expect(Event::New(size));
 r.expect(Event::Drawn(Role::Solo,vec![],size));
 r.step();r.expect(Event::Drawn(Role::Controls,vec![],size));
 assert_eq!(probe.tick(false,false,Some(Route::Presentation)),(false,false,false,Some(t)));
 session(|s| {assert_eq!(s.role(OWNER),Role::Hero);assert_eq!(s.panels[&t].display,4);});
}
fn end_04(r:&Rig,t:usize){
 r.step();r.expect(Event::DroppedSurface);r.expect(Event::DroppedWindow);
 detach(JNIEnv(0),0,t as i64);
}
#[test]
fn topology_04_clean_and_retired_activity_swaps_and_stale_callbacks(){
 let _guard=TEST_LOCK.lock().unwrap();
 for (w,h) in [(1080,1240),(1240,1080)] {
  let (r,mut probe)=set_fresh_host_04();
  let first=launch_04(&mut probe,false,w,h);
  frame_04(&r,&mut probe,first,w,h);
  let (launch,_,_,token)=probe.tick(true,false,None);
  assert!(launch && token.is_none() && probe.next==Some(Route::Activity));
  end_04(&r,first);
  let old=next_id();
  begin_activity(old,4,true);
  probe.tick(false,false,Some(Route::Activity));
  let second=launch_04(&mut probe,true,w,h);
  session(|s|{assert!(s.panels[&old].retired);s.panels.get_mut(&old).unwrap().frames.presented(Instant::now());});
  frame_04(&r,&mut probe,second,w,h);
  let late=next_id();
  session(|s| {
    let mut automatic=Panel::attach(&mut s.panels,4,true,true,false);
    assert!(automatic.retired);
    automatic.frames.presented(Instant::now());
    s.panels.insert(late,automatic);
  });
  detach(JNIEnv(0),0,first as i64);
  touch(JNIEnv(0),0,first as i64,5.,9.,8.,12.);
  attach(JNIEnv(0),0,first as i64,4,JObject(1));
  r.expect(Event::DroppedWindow);
  r.step();r.expect(Event::Drawn(Role::Controls,vec![],[w as u32,h as u32]));
  assert_eq!(probe.tick(false,true,Some(Route::Activity)),(false,true,false,Some(second)));
  assert_eq!(probe.next,Some(Route::Presentation));
  session(|s|{assert_eq!(s.role(OWNER),Role::Hero);assert!(!s.panels[&second].retired);});
  probe.tick(true,false,None);
  end_04(&r,second);
 }
}

fn warm_companion_04(){
 session(|s|{
    s.panels.get_mut(&OWNER).unwrap().activity_launch=Some(54);
    let mut existing=Panel::attach_activity(&mut s.panels,4,Some(54),true,false);
    assert!(!existing.retired);
    existing.frames.presented(Instant::now());
    s.panels.insert(55,existing);
 });
}
#[test]
fn topology_04_warm_relaunch_with_hidden_activity_retries_automatic_presentation(){
 let _guard=TEST_LOCK.lock().unwrap();
 for (w,h) in [(1080,1240),(1240,1080)] {
  let (r,mut probe)=set_fresh_host_04();
  warm_companion_04();
  session(|s|{
   let mut new=Panel::attach_activity(&mut s.panels,0,None,true,false);
   new.resumed=true;
   new.frames.presented(Instant::now());
   assert!(s.panels[&55].retired);
   s.panels.insert(OWNER,new);
  });
  let t=launch_04(&mut probe,false,w,h);
  frame_04(&r,&mut probe,t,w,h);
  probe.tick(true,false,None);end_04(&r,t);
 }
}
#[test]
fn topology_04_late_activity_before_surface_is_retired(){
 let _guard=TEST_LOCK.lock().unwrap();
 for (w,h) in [(1080,1240),(1240,1080)] {
  let (r,mut probe)=set_fresh_host_04();
  warm_companion_04();
  let t=launch_04(&mut probe,true,w,h);
  session(|s|{
    let mut delayed=Panel::attach_activity(&mut s.panels,4,Some(54),true,false);
    assert!(delayed.retired);
    delayed.frames.presented(Instant::now());
    s.panels.insert(56,delayed);
  });
  frame_04(&r,&mut probe,t,w,h);
  probe.tick(true,false,None);end_04(&r,t);
 }
}
