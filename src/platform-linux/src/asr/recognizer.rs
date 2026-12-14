//! Speech recognizer abstraction and SenseVoice implementation.

#[cfg(feature = "asr")]
use std::path::Path;

use sofadec_core::{AsrCorrection, AsrSettings};

use super::AsrError;
#[cfg(feature = "asr")]
use super::correct::TextCorrector;
#[cfg(feature = "asr")]
use super::model::{model_paths, verify_model};
#[cfg(feature = "asr")]
use crate::voice::resample::resample_to_16k;

pub const ASR_SAMPLE_RATE: u32 = 16_000;

pub fn pcm_to_f32(samples: &[i16]) -> Vec<f32> {
    samples.iter().map(|&s| f32::from(s) / 32_768.0).collect()
}

pub trait SpeechRecognizer: Send {
    fn transcribe(&mut self, samples: &[i16], sample_rate: u32) -> Result<String, AsrError>;

    fn set_corrections(&mut self, _corrections: &[AsrCorrection]) {}
}

pub trait RecognizerFactory: Send {
    fn create(&self, settings: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError>;
}

#[derive(Debug, Default)]
pub struct SherpaFactory;

impl RecognizerFactory for SherpaFactory {
    fn create(&self, settings: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError> {
        create_sense_voice(settings)
    }
}

#[cfg(feature = "asr")]
pub fn create_sense_voice(settings: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError> {
    let (model, tokens) = model_paths(settings.model_dir.as_deref());
    verify_model(settings.model_dir.as_deref())?;
    let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
    config.model_config.tokens = Some(path_to_str(&tokens)?);
    config.model_config.num_threads = settings.num_threads.clamp(1, 8) as i32;
    config.model_config.debug = false;
    config.model_config.sense_voice = sherpa_onnx::OfflineSenseVoiceModelConfig {
        model: Some(path_to_str(&model)?),
        language: Some(settings.language.clone()),
        use_itn: settings.use_itn,
    };
    let recognizer = sherpa_onnx::OfflineRecognizer::create(&config).ok_or_else(|| {
        AsrError::Recognize("sherpa-onnx 无法加载模型（请检查模型文件与语言设置）".into())
    })?;
    Ok(Box::new(SherpaRecognizer {
        recognizer,
        corrector: TextCorrector::new(&settings.corrections),
    }))
}

#[cfg(not(feature = "asr"))]
pub fn create_sense_voice(_settings: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError> {
    Err(AsrError::Recognize(
        "当前构建未启用 asr feature，本地语音识别不可用".into(),
    ))
}

#[cfg(feature = "asr")]
struct SherpaRecognizer {
    recognizer: sherpa_onnx::OfflineRecognizer,
    corrector: TextCorrector,
}

#[cfg(feature = "asr")]
impl SpeechRecognizer for SherpaRecognizer {
    fn transcribe(&mut self, samples: &[i16], sample_rate: u32) -> Result<String, AsrError> {
        if samples.is_empty() {
            return Err(AsrError::NoSpeech);
        }
        let resampled;
        let pcm = if sample_rate == ASR_SAMPLE_RATE {
            samples
        } else {
            resampled = resample_to_16k(samples, sample_rate);
            &resampled
        };
        let floats = pcm_to_f32(pcm);
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(ASR_SAMPLE_RATE as i32, &floats);
        self.recognizer.decode(&stream);
        let text = stream
            .get_result()
            .map(|result| result.text.trim().to_string())
            .unwrap_or_default();
        if text.is_empty() {
            return Err(AsrError::NoSpeech);
        }
        Ok(self.corrector.apply(&text))
    }

    fn set_corrections(&mut self, corrections: &[AsrCorrection]) {
        self.corrector = TextCorrector::new(corrections);
    }
}

#[cfg(feature = "asr")]
fn path_to_str(path: &Path) -> Result<String, AsrError> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        AsrError::Recognize(format!("模型路径包含非 UTF-8 字符: {}", path.display()))
    })
}
