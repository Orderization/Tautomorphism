use anyhow::{ensure, Result};
use candle_core::{
    quantized::gguf_file::{Content, Value},
    Device, Tensor,
};
use candle_transformers::models::quantized_qwen3::ModelWeights;
use hy_mt_core::{
    gguf::HyGgufFile,
    sampling::{Sampler, SamplingParams},
    tokenizer::HyTokenizer,
    ModelSource,
};
use std::{fs::File, io::BufReader, path::Path};

pub struct Translator {
    decoder: ModelWeights,
    tokenizer: HyTokenizer,
    device: Device,
    eos: u32,
    alt_eos: Option<u32>,
}

impl Translator {
    pub fn load(path: &Path, device: Device) -> Result<Self> {
        let hy = HyGgufFile::load(path)?;
        let tokenizer = HyTokenizer::from_gguf(hy.content())?;
        let config = *hy.config();
        drop(hy);
        ensure!(
            config.use_qk_norm && config.n_heads * config.head_dim == config.hidden_size,
            "Unsupported Hy-MT2 architecture"
        );
        // These dense Hy-MT2 checkpoints share Candle's quantized Qwen3 decoder
        // layout (GQA, per-head QK norm, split-half RoPE, SwiGLU). Only map
        // header fields in memory. Weights, tokenizer and chat template are Hy-MT2.
        let mut reader = BufReader::new(File::open(path)?);
        let mut gguf = Content::read(&mut reader)?;
        for (key, n) in [
            ("attention.head_count", config.n_heads),
            ("attention.head_count_kv", config.n_kv_heads),
            ("attention.key_length", config.head_dim),
            ("block_count", config.n_layers),
            ("embedding_length", config.hidden_size),
            ("context_length", config.max_position_embeddings.min(4096)),
        ] {
            gguf.metadata
                .insert(format!("qwen3.{key}"), Value::U32(n as u32));
        }
        gguf.metadata
            .insert("qwen3.rope.freq_base".into(), Value::F32(config.rope_theta));
        gguf.metadata.insert(
            "qwen3.attention.layer_norm_rms_epsilon".into(),
            Value::F32(config.rms_norm_eps),
        );
        gguf.metadata.insert("general.dtype".into(), Value::U32(0));
        let decoder = ModelWeights::from_gguf(gguf, &mut reader, &device)?;
        Ok(Self {
            decoder,
            tokenizer,
            device,
            eos: config.eos_id,
            alt_eos: config.tokenizer_family.legacy_eos(),
        })
    }

    pub fn is_gpu(&self) -> bool {
        self.device.is_cuda()
    }

    pub fn unload(self) {
        // A later activation can unload the model on a different thread.
        // Synchronizing binds the CUDA context there before asynchronous frees.
        let device = self.device.clone();
        let _ = device.synchronize();
        drop(self);
        let _ = device.synchronize();
    }

    pub fn translate(
        &mut self,
        text: &str,
        source: Option<&str>,
        target: &str,
        check: impl FnMut() -> Result<()>,
    ) -> Result<String> {
        let prompt = match (source, target) {
            (None, "Simplified Chinese") => self.tokenizer.apply_chat_template(
                None, &format!("将以下文本翻译为简体中文，注意只需要输出翻译后的结果，不要额外解释。\n\n{text}"),
            )?,
            (Some(lang), _) => self.tokenizer.apply_chat_template(
                None, &format!(
                    "Translate the following text from {lang} into {target}. Only output the translation without explanation.\n\n{text}"
                ),
            )?,
            (None, _) => self.tokenizer.build_translate_prompt(target, text)?,
        };
        ensure!(
            prompt.len() <= 2048,
            "Selection too long for a single translation"
        );
        let output = self.generate(&prompt, check);
        self.decoder.clear_kv_cache();
        output
    }

    fn generate(
        &mut self,
        prompt: &[u32],
        mut check: impl FnMut() -> Result<()>,
    ) -> Result<String> {
        let mut sampler = Sampler::new(SamplingParams {
            temperature: 0.,
            repeat_penalty: 1.05,
            ..Default::default()
        });
        let mut tokens = Vec::new();
        let mut position = 0;
        for _ in 0..(prompt.len() * 4 + 64).min(2048) {
            check()?;
            let input = if position == 0 {
                prompt
            } else {
                &tokens[tokens.len() - 1..]
            };
            let xs = Tensor::from_slice(input, (1, input.len()), &self.device)?;
            let mut logits = self
                .decoder
                .forward(&xs, position)?
                .flatten_all()?
                .to_vec1::<f32>()?;
            position += input.len();
            let token = sampler.sample(&mut logits, &tokens)?;
            if token == self.eos || Some(token) == self.alt_eos {
                let translated = self.tokenizer.decode(&tokens)?.trim().to_owned();
                ensure!(!translated.is_empty(), "Hy-MT2 returned no translation");
                return Ok(translated);
            }
            tokens.push(token);
        }
        anyhow::bail!("Hy-MT2 reached its output limit. Try a shorter selection.")
    }
}
