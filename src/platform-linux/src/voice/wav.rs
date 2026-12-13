//! WAV persistence for decoded ATVV voice sessions.
//!
//! Recordings are written as mono 16-bit PCM (`hound`) to a hidden temporary
//! file in the destination directory and atomically renamed to
//! `rec-YYYYMMDD-HHMMSS.wav` (with a numeric suffix on same-second conflicts).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

/// ATVV capability bit for 8 kHz IMA ADPCM audio.
pub const CODEC_8KHZ: u16 = 0x0001;
/// ATVV capability bit for 16 kHz IMA ADPCM audio.
pub const CODEC_16KHZ: u16 = 0x0002;
/// Fallback sample rate when capabilities are missing or unrecognized.
pub const DEFAULT_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Error)]
pub enum WavError {
    #[error("wav io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("wav encode error: {0}")]
    Encode(#[from] hound::Error),
}

/// Resolves the PCM sample rate from the `GET_CAPS_RESP` codec bitmask.
///
/// Bit 1 (`0x0002`, 16 kHz) is preferred when both bits are advertised; unknown
/// or missing capabilities fall back to 16 kHz with a warning.
pub fn sample_rate_from_codecs(codecs: Option<u16>) -> u32 {
    match codecs {
        Some(mask) if mask & CODEC_16KHZ != 0 => 16_000,
        Some(mask) if mask & CODEC_8KHZ != 0 => 8_000,
        other => {
            tracing::warn!(
                codecs = ?other,
                "unknown or missing ATVV audio codec capabilities; falling back to {DEFAULT_SAMPLE_RATE} Hz"
            );
            DEFAULT_SAMPLE_RATE
        }
    }
}

/// Writes mono 16-bit PCM samples to a timestamped WAV file in `output_dir`.
pub fn write_wav(
    output_dir: &Path,
    sample_rate: u32,
    samples: &[i16],
) -> Result<PathBuf, WavError> {
    write_wav_at(output_dir, sample_rate, samples, SystemTime::now())
}

/// Like [`write_wav`], with an explicit wall-clock timestamp (useful for tests).
pub fn write_wav_at(
    output_dir: &Path,
    sample_rate: u32,
    samples: &[i16],
    now: SystemTime,
) -> Result<PathBuf, WavError> {
    fs::create_dir_all(output_dir)?;

    let unix_secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let stem = recording_stem(unix_secs, local_utc_offset(unix_secs));
    let target_path = next_available_path(output_dir, &stem);
    let file_name = target_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("recording.wav");
    let tmp_path = output_dir.join(format!(".{file_name}.{}.tmp", std::process::id()));

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let result = (|| {
        let mut writer = hound::WavWriter::create(&tmp_path, spec)?;
        for &sample in samples {
            writer.write_sample(sample)?;
        }
        writer.finalize()?;
        fs::rename(&tmp_path, &target_path)?;
        Ok(target_path.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

fn next_available_path(output_dir: &Path, stem: &str) -> PathBuf {
    let candidate = output_dir.join(format!("{stem}.wav"));
    if !candidate.exists() {
        return candidate;
    }
    for seq in 1..10_000u32 {
        let candidate = output_dir.join(format!("{stem}-{seq}.wav"));
        if !candidate.exists() {
            return candidate;
        }
    }
    // Extremely unlikely fallback if 10k recordings share the same second.
    output_dir.join(format!("{stem}-{}.wav", std::process::id()))
}

fn recording_stem(unix_secs: i64, utc_offset_secs: i32) -> String {
    let local_secs = unix_secs + i64::from(utc_offset_secs);
    let days = local_secs.div_euclid(86_400);
    let day_secs = local_secs.rem_euclid(86_400);
    let hour = day_secs / 3_600;
    let minute = (day_secs % 3_600) / 60;
    let second = day_secs % 60;
    let (year, month, day) = civil_from_days(days);
    format!("rec-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// Converts days since 1970-01-01 to `(year, month, day)` (Howard Hinnant's algorithm).
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Reads the local UTC offset (in seconds) for `unix_secs` from `/etc/localtime`
/// (TZif v1/v2/v3), falling back to UTC when unavailable.
fn local_utc_offset(unix_secs: i64) -> i32 {
    fs::read("/etc/localtime")
        .ok()
        .and_then(|data| tzif_utc_offset(&data, unix_secs))
        .unwrap_or(0)
}

struct TzifHeader {
    isutcnt: usize,
    isstdcnt: usize,
    leapcnt: usize,
    timecnt: usize,
    typecnt: usize,
    charcnt: usize,
}

impl TzifHeader {
    fn block_len(&self, time_size: usize) -> Option<usize> {
        self.timecnt
            .checked_mul(time_size + 1)?
            .checked_add(self.typecnt.checked_mul(6)?)?
            .checked_add(self.charcnt)?
            .checked_add(self.leapcnt.checked_mul(time_size + 4)?)?
            .checked_add(self.isstdcnt)?
            .checked_add(self.isutcnt)
    }
}

fn tzif_utc_offset(data: &[u8], unix_secs: i64) -> Option<i32> {
    let (version, header_v1) = parse_tzif_header(data, 0)?;
    let (header, base, time_size) = if matches!(version, b'2' | b'3' | b'4') {
        let second_header = 44 + header_v1.block_len(4)?;
        let (_, header_v2) = parse_tzif_header(data, second_header)?;
        (header_v2, second_header + 44, 8)
    } else {
        (header_v1, 44, 4)
    };
    if header.typecnt == 0 {
        return None;
    }

    let times_len = header.timecnt.checked_mul(time_size)?;
    let indices_offset = base.checked_add(times_len)?;
    let ttinfo_offset = indices_offset.checked_add(header.timecnt)?;
    let end_offset = ttinfo_offset
        .checked_add(header.typecnt.checked_mul(6)?)?
        .checked_add(header.charcnt)?;
    if end_offset > data.len() {
        return None;
    }

    let read_time = |idx: usize| -> Option<i64> {
        let offset = base + idx * time_size;
        if time_size == 8 {
            read_be_i64(data, offset)
        } else {
            read_be_i32(data, offset).map(i64::from)
        }
    };
    let is_std = |idx: usize| data.get(ttinfo_offset + idx * 6 + 4) == Some(&0);

    let mut chosen = None;
    for idx in 0..header.timecnt {
        let Some(transition) = read_time(idx) else {
            break;
        };
        if transition > unix_secs {
            break;
        }
        chosen = data.get(indices_offset + idx).map(|&b| usize::from(b));
    }
    let type_idx = chosen.or_else(|| (0..header.typecnt).find(|&idx| is_std(idx)))?;
    if type_idx >= header.typecnt {
        return None;
    }
    read_be_i32(data, ttinfo_offset + type_idx * 6)
}

fn parse_tzif_header(data: &[u8], offset: usize) -> Option<(u8, TzifHeader)> {
    if data.get(offset..offset + 4)? != b"TZif" {
        return None;
    }
    let version = *data.get(offset + 4)?;
    Some((
        version,
        TzifHeader {
            isutcnt: read_be_u32(data, offset + 20)? as usize,
            isstdcnt: read_be_u32(data, offset + 24)? as usize,
            leapcnt: read_be_u32(data, offset + 28)? as usize,
            timecnt: read_be_u32(data, offset + 32)? as usize,
            typecnt: read_be_u32(data, offset + 36)? as usize,
            charcnt: read_be_u32(data, offset + 40)? as usize,
        },
    ))
}

fn read_be_u32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(bytes))
}

fn read_be_i32(data: &[u8], offset: usize) -> Option<i32> {
    let bytes: [u8; 4] = data.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(i32::from_be_bytes(bytes))
}

fn read_be_i64(data: &[u8], offset: usize) -> Option<i64> {
    let bytes: [u8; 8] = data.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(i64::from_be_bytes(bytes))
}
