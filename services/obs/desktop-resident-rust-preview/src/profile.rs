use super::*;
fn approved(folder:&str)->bool{
 let normalized=folder.replace('/',r"\");
 let Some(rest)=normalized.strip_prefix(r"D:\OBS_Replay\Managed\.recorder-staging\")else{return false};
 let a:Vec<_>=rest.split('\\').collect();a.len()==2&&a[1]=="Desktop"&&super::archive::run_name(a[0])
}
fn build(folder:&str,x264:bool,secret_fixture:&str)->Res<Value>{
 if !approved(folder)||secret_fixture.len()!=42||!secret_fixture.bytes().all(|c|c.is_ascii_hexdigit()){
    return Err(bad("invalid Desktop config staging scope").into())
 }
 let path=folder.replace('\\',"/");
 let input=["[General]","Name=Desktop","","[Video]","BaseCX=3840","BaseCY=1080","OutputCX=2880","OutputCY=810","FPSType=1","FPSInt=30","","[Audio]","SampleRate=48000","ChannelSetup=Stereo","","[Output]","Mode=Advanced","FilenameFormatting=Desktop-%CCYY-%MM-%DD_%hh-%mm-%ss","","[AdvOut]","RecType=Standard"];
 let mut basic=input.join("\n");
 basic.push_str(&format!("\nRecFilePath={path}\nFFOutputToFile=true\nFFFilePath={path}\nRecFormat2=mkv\nRecEncoder={}\nRecAudioEncoder=ffmpeg_aac\nRecTracks=7\nTrack1Bitrate=128\nTrack2Bitrate=128\nTrack3Bitrate=128\nRecSplitFile=true\nRecSplitFileType=Time\nRecSplitFileTime=30\nRecRB=true\nRecRBTime=60\nRecRBSize=160\nRecRBPrefix=Replay\nRecRBStreamOutput=false\n\n[SimpleOutput]\nFilePath={path}\n\n[Hotkeys]\nReplayBuffer={{\"ReplayBuffer.Save\":[{{\"shift\":true,\"control\":true,\"alt\":true,\"key\":\"OBS_KEY_S\"}}]}}\n", if x264{"obs_x264"}else{"h264_texture_amf"}));
 let user="[General]\nFirstRun=true\n[Basic]\nProfile=Desktop\nProfileDir=Desktop\n[BasicWindow]\nPreviewEnabled=true\nSysTrayEnabled=true\nSysTrayWhenStarted=true\n";
 let encoder=if x264{json!({"rate_control":"CBR","bitrate":8000,"preset":"veryfast","profile":"high","keyint_sec":2})}else{json!({"rate_control":"CBR","bitrate":8000,"preset":"balanced","keyint_sec":2,"pre_analysis":false})};
 let ws=json!({"server_enabled":true,"server_port":28615,"auth_required":true,"server_password":secret_fixture,"alerts_enabled":false,"first_load":false});
 let args=["--portable","--multi","--disable-shutdown-check","--minimize-to-tray","--profile","Desktop"];
 Ok(json!({"userIni":user,"basicIni":basic,"recordEncoder":encoder,"obsWebsocket":ws,"argv":args,"cwdSuffix":"Desktop/bin/64bit","vendorCopied":false}))
}
fn encode(secret:&str)->String{
 let bytes:Vec<_>=secret.encode_utf16().flat_map(|w|w.to_le_bytes()).collect();
 base64::engine::general_purpose::STANDARD.encode(bytes)
}
fn notifier(f:&Value)->Value{
 let obs=&f["obs"];let current=&f["settings"];
 if obs["server_enabled"]!=true{return json!({"state":"waiting for OBS"})}
 let Some(pass)=obs["server_password"].as_str().filter(|s|!s.is_empty()&&obs["server_port"]==28615&&obs["auth_required"]==true)else{return json!({"state":"unexpected authentication"})};
 let expected=encode(pass);
 let ids=f["ids"].as_array().cloned().unwrap_or_default();
 let owner=f["ownedPid"].as_u64();
 let cfg=current["ServerAddress"]=="ws://127.0.0.1:28615"&&current["Password"]==expected;
 let conn=ids.iter().any(|x|f["connections"].as_array().is_some_and(|l|l.iter().any(|p|p["pid"]==*x&&p["remote"]=="127.0.0.1:28615"&&p["state"]=="ESTABLISHED")));
 if conn&&cfg{
   let id=ids.first().and_then(Value::as_u64);
   return json!({"state":"connected","recordOwner":if ids.len()==1&&owner.is_none_or(|a|Some(a)==id){id}else{None}})
 }
 if !ids.is_empty()&&(ids.len()!=1||ids[0].as_u64()!=owner){return json!({"state":"unmanaged notifier"})}
 let mut s=current.clone();s["ServerAddress"]=json!("ws://127.0.0.1:28615");s["Password"]=json!(expected);
 s["IsManuallyConnected"]=true.into();s["IsCloseOnOBSClosing"]=true.into();
 json!({"state":"prepare start","normalTaskStopRequired":!ids.is_empty(),"rawProcessKill":false,"vendorSettings":s})
}
pub fn fixture(path:&Path)->Res<Value>{
 let root=fixture_dir(path)?;let f=data(&root.join("desktop-profile-fixture.json"))?;
 let a=f["profiles"].as_array().ok_or_else(||bad("fixture profile list absent"))?;
 let b=f["notifier"].as_array().ok_or_else(||bad("fixture notifier list absent"))?;
 Ok(json!({"profiles":a.iter().map(|v|build(v["folder"].as_str().unwrap_or_default(),v["x264"]==true,v["syntheticPass"].as_str().unwrap_or_default()).ok()).collect::<Vec<_>>(),"notifier":b.iter().map(notifier).collect::<Vec<_>>() }))
}
