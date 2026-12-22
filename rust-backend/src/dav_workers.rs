use std::{collections::HashMap,io,path::Path};
use super::dav_transport::Worker;

#[derive(Default)]
pub struct MountWorkers(HashMap<String,Worker>);
impl MountWorkers {
    pub fn active(&mut self,id:&str)->io::Result<bool>{
        match self.0.get_mut(id){
            Some(w) => w.ready(),
            _ => Ok(false),
        }
    }
    pub fn start(&mut self,id:&str,exe:&Path,approved:&Path)->io::Result<()>{
        if self.active(id)? {return Ok(())}
        self.pause(id)?;
        if self.0.len()>=16 {return Err(io::Error::other("worker capacity"))}
        let w=Worker::start(exe,approved)?;
        self.0.insert(id.into(),w);
        Ok(())
    }
    pub fn pause(&mut self,id:&str)->io::Result<()>{
        if let Some(w)=self.0.get_mut(id){w.stop()?;}
        self.0.remove(id);
        Ok(())
    }
    pub fn restart(&mut self,id:&str,exe:&Path,approved:&Path)->io::Result<()>{
        self.pause(id)?;
        self.start(id,exe,approved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local rclone fixture executable"]
    fn paths_pause_and_restart_independently(){
        let exe=std::path::PathBuf::from(std::env::var_os("WD_DAV_TEST_RCLONE").unwrap());
        let base=std::env::temp_dir().join(format!("wd-dav-multiple-{}",crate::random_token()));
        let a=base.join("a");let b=base.join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let a_file=a.join("keep.txt");std::fs::write(&a_file,"a").unwrap();
        let mut workers=MountWorkers::default();
        workers.start("a",&exe,&a).unwrap();
        workers.start("b",&exe,&b).unwrap();
        assert!(workers.active("a").unwrap()&&workers.active("b").unwrap());
        workers.pause("a").unwrap();
        assert!(!workers.active("a").unwrap()&&workers.active("b").unwrap());
        workers.restart("a",&exe,&a).unwrap();
        assert!(workers.active("a").unwrap()&&workers.active("b").unwrap());
        assert!(workers.restart("a",&exe,&base.join("absent")).is_err());
        assert!(!workers.active("a").unwrap()&&workers.active("b").unwrap());
        drop(workers);
        assert_eq!(std::fs::read_to_string(&a_file).unwrap(),"a");
        std::fs::remove_file(a_file).unwrap();
        for p in [a,b,base]{std::fs::remove_dir(p).unwrap();}
    }
}

