use std::{fs::{self,OpenOptions},io::{self,Write},path::Path};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum State { Running, Stopped, Abnormal }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action { Start, Stop, Restart }
#[derive(Debug)]
pub(crate) enum ApplyError { Conflict, Io(io::Error) }
impl From<io::Error> for ApplyError {
    fn from(error: io::Error) -> Self { Self::Io(error) }
}

fn redirected(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    { m.file_attributes() & 0x400 != 0 }
    #[cfg(not(windows))]
    { m.file_type().is_symlink() }
}

pub(crate) fn supervisor_fresh(root: &Path, now_ms: u64) -> bool {
    use std::io::Read;
    if !root.is_absolute() { return false; }
    if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !redirected(&m)) { return false; }
    let path = root.join("proxy.supervisor");
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !redirected(&m) && m.len() == 13) {
        return false;
    }
    let Ok(file) = fs::File::open(path) else {return false};
    let mut value=String::new();
    if file.take(14).read_to_string(&mut value).is_err() || value.len()!=13 || !value.bytes().all(|c|c.is_ascii_digit()) { return false; }
    value.parse::<u64>().ok().and_then(|time| now_ms.checked_sub(time)).is_some_and(|age| age <= 25_000)
}

pub(crate) fn restart_confirmed(root: &Path, id: u128) -> bool {
    use std::io::Read;
    let marker = root.join("proxy.restarted");
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && !redirected(&m) && m.len() == 32) {
        return false;
    }
    let Ok(file) = fs::File::open(marker) else { return false };
    let mut value = String::new();
    file.take(33).read_to_string(&mut value).is_ok() && value == format!("{id:032x}")
}
pub(crate) fn apply(root: &Path, state: State, action: Action, id: u128) -> Result<(), ApplyError> {
    if !matches!((state, action), (State::Running, Action::Stop | Action::Restart) | (State::Stopped, Action::Start)) {
        return Err(ApplyError::Conflict);
    }
    if !root.is_absolute() { return Err(ApplyError::Conflict); }
    let root_meta = fs::symlink_metadata(root)?;
    if !root_meta.is_dir() || redirected(&root_meta) { return Err(ApplyError::Conflict); }
    let (name, bytes) = match action {
        Action::Start => {
            let pause = root.join("proxy.paused");
            let m = fs::symlink_metadata(&pause)?;
            if !m.is_file() || redirected(&m) { return Err(ApplyError::Conflict); }
            return fs::remove_file(pause).map_err(ApplyError::from)
        }
        Action::Stop => ("proxy.paused", Vec::new()),
        Action::Restart => ("proxy.restart", format!("{id:032x}").into_bytes()),
    };
    let target = root.join(name);
    match fs::symlink_metadata(&target) {
        Ok(ref m) if !m.is_file() || redirected(m) || action == Action::Stop => return Err(ApplyError::Conflict),
        Ok(_) => {},
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.into()),
    }
    let tmp = root.join(format!(".intent-{id:032x}.tmp"));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| fs::rename(&tmp, &target));
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result.map_err(ApplyError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with_root(name: &str, f: impl FnOnce(&Path)) {
        let root=std::env::temp_dir().join(format!("wd-proxy-intent-{}-{name}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        f(&root);
        for entry in fs::read_dir(&root).unwrap() {
            let entry=entry.unwrap();
            if entry.file_type().unwrap().is_dir() {fs::remove_dir(entry.path()).unwrap()} else {fs::remove_file(entry.path()).unwrap()}
        }
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn heartbeat_accepts_recent_exact_timestamp_only() {
        with_root("heartbeat",|root| {
            let now=1_800_000_000_000;
            let marker=root.join("proxy.supervisor");
            assert!(!supervisor_fresh(root,now));
            fs::write(&marker,(now-5000).to_string()).unwrap();
            assert!(supervisor_fresh(root,now));
            fs::write(&marker,(now-25001).to_string()).unwrap();
            assert!(!supervisor_fresh(root,now));
            fs::write(&marker,(now+1).to_string()).unwrap();
            assert!(!supervisor_fresh(root,now));
            fs::write(&marker,"not-a-counter").unwrap();
            assert!(!supervisor_fresh(root,now));
        });
    }
    #[test]
    fn enforces_all_nine_state_action_combinations() {
        for state in [State::Running, State::Stopped, State::Abnormal] {
            for action in [Action::Start, Action::Stop, Action::Restart] {
                with_root(&format!("{state:?}-{action:?}"),|root| {
                    let pause=root.join("proxy.paused");
                    if state == State::Stopped { fs::write(&pause,[]).unwrap(); }
                    let result=apply(root,state,action,1);
                    let permitted=matches!((state,action),(State::Running,Action::Stop|Action::Restart)|(State::Stopped,Action::Start));
                    assert_eq!(result.is_ok(),permitted);
                    if !permitted { assert!(matches!(result,Err(ApplyError::Conflict))); }
                    assert_eq!(pause.exists(),(state==State::Stopped && action != Action::Start) || (state==State::Running && action==Action::Stop));
                });
            }
        }
    }
    #[test]
    fn writes_exact_restart_format_and_replaces_prior_request() {
        with_root("generation",|root| {
            apply(root,State::Running,Action::Restart,0x1234).unwrap();
            apply(root,State::Running,Action::Restart,0x5678).unwrap();
            assert_eq!(fs::read(root.join("proxy.restart")).unwrap(),b"00000000000000000000000000005678");
            assert_eq!(fs::read_dir(root).unwrap().count(),1);
        });
    }
    #[test]
    fn malformed_marker_is_left_untouched() {
        with_root("malformed",|root| {
            fs::create_dir(root.join("proxy.paused")).unwrap();
            assert!(matches!(apply(root,State::Stopped,Action::Start,1),Err(ApplyError::Conflict)));
            assert!(root.join("proxy.paused").is_dir());
        });
    }
}
