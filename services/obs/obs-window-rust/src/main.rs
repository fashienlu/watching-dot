#![windows_subsystem = "windows"]
use std::{env, fs, io, os::windows::ffi::OsStrExt, path::{Path,PathBuf}, ptr, thread, time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

type H = isize;
type Enumerate = unsafe extern "system" fn(H,isize)->i32;
#[link(name="user32")]
unsafe extern "system" {
 fn EnumWindows(callback:Enumerate,arg:isize)->i32;
 fn GetWindowThreadProcessId(hwnd:H,pid:*mut u32)->u32;
 fn GetWindow(hwnd:H,cmd:u32)->H;
 fn GetWindowTextW(hwnd:H,buf:*mut u16,n:i32)->i32;
 fn GetClassNameW(hwnd:H,buf:*mut u16,n:i32)->i32;
 fn IsWindowVisible(hwnd:H)->i32;
 fn IsIconic(hwnd:H)->i32;
 fn PostMessageW(hwnd:H,msg:u32,w:usize,l:isize)->i32;
 fn IsWindow(hwnd:H)->i32;
 fn ShowWindowAsync(hwnd:H,cmd:i32)->i32;
 fn SetForegroundWindow(hwnd:H)->i32;
}
#[link(name="kernel32")]
unsafe extern "system" {
 fn OpenProcess(access:u32,inherit:i32,pid:u32)->H;
 fn CloseHandle(h:H)->i32;
 fn QueryFullProcessImageNameW(h:H,flags:u32,buf:*mut u16,n:*mut u32)->i32;
 fn ProcessIdToSessionId(pid:u32,out:*mut u32)->i32;
 fn MoveFileW(src:*const u16,dst:*const u16)->i32;
}
#[link(name="version")]
unsafe extern "system" {
 fn GetFileVersionInfoSizeW(name:*const u16,handle:*mut u32)->u32;
 fn GetFileVersionInfoW(name:*const u16,handle:u32,len:u32,data:*mut u8)->i32;
 fn VerQueryValueW(data:*const u8,sub:*const u16,buf:*mut *const u32,len:*mut u32)->i32;
}

fn wide(path:&Path)->Vec<u16>{path.as_os_str().encode_wide().chain(Some(0)).collect()}
fn session(pid:u32)->Option<u32>{
 let mut id=0;
 (unsafe{ProcessIdToSessionId(pid,&mut id)}!=0).then_some(id)
}
fn image(pid:u32)->Option<PathBuf>{
 let h=unsafe{OpenProcess(0x1000,0,pid)};
 if h==0{return None}
 let mut v=vec![0;32_768];let mut n=v.len() as u32;
 let ok=unsafe {QueryFullProcessImageNameW(h,0,v.as_mut_ptr(),&mut n)};
 unsafe{CloseHandle(h)};
 if ok==0{return None}
 use std::os::windows::ffi::OsStringExt;
 Some(std::ffi::OsString::from_wide(&v[..n as usize]).into())
}
fn window_pid(hwnd:H)->u32{let mut id=0; unsafe{GetWindowThreadProcessId(hwnd,&mut id)};id}
fn window_name<const N:usize>(hwnd:H,cls:bool)->String{
 let mut data=[0;N];
 let len=unsafe{if cls{GetClassNameW(hwnd,data.as_mut_ptr(),N as i32)}else{GetWindowTextW(hwnd,data.as_mut_ptr(),N as i32)}};
 String::from_utf16_lossy(&data[..len.max(0) as usize])
}
fn unique<F:FnMut(H)->bool>(mut f:F)->H{
 unsafe extern "system" fn cb<F:FnMut(H)->bool>(h:H, raw:isize)->i32{
  let (f,selected,count)=unsafe{&mut *(raw as *mut (F,H,usize))};
  if f(h){*selected=h;*count+=1}
  1
 }
 let mut state=(&mut f,0,0);
 unsafe{EnumWindows(cb::<&mut F>, (&mut state as *mut _) as isize)};
 if state.2==1{state.1}else{0}
}
fn find(pid:i32,profile:&str)->H{
 if pid<=0{return 0}
 let pid=pid as u32;
 if !session(pid).zip(session(std::process::id())).is_some_and(|(a,b)|a==b){return 0}
 let Some(home)=env::var_os("USERPROFILE") else {return 0};
 let expected=PathBuf::from(home).join("AI").join("obs-dual-capture").join(profile).join("bin").join("64bit").join("obs64.exe");
 if !image(pid).is_some_and(|p|p.to_string_lossy().eq_ignore_ascii_case(&expected.to_string_lossy())){return 0}
 unique(|h|window_pid(h)==pid && unsafe{GetWindow(h,4)}==0 && window_name::<240>(h,false).get(..4).is_some_and(|s|s.eq_ignore_ascii_case("OBS ")))
}
fn qt_6_11(path:&Path)->bool {
 let w=wide(path);let mut ignored=0;
 let n=unsafe{GetFileVersionInfoSizeW(w.as_ptr(),&mut ignored)};
 if !(52..=8*1024*1024).contains(&n){return false}
 let mut aligned=vec![0u32;(n as usize).div_ceil(4)];
 let data=aligned.as_mut_ptr().cast::<u8>();
 if unsafe{GetFileVersionInfoW(w.as_ptr(),0,n,data)}==0{return false}
 let mut fixed=ptr::null();let mut len=0;
 if unsafe{VerQueryValueW(data,[92u16,0].as_ptr(),&mut fixed,&mut len)}==0 || fixed.is_null() || len<52{return false}
 let sig=unsafe{fixed.read_unaligned()};let major_minor=unsafe{fixed.add(2).read_unaligned()};
 sig==0xfeef04bd && major_minor==0x0006000b
}
fn find_tray(main:H)->H{
 let id=window_pid(main);
 if id==0 || !image(id).and_then(|path|path.parent().map(|p|p.join("Qt6Core.dll"))).is_some_and(|p|qt_6_11(&p)){return 0}
 unique(|h|window_pid(h)==id && window_name::<100>(h,false)=="QTrayIconMessageWindow" && window_name::<150>(h,true).contains("TrayIconMessageWindowClass"))
}
fn visible(h:H)->bool{unsafe{IsWindowVisible(h)!=0}}
fn iconic(h:H)->bool{unsafe{IsIconic(h)!=0}}
fn current(h:H)->&'static str{if h==0{"missing"}else if visible(h)&&!iconic(h){"visible"}else{"hidden"}}
fn reached(h:H, action:&str)->bool{if action=="show"{visible(h)&&!iconic(h)}else{!visible(h)}}
fn foreground(h:H,action:&str){if action=="show"{unsafe{SetForegroundWindow(h)};}}
fn toggle(h:H, action:&str)->&'static str{
 if h==0{return "missing"}
 if reached(h,action){foreground(h,action);return "ok"}
 if action=="show" && visible(h) && iconic(h) {
  if unsafe{ShowWindowAsync(h,9)}==0{return "unconfirmed"}
 } else {
  let tray=find_tray(h);
  if tray==0 || unsafe{PostMessageW(tray,0x8065,0,0x400)}==0{return "unconfirmed"}
 }
 let start=Instant::now();let mut stable=0;
 loop{
  if unsafe{IsWindow(h)}==0{return "missing"}
  if reached(h,action){stable+=1;if stable>=2{foreground(h,action);return "ok"}}else{stable=0}
  thread::sleep(Duration::from_millis(72));
  if start.elapsed().as_millis()>=4900{return "unconfirmed"}
 }
}
fn epoch()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64}
struct Request<'a>{nonce:&'a str,target:&'a str,action:&'a str,desktop:i32,camera:i32}
fn parse(s:&str,now:u64)->Result<Request<'_>,i32>{
 let v=s.trim().split('|').collect::<Vec<_>>();
 if v.len()!=6 || v[0].len()!=32 || !v[0].bytes().all(|b|b.is_ascii_hexdigit()) || v[1].is_empty() || !v[1].bytes().all(|b|b.is_ascii_digit()){return Err(2)}
 let until=v[1].parse::<i64>().map_err(|_|2)?;
 let desktop=v[4].trim().parse::<i32>().map_err(|_|2)?;
 let camera=v[5].trim().parse::<i32>().map_err(|_|2)?;
 let until=until as u64;
 if !(now..=now.saturating_add(15_000)).contains(&until){return Err(3)}
 let target=v[2];let action=v[3];
 if !matches!(target,"both"|"obs-desktop"|"obs-camera"){return Err(4)}
 if !matches!(action,"query"|"show"|"hide") || target=="both" && action!="query"{return Err(5)}
 Ok(Request{nonce:v[0],target,action,desktop,camera})
}
fn atomically_reply(path:&Path,data:&str)->io::Result<()>{
 let next=path.with_extension("txt.next");
 fs::write(&next,data)?;
 if unsafe{MoveFileW(wide(&next).as_ptr(),wide(path).as_ptr())}==0{return Err(io::Error::last_os_error())}
 Ok(())
}
fn run(data:&Path,fixture:bool)->Result<(),i32>{
 let req=data.join("obs-window-request.txt");
 let bytes=match fs::read(req){Ok(v)=>v,Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(()),Err(_)=>return Err(7)};
 let text=std::str::from_utf8(&bytes).map_err(|_|7)?.trim_start_matches('\u{feff}');
 let q=parse(text,epoch())?;
 // Fixture irrevocably substitutes absent windows. No Win32 target lookup is performed.
 let (d,c)=if fixture{(0,0)}else{(find(q.desktop,"Desktop"),find(q.camera,"Camera"))};
 let result=if q.action=="query"{"ok"}else{toggle(if q.target=="obs-desktop"{d}else{c},q.action)};
 let path=data.join(format!("obs-window-reply-{}.txt",q.nonce));
 atomically_reply(&path,&format!("{}|{}|{}|{}",q.nonce,result,current(d),current(c))).map_err(|_|7)
}
fn main(){
 let args=env::args_os().skip(1).collect::<Vec<_>>();
 let scope=match args.as_slice(){
  []=>env::current_exe().ok().and_then(|p|p.parent().map(|p|(p.join("data"),false))),
  [flag,path] if flag=="--fixture"=>{
   let p=PathBuf::from(path);
   if p.is_absolute() && fs::read_to_string(p.join("fixture-only.flag")).as_deref().ok()==Some("OBS-WINDOW-FIXTURE"){Some((p,true))}else{None}
  },
  _=>None
 };
 let code=scope.map_or(7, |(p,f)|run(&p,f).err().unwrap_or(0));
 std::process::exit(code);
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test]fn request_validation(){
  let n="0123456789abcdef0123456789abcdef";
  assert!(parse(&format!("{n}|200|both|query|0|0"),100).is_ok());
  assert_eq!(parse(&format!("{n}|99|both|query|0|0"),100).err(),Some(3));
  assert_eq!(parse(&format!("{n}|15101|both|query|0|0"),100).err(),Some(3));
  assert_eq!(parse(&format!("{n}|200|bad|query|0|0"),100).err(),Some(4));
  assert_eq!(parse(&format!("{n}|200|both|show|0|0"),100).err(),Some(5));
  assert_eq!(parse(&format!("../bad|200|both|query|0|0"),100).err(),Some(2));
 }
}
