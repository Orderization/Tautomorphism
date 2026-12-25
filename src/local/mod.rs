//! Local-only inference. Only the model installer knows about HTTP.
mod inference;
mod models;

use crate::AppConfig;
use anyhow::{ensure, Context, Result};
use candle_core::Device;
use inference::Translator;
pub(crate) use models::Model;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Preference {
    #[default]
    GpuFirst,
    Cpu,
}

pub fn model_dir() -> Result<PathBuf> {
    Ok(crate::config_path()?.with_file_name("models"))
}

pub const LANGUAGES: &[(&str, &str)] = &[
    ("Simplified Chinese", "zh-CN"),
    ("Traditional Chinese", "zh-TW"),
    ("English", "en"),
    ("Japanese", "ja"),
    ("Korean", "ko"),
    ("German", "de"),
    ("French", "fr"),
    ("Spanish", "es"),
    ("Italian", "it"),
    ("Portuguese", "pt"),
    ("Russian", "ru"),
    ("Arabic", "ar"),
    ("Turkish", "tr"),
    ("Indonesian", "id"),
    ("Malay", "ms"),
    ("Thai", "th"),
    ("Vietnamese", "vi"),
    ("Filipino", "fil"),
    ("Hindi", "hi"),
    ("Polish", "pl"),
    ("Czech", "cs"),
    ("Dutch", "nl"),
    ("Hebrew", "he"),
    ("Bengali", "bn"),
    ("Tamil", "ta"),
    ("Ukrainian", "uk"),
    ("Khmer", "km"),
    ("Burmese", "my"),
    ("Persian", "fa"),
    ("Gujarati", "gu"),
    ("Urdu", "ur"),
    ("Telugu", "te"),
    ("Marathi", "mr"),
    ("Cantonese", "yue"),
    ("Tibetan", "bo"),
    ("Kazakh", "kk"),
    ("Mongolian", "mn"),
    ("Uyghur", "ug"),
];

fn language(code: &str) -> Option<&'static str> {
    let code = if code == "zh" { "zh-CN" } else { code };
    LANGUAGES
        .iter()
        .find(|(_, c)| *c == code)
        .map(|(name, _)| *name)
}

pub fn languages(config: &AppConfig) -> Result<(Option<&'static str>, &'static str)> {
    let source = match config.local_source_lang.as_str() {
        "" | "auto" => None,
        lang => Some(language(lang).context("Select a supported Hy-MT2 source language.")?),
    };
    let target = language(&config.local_target_lang)
        .context("Select a supported Hy-MT2 target language.")?;
    Ok((source, target))
}

#[derive(Default)]
pub struct Task {
    cancelled: AtomicBool,
    gpu: AtomicBool,
    status: Mutex<(String, Option<f64>)>,
}

impl Task {
    pub fn used_gpu(&self) -> bool {
        self.gpu.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Cancelled");
        Ok(())
    }
    fn status(&self, label: &str) {
        *self.status.lock().unwrap() = (label.to_owned(), None);
    }
    fn progress(&self, label: &str, fraction: f64) {
        *self.status.lock().unwrap() =
            (format!("{label} · {:.0}%", fraction * 100.), Some(fraction));
    }
    pub fn snapshot(&self) -> (String, Option<f64>) {
        self.status.lock().unwrap().clone()
    }
}

struct Loaded {
    model: Model,
    preference: Preference,
    engine: Translator,
    pool: rayon::ThreadPool,
}

static CACHE: Mutex<Option<Loaded>> = Mutex::new(None);

fn unload(cached: &mut Option<Loaded>) {
    if let Some(loaded) = cached.take() {
        loaded.engine.unload();
    }
}

pub fn release() {
    if let Ok(mut cached) = CACHE.try_lock() {
        unload(&mut cached);
    }
}

fn load(model: Model, preference: Preference, use_gpu: bool, task: &Task) -> Result<Loaded> {
    let path = model.spec().prepare(&model_dir()?, task)?;
    task.check()?;
    let device = if use_gpu {
        task.status("Loading Hy-MT2 on GPU…");
        Device::new_cuda(0)?
    } else {
        task.status("Loading Hy-MT2 on CPU…");
        Device::Cpu
    };
    let engine = Translator::load(&path, device).context("Cannot load Hy-MT2")?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(if use_gpu {
            1
        } else {
            std::thread::available_parallelism().map_or(4, |n| n.get().min(10))
        })
        .build()?;
    Ok(Loaded {
        model,
        preference,
        engine,
        pool,
    })
}

pub fn translate(text: &str, config: &AppConfig, task: &Task) -> Result<String> {
    let (source, target) = languages(config)?;
    let model = config.local_model;
    let preference = config.local_device;
    task.status("Preparing Hy-MT2…");
    let mut cached = CACHE
        .lock()
        .map_err(|_| anyhow::anyhow!("Local model worker stopped"))?;
    task.check()?;
    if cached
        .as_ref()
        .is_some_and(|old| old.model != model || old.preference != preference)
    {
        unload(&mut cached);
    }
    let mut use_gpu = preference == Preference::GpuFirst && cfg!(feature = "cuda");
    loop {
        if cached.is_none() {
            match load(model, preference, use_gpu, task) {
                Ok(loaded) => *cached = Some(loaded),
                Err(err) if use_gpu && err.is::<candle_core::Error>() => {
                    task.check()?;
                    eprintln!("CUDA initialization failed, using CPU: {err:#}");
                    use_gpu = false;
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        let loaded = cached.as_mut().unwrap();
        let output = translate_segments(loaded, text, source, target, task);
        if loaded.engine.is_gpu()
            && output
                .as_ref()
                .is_err_and(|err| err.is::<candle_core::Error>())
        {
            task.check()?;
            eprintln!("CUDA inference failed, retrying on CPU");
            unload(&mut cached);
            use_gpu = false;
            continue;
        }
        return output;
    }
}

fn translate_segments(
    loaded: &mut Loaded,
    text: &str,
    source: Option<&str>,
    target: &str,
    task: &Task,
) -> Result<String> {
    let Loaded { engine, pool, .. } = loaded;
    task.gpu.store(engine.is_gpu(), Ordering::Relaxed);
    task.status(if engine.is_gpu() {
        "Translating · GPU (CUDA)"
    } else {
        "Translating · CPU"
    });
    let mut result = Vec::new();
    for paragraph in text.split("\n\n").filter(|s| !s.trim().is_empty()) {
        let mut translated = Vec::new();
        for chunk in segments(paragraph) {
            task.check()?;
            let output =
                pool.install(|| engine.translate(chunk, source, target, || task.check()))?;
            translated.push(output);
        }
        result.push(translated.join(" "));
    }
    task.check()?;
    ensure!(!result.is_empty(), "Empty translation");
    Ok(result.join("\n\n"))
}

// Keep attention memory bounded for long PDF selections. Prefer complete sentences.
fn segments(mut text: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    text = text.trim();
    while let Some((max, _)) = text.char_indices().nth(420) {
        let prefix = &text[..max];
        let end = prefix
            .rmatch_indices(['。', '！', '？', '.', '!', '?', '\n'])
            .find(|(i, _)| *i >= max / 2)
            .map(|(i, c)| i + c.len())
            .or_else(|| prefix.rfind(char::is_whitespace).filter(|i| *i > 0))
            .unwrap_or(max);
        chunks.push(text[..end].trim());
        text = text[end..].trim_start();
    }
    if !text.is_empty() {
        chunks.push(text);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_selection_keeps_unicode_and_sentence_boundaries() {
        let first = format!("{}。", "译".repeat(300));
        let s = format!("{first}{}", "字".repeat(800));
        let pieces = segments(&s);
        assert_eq!(pieces[0], first);
        assert_eq!(pieces.concat(), s);
        assert!(pieces.iter().all(|p| p.chars().count() <= 420));
    }

    #[test]
    #[ignore = "requires a verified local Hy-MT2 model"]
    fn real_model() {
        let mut config = AppConfig {
            translation_mode: crate::TranslationMode::Local,
            ..Default::default()
        };
        if let Ok(model) = std::env::var("TAUT_TEST_MODEL") {
            config.local_model = serde_json::from_value(model.into()).unwrap();
        }
        if std::env::var_os("TAUT_TEST_CPU").is_some() {
            config.local_device = Preference::Cpu;
        }
        let task = Task::default();
        let start = std::time::Instant::now();
        let zh = crate::translate("Hello, world!", &config, &task).unwrap();
        eprintln!("GPU={} Cold {:?}: {zh}", task.used_gpu(), start.elapsed());
        if std::env::var_os("TAUT_TEST_GPU").is_some() {
            assert!(task.used_gpu());
        }
        if config.local_device == Preference::Cpu {
            assert!(!task.used_gpu());
        }
        assert!(zh.contains("世界"));
        config.local_source_lang = "zh-CN".into();
        config.local_target_lang = "en".into();
        let start = std::time::Instant::now();
        let en = crate::translate("这个工具可以离线使用。", &config, &task).unwrap();
        eprintln!("Warm {:?}: {en}", start.elapsed());
        assert!(en.to_lowercase().contains("offline"));
    }
}
