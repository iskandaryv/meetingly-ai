//! Speech model files (port of electron/services/asrModel.ts and refine.ts): found in <userData>/models or
//! downloaded once (our mirror first, then Hugging Face), resumable, checked against their SHA-256.

use crate::i18n::tv;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct ModelSpec {
    pub file: &'static str,
    pub repo: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

impl ModelSpec {
    fn urls(&self) -> [String; 2] {
        [format!("https://meetinglyai.com/download/models/{}", self.file), format!("https://huggingface.co/handy-computer/{}/resolve/main/{}", self.repo, self.file)]
    }
}

/// NVIDIA Nemotron 3.5 ASR Streaming 0.6B, 5-bit (OpenMDW-1.1): the live model.
pub const ASR_MODEL: ModelSpec = ModelSpec {
    file: "nemotron-3.5-asr-streaming-0.6b-Q5_K_M.gguf",
    repo: "nemotron-3.5-asr-streaming-0.6b-gguf",
    bytes: 559_647_200,
    sha256: "86429e8c4f7fdcf9b3312269ad1ca6669478ba7805331c4aea7a2e33e9910d65",
};
/// Parakeet Ultra (25 European languages) and Qwen3-ASR 0.6B (zh, ja, ko, vi): the second pass, chosen by
/// measurement (see asrModel.ts for the numbers).
pub const PARAKEET: ModelSpec = ModelSpec {
    file: "parakeet-ultra-Q5_K_M.gguf",
    repo: "parakeet-ultra-gguf",
    bytes: 549_800_864,
    sha256: "f6e3d8172547a3bb468e92ff395696e6d2e0371a9e52690a27741b4e8561c997",
};
pub const QWEN: ModelSpec = ModelSpec {
    file: "Qwen3-ASR-0.6B-Q5_K_M.gguf",
    repo: "Qwen3-ASR-0.6B-gguf",
    bytes: 645_356_192,
    sha256: "062a7bcb18675c2fe5ffd0e8b354eac6a1ceada9b2af9ef7168746ae16b54358",
};

/// Which model writes each finished utterance again, per meeting language; the others keep the live text.
pub fn refine_model_for(language: &str) -> Option<&'static ModelSpec> {
    match language {
        "en" | "bg" | "hr" | "cs" | "da" | "nl" | "et" | "fi" | "fr" | "de" | "hu" | "it" | "pl" | "pt" | "ro" | "ru" | "sk" | "es" | "sv" | "uk" => Some(&PARAKEET),
        "zh" | "ja" | "ko" | "vi" => Some(&QWEN),
        _ => None,
    }
}

type Progress = Arc<dyn Fn(u8) + Send + Sync>;

/// Finds or downloads one model. One download at a time; callers share it.
pub struct AsrModel {
    dir: PathBuf,
    pub spec: &'static ModelSpec,
    download: tokio::sync::Mutex<()>,
    listeners: Mutex<Vec<(u64, Progress)>>,
    next_listener: Mutex<u64>,
}

impl AsrModel {
    pub fn new(dir: PathBuf, spec: &'static ModelSpec) -> Arc<AsrModel> {
        Arc::new(AsrModel { dir, spec, download: tokio::sync::Mutex::new(()), listeners: Default::default(), next_listener: Mutex::new(0) })
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(self.spec.file)
    }

    /// Present and complete (size check; the checksum is verified when downloading).
    pub fn is_ready(&self) -> bool {
        std::fs::metadata(self.path()).map(|m| m.len() == self.spec.bytes).unwrap_or(false)
    }

    pub fn on_progress(&self, f: impl Fn(u8) + Send + Sync + 'static) -> u64 {
        let mut n = self.next_listener.lock().unwrap();
        *n += 1;
        self.listeners.lock().unwrap().push((*n, Arc::new(f)));
        *n
    }

    pub fn off_progress(&self, id: u64) {
        self.listeners.lock().unwrap().retain(|(i, _)| *i != id);
    }

    fn progress(&self, p: u8) {
        let ls: Vec<Progress> = self.listeners.lock().unwrap().iter().map(|(_, f)| f.clone()).collect();
        for f in ls {
            f(p);
        }
    }

    pub async fn ensure(&self) -> Result<PathBuf, String> {
        if self.is_ready() {
            return Ok(self.path());
        }
        let _guard = self.download.lock().await;
        if self.is_ready() {
            return Ok(self.path()); // another caller finished it meanwhile
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let mut last = String::new();
        for url in self.spec.urls() {
            match self.fetch_from(&url).await {
                Ok(()) => return Ok(self.path()),
                Err(e) => {
                    crate::warn!("asr-model", "download failed from {url} - {e}");
                    last = e;
                }
            }
        }
        Err(tv("Could not download the speech model: {error}", &[("error", last)]))
    }

    async fn fetch_from(&self, url: &str) -> Result<(), String> {
        let part = PathBuf::from(format!("{}.part", self.path().display()));
        // Resume a partial download when the server supports ranges.
        let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if have >= self.spec.bytes {
            let _ = std::fs::remove_file(&part);
            have = 0;
        }
        let client = reqwest::Client::new();
        let mut req = client.get(url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let res = req.send().await.map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        if status == 200 && have > 0 {
            have = 0; // server ignored the range: start over
        } else if status != 200 && status != 206 {
            return Err(format!("HTTP {status}"));
        }
        let mut hash = Sha256::new();
        if have > 0 {
            // Hash the bytes already here so the checksum covers the whole file.
            let mut f = std::fs::File::open(&part).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1 << 20];
            loop {
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
            }
        }
        let mut out = std::fs::OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(&part).map_err(|e| e.to_string())?;
        let mut received = have;
        let mut last_percent = 255u8;
        let mut stream = res.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| e.to_string())?;
            hash.update(&chunk);
            out.write_all(&chunk).map_err(|e| e.to_string())?;
            received += chunk.len() as u64;
            let percent = ((received as f64 / self.spec.bytes as f64) * 100.0).floor().min(100.0) as u8;
            if percent != last_percent {
                last_percent = percent;
                self.progress(percent);
            }
        }
        out.flush().map_err(|e| e.to_string())?;
        drop(out);
        if received != self.spec.bytes {
            return Err(format!("incomplete download ({received} of {} bytes)", self.spec.bytes));
        }
        let digest = format!("{:x}", hash.finalize());
        if digest != self.spec.sha256 {
            let _ = std::fs::remove_file(&part);
            return Err("checksum mismatch".into());
        }
        std::fs::rename(&part, self.path()).map_err(|e| e.to_string())
    }
}

/// The second-pass models in the models folder: each downloaded once, the first time a meeting language needs it.
/// MEETINGLY_REFINE=0 turns the second pass off.
pub struct RefineModels {
    parakeet: Arc<AsrModel>,
    qwen: Arc<AsrModel>,
    downloading: Mutex<Vec<&'static str>>,
}

pub struct RefineOptions {
    pub model_path: PathBuf,
    pub language: String,
}

impl RefineModels {
    pub fn new(dir: PathBuf) -> Arc<RefineModels> {
        Arc::new(RefineModels { parakeet: AsrModel::new(dir.clone(), &PARAKEET), qwen: AsrModel::new(dir, &QWEN), downloading: Default::default() })
    }

    fn model(&self, spec: &ModelSpec) -> Arc<AsrModel> {
        if spec.file == PARAKEET.file {
            self.parakeet.clone()
        } else {
            self.qwen.clone()
        }
    }

    fn off() -> bool {
        std::env::var("MEETINGLY_REFINE").as_deref() == Ok("0")
    }

    /// The second pass for a meeting language when its model is on disk; otherwise None, and the download starts.
    pub fn for_language(self: &Arc<Self>, code: &str) -> Option<RefineOptions> {
        let spec = refine_model_for(code)?;
        if Self::off() {
            return None;
        }
        let model = self.model(spec);
        if model.is_ready() {
            return Some(RefineOptions { model_path: model.path(), language: code.into() });
        }
        self.prefetch(code);
        None
    }

    /// Downloads the language's second-pass model in the background, if it has one and it isn't here yet.
    pub fn prefetch(self: &Arc<Self>, code: &str) {
        let Some(spec) = refine_model_for(code) else { return };
        if Self::off() {
            return;
        }
        let model = self.model(spec);
        if model.is_ready() {
            return;
        }
        {
            let mut d = self.downloading.lock().unwrap();
            if d.contains(&spec.file) {
                return;
            }
            d.push(spec.file);
        }
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let logged = Arc::new(Mutex::new(-10i32));
            let l = logged.clone();
            let file = model.spec.file;
            let id = model.on_progress(move |p| {
                let mut last = l.lock().unwrap();
                if p as i32 >= *last + 10 {
                    *last = p as i32;
                    crate::info!("asr-model", "{file} {p}%");
                }
            });
            match model.ensure().await {
                Ok(_) => crate::info!("asr-model", "{file} ready"),
                Err(e) => crate::warn!("asr-model", "{file} download failed: {e}"),
            }
            model.off_progress(id);
            me.downloading.lock().unwrap().retain(|f| *f != file);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_pass_models_per_language() {
        assert_eq!(refine_model_for("ru").unwrap().file, PARAKEET.file);
        assert_eq!(refine_model_for("ja").unwrap().file, QWEN.file);
        assert!(refine_model_for("ar").is_none() && refine_model_for("no").is_none());
    }

    #[test]
    fn a_file_of_the_right_size_is_ready() {
        let dir = std::env::temp_dir().join(format!("meetingly-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let m = AsrModel::new(dir.clone(), &ASR_MODEL);
        assert!(!m.is_ready());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::File::create(m.path()).unwrap().set_len(ASR_MODEL.bytes).unwrap();
        assert!(m.is_ready());
        let _ = std::fs::remove_dir_all(dir);
    }
}
