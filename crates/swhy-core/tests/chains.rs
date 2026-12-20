use swhy_core::{query::{query,Request},response::Response};

#[test]
fn regression_survives_move() {
 let dir=fixtures::build("fx-chain");
 let req=Request::new(&dir,"Sources/UI/Cell.swift",(3,3));
 let Response::History(h)=query(&req) else {panic!()};
 assert_eq!(h.events.iter().find(|e|e.task.as_deref()==Some("IOS-100")).unwrap().caused,["IOS-200"],"{h:?}");
 assert_eq!(h.protected_lines[0].broke_before,["IOS-100"]);
 assert_eq!(Response::History(h),query(&req));
}
