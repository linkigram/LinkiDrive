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
    #[serde(default)]
    pub(crate) source: Option<(i64, String)>,
    pub attempts: u32,
    #[serde(default)]
    cluster_retried: bool,
    #[serde(skip)]
    pub running: bool,
}
const CLUSTER: &str = "MTPROTO_CLUSTER_INVALID";
impl Job {
    fn confirmed_upload(&self) -> u64 {
        (self.item.parts.len() as u64)
            .saturating_mul(self.item.chunk)
            .min(self.item.size)
    }
    pub(crate) fn restore_progress(&mut self) {
        if self.upload {
            self.done = self.confirmed_upload();
        }
        // Older versions left the first cluster rejection permanently failed.
        if self.status == "failed" && self.error == CLUSTER && !self.cluster_retried {
            self.status = "queued".into();
            self.cluster_retried = true;
        }
    }
    fn cluster_retry(&self) -> bool {
        self.error == CLUSTER && !self.cluster_retried
    }
    pub(crate) fn new(item: Item, path: PathBuf, upload: bool) -> Self {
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
            source: None,
            attempts: 0,
            cluster_retried: false,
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
    pub(crate) fn enqueue(self: &Arc<Self>, job: Job) -> Result<()> {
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
                    j.cluster_retried = false;
                    if j.error != CLUSTER {
                        j.error.clear()
                    }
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
            let reconnect = job.error == CLUSTER;
            if reconnect {
                job.cluster_retried = true;
            }
            job.error.clear();
            let v = self.clone();
            let j = job.clone();
            tokio::spawn(async move {
                let mut job = j;
                let result = async {
                    if reconnect {
                        v.td.recover_cluster().await?;
                    }
                    v.process(&mut job).await
                }
                .await;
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
            if j.upload {
                j.done = j.confirmed_upload();
            }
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
                    j.status = if j.cluster_retry() {
                        j.cluster_retried = true;
                        retry = Some(2);
                        "waiting"
                    } else if flood.is_some() || (network && j.attempts < 4) {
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
                // Network counters include the encrypted frame overhead. A part
                // is complete only after TDLib confirms the message.
                let end = base.saturating_add(j.item.chunk).min(j.item.size);
                j.done = base
                    .saturating_add(bytes)
                    .min(end.saturating_sub((end.saturating_sub(base)).div_ceil(100)));
                j.speed = (bytes as f64 / start.elapsed().as_secs_f64()) as u64;
                let data = j.public();
                drop(jobs);
                (self.emit)("progress", data);
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rejected() -> Job {
        let item = Item {
            id: "fixture".into(),
            name: "test.bin".into(),
            parent: String::new(),
            folder: false,
            favorite: false,
            size: 9626,
            chunk: 8192,
            date: 0,
            parts: vec![],
        };
        let mut job = Job::new(item, PathBuf::new(), true);
        job.status = "failed".into();
        job.done = job.item.size;
        job.error = CLUSTER.into();
        job
    }
    #[test]
    fn legacy_rejection_retries_once_and_drops_unconfirmed_bytes() {
        let mut old = json!(rejected());
        old.as_object_mut().unwrap().remove("cluster_retried");
        let mut job: Job = serde_json::from_value(old).unwrap();
        assert!(job.cluster_retry());
        job.restore_progress();
        assert_eq!(job.status, "queued");
        assert_eq!(job.done, 0);
        job.status = "failed".into();
        let mut restored: Job = serde_json::from_value(json!(job)).unwrap();
        restored.restore_progress();
        assert!(!restored.cluster_retry());
        assert_eq!(restored.status, "failed");
    }
    #[test]
    fn keep_confirmed_parts_and_respect_pause() {
        let mut job = rejected();
        job.item.parts.push(7);
        job.status = "paused".into();
        job.restore_progress();
        assert_eq!(job.done, 8192);
        assert_eq!(job.status, "paused");
        job.item.parts.push(9);
        job.status = "failed".into();
        job.error = "INTEGRITY".into();
        job.restore_progress();
        assert_eq!(job.done, 9626);
        assert_eq!(job.status, "failed");
        assert_eq!(job.item.parts, [7, 9]);
    }
}
