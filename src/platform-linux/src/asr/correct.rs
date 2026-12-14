//! Offline pinyin-aware phrase correction for ASR output.
//!
//! Uses the bundled sherpa-onnx / pypinyin lexicon (`asr_lexicon.txt`) to map
//! recurring homophone mistakes (e.g. `复制没有问题 => 复测没有问题`) back to the
//! intended phrase, plus literal replacement for mixed-language terms.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;

use sofadec_core::AsrCorrection;

const LEXICON_RAW: &str = include_str!("../../assets/asr_lexicon.txt");
const MAX_WORD_CHARS: usize = 10;

struct Lexicon {
    words: HashMap<&'static str, &'static str>,
    bodies: HashSet<&'static str>,
}

fn lexicon() -> &'static Lexicon {
    static INSTANCE: OnceLock<Lexicon> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        let mut words = HashMap::with_capacity(66_395);
        let mut bodies = HashSet::with_capacity(512);
        for line in LEXICON_RAW.lines() {
            let Some((word, rest)) = line.split_once(char::is_whitespace) else {
                continue;
            };
            let pinyin = rest.trim_start();
            for syl in pinyin.split_whitespace() {
                if syl.len() > 1 {
                    bodies.insert(&syl[..syl.len() - 1]);
                }
            }
            words.insert(word, pinyin);
        }
        Lexicon { words, bodies }
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Syllable {
    body: String,
    tone: Option<u8>,
}

impl Syllable {
    fn from_lexicon(token: &str) -> Option<Self> {
        let last = *token.as_bytes().last()?;
        if !last.is_ascii_digit() || token.len() < 2 {
            return None;
        }
        Some(Self {
            body: token[..token.len() - 1].to_string(),
            tone: Some(last - b'0'),
        })
    }

    fn matches(&self, spoken: &Self) -> bool {
        !self.body.is_empty()
            && self.body == spoken.body
            && (self.tone.is_none() || self.tone == spoken.tone)
    }
}

fn normalize_pinyin_input(input: &str) -> String {
    input
        .trim()
        .to_ascii_lowercase()
        .replace("u:", "v")
        .replace('ü', "v")
}

fn parse_pinyin_pattern(input: &str) -> Option<Vec<Syllable>> {
    let normalized = normalize_pinyin_input(input);
    if !normalized
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b' ' || b == b'\'')
    {
        return None;
    }
    let mut out = Vec::new();
    for chunk in normalized.split([' ', '\'']).filter(|s| !s.is_empty()) {
        out.extend(parse_chunk(chunk)?);
    }
    if out.is_empty() { None } else { Some(out) }
}

fn parse_chunk(chunk: &str) -> Option<Vec<Syllable>> {
    let bytes = chunk.as_bytes();
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return None;
    }
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            if !(b'1'..=b'5').contains(&b) || i == start {
                return None;
            }
            parts.push(&chunk[start..=i]);
            start = i + 1;
        }
    }
    if start < chunk.len() {
        parts.push(&chunk[start..]);
    }
    let mut out = Vec::new();
    for part in parts {
        out.extend(split_body(part)?);
    }
    if out.is_empty() { None } else { Some(out) }
}

fn split_body(part: &str) -> Option<Vec<Syllable>> {
    let (body, tone) = match part.as_bytes().last() {
        Some(b'1'..=b'5') => {
            let tone = part.as_bytes()[part.len() - 1] - b'0';
            (&part[..part.len() - 1], Some(tone))
        }
        _ => (part, None),
    };
    if body.is_empty() {
        return None;
    }
    let lex = lexicon();
    if lex.bodies.contains(body) {
        return Some(vec![Syllable {
            body: body.to_string(),
            tone,
        }]);
    }
    if tone.is_some() {
        return None;
    }
    let n = body.len();
    let mut memo: Vec<Option<Vec<Syllable>>> = vec![None; n + 1];
    memo[n] = Some(Vec::new());
    for end in (0..n).rev() {
        for len in 1..=(n - end).min(6) {
            let stop = end + len;
            let Some(tail) = &memo[stop] else { continue };
            let candidate = &body[end..stop];
            if lex.bodies.contains(candidate) {
                let mut syllables = Vec::with_capacity(tail.len() + 1);
                syllables.push(Syllable {
                    body: candidate.to_string(),
                    tone: None,
                });
                syllables.extend(tail.iter().cloned());
                memo[end] = Some(syllables);
                break;
            }
        }
    }
    memo[0].clone()
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff)
}

fn text_to_syllables(text: &str) -> Option<Vec<Syllable>> {
    let mut out = Vec::new();
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if !is_cjk(ch) {
            return None;
        }
        let mut buf = [0u8; 4];
        let word = ch.encode_utf8(&mut buf);
        let pinyin = lexicon().words.get(word)?;
        for syl in pinyin.split_whitespace() {
            out.push(Syllable::from_lexicon(syl)?);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

struct PositionedSyllable {
    range: Range<usize>,
    syl: Syllable,
}

fn chinese_run_syllables(run: &str, base: usize) -> Vec<PositionedSyllable> {
    let lex = lexicon();
    let chars: Vec<(usize, char)> = run.char_indices().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let mut matched = None;
        for n in (1..=(chars.len() - i).min(MAX_WORD_CHARS)).rev() {
            let end = chars.get(i + n).map(|&(b, _)| b).unwrap_or(run.len());
            if let Some(&pinyin) = lex.words.get(&run[chars[i].0..end]) {
                matched = Some((n, end, pinyin));
                break;
            }
        }
        if let Some((n, end, pinyin)) = matched {
            for (offset, token) in pinyin.split_whitespace().enumerate() {
                let c_start = chars[i + offset].0;
                let c_end = chars.get(i + offset + 1).map(|&(b, _)| b).unwrap_or(end);
                if let Some(syl) = Syllable::from_lexicon(token) {
                    out.push(PositionedSyllable {
                        range: base + c_start..base + c_end,
                        syl,
                    });
                }
            }
            i += n;
        } else {
            let end = chars.get(i + 1).map(|&(b, _)| b).unwrap_or(run.len());
            out.push(PositionedSyllable {
                range: base + chars[i].0..base + end,
                syl: Syllable {
                    body: String::new(),
                    tone: None,
                },
            });
            i += 1;
        }
    }
    out
}

fn segment_text(text: &str) -> Vec<Option<PositionedSyllable>> {
    let mut tokens = Vec::new();
    let mut run_start = None;
    for (idx, ch) in text.char_indices() {
        if is_cjk(ch) {
            run_start.get_or_insert(idx);
        } else {
            if let Some(start) = run_start.take() {
                tokens.extend(
                    chinese_run_syllables(&text[start..idx], start)
                        .into_iter()
                        .map(Some),
                );
            }
            tokens.push(None);
        }
    }
    if let Some(start) = run_start {
        tokens.extend(
            chinese_run_syllables(&text[start..], start)
                .into_iter()
                .map(Some),
        );
    }
    tokens
}

struct PinyinRule {
    patterns: Vec<Vec<Syllable>>,
    to: String,
}

struct LiteralRule {
    from: String,
    to: String,
}

pub struct TextCorrector {
    literal_rules: Vec<LiteralRule>,
    pinyin_rules: Vec<PinyinRule>,
}

impl TextCorrector {
    pub fn new(corrections: &[AsrCorrection]) -> Self {
        let mut literal_rules = Vec::new();
        let mut pinyin_rules = Vec::new();
        for item in corrections {
            let from = item.from.trim();
            let to = item.to.trim();
            if from.is_empty() || to.is_empty() {
                continue;
            }
            if from.chars().any(is_cjk) {
                let mut patterns = Vec::new();
                if let Some(p) = text_to_syllables(from) {
                    patterns.push(p);
                }
                if let Some(p) = text_to_syllables(to)
                    && !patterns.contains(&p)
                {
                    patterns.push(p);
                }
                if !patterns.is_empty() {
                    pinyin_rules.push(PinyinRule {
                        patterns,
                        to: to.to_string(),
                    });
                    continue;
                }
            } else if let Some(pattern) = parse_pinyin_pattern(from) {
                pinyin_rules.push(PinyinRule {
                    patterns: vec![pattern],
                    to: to.to_string(),
                });
                continue;
            }
            literal_rules.push(LiteralRule {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        pinyin_rules.sort_by_key(|rule| std::cmp::Reverse(rule.patterns[0].len()));
        Self {
            literal_rules,
            pinyin_rules,
        }
    }

    pub fn is_noop(&self) -> bool {
        self.literal_rules.is_empty() && self.pinyin_rules.is_empty()
    }

    pub fn apply(&self, text: &str) -> String {
        if self.is_noop() || text.is_empty() {
            return text.to_string();
        }
        let mut current = text.to_string();
        for rule in &self.literal_rules {
            let LiteralRule { from, to } = rule;
            current = if from.is_ascii() {
                replace_ascii_ci(&current, from, to)
            } else {
                current.replace(from, to)
            };
        }
        if !self.pinyin_rules.is_empty() {
            current = self.apply_pinyin(&current);
        }
        current
    }

    fn apply_pinyin(&self, text: &str) -> String {
        let tokens = segment_text(text);
        let mut edits: Vec<(Range<usize>, &str)> = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let Some(first) = &tokens[i] else {
                i += 1;
                continue;
            };
            let mut matched = None;
            for rule in &self.pinyin_rules {
                for pattern in &rule.patterns {
                    let end = i + pattern.len();
                    if end > tokens.len() {
                        continue;
                    }
                    let all_match = pattern
                        .iter()
                        .zip(&tokens[i..end])
                        .all(|(pat, tok)| tok.as_ref().is_some_and(|pos| pat.matches(&pos.syl)));
                    if all_match {
                        let last = tokens[end - 1].as_ref().unwrap();
                        matched = Some((
                            first.range.start..last.range.end,
                            rule.to.as_str(),
                            pattern.len(),
                        ));
                        break;
                    }
                }
                if matched.is_some() {
                    break;
                }
            }
            if let Some((range, to, consumed)) = matched {
                edits.push((range, to));
                i += consumed;
            } else {
                i += 1;
            }
        }
        if edits.is_empty() {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0;
        for (range, to) in edits {
            out.push_str(&text[cursor..range.start]);
            out.push_str(to);
            cursor = range.end;
        }
        out.push_str(&text[cursor..]);
        out
    }
}

fn replace_ascii_ci(text: &str, from: &str, to: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = from.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(pos) = lower[cursor..].find(&needle) {
        let start = cursor + pos;
        out.push_str(&text[cursor..start]);
        out.push_str(to);
        cursor = start + from.len();
    }
    out.push_str(&text[cursor..]);
    out
}
