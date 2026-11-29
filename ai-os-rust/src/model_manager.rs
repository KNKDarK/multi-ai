use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    process::{Child, Command},
    sync::Mutex,
};

pub struct ChildGuard {
    child: Option<Child>,
}
impl ChildGuard {
    pub fn new(mut cmd: Command) -> std::io::Result<Self> {
        cmd.kill_on_drop(true);
        Ok(Self {
            child: Some(cmd.spawn()?),
        })
    }
    pub async fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill().await;
            let _ = c.wait().await;
        }
    }
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(c) = self.child.as_mut() {
            let _ = c.start_kill();
        }
    }
}
#[derive(Clone)]
pub struct ModelManager {
    inner: Arc<Mutex<State>>,
}
struct State {
    id: Option<String>,
    path: Option<PathBuf>,
    last: Instant,
    process: Option<ChildGuard>,
    swapped: bool,
}
impl ModelManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(State {
                id: None,
                path: None,
                last: Instant::now(),
                process: None,
                swapped: false,
            })),
        }
    }
    pub async fn load(
        &self,
        id: &str,
        path: PathBuf,
        binary: &str,
        port: u16,
        opts: &[String],
    ) -> Result<bool, String> {
        let mut s = self.inner.lock().await;
        if s.id.as_deref() == Some(id) && s.process.is_some() {
            s.last = Instant::now();
            s.swapped = false;
            return Ok(false);
        }
        let swap = s.id.is_some();
        if let Some(mut p) = s.process.take() {
            p.stop().await
        }
        let mut c = Command::new(binary);
        c.arg("--model")
            .arg(&path)
            .arg("--port")
            .arg(port.to_string())
            .arg("--jinja")
            .args(opts);
        let p = ChildGuard::new(c).map_err(|e| e.to_string())?;
        s.id = Some(id.into());
        s.path = Some(path);
        s.last = Instant::now();
        s.process = Some(p);
        s.swapped = swap;
        Ok(swap)
    }
    pub async fn evict_idle(&self, ttl: Duration) {
        let mut s = self.inner.lock().await;
        if s.id.is_some() && s.last.elapsed() > ttl {
            if let Some(mut p) = s.process.take() {
                p.stop().await
            }
            s.id = None;
            s.path = None;
        }
    }
    pub async fn swapped(&self) -> bool {
        self.inner.lock().await.swapped
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn drop_guard_terminates_child() {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 30"]);
        let mut g = ChildGuard::new(c).unwrap();
        g.stop().await;
        assert!(g.child.is_none());
    }
}
