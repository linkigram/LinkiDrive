use super::*;
use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;
#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub upload: bool,
    pub item: Item,
    pub path: PathBuf,
    pub status: String,
    pub error: String,
    pub done: u64,
    pub speed: u64,
    pub modified: u128,
    pub attempts: u32,
    #[serde(skip)]
    pub running: bool,
}
impl Job {
    fn new(item: Item, path: PathBuf, upload: bool) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            item,
            path,
            upload,
            status: "queued".into(),
            error: String::new(),
            done: 0,
            speed: 0,
            modified: 0,
            attempts: 0,
            running: false,
        }
    }
    pub fn public(&self) -> V {
        json!({"id":self.id,"name":self.item.name,"size":self.item.size,"upload":self.upload,"status":self.status,"error":self.error,"done":self.done,"speed":self.speed})
    }
}
impl Vault {
    pub fn upload(self: &Arc<Self>, path: PathBuf, parent: String) -> Result<()> {
        let m = path.metadata()?;
        ensure!(m.is_file(), "FILE");
        let item = Item {
            id: Uuid::new_v4().to_string(),
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| anyhow!("NAME"))?
                .into(),
            parent,
            folder: false,
            favorite: false,
            size: m.len(),
            date: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64,
            chunk: if self.premium { 256 << 20 } else { 128 << 20 },
            parts: vec![],
        };
        self.index
            .lock()
            .unwrap()
            .validate(&Event::Put(item.clone()))?;
        let mut job = Job::new(item, path, true);
        job.modified = m.modified()?.duration_since(UNIX_EPOCH)?.as_nanos();
        self.enqueue(job)
    }
    pub fn download(self: &Arc<Self>, id: &str, dir: PathBuf) -> Result<()> {
        let item = self
            .index
            .lock()
            .unwrap()
            .items
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow!("ITEM"))?;
        ensure!(!item.folder && valid_name(&item.name), "FILE");
        let path = dir.join(&item.name);
        ensure!(!path.exists(), "EXISTS");
        self.enqueue(Job::new(item, path, false))
    }
    fn enqueue(self: &Arc<Self>, job: Job) -> Result<()> {
        self.db.save("jobs", &job.id, &job)?;
        self.jobs.lock().unwrap().push(job);
        self.schedule();
        Ok(())
    }
    pub fn queue(&self) -> V {
        V::Array(self.jobs.lock().unwrap().iter().map(Job::public).collect())
    }
    fn notify(&self) {
        (self.emit)("queue", self.queue())
    }
    pub fn control(self: &Arc<Self>, id: &str, action: &str) -> Result<()> {
        {
            let mut jobs = self.jobs.lock().unwrap();
            let j = jobs
                .iter_mut()
                .find(|j| j.id == id)
                .ok_or_else(|| anyhow!("JOB"))?;
            match action {
                "pause" if matches!(j.status.as_str(), "active" | "queued" | "waiting") => {
                    j.status = "paused".into();
                    j.speed = 0
                }
                "resume" if matches!(j.status.as_str(), "paused" | "failed" | "waiting") => {
                    j.status = "queued".into();
                    j.attempts = 0;
                    j.error.clear()
                }
                "cancel" if j.status != "committing" => j.status = "cancelled".into(),
                _ => bail!("JOB"),
            }
            if j.status == "cancelled" && !j.running {
                self.db.remove("jobs", id)?;
                self.clean(j);
                jobs.retain(|j| j.id != id)
            } else {
                self.db.save("jobs", id, j)?
            }
        }
        self.schedule();
        Ok(())
    }
    pub fn schedule(self: &Arc<Self>) {
        if !self.live.load(Ordering::Acquire) {
            return;
        }
        let mut jobs = self.jobs.lock().unwrap();
        let slots = self
            .limit
            .load(Ordering::Relaxed)
            .saturating_sub(jobs.iter().filter(|j| j.running).count());
        for job in jobs
            .iter_mut()
            .filter(|j| !j.running && j.status == "queued")
            .take(slots)
        {
            job.running = true;
            job.status = "active".into();
            job.error.clear();
            let v = self.clone();
            let j = job.clone();
            tokio::spawn(async move {
                let mut job = j;
                let result = v.process(&mut job).await;
                v.finish(job, result)
            });
        }
        drop(jobs);
        self.notify()
    }
    fn finish(self: &Arc<Self>, job: Job, result: Result<()>) {
        let mut retry = None;
        {
            let mut jobs = self.jobs.lock().unwrap();
            let j = jobs.iter_mut().find(|j| j.id == job.id).unwrap();
            j.item = job.item;
            j.running = false;
            j.speed = 0;
            if result.is_ok() || j.status == "cancelled" {
                if result.is_ok() {
                    (self.emit)("completed", json!(j.item.name))
                }
                self.clean(j);
                if let Err(e) = self.db.remove("jobs", &j.id) {
                    (self.emit)("warning", json!(e.to_string()))
                }
                jobs.retain(|j| j.id != job.id);
            } else {
                if j.status != "paused" && j.status != "queued" {
                    let error = result.err().unwrap().to_string();
                    let flood = error
                        .strip_prefix("FLOOD_WAIT_")
                        .and_then(|s| s.parse::<u64>().ok());
                    let network = matches!(
                        error.as_str(),
                        "NETWORK" | "TD_500" | "TIMEOUT" | "UPDATES_LOST"
                    );
                    j.error = error;
                    j.status = if flood.is_some() || (network && j.attempts < 4) {
                        j.attempts += 1;
                        retry = Some(flood.unwrap_or(2u64.pow(j.attempts.min(6))).max(1));
                        "waiting"
                    } else {
                        "failed"
                    }
                    .into();
                }
                if let Err(e) = self.db.save("jobs", &j.id, j) {
                    (self.emit)("warning", json!(e.to_string()))
                }
            }
        }
        if let Some(wait) = retry {
            let v = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                {
                    let mut jobs = v.jobs.lock().unwrap();
                    if let Some(j) = jobs
                        .iter_mut()
                        .find(|j| j.id == job.id && j.status == "waiting")
                    {
                        j.status = "queued".into()
                    }
                }
                v.schedule()
            });
        }
        self.schedule()
    }
    pub(crate) fn checkpoint(&self, job: &Job, commit: bool) -> Result<()> {
        let mut jobs = self.jobs.lock().unwrap();
        let j = jobs.iter_mut().find(|j| j.id == job.id).unwrap();
        j.item = job.item.clone();
        ensure!(
            self.live.load(Ordering::Acquire) && j.status == "active",
            "INTERRUPTED"
        );
        if commit {
            j.status = "committing".into()
        }
        j.done = job.done;
        self.db.save("jobs", &j.id, j)?;
        drop(jobs);
        self.notify();
        Ok(())
    }
    pub(crate) fn meter<'a>(&'a self, job: &'a Job, base: u64) -> impl Fn(u64) -> bool + 'a {
        let start = Instant::now();
        let last = Mutex::new(start);
        move |bytes| {
            if !self.live.load(Ordering::Acquire) {
                return false;
            }
            let mut jobs = self.jobs.lock().unwrap();
            let Some(j) = jobs
                .iter_mut()
                .find(|j| j.id == job.id && j.status == "active")
            else {
                return false;
            };
            let mut tick = last.lock().unwrap();
            if tick.elapsed().as_millis() >= 250 {
                *tick = Instant::now();
                j.done = (base + bytes).min(j.item.size);
                j.speed = (bytes as f64 / start.elapsed().as_secs_f64()) as u64;
                let data = j.public();
                drop(jobs);
                (self.emit)("progress", data);
            }
            true
        }
    }
}
