use super::*;
use linkidrive_crypto::Range;
use std::{
    fs::File,
    io::{Cursor, Seek, SeekFrom},
    time::UNIX_EPOCH,
};
use tokio::{fs, task::spawn_blocking};
fn check_source(j: &Job) -> Result<()> {
    let m = j.path.metadata()?;
    ensure!(
        m.len() == j.item.size
            && m.modified()?.duration_since(UNIX_EPOCH)?.as_nanos() == j.modified,
        "CHANGED"
    );
    Ok(())
}
fn bounds(i: &Item, n: u64) -> Range<'_> {
    let start = n * i.chunk;
    Range {
        id: &i.id,
        size: i.size,
        start,
        end: (start + i.chunk).min(i.size),
    }
}
impl Vault {
    fn cached(&self, j: &Job, n: usize) -> PathBuf {
        self.dir.join(format!("{}-{n}.part", j.id))
    }
    pub(crate) fn clean(&self, j: &Job) {
        #[cfg(target_os = "android")]
        if j.upload {
            if let (Some(root), Some(parent)) = (self.dir.parent(), j.path.parent()) {
                if parent.parent() == Some(root.join("uploads").as_path()) {
                    let _ = std::fs::remove_file(&j.path);
                    let _ = std::fs::remove_dir(parent);
                }
            }
        }
        if !j.upload {
            for n in 0..j.item.parts.len() {
                let _ = std::fs::remove_file(self.cached(j, n));
            }
        }
    }
    pub(crate) async fn process(&self, j: &mut Job) -> Result<()> {
        if let Some((n, unique)) = j.source.clone() {
            if self
                .index
                .lock()
                .unwrap()
                .log
                .values()
                .any(|e| matches!(e,Event::Put(i) if i.id==j.item.id))
            {
                return Ok(());
            }
            if j.item.parts.len() as u64 == j.item.size.div_ceil(j.item.chunk)
                && !j.item.parts.is_empty()
            {
                self.checkpoint(j, true)?;
                return self.commit(Event::Put(j.item.clone())).await;
            }
            let (fid, path) = self.source_file(j, n, &unique).await?;
            j.path = path;
            let result = async {
                j.modified = j
                    .path
                    .metadata()?
                    .modified()?
                    .duration_since(UNIX_EPOCH)?
                    .as_nanos();
                self.transfer(j).await
            }
            .await;
            self.td.forget(fid).await;
            return result;
        }
        self.transfer(j).await
    }
    async fn transfer(&self, j: &mut Job) -> Result<()> {
        if j.upload {
            if self.index.lock().unwrap().items.contains_key(&j.item.id) {
                return Ok(());
            }
            check_source(j)?;
            while (j.item.parts.len() as u64) < j.item.size.div_ceil(j.item.chunk) {
                self.checkpoint(j, false)?;
                let i = j.item.clone();
                let path = j.path.clone();
                let k = self.key.clone();
                let temp = tempfile::Builder::new()
                    .suffix(".ld")
                    .tempfile_in(&self.dir)?;
                let file = temp.reopen()?;
                let n = i.parts.len() as u64;
                let base = n * i.chunk;
                spawn_blocking(move || -> Result<()> {
                    let mut input = File::open(path)?;
                    input.seek(SeekFrom::Start(base))?;
                    k.stream(input, file, bounds(&i, n), false)
                })
                .await??;
                check_source(j)?;
                let message = self
                    .td
                    .doc(self.chat, temp.path(), "LD1", self.meter(j, base))
                    .await?;
                j.item.parts.push(message);
                j.done = (base + j.item.chunk).min(j.item.size);
                self.checkpoint(j, false)?;
            }
            check_source(j)?;
            self.checkpoint(j, true)?;
            self.commit(Event::Put(j.item.clone())).await
        } else {
            ensure!(!j.path.exists(), "EXISTS");
            ensure!(
                j.item.chunk > 0
                    && j.item.chunk <= 256 << 20
                    && j.item.parts.len() as u64 == j.item.size.div_ceil(j.item.chunk),
                "INTEGRITY"
            );
            for (n, msg) in j.item.parts.iter().enumerate() {
                self.checkpoint(j, false)?;
                let part = self.cached(j, n);
                let base = n as u64 * j.item.chunk;
                if !part.exists() {
                    let m = self.message(*msg).await?;
                    let (fid, p) = self
                        .td
                        .download(&m, j.item.chunk + 8192, self.meter(j, base))
                        .await?;
                    let tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
                    let res = fs::copy(p, tmp.path()).await;
                    self.td.forget(fid).await;
                    res?;
                    tmp.persist(&part)?;
                }
                j.done = (base + j.item.chunk).min(j.item.size);
            }
            self.checkpoint(j, true)?;
            let parts: Vec<_> = (0..j.item.parts.len()).map(|n| self.cached(j, n)).collect();
            let k = self.key.clone();
            let i = j.item.clone();
            let target = j.path.clone();
            // Android exports every published file via MediaStore. Keep partial
            // plaintext outside that directory until integrity checks finish.
            #[cfg(target_os = "android")]
            let staging = self.dir.clone();
            #[cfg(not(target_os = "android"))]
            let staging = target.parent().ok_or_else(|| anyhow!("PATH"))?.to_owned();
            let result = spawn_blocking(move || -> Result<()> {
                let mut out = tempfile::NamedTempFile::new_in(staging)?;
                for (n, p) in parts.iter().enumerate() {
                    k.stream(File::open(p)?, &mut out, bounds(&i, n as u64), true)?
                }
                out.as_file().sync_all()?;
                out.persist_noclobber(target)?;
                Ok(())
            })
            .await?;
            if result.is_err() {
                self.clean(j)
            }
            result
        }
    }
    pub(super) async fn message(&self, msg: i64) -> Result<V> {
        self.td
            .call(json!({"@type":"getMessage","chat_id":self.chat,"message_id":msg}))
            .await
    }
    pub async fn preview(&self, id: &str) -> Result<String> {
        let i = self
            .index
            .lock()
            .unwrap()
            .items
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow!("ITEM"))?;
        ensure!(i.size <= 12 << 20 && i.parts.len() == 1, "SIZE");
        let m = self.message(i.parts[0]).await?;
        let (fid, path) = self.td.download(&m, (12 << 20) + 1024, |_| true).await?;
        let key = self.key.clone();
        let res = spawn_blocking(move || -> Result<String> {
            let mut data = vec![];
            key.stream(File::open(path)?, &mut data, bounds(&i, 0), true)?;
            let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(96 << 20);
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            reader.limits(limits);
            let img = reader.decode()?.thumbnail(720, 520);
            let mut bytes = Cursor::new(Vec::new());
            img.write_to(&mut bytes, image::ImageFormat::Jpeg)?;
            Ok(format!(
                "data:image/jpeg;base64,{}",
                STANDARD.encode(bytes.into_inner())
            ))
        })
        .await?;
        self.td.forget(fid).await;
        res
    }
}
