use serde::Deserialize;
use std::{path::Path, time::{SystemTime, UNIX_EPOCH}};
use std::io::Read;
const MAX_BYTES: u64 = 512;
const MAX_AGE_MS: u64 = 45_000;
const MAX_SKEW_MS: u64 = 3_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Receipt {
    version: u8,
    source: String,
    observed_at_ms: u64,
    session_id: u32,
    state: String,
}
fn parse(input: &[u8], now: u64) -> Option<String> {
    if input.len() as u64 > MAX_BYTES { return None; }
    let r: Receipt = serde_json::from_slice(input).ok()?;
    if r.version != 1 || r.source != "obs-notifier-desktop" || r.session_id == 0 ||
        r.observed_at_ms > now.saturating_add(MAX_SKEW_MS) ||
        now.saturating_sub(r.observed_at_ms) > MAX_AGE_MS {
        return None;
    }
    match r.state.as_str() {
        "held" | "blocked" | "connected" | "unverified" | "obs_unavailable" |
        "disconnected" | "unconfirmed" | "mismatch" | "absent" => Some(r.state),
        _ => None,
    }
}
fn reparse(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))] {
        m.file_type().is_symlink()
    }
}
pub fn read(root: &Path) -> Option<String> {
    let folder = root.join("data");
    let dir = folder.join("obs-notifier-desktop");
    for p in [root, folder.as_path(), dir.as_path()] {
        let m = std::fs::symlink_metadata(p).ok()?;
        if !m.is_dir() || reparse(&m) { return None; }
    }
    let file = dir.join("desktop-receipt.json");
    let m = std::fs::symlink_metadata(&file).ok()?;
    if !m.is_file() || reparse(&m) || m.len() > MAX_BYTES { return None; }
    #[cfg(windows)]
    let f = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).custom_flags(0x0020_0000).open(&file).ok()?
    };
    #[cfg(not(windows))]
    let f = std::fs::File::open(&file).ok()?;
    if reparse(&f.metadata().ok()?) { return None; }
    let mut payload = Vec::new();
    f.take(MAX_BYTES + 1).read_to_end(&mut payload).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis().try_into().ok()?;
    parse(&payload, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(state: &str, stamp: u64, session: u32) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({"version":1,"source":"obs-notifier-desktop","observedAtMs":stamp,"sessionId":session,"state":state})).unwrap()
    }
    #[test]
    fn receipt_must_be_fresh_identified_and_bounded() {
        let now = 1_000_000;
        assert_eq!(parse(&record("connected",now,1),now).as_deref(),Some("connected"));
        assert_eq!(parse(&record("disconnected",now,1),now).as_deref(),Some("disconnected"));
        assert!(parse(&record("connected",now-45_001,1),now).is_none());
        assert!(parse(&record("connected",now+3_001,1),now).is_none());
        assert!(parse(&record("connected",now,0),now).is_none());
        assert!(parse(&record("unsupported",now,1),now).is_none());
        assert!(parse(&vec![b' ';513],now).is_none());
        assert!(parse(b"truncated",now).is_none());
    }
}