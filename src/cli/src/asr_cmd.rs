use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

use anyhow::Context;
use sofadec_core::{AsrCorrection, AsrSettings, ConfigStore};
use sofadec_platform_linux::asr::model::{
    MODEL_BASE_URLS, ModelStatus, UreqFetcher, inspect_model, install_model,
};
use sofadec_platform_linux::asr::recognizer::create_sense_voice;

pub fn cmd_model_download(dir: Option<PathBuf>) -> anyhow::Result<()> {
    let stop = super::ctrlc_flag();
    let mut fetcher = UreqFetcher::default();
    let mut last_percent: Option<u64> = None;
    let started = Instant::now();
    let path = install_model(
        dir.as_deref(),
        &mut fetcher,
        MODEL_BASE_URLS,
        &stop,
        &mut |progress| {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let percent = progress
                .total_bytes
                .filter(|total| *total > 0)
                .map(|total| progress.downloaded_bytes.saturating_mul(100) / total);
            if percent != last_percent {
                last_percent = percent;
                match (percent, progress.total_bytes) {
                    (Some(pct), Some(total)) => eprint!(
                        "\r[{}] {:>3}% ({:.1}/{:.1} MB, 源 #{})   ",
                        progress.file_name,
                        pct,
                        progress.downloaded_bytes as f64 / 1_048_576.0,
                        total as f64 / 1_048_576.0,
                        progress.source_index + 1
                    ),
                    _ => eprint!(
                        "\r[{}] {:.1} MB (源 #{})   ",
                        progress.file_name,
                        progress.downloaded_bytes as f64 / 1_048_576.0,
                        progress.source_index + 1
                    ),
                }
                let _ = io::stderr().flush();
            }
        },
    )?;
    eprintln!();
    println!(
        "SenseVoice model ready at {} (elapsed {:.1}s)",
        path.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

pub fn cmd_asr_test(
    wav: PathBuf,
    dir: Option<PathBuf>,
    language: Option<String>,
    extra_corrections: Vec<String>,
) -> anyhow::Result<()> {
    let store = ConfigStore::user_default()?;
    let mut doc = store.load_settings()?;
    doc.normalize();
    let model_dir = dir.or_else(|| doc.asr.model_dir.clone());
    match inspect_model(model_dir.as_deref()) {
        ModelStatus::Ready { size_bytes } => {
            eprintln!(
                "Model: {} ({size_bytes} bytes)",
                model_dir
                    .as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "default".into())
            );
        }
        other => anyhow::bail!("Model not ready ({other:?}); run `sofadec model-download` first"),
    }
    let mut reader =
        hound::WavReader::open(&wav).with_context(|| format!("open WAV {}", wav.display()))?;
    let spec = reader.spec();
    let samples: Vec<i16> = match spec.sample_format {
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|s| s.map_err(anyhow::Error::from))
            .collect::<anyhow::Result<Vec<_>>>()?,
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|s| {
                s.map(|v| (v.clamp(-1.0, 1.0) * 32_767.0).round() as i16)
                    .map_err(anyhow::Error::from)
            })
            .collect::<anyhow::Result<Vec<_>>>()?,
    };
    let mono = if spec.channels > 1 {
        let ch = usize::from(spec.channels);
        samples
            .chunks_exact(ch)
            .map(|frame| {
                let sum: i32 = frame.iter().map(|&v| i32::from(v)).sum();
                (sum / ch as i32) as i16
            })
            .collect()
    } else {
        samples
    };
    anyhow::ensure!(!mono.is_empty(), "WAV contains no audio samples");

    let mut corrections = doc.asr.corrections;
    for spec in extra_corrections {
        let (from, to) = spec
            .split_once("=>")
            .ok_or_else(|| anyhow::anyhow!("--correction expects 'from => to', got {spec:?}"))?;
        corrections.push(AsrCorrection {
            from: from.trim().to_string(),
            to: to.trim().to_string(),
        });
    }
    let rule_count = corrections.len();
    let settings = AsrSettings {
        language: language.unwrap_or(doc.asr.language),
        use_itn: doc.asr.use_itn,
        num_threads: doc.asr.num_threads,
        model_dir,
        inject_text: false,
        corrections,
    };
    let mut recognizer = create_sense_voice(&settings).map_err(|err| anyhow::anyhow!(err))?;
    if rule_count > 0 {
        eprintln!("Correction rules: {rule_count}");
    }
    let started = Instant::now();
    let duration_secs = mono.len() as f64 / f64::from(spec.sample_rate.max(1));
    let text = recognizer
        .transcribe(&mono, spec.sample_rate)
        .map_err(|err| anyhow::anyhow!(err))?;
    eprintln!(
        "Audio: {:.2}s @ {} Hz ({} ch) | decoded in {:.2}s",
        duration_secs,
        spec.sample_rate,
        spec.channels,
        started.elapsed().as_secs_f64()
    );
    println!("{text}");
    Ok(())
}
