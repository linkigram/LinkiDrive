use anyhow::Result;
use linkidrive_crypto::{Key, Range};
use linkidrive_telegram::Td;
use linkidrive_transfer::{Event, Item, Vault};
use serde_json::json;
use std::{
    fs::File,
    io::{repeat, Read},
    path::Path,
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

async fn exercise(size: u64, chunk: u64) -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("vault");
    let out = root.path().join("result.bin");
    let native = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/native")
        .join(if cfg!(windows) {
            "tdjson.dll"
        } else {
            "libtdjson.so"
        });
    let td = Td::load(&native)?;
    let key = Key::generate();
    let open = || {
        Vault::open(
            td.clone(),
            -1,
            key.clone(),
            dir.clone(),
            Arc::new(|_, _| {}),
            false,
        )
    };
    let item = Item {
        id: "file".into(),
        parent: String::new(),
        name: "result.bin".into(),
        folder: false,
        favorite: true,
        size,
        date: 2,
        chunk,
        parts: (1..=size.div_ceil(chunk) as i64).collect(),
    };
    let vault = open()?;
    vault.limit.store(0, Ordering::Relaxed);
    for (n, e) in [(1, Event::Init), (2, Event::Put(item.clone()))] {
        vault.db.save("events", &n.to_string(), &(n, &e))?;
        vault.index.lock().unwrap().insert(n, e);
    }
    vault.download("file", root.path().to_owned())?;
    let job = vault.jobs.lock().unwrap()[0].clone();
    vault.control(&job.id, "pause")?;
    drop(vault);
    let started = Instant::now();
    for n in 0..size.div_ceil(chunk) {
        let file = File::create(dir.join(format!("{}-{n}.part", job.id)))?;
        key.stream(
            repeat(n as u8),
            file,
            Range {
                id: "file",
                start: n * chunk,
                end: ((n + 1) * chunk).min(size),
                size,
            },
            false,
        )?;
    }
    let encrypted = started.elapsed();
    let vault = open()?;
    assert!(vault.index.lock().unwrap().ready);
    assert_eq!(vault.queue()[0]["status"], "paused");
    let start = Instant::now();
    vault.control(&job.id, "resume")?;
    timeout(Duration::from_secs(240), async {
        loop {
            let q = vault.queue();
            if q == json!([]) {
                break;
            }
            assert_ne!(q[0]["status"], "failed", "{q}");
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    let merged = start.elapsed();
    let mut f = File::open(&out)?;
    assert_eq!(f.metadata()?.len(), size);
    let mut buf = vec![0; 1024 * 1024];
    let mut pos = 0;
    while pos < size {
        let len = (size - pos).min(chunk - pos % chunk).min(buf.len() as u64) as usize;
        f.read_exact(&mut buf[..len])?;
        assert!(buf[..len].iter().all(|b| *b == (pos / chunk) as u8));
        pos += len as u64;
    }
    assert!(vault.download("file", root.path().to_owned()).is_err());
    assert!(vault
        .db
        .list::<linkidrive_transfer::Job>("jobs")?
        .is_empty());
    assert!(!dir.join(format!("{}-0.part", job.id)).exists());
    println!("{size} bytes, {} parts, encrypted to disk {encrypted:.3?}, resumed and merged {merged:.3?}, verified after {:.3?}",item.parts.len(),started.elapsed());
    td.call(json!({"@type":"close"})).await?;
    Ok(())
}

#[tokio::test]
async fn paused_queue_reopens_and_assembles_authenticated_parts() -> Result<()> {
    exercise(2 * 1024 * 1024 + 53, 1024 * 1024).await
}
#[tokio::test]
#[ignore = "uses over 8 GiB of temporary disk space, run separately with --release"]
async fn four_gib_disk() -> Result<()> {
    exercise((4u64 << 30) + 37, 128 << 20).await
}
