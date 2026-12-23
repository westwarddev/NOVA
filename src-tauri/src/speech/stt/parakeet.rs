//! NVIDIA Parakeet TDT 0.6B v3 (int8, ONNX export by onnx-asr): offline
//! speech recognition for 25 European languages, German included. Audio →
//! log-mel features (nemo128.onnx) → encoder → token-and-duration decoding.

use std::path::Path;
use std::sync::Arc;

use ort::session::Session;
use ort::value::Tensor;

use super::words::{Words, LIKELY};
use crate::speech::runtime::{self, Device, Runtime};

/// Tokens emitted for one encoder frame before NOVA moves on regardless.
const MAX_TOKENS_PER_STEP: usize = 10;

pub struct Parakeet {
    preprocessor: Session,
    encoder: Session,
    decoder: Session,
    vocab: Vec<String>,
    blank: usize,
    state_shape: [usize; 3],
}

/// The token table: "token id" per line; "▁" marks a word start.
pub fn read_vocab(text: &str) -> Vec<String> {
    let mut pairs: Vec<(usize, String)> = text
        .lines()
        .filter_map(|line| {
            let (token, id) = line.rsplit_once(' ')?;
            Some((id.trim().parse().ok()?, token.to_string()))
        })
        .collect();
    pairs.sort_by_key(|(id, _)| *id);
    pairs.into_iter().map(|(_, t)| t).collect()
}

/// Joins tokens into text.
pub fn detokenize(vocab: &[String], tokens: &[usize]) -> String {
    let text: String = tokens.iter().filter_map(|&t| vocab.get(t)).filter(|t| !(t.starts_with("<") && t.ends_with('>'))).map(|t| t.replace('▁', " ")).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Readings of a phrase that are followed at the same time. Two or three words get more of them:
/// there the first sound decides on the language, and is often heard wrong. A long sentence
/// carries itself, and twice as many readings take twice as long.
const READINGS: usize = 4;
const READINGS_OF_A_LONG_ONE: usize = 2;
/// Longer than any command (encoder frames of 80 ms).
const LONG: usize = 75;
/// So many tokens are looked at for each reading and frame.
const CHOICES: usize = 4;
/// Every token more costs a reading some of its likeness, so of several the shortest won: words were
/// left out, and a clearly spoken "Lass uns … spielen" came out as nothing at all. This much for each
/// token makes up for it. Of 408 requests of real people 303 instead of 301 came out word for word;
/// with more, names fell apart.
const PER_TOKEN: f32 = 0.2;

/// What the joint network says after one step: a logit per token and per number of frames to
/// skip, and the state it is in once the token counts.
pub struct Step<S> {
    pub tokens: Vec<f32>,
    pub durations: Vec<f32>,
    pub state: S,
}

/// One way to read the phrase, up to encoder frame `at`.
#[derive(Clone)]
struct Reading<S> {
    at: usize,
    /// Tokens in this frame so far.
    here: usize,
    tokens: Vec<usize>,
    state: S,
    /// How well it fits the sound (a log probability).
    fits: f32,
    /// What its finished words are worth (`Words`), and the word that is being spelled.
    words: f32,
    word: String,
}

impl<S> Reading<S> {
    /// Takes the letters of a token in.
    fn spell(&mut self, token: &str, likely: &Words) {
        if token.starts_with('▁') || !token.chars().any(char::is_alphanumeric) {
            self.words += likely.complete(&self.word);
            self.word.clear();
        }
        self.word.extend(token.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase));
    }

    fn so_far(&self, likely: &Words) -> f32 {
        self.fits + PER_TOKEN * self.tokens.len() as f32 + self.words + likely.so_far(&self.word)
    }

    fn whole(&self, likely: &Words) -> f32 {
        self.fits + PER_TOKEN * self.tokens.len() as f32 + self.words + likely.complete(&self.word)
    }
}

/// Decoding for a token-and-duration transducer: at each frame the joint network names a token
/// (or blank) and how many frames to skip. Follows the best few readings instead of only the
/// likeliest token, and prefers one with words people say to NOVA (`likely`).
pub fn tdt_decode<S: Clone>(frames: usize, vocab: &[String], blank: usize, start: S, likely: &Words, mut step: impl FnMut(usize, Option<usize>, &S) -> Result<Step<S>, String>) -> Result<Vec<usize>, String> {
    let readings = if frames > LONG { READINGS_OF_A_LONG_ONE } else { READINGS };
    let mut open = vec![Reading { at: 0, here: 0, tokens: Vec::new(), state: start, fits: 0.0, words: 0.0, word: String::new() }];
    let mut best: Option<(f32, Vec<usize>)> = None;
    // Always the ones furthest behind, so what is compared has heard about the same.
    while let Some(at) = open.iter().map(|reading| reading.at).min() {
        let (now, mut next): (Vec<_>, Vec<_>) = open.into_iter().partition(|reading| reading.at == at);
        for reading in now {
            let Step { tokens, durations, state } = step(at, reading.tokens.last().copied(), &reading.state)?;
            let skip = argmax(&durations);
            let total = log_sum(&tokens);
            let mut choices = likeliest(&tokens, CHOICES);
            if !choices.contains(&blank) {
                choices.push(blank);
            }
            for token in choices {
                let mut to = Reading { fits: reading.fits + tokens[token] - total, ..reading.clone() };
                if token == blank {
                    to.at += skip.max(1);
                    to.here = 0;
                } else {
                    to.tokens.push(token);
                    to.state = state.clone();
                    to.here += 1;
                    to.spell(vocab.get(token).map_or("", String::as_str), likely);
                    if skip > 0 || to.here == MAX_TOKENS_PER_STEP {
                        to.at += skip.max(1);
                        to.here = 0;
                    }
                }
                if to.at >= frames {
                    let worth = to.whole(likely);
                    if best.as_ref().is_none_or(|(most, _)| worth > *most) {
                        best = Some((worth, to.tokens));
                    }
                    continue;
                }
                // The same words at the same place count once.
                match next.iter_mut().find(|other| other.at == to.at && other.tokens == to.tokens) {
                    Some(other) if other.fits < to.fits => *other = to,
                    Some(_) => {}
                    None => next.push(to),
                }
            }
        }
        next.sort_by(|a, b| b.so_far(likely).total_cmp(&a.so_far(likely)));
        next.truncate(readings);
        open = next;
    }
    Ok(best.map(|(_, tokens)| tokens).unwrap_or_default())
}

/// The logarithm of the sum of the exponentials: what turns logits into log probabilities.
fn log_sum(values: &[f32]) -> f32 {
    let most = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    most + values.iter().map(|value| (value - most).exp()).sum::<f32>().ln()
}

/// The places of the `count` largest values.
fn likeliest(values: &[f32], count: usize) -> Vec<usize> {
    let mut places: Vec<usize> = Vec::with_capacity(count + 1);
    for (place, value) in values.iter().enumerate() {
        if places.len() < count || *value > values[places[count - 1]] {
            let before = places.iter().position(|&other| *value > values[other]).unwrap_or(places.len());
            places.insert(before, place);
            places.truncate(count);
        }
    }
    places
}

fn argmax(values: &[f32]) -> usize {
    values.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i).unwrap_or(0)
}

impl Parakeet {
    pub fn open(runtime: &Runtime, dir: &Path, device: &Device) -> Result<Self, String> {
        // Feature extraction is tiny and shape-changing: it always runs on the processor.
        let preprocessor = runtime::session(runtime, &dir.join("nemo128.onnx"), &Device::Cpu { threads: 1 })?;
        let encoder = runtime::session(runtime, &dir.join("encoder-model.int8.onnx"), device)?;
        let decoder = runtime::session(runtime, &dir.join("decoder_joint-model.int8.onnx"), &match device {
            // The decoder runs once per frame on tiny inputs: the processor is faster for it.
            Device::DirectMl { .. } => Device::Cpu { threads: 1 },
            other => other.clone(),
        })?;
        let vocab = read_vocab(&std::fs::read_to_string(dir.join("vocab.txt")).map_err(|e| e.to_string())?);
        let blank = vocab.iter().position(|t| t == "<blk>").unwrap_or(vocab.len().saturating_sub(1));
        let state_shape = decoder
            .inputs()
            .iter()
            .find(|i| i.name() == "input_states_1")
            .and_then(|i| i.dtype().tensor_shape().map(|s| s.to_vec()))
            .map(|s| [s.first().copied().unwrap_or(2).max(1) as usize, 1, s.get(2).copied().unwrap_or(640).max(1) as usize])
            .unwrap_or([2, 1, 640]);
        Ok(Self { preprocessor, encoder, decoder, vocab, blank, state_shape })
    }

    /// Text spoken in `audio` (16 kHz mono).
    pub fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
        if audio.len() < 1600 {
            return Ok(String::new());
        }
        let fail = |e: ort::Error| e.to_string();
        let features = self
            .preprocessor
            .run(ort::inputs![
                "waveforms" => Tensor::from_array(([1usize, audio.len()], audio.to_vec())).map_err(fail)?,
                "waveforms_lens" => Tensor::from_array(([1usize], vec![audio.len() as i64])).map_err(fail)?,
            ])
            .map_err(fail)?;
        let (shape, data) = features["features"].try_extract_tensor::<f32>().map_err(fail)?;
        let (mels, frames) = (shape[1] as usize, shape[2] as usize);
        let lens = features["features_lens"].try_extract_tensor::<i64>().map_err(fail)?.1.first().copied().unwrap_or(frames as i64);
        let input = Tensor::from_array(([1usize, mels, frames], data.to_vec())).map_err(fail)?;
        drop(features);
        let encoded = self
            .encoder
            .run(ort::inputs!["audio_signal" => input, "length" => Tensor::from_array(([1usize], vec![lens])).map_err(fail)?])
            .map_err(fail)?;
        let (shape, data) = encoded["outputs"].try_extract_tensor::<f32>().map_err(fail)?;
        let (dim, steps) = (shape[1] as usize, shape[2] as usize);
        let valid = encoded["encoded_lengths"].try_extract_tensor::<i64>().map_err(fail)?.1.first().map(|&l| l as usize).unwrap_or(steps).min(steps);
        // [1, D, T] → one D-vector per frame.
        let frame = |t: usize| -> Vec<f32> { (0..dim).map(|d| data[d * steps + t]).collect() };
        let vocab_len = self.vocab.len();
        let state_len: usize = self.state_shape.iter().product();
        let start = Arc::new((vec![0f32; state_len], vec![0f32; state_len]));
        let blank = self.blank;
        let shape = self.state_shape;
        let decoder = &mut self.decoder;
        let tokens = tdt_decode(valid, &self.vocab, blank, start, &LIKELY, |t, last, state| {
            let outputs = decoder
                .run(ort::inputs![
                    "encoder_outputs" => Tensor::from_array(([1usize, dim, 1], frame(t))).map_err(fail)?,
                    "targets" => Tensor::from_array(([1usize, 1], vec![last.unwrap_or(blank) as i32])).map_err(fail)?,
                    "target_length" => Tensor::from_array(([1usize], vec![1i32])).map_err(fail)?,
                    "input_states_1" => Tensor::from_array((shape, state.0.clone())).map_err(fail)?,
                    "input_states_2" => Tensor::from_array((shape, state.1.clone())).map_err(fail)?,
                ])
                .map_err(fail)?;
            let (_, logits) = outputs["outputs"].try_extract_tensor::<f32>().map_err(fail)?;
            Ok(Step {
                tokens: logits[..vocab_len.min(logits.len())].to_vec(),
                durations: logits.get(vocab_len..).unwrap_or(&[]).to_vec(),
                // Counts only for a reading that takes a real token from here.
                state: Arc::new((outputs["output_states_1"].try_extract_tensor::<f32>().map_err(fail)?.1.to_vec(), outputs["output_states_2"].try_extract_tensor::<f32>().map_err(fail)?.1.to_vec())),
            })
        })?;
        Ok(detokenize(&self.vocab, &tokens))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_token_table_and_joins_words() {
        let vocab = read_vocab("<unk> 0\n▁Hallo 1\n▁Welt 2\n! 3\n<blk> 4\n");
        assert_eq!(vocab, vec!["<unk>", "▁Hallo", "▁Welt", "!", "<blk>"]);
        assert_eq!(detokenize(&vocab, &[1, 2, 3]), "Hallo Welt!");
        assert_eq!(detokenize(&vocab, &[0, 1]), "Hallo");
    }

    fn table(tokens: &[&str]) -> Vec<String> {
        tokens.iter().map(|token| token.to_string()).collect()
    }

    /// Logits that say exactly these probabilities, and how many frames to skip.
    fn named(probabilities: &[f32], skip: usize) -> Step<()> {
        let durations = (0..5).map(|n| if n == skip { 9.0 } else { 0.0 }).collect();
        Step { tokens: probabilities.iter().map(|p| p.max(1e-9).ln()).collect(), durations, state: () }
    }

    #[test]
    fn decodes_tokens_and_durations() {
        // Frames 0..6; blank = 3. Frame 0: token 1, stay; then blank, skip 2; frame 2: token 2 and skip 4 → done.
        let vocab = table(&["<unk>", "▁a", "▁b", "<blk>"]);
        let tokens = tdt_decode(6, &vocab, 3, (), &Words::new(""), |t, last, _| {
            Ok(match (t, last) {
                (0, None) => named(&[0.0, 0.9, 0.0, 0.1], 0),
                (0, Some(1)) => named(&[0.0, 0.1, 0.0, 0.9], 2),
                (2, _) => named(&[0.0, 0.0, 0.9, 0.1], 4),
                _ => named(&[0.0, 0.0, 0.0, 1.0], 1),
            })
        })
        .unwrap();
        assert_eq!(tokens, vec![1, 2]);
        // A frame that keeps naming tokens moves on after ten.
        let stuck = tdt_decode(2, &vocab, 3, (), &Words::new(""), |_, _, _| Ok(named(&[0.0, 1.0, 0.0, 0.0], 0))).unwrap();
        assert_eq!(stuck.len(), 2 * MAX_TOKENS_PER_STEP);
    }

    /// "Öffne Paint" as it was read: the first sound is a little more like "Of" than like "Öff".
    fn of_a_pint(_: usize, last: Option<usize>, _: &()) -> Result<Step<()>, String> {
        Ok(match last {
            None => named(&[0.55, 0.0, 0.0, 0.4, 0.0, 0.0, 0.05], 1),
            Some(0) => named(&[0.0, 0.9, 0.0, 0.0, 0.0, 0.0, 0.1], 1),
            Some(1) => named(&[0.0, 0.0, 0.9, 0.0, 0.0, 0.0, 0.1], 1),
            Some(3) => named(&[0.0, 0.0, 0.0, 0.0, 0.9, 0.0, 0.1], 1),
            Some(4) => named(&[0.0, 0.0, 0.45, 0.0, 0.0, 0.4, 0.15], 1),
            _ => named(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0], 1),
        })
    }

    #[test]
    fn a_command_wins_over_words_that_sound_like_it() {
        let vocab = table(&["▁Of", "▁a", "▁pint", "▁Öff", "ne", "▁Paint", "<blk>"]);
        let read = |words: &'static str| detokenize(&vocab, &tdt_decode(5, &vocab, 6, (), &Words::new(words), of_a_pint).unwrap());
        assert_eq!(read(""), "Of a pint", "what the sound alone says");
        assert_eq!(read("öffne paint"), "Öffne Paint");
        // Only whole words count: this isn't "öffnen", and nothing here sounds like the others.
        assert_eq!(read("öffnen schließen"), "Of a pint");
        // The last word counts too, though nothing comes after it.
        assert_eq!(read("öffne"), "Öffne pint");
    }

    #[test]
    fn a_word_is_not_left_out_only_because_less_is_likelier() {
        // Each word is the likeliest where it is said. But with a little doubt in every one, all
        // of them are less likely than nothing: only the first has to be missed for that.
        let vocab = table(&["▁Lass", "▁uns", "▁los", "<blk>"]);
        let tokens = tdt_decode(3, &vocab, 3, (), &Words::new(""), |at, last, _| {
            Ok(match (at, last) {
                (0, _) => named(&[0.52, 0.0, 0.0, 0.48], 1),
                (_, Some(0)) => named(&[0.0, 0.9, 0.0, 0.1], 1),
                (_, Some(1)) => named(&[0.0, 0.0, 0.7, 0.3], 1),
                _ => named(&[0.0, 0.0, 0.0, 1.0], 1),
            })
        })
        .unwrap();
        assert_eq!(detokenize(&vocab, &tokens), "Lass uns los");
    }

    #[test]
    fn finds_the_likeliest_tokens() {
        assert_eq!(likeliest(&[0.1, 3.0, -1.0, 2.0, 5.0], 3), vec![4, 1, 3]);
        assert_eq!(likeliest(&[1.0, 2.0], 4), vec![1, 0]);
        assert!((log_sum(&[0.25f32.ln(), 0.75f32.ln()])).abs() < 1e-5);
    }
}
