use axum::http::{HeaderMap,HeaderValue,StatusCode,header};
use axum::response::{IntoResponse,Redirect,Response};
use std::net::{IpAddr,Ipv4Addr,SocketAddr};
use super::{Shared,authenticated_for,cookie,issue_session,same_origin};
fn ipv4(ip:IpAddr)->Option<Ipv4Addr>{
    match ip {IpAddr::V4(v)=>Some(v),IpAddr::V6(v)=>v.to_ipv4_mapped()}
}
fn self_browser(ip:Ipv4Addr,host:&str)->bool{
    ip==Ipv4Addr::LOCALHOST&&(host.eq_ignore_ascii_case("localhost:28446")||host=="127.0.0.1:28446")
}
fn lan_browser(_ip:Ipv4Addr,_host:&str)->bool{false}
pub async fn open(a:&Shared,h:&HeaderMap,peer:SocketAddr,local_listener:bool,head_only:bool)->Response{
    open_for(a,h,peer,local_listener,ConsoleUi::Existing,head_only).await
}
pub async fn open_desktop_react(a:&Shared,h:&HeaderMap,peer:SocketAddr,local_listener:bool,head_only:bool)->Response{
    if !local_listener || ipv4(peer.ip())!=Some(Ipv4Addr::LOCALHOST) {return StatusCode::NOT_FOUND.into_response()}
    if !same_origin(h)||h.get("sec-fetch-dest").is_some_and(|x|x!="document"){
        return StatusCode::FORBIDDEN.into_response()
    }
    open_for(a,h,peer,true,ConsoleUi::Desktop,head_only).await
}
#[derive(Clone,Copy)]
enum ConsoleUi { Existing, Desktop, ReactWeb }
pub async fn open_web_react(a:&Shared,h:&HeaderMap,peer:SocketAddr,local_listener:bool,head_only:bool)->Response{
    open_for(a,h,peer,local_listener,ConsoleUi::ReactWeb,head_only).await
}
async fn render(a:&Shared,h:&HeaderMap,ui:ConsoleUi)->Response{
    match ui{
        ConsoleUi::Existing=>super::flutter_preview::render(a,h).await,
        ConsoleUi::Desktop=>super::desktop_react::render(a,h,false).await,
        ConsoleUi::ReactWeb=>super::desktop_react::render(a,h,true).await,
    }
}
async fn open_for(a:&Shared,h:&HeaderMap,peer:SocketAddr,local_listener:bool,ui:ConsoleUi,head_only:bool)->Response{
    if authenticated_for(a,h,!head_only).await{
        let mut out=render(a,h,ui).await;
        if head_only{out.headers_mut().remove(header::SET_COOKIE);}
        return out
    }
    // A user-activated link may enter a trusted console from another site.
    // Subresources, frames, and automatic cross-site navigations remain denied.
    let direct_link=!h.contains_key(header::ORIGIN)
        && h.get("sec-fetch-mode").is_some_and(|x|x=="navigate")
        && h.get("sec-fetch-user").is_some_and(|x|x=="?1")
        && h.get("sec-fetch-dest").is_some_and(|x|x=="document");
    if (!same_origin(h)&&!direct_link)||h.get("sec-fetch-dest").is_some_and(|x|x!="document"){
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip=ipv4(peer.ip());
    let host=h.get(header::HOST).and_then(|v|v.to_str().ok()).unwrap_or("");
    let local=super::entry::from_serve(h,peer) || (local_listener && ip==Some(Ipv4Addr::LOCALHOST)) || (a.scope.private && ip.is_some_and(|ip|self_browser(ip,host)||lan_browser(ip,host)));
    if !local { return StatusCode::FORBIDDEN.into_response(); }
    let mut out=render(a,h,ui).await;
    if head_only{out.headers_mut().remove(header::SET_COOKIE);return out}
    if !out.status().is_success(){return out}
    let token=issue_session(a,None,false).await;
    out.headers_mut().append(header::SET_COOKIE,HeaderValue::from_str(&cookie("__Host-wd-rust",&token,28800)).expect("generated session cookie"));
    out
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn self_alias_refuses_other_sources_and_wrong_authority(){
        assert!(self_browser("127.0.0.1".parse().unwrap(),"127.0.0.1:28446"));
        assert!(!self_browser("127.0.0.1".parse().unwrap(),"192.168.50.7:28446"));
        assert!(!self_browser("192.168.50.8".parse().unwrap(),"192.168.50.7:28446"));
        assert!(!self_browser("10.8.0.2".parse().unwrap(),"10.8.0.1:28446"));
        assert!(!self_browser("100.100.20.2".parse().unwrap(),"100.100.20.1:28446"));
    }

}