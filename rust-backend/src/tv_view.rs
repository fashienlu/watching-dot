use super::*;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(serde::Serialize, PartialEq, Debug)]
struct Screen {
    id: u32,
    #[serde(rename = "virtual")]
    is_virtual: bool,
}

// Android 11 screencap -d takes physical IDs. Never pass a logical virtual ID to it.
fn screens(text: &str) -> Option<Vec<Screen>> {
    let mut result = Vec::new();
    let mut logical = None;
    for line in text.lines().map(str::trim) {
        if let Some(id) = line.strip_prefix("mDisplayId=") {
            logical = Some(id.parse::<u32>().ok()?);
        }
        if !line.starts_with("mBaseDisplayInfo=DisplayInfo{") { continue; }
        let id = logical.take()?;
        let info = line.rsplit_once(", displayId ")?.1;
        if info.split(',').next()?.parse::<u32>().ok()? != id { return None; }
        let kind = info.rsplit_once(", type ")?.1.split(',').next()?;
        let is_virtual = kind == "VIRTUAL";
        if (id == 0 && kind == "INTERNAL") || (id != 0 && is_virtual) {
            if result.iter().any(|s: &Screen| s.id == id) { return None; }
            result.push(Screen { id, is_virtual });
        }
    }
    result.iter().any(|s| !s.is_virtual).then_some(result)
}

struct Clip(std::path::PathBuf);
impl Drop for Clip {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

fn virtual_preview(id: u32, cancelled: &AtomicBool) -> Option<Vec<u8>> {
    let exe = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join(r"Microsoft\WinGet\Packages\Genymobile.scrcpy_Microsoft.Winget.Source_8wekyb3d8bbwe\scrcpy-win64-v5.0.1\scrcpy.exe");
    let path = std::env::temp_dir().join(format!("wd-view-{:032x}.mp4",rand::random::<u128>()));
    std::fs::File::create_new(&path).ok()?;
    let clip = Clip(path);
    let mut child = Command::new(exe).creation_flags(0x08000000)
        .env("ADB", ADB).env_remove("ADB_SERVER_SOCKET").env_remove("SCRCPY_SERVER_PATH")
        .env("ANDROID_ADB_SERVER_ADDRESS","127.0.0.1").env("ANDROID_ADB_SERVER_PORT","5037")
        .args(["-s", TV.address, "--no-control", "--no-audio", "--no-power-on",
               "--no-playback", "--max-size=1280", "--max-fps=8", "--time-limit=1"])
        .arg(format!("--display-id={id}")).arg("-r").arg(&clip.0)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let until = Instant::now() + Duration::from_secs(9);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < until && !cancelled.load(Ordering::Relaxed) =>
                std::thread::sleep(Duration::from_millis(60)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&clip.0).ok()?.take(8_388_609).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 8_388_608 && bytes.get(4..8) == Some(&b"ftyp"[..])).then_some(bytes)
}

fn capture(target: &str, cancelled: &AtomicBool) -> Option<Response> {
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = BUSY.try_lock().ok()?;
    identify(&TV)?;
    let raw = run(&TV, args(&["shell","dumpsys","display"]), 1024*1024)?;
    let rows = screens(std::str::from_utf8(&raw).ok()?)?;
    if cancelled.load(Ordering::Relaxed) { return None; }
    if target == "displays" { return Some(Json(rows).into_response()); }
    let screen = rows.iter().find(|s| s.id.to_string() == target)?;
    let (mime, bytes) = if screen.is_virtual {
        ("video/mp4", virtual_preview(screen.id, cancelled)?)
    } else {
        let bytes = run(&TV, args(&["exec-out","screencap","-p"]), 12*1024*1024)?;
        dimension(&bytes)?;
        ("image/png", bytes)
    };
    Some(([(header::CONTENT_TYPE,mime)],bytes).into_response())
}

struct Cancel(std::sync::Arc<AtomicBool>);
impl Drop for Cancel {
    fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); }
}

pub(super) async fn view(peer: SocketAddr, h: &HeaderMap, target: String) -> Response {
    let direct = peer.ip().to_canonical();
    let private = (direct.is_loopback() || matches!(direct, std::net::IpAddr::V4(ip) if ip.is_private()))
        && !["forwarded","x-forwarded-for","x-forwarded-host","x-real-ip","x-forwarded-proto"].iter().any(|k|h.contains_key(*k));
    if !private || !h.get("x-wd-view").is_some_and(|v|v=="1")
        || !h.get("sec-fetch-site").is_some_and(|v|v=="same-origin") {
        return StatusCode::FORBIDDEN.into_response();
    }
    if target != "displays" && target.parse::<u32>().is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let guard = Cancel(Default::default());
    let cancelled = guard.0.clone();
    let mut response = tokio::task::spawn_blocking(move ||capture(&target,&cancelled))
        .await.ok().flatten().unwrap_or_else(||fault(StatusCode::SERVICE_UNAVAILABLE,"无法读取电视屏幕，请重新检测。"));
    response.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("private, no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_existing_displays() {
        let main = "mDisplayId=0\nmBaseDisplayInfo=DisplayInfo{\"TV\", displayId 0, type INTERNAL, x}\n";
        assert_eq!(screens(main).unwrap().len(),1);
        let other = "mDisplayId=72\nmBaseDisplayInfo=DisplayInfo{\"V\", displayId 72, type VIRTUAL, x}\n";
        assert_eq!(screens(&format!("{main}{other}")).unwrap()[1],Screen{id:72,is_virtual:true});
        assert!(screens(other).is_none());
        assert!(screens(&format!("{main}{other}{other}")).is_none());
        assert!(screens(&main.replace("INTERNAL","UNKNOWN")).is_none());
    }
}
