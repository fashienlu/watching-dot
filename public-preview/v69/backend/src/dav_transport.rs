// Isolated read-only transport candidate. Not registered in the production service.
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::windows::{io::{AsRawHandle, FromRawHandle, OwnedHandle}, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rand::{RngCore, rngs::OsRng};


use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
struct WorkerJob(OwnedHandle);
impl WorkerJob {
    fn new() -> io::Result<Self> {
        // The unnamed handle is not inheritable.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe { SetInformationJobObject(
            job.0.as_raw_handle(), JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) } == 0 { return Err(io::Error::last_os_error()); }
        Ok(job)
    }
    fn attach(&self, child: &Child) -> io::Result<()> {
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub struct Worker {
    _job: WorkerJob,
    child: Child,
    addr: SocketAddr,
    auth: String,
}

impl Worker {
    // Caller must locally verify the executable and revalidate the approved directory
    // immediately before calling. This transport does not authorize directory selection.
    pub fn start(executable: &Path, approved: &Path) -> io::Result<Self> {
        if !executable.is_absolute() || !approved.is_absolute() || !approved.is_dir() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid executable or folder"));
        }
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = socket.local_addr()?;
        let mut random = [0u8; 32];
        OsRng.try_fill_bytes(&mut random).map_err(|_| io::Error::other("random source"))?;
        let password = hex::encode(random);
        let auth = STANDARD.encode(format!("wd:{password}"));
        let mut command = Command::new(executable);
        command.args(["serve", "webdav"]).arg(approved)
            .args(["--addr", &addr.to_string(), "--read-only", "--config", "NUL", "--vfs-cache-mode", "off"])
            .env_clear().env("RCLONE_USER", "wd").env("RCLONE_PASS", password)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .creation_flags(0x08000000);
        for name in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(name) { command.env(name, value); }
        }
        drop(socket);
        let job = WorkerJob::new()?;
        let mut child = command.spawn()?;
        if let Err(error) = job.attach(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        let mut worker = Self { _job: job, child, addr, auth };
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if worker.child.try_wait()?.is_some() {
                return Err(io::Error::other("WebDAV worker exited"));
            }
            // Credentials are unique per start. No file data will be fetched by this probe.
            if worker.probe(false) == Ok(401) && worker.probe(true) == Ok(200) && worker.child.try_wait()?.is_none() {
                return Ok(worker);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "WebDAV worker did not become ready"))
    }
    fn probe(&self, auth: bool) -> Result<u16, ()> {
        let limit = Duration::from_millis(150);
        let mut socket = TcpStream::connect_timeout(&self.addr, limit).map_err(|_| ())?;
        socket.set_read_timeout(Some(limit)).map_err(|_| ())?;
        socket.set_write_timeout(Some(limit)).map_err(|_| ())?;
        write!(socket, "HEAD / HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n", self.addr).map_err(|_| ())?;
        if auth { write!(socket, "Authorization: Basic {}\r\n", self.auth).map_err(|_| ())?; }
        write!(socket, "\r\n").map_err(|_| ())?;
        let mut head = String::new();
        let mut reader = BufReader::new(socket);
        use std::io::Read;
        (&mut reader).take(128).read_line(&mut head).map_err(|_| ())?;
        head.split_ascii_whitespace().nth(1).ok_or(())?.parse().map_err(|_| ())
    }
    pub fn ready(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none() && self.probe(true) == Ok(200))
    }
    pub fn stop(&mut self) -> io::Result<()> {
        if self.child.try_wait()?.is_none() {
            if let Err(e) = self.child.kill() {
                if self.child.try_wait()?.is_none() { return Err(e); }
            }
            self.child.wait()?;
        }
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) { let _ = self.stop(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "use isolated fixture with WD_DAV_TEST_RCLONE set explicitly"]
    fn private_worker_stop_and_restart() {
        let exe = std::path::PathBuf::from(std::env::var_os("WD_DAV_TEST_RCLONE").unwrap());
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let folder = std::env::temp_dir().join(format!("wd-dav-worker-{}", hex::encode(nonce)));
        std::fs::create_dir(&folder).unwrap();
        let mut first = Worker::start(&exe, &folder).unwrap();
        assert_eq!(first.probe(false), Ok(401));
        assert_eq!(first.probe(true), Ok(200));
        first.stop().unwrap();
        assert!(first.child.try_wait().unwrap().is_some());
        let next = Worker::start(&exe, &folder).unwrap();
        assert_eq!(next.probe(true), Ok(200));
        assert_ne!(first.auth, next.auth);
        drop(next);
        std::fs::remove_dir(&folder).unwrap();
    }
}

