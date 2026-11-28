//! Background image decoding, so large photos never stall the windows.
//!
//! A request carries an ordered list of candidate files; a worker decodes the first one
//! that works and reports the ones that failed. Each window has a generation number, and
//! only its newest request matters: older ones are skipped if not started yet, and their
//! results are discarded otherwise.

use crate::picture::Picture;
use std::collections::HashMap;
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

const MAX_WORKERS: usize = 4;

pub struct Decoded<K> {
    pub key: K,
    pub generation: u64,
    /// The first candidate that decoded, or `None` if none did.
    pub picture: Option<Picture>,
    /// Candidates that failed to decode before the result was found.
    pub failed: Vec<PathBuf>,
}

struct Job<K> {
    key: K,
    generation: u64,
    candidates: Vec<PathBuf>,
    max: (u32, u32),
}

pub struct Decoder<K> {
    jobs: Sender<Job<K>>,
    /// The newest generation requested for each key; anything older is stale.
    latest: Arc<Mutex<HashMap<K, u64>>>,
    next_generation: u64,
}

impl<K: Copy + Eq + Hash + Send + 'static> Decoder<K> {
    /// Starts the workers. `deliver` is called on a worker thread with each result.
    pub fn new(deliver: impl Fn(Decoded<K>) + Send + Sync + 'static) -> Self {
        let (jobs, queue) = channel::<Job<K>>();
        let queue = Arc::new(Mutex::new(queue));
        let latest = Arc::new(Mutex::new(HashMap::new()));
        let deliver = Arc::new(deliver);
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, MAX_WORKERS);
        for _ in 0..workers {
            let (queue, latest, deliver) = (queue.clone(), latest.clone(), deliver.clone());
            std::thread::spawn(move || work(&queue, &latest, &*deliver));
        }
        Self { jobs, latest, next_generation: 1 }
    }

    /// Queues a decode for `key`, superseding any earlier request for it. Returns the
    /// request's generation.
    pub fn request(&mut self, key: K, candidates: Vec<PathBuf>, max: (u32, u32)) -> u64 {
        let generation = self.next_generation;
        self.next_generation += 1;
        self.latest.lock().expect("decoder lock").insert(key, generation);
        let _ = self.jobs.send(Job { key, generation, candidates, max });
        generation
    }

    /// Drops interest in `key` (its window closed); queued work for it is skipped.
    pub fn cancel(&self, key: K) {
        self.latest.lock().expect("decoder lock").remove(&key);
    }

    pub fn is_current(&self, key: K, generation: u64) -> bool {
        is_current(&self.latest, key, generation)
    }
}

fn is_current<K: Eq + Hash>(latest: &Mutex<HashMap<K, u64>>, key: K, generation: u64) -> bool {
    latest.lock().expect("decoder lock").get(&key) == Some(&generation)
}

fn work<K: Copy + Eq + Hash>(queue: &Mutex<Receiver<Job<K>>>, latest: &Mutex<HashMap<K, u64>>, deliver: &dyn Fn(Decoded<K>)) {
    loop {
        // Hold the queue lock only while taking a job, not while decoding it.
        let Ok(job) = queue.lock().expect("decoder lock").recv() else { return };
        let mut failed = Vec::new();
        let mut picture = None;
        for path in job.candidates {
            if !is_current(latest, job.key, job.generation) {
                break;
            }
            match Picture::load(&path, job.max.0, job.max.1) {
                Ok(p) => {
                    picture = Some(p);
                    break;
                }
                Err(e) => {
                    eprintln!("Could not load {}: {e}", path.display());
                    failed.push(path);
                }
            }
        }
        if is_current(latest, job.key, job.generation) {
            deliver(Decoded { key: job.key, generation: job.generation, picture, failed });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("my-images-decoder-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn decoder() -> (Decoder<u32>, Receiver<Decoded<u32>>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        (Decoder::new(move |d| tx.lock().unwrap().send(d).unwrap()), rx)
    }

    #[test]
    fn skips_unreadable_candidates() {
        let dir = temp_dir("skip");
        let bad = dir.join("bad.png");
        let good = dir.join("good.png");
        std::fs::write(&bad, b"not an image").unwrap();
        image::RgbaImage::from_pixel(4, 3, image::Rgba([1, 2, 3, 255])).save(&good).unwrap();

        let (mut decoder, rx) = decoder();
        let generation = decoder.request(7, vec![bad.clone(), good.clone()], (100, 100));
        let result = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((result.key, result.generation), (7, generation));
        assert_eq!(result.failed, [bad]);
        let picture = result.picture.unwrap();
        assert_eq!((picture.path.clone(), picture.width(), picture.height()), (good, 4, 3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_decodable_reports_none() {
        let (mut decoder, rx) = decoder();
        decoder.request(1, vec![PathBuf::from(r"Z:\no\such\file.png")], (100, 100));
        let result = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(result.picture.is_none());
        assert_eq!(result.failed.len(), 1);
    }

    #[test]
    fn cancelled_requests_are_not_delivered() {
        let dir = temp_dir("cancel");
        let good = dir.join("good.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 255])).save(&good).unwrap();

        let (mut decoder, rx) = decoder();
        decoder.request(3, vec![good.clone()], (100, 100));
        decoder.cancel(3);
        // Either the worker saw the cancel before decoding, or before delivering.
        assert!(matches!(rx.recv_timeout(Duration::from_millis(500)), Err(RecvTimeoutError::Timeout)));
        let newer = decoder.request(3, vec![good], (100, 100));
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap().generation, newer);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
