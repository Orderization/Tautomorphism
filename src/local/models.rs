use super::Task;
use anyhow::{bail, ensure, Context, Result};
use reqwest::{
    blocking::Client,
    header::{CONTENT_RANGE, RANGE},
    StatusCode,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Model {
    Fast,
    #[default]
    Balanced,
    Quality,
}

pub(crate) struct Spec {
    pub label: &'static str,
    repo: &'static str,
    revision: &'static str,
    pub file: &'static str,
    bytes: u64,
    sha256: &'static str,
}

impl Model {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Balanced, Self::Quality];
    pub fn spec(self) -> Spec {
        const SMALL: &str = "tencent/Hy-MT2-1.8B-GGUF";
        const REV: &str = "6c541cd9ceb0f6ae60efb2c29fb597a498203db1";
        match self {
            Self::Fast => Spec {
                label: "Hy-MT2 1.8B · Q4 · 1.13 GB",
                repo: SMALL,
                revision: REV,
                file: "Hy-MT2-1.8B-Q4_K_M.gguf",
                bytes: 1_133_080_448,
                sha256: "dc5f44fcf1fa496ee7ad725982c0c8c553a4de00259b53af84c4b89fb0c06699",
            },
            Self::Balanced => Spec {
                label: "Hy-MT2 1.8B · Q6 · 1.47 GB",
                repo: SMALL,
                revision: REV,
                file: "Hy-MT2-1.8B-Q6_K.gguf",
                bytes: 1_474_785_120,
                sha256: "d98fe604dec1f28f58f80d7d560f7177e584d3b8e5835862687660e5ff97cb40",
            },
            Self::Quality => Spec {
                label: "Hy-MT2 7B · Q4 · 4.62 GB",
                repo: "tencent/Hy-MT2-7B-GGUF",
                revision: "0924f827befbb4f3db4cea8a07dc74fa94024662",
                file: "Hy-MT2-7B-Q4_K_M.gguf",
                bytes: 4_624_648_896,
                sha256: "9f96256500f3fc1ab4d64336b58f52a949a95ad7516b0c229476eef782f9f77b",
            },
        }
    }
}

fn hub_cache() -> Option<PathBuf> {
    std::env::var_os("HF_HUB_CACHE")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HF_HOME")
                .map(PathBuf::from)
                .or_else(|| dirs::cache_dir().map(|dir| dir.join("huggingface")))
                .map(|dir| dir.join("hub"))
        })
}

impl Spec {
    fn url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.file
        )
    }

    fn cached_file(&self) -> Option<PathBuf> {
        let repo = hub_cache()?.join(format!("models--{}", self.repo.replace('/', "--")));
        [
            repo.join("blobs").join(self.sha256),
            repo.join("snapshots").join(self.revision).join(self.file),
        ]
        .into_iter()
        .find(|p| self.matches_size(p))
    }

    fn matches_size(&self, path: &Path) -> bool {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.len() == self.bytes)
    }

    pub fn present(&self, dir: &Path) -> bool {
        self.matches_size(&dir.join(self.file)) || self.cached_file().is_some()
    }

    fn verified(&self, path: &Path, task: &Task) -> Result<bool> {
        if !self.matches_size(path) {
            return Ok(false);
        }
        let mut file = File::open(path)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut done = 0;
        loop {
            task.check()?;
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            done += n as u64;
            task.progress("Verifying model", done as f64 / self.bytes as f64);
        }
        Ok(format!("{:x}", hash.finalize()) == self.sha256)
    }

    pub fn prepare(&self, dir: &Path, task: &Task) -> Result<PathBuf> {
        task.check()?;
        fs::create_dir_all(dir).context("Cannot create model directory")?;
        // Config and popup are separate processes. A second request waits for
        // the same download instead of touching the first process's partial file.
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(format!("{}.lock", self.file)))?;
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) => {
                    task.status("Waiting for model download…");
                    task.check()?;
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(err) => return Err(err.into()),
            }
        }
        let path = dir.join(self.file);
        if self.verified(&path, task)? {
            return Ok(path);
        }
        if let Some(cached) = self.cached_file() {
            if self.verified(&cached, task)? {
                return Ok(cached);
            }
        }
        let partial = path.with_extension("gguf.part");
        let offset = match fs::symlink_metadata(&partial) {
            Ok(meta) => {
                ensure!(meta.is_file(), "Invalid partial model file");
                if meta.len() <= self.bytes {
                    meta.len()
                } else {
                    0
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e.into()),
        };
        if offset != self.bytes {
            self.download(&partial, offset, task)?;
        }
        task.check()?;
        if !self.verified(&partial, task)? {
            fs::remove_file(&partial)?;
            bail!("Model verification failed. Retry the download.");
        }
        fs::rename(&partial, &path)?;
        Ok(path)
    }

    fn download(&self, partial: &Path, mut offset: u64, task: &Task) -> Result<()> {
        let dir = partial.parent().context("Missing model directory")?;
        ensure!(
            fs2::available_space(dir)? >= self.bytes - offset,
            "Not enough disk space for {}",
            self.file
        );
        task.status("Connecting to Hugging Face…");
        let client = Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(3600))
            .build()?;
        let mut request = client.get(self.url());
        if offset != 0 {
            request = request.header(RANGE, format!("bytes={offset}-"));
        }
        let mut response = request
            .send()
            .context("Cannot reach Hugging Face. Check your connection and retry.")?;
        offset = resume_offset(
            response.status(),
            response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|h| h.to_str().ok()),
            offset,
            self.bytes,
        )?;
        if let Some(length) = response.content_length() {
            ensure!(length == self.bytes - offset, "Unexpected download size");
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create(true)
            .append(offset != 0)
            .truncate(offset == 0)
            .open(partial)?;
        let started = Instant::now();
        let mut last = started;
        let mut done = offset;
        let mut buffer = vec![0; 256 * 1024];
        loop {
            task.check()?;
            let n = response
                .read(&mut buffer)
                .context("Download interrupted. Retry to resume.")?;
            if n == 0 {
                break;
            }
            done += n as u64;
            ensure!(
                done <= self.bytes,
                "Model download exceeded the expected size"
            );
            out.write_all(&buffer[..n])?;
            if last.elapsed() >= Duration::from_millis(150) {
                let rate = (done - offset) as f64 / started.elapsed().as_secs_f64() / 1e6;
                task.progress(
                    &format!("Downloading · {rate:.1} MB/s"),
                    done as f64 / self.bytes as f64,
                );
                last = Instant::now();
            }
        }
        ensure!(done == self.bytes, "Incomplete download. Retry to resume.");
        out.sync_all()?;
        Ok(())
    }
}

fn resume_offset(status: StatusCode, range: Option<&str>, offset: u64, total: u64) -> Result<u64> {
    match status {
        StatusCode::OK => Ok(0),
        StatusCode::PARTIAL_CONTENT
            if range == Some(&format!("bytes {offset}-{}/{total}", total - 1)) =>
        {
            Ok(offset)
        }
        _ => bail!("Unexpected download response ({status}). Retry later."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_verified_files_are_installed_and_reused() {
        let dir = std::env::temp_dir().join(format!("taut-model-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let spec = Spec {
            file: "fixture.gguf",
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ..Model::Balanced.spec()
        };
        let task = Task::default();
        let path = dir.join(spec.file);
        let part = dir.join("fixture.gguf.part");
        fs::write(&part, b"xyz").unwrap();
        assert!(spec.prepare(&dir, &task).is_err());
        assert!(!path.exists() && !part.exists());
        fs::write(&part, b"abc").unwrap();
        assert_eq!(spec.prepare(&dir, &task).unwrap(), path);
        assert!(!part.exists());
        assert_eq!(spec.prepare(&dir, &task).unwrap(), path);
        task.cancel();
        assert!(spec.prepare(&dir, &task).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn resume_requires_a_matching_range() {
        assert_eq!(resume_offset(StatusCode::OK, None, 5, 10).unwrap(), 0);
        assert_eq!(
            resume_offset(StatusCode::PARTIAL_CONTENT, Some("bytes 5-9/10"), 5, 10).unwrap(),
            5
        );
        assert!(resume_offset(StatusCode::PARTIAL_CONTENT, Some("bytes 0-9/10"), 5, 10).is_err());
        assert!(resume_offset(StatusCode::FORBIDDEN, None, 0, 10).is_err());
    }
}
