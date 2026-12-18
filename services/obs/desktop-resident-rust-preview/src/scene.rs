use super::*;
const MONITORS:[(&str,&str,i64);2]=[("Dot Desktop DXGI Main","TF-G240",1920),("Dot Desktop DXGI Side","27G7S-PRO",0)];
fn add(out:&mut Vec<Value>,t:&str,data:Value){out.push(json!({"request":t,"data":data}));}
fn ensure_input(out:&mut Vec<Value>,s:&str,name:&str,kind:&str,settings:Value,fixture:&mut Value,audio:Option<u8>)->Res<i64>{
 add(out,"GetInputList",json!({}));
 let item=fixture["inputs"][name].as_object().ok_or_else(||bad("fixture input entry absent"))?;
 let id=item.get("sceneItemId").and_then(Value::as_i64).ok_or_else(||bad("fixture scene item ID missing"))?;
 if item.get("exists")==Some(&Value::Bool(true)){
  add(out,"SetInputSettings",json!({"inputName":name,"inputSettings":settings,"overlay":false}));
  add(out,"GetSceneItemId",json!({"sceneName":s,"sourceName":name}));
  if item.get("inScene")!=Some(&Value::Bool(true)){
    add(out,"CreateSceneItem",json!({"sceneName":s,"sourceName":name,"sceneItemEnabled":true}));
  }
 }else{
  add(out,"CreateInput",json!({"sceneName":s,"inputName":name,"inputKind":kind,"inputSettings":settings,"sceneItemEnabled":true}));
 }
 fixture["inputs"][name]["exists"]=true.into(); fixture["inputs"][name]["inScene"]=true.into();
 if let Some(track)=audio{
  add(out,"SetInputAudioTracks",json!({"inputName":name,"inputAudioTracks":{"1":true,"2":track==2,"3":track==3,"4":false,"5":false,"6":false}}));
 }
 Ok(id)
}
fn body(f:&Value)->Res<Value>{
 let mut calls=vec![];let mut store=f.clone();
 let scene=f["scene"].as_str().filter(|x|!x.is_empty()).ok_or_else(||bad("fixture has no usable scene"))?;
 add(&mut calls,"GetVideoSettings",json!({}));
 if f["canvas"]["baseWidth"]!=3840||f["canvas"]["baseHeight"]!=1080{return Err(bad("Desktop canvas differs").into())}
 let settings=json!({"method":1,"capture_cursor":true});
 ensure_input(&mut calls,scene,MONITORS[0].0,"monitor_capture",settings,&mut store,None)?;
 add(&mut calls,"GetInputPropertiesListPropertyItems",json!({"inputName":MONITORS[0].0,"propertyName":"monitor_id"}));
 let list=f["properties"].as_array().ok_or_else(||bad("fixture monitor disclosure absent"))?;
 let mut ids=vec![];
 for (name,device,x) in MONITORS{
  let matches:Vec<_>=list.iter().filter(|i|i["itemEnabled"]==true&&i["itemName"].as_str().is_some_and(|n|n.contains(device))).collect();
  if matches.len()!=1{return Err(bad("Desktop monitor missing or ambiguous").into())}
  let settings=json!({"method":1,"monitor_id":matches[0]["itemValue"],"capture_cursor":true});
  let id=ensure_input(&mut calls,scene,name,"monitor_capture",settings,&mut store,None)?;
  ids.push(id);
  add(&mut calls,"SetSceneItemTransform",json!({"sceneName":scene,"sceneItemId":id,"sceneItemTransform":{"positionX":x,"positionY":0,"alignment":5,"boundsType":"OBS_BOUNDS_SCALE_INNER","boundsAlignment":0,"boundsWidth":1920,"boundsHeight":1080}}));
  add(&mut calls,"SetSceneItemEnabled",json!({"sceneName":scene,"sceneItemId":id,"sceneItemEnabled":true}));
 }
 add(&mut calls,"GetSceneItemList",json!({"sceneName":scene}));
 for z in f["sceneItems"].as_array().into_iter().flatten(){
  match z["sourceName"].as_str(){
   Some("Dot Dual Display")=>add(&mut calls,"RemoveSceneItem",json!({"sceneName":scene,"sceneItemId":z["sceneItemId"]})),
   Some("Dot Display 1"|"Dot Display 2")=>add(&mut calls,"SetSceneItemEnabled",json!({"sceneName":scene,"sceneItemId":z["sceneItemId"],"sceneItemEnabled":false})),
   _=>{}
  }
 }
  for id in ids{
  let attempts=f["readyAfter"][id.to_string()].as_u64().unwrap_or(1).max(1).min(25);
  for _ in 0..attempts.min(24){add(&mut calls,"GetSceneItemTransform",json!({"sceneName":scene,"sceneItemId":id}));}
  if attempts>24{return Err(bad("desktop monitor source never initialized").into())}
 }
 ensure_input(&mut calls,scene,"Dot PC sound","wasapi_output_capture",json!({"device_id":"default"}),&mut store,Some(2))?;
 ensure_input(&mut calls,scene,"Dot PC microphone","wasapi_input_capture",json!({"device_id":"default"}),&mut store,Some(3))?;
 Ok(json!(calls))
}
pub fn fixture(p:&Path)->Res<Value>{let f=fixture_dir(p)?; let cases=data(&f.join("scene-tests.json"))?;let a=cases.as_array().ok_or_else(||bad("missing synthetic scenes"))?;Ok(json!(a.iter().map(|f|match body(f){Ok(v)=>json!({"ok":true,"calls":v}),Err(_)=>json!({"ok":false})}).collect::<Vec<_>>()))}
