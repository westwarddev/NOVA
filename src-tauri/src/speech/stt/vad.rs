//! Silero VAD (v5): how likely each 32 ms of microphone audio is speech, and
//! where spoken phrases start and end.

use std::path::Path;

use ort::session::Session;
use ort::value::Tensor;

use crate::speech::runtime::{self, Device, Runtime};

/// Samples per frame at 16 kHz (32 ms).
pub const FRAME: usize = 512;
/// Silero v5 looks at the end of the previous frame too.
const CONTEXT: usize = 64;
pub const FRAME_MS: u32 = 32;
/// Above it there is no doubt that somebody speaks.
const SURE: f32 = 0.9;

/// Quiet microphones are made louder for the detector: it knows speech by how loud it is, too. Of
/// requests recorded at a hundredth of full level it missed 3 in 50 and was unsure of 10 more,
/// and it noticed the others a tenth of a second later, too late for their first sound. With
/// this it misses none.
#[derive(Default)]
struct Level {
    /// The loudest lately, forgotten bit by bit.
    loudest: f32,
}

impl Level {
    const TARGET: f32 = 0.25;
    /// More would make voices out of the noise of the microphone itself.
    const MOST: f32 = 8.0;
    /// Half forgotten after about 15 s: a slammed door doesn't make NOVA deaf for long.
    const KEPT: f32 = 0.9985;

    /// How much louder this frame has to be. Looks at the frame first, so nothing is ever clipped.
    fn gain(&mut self, frame: &[f32]) -> f32 {
        let peak = frame.iter().fold(0f32, |most, sample| most.max(sample.abs()));
        self.loudest = peak.max(self.loudest * Self::KEPT);
        (Self::TARGET / self.loudest.max(1e-5)).clamp(1.0, Self::MOST)
    }
}

pub struct Vad {
    session: Session,
    state: Vec<f32>,
    context: Vec<f32>,
    level: Level,
    /// Some exports take the sample rate as a scalar, others as [1].
    scalar_rate: bool,
}

impl Vad {
    pub fn open(runtime: &Runtime, model: &Path) -> Result<Self, String> {
        let session = runtime::session(runtime, model, &Device::Cpu { threads: 1 })?;
        let scalar_rate = session.inputs().iter().find(|i| i.name() == "sr").and_then(|i| i.dtype().tensor_shape().map(|s| s.is_empty())).unwrap_or(true);
        Ok(Self { session, state: vec![0.0; 2 * 128], context: vec![0.0; CONTEXT], level: Level::default(), scalar_rate })
    }

    pub fn reset(&mut self) {
        self.state.iter_mut().for_each(|s| *s = 0.0);
        self.context.iter_mut().for_each(|s| *s = 0.0);
        self.level = Level::default();
    }

    /// Speech probability of one frame (`FRAME` samples, 16 kHz).
    pub fn probability(&mut self, frame: &[f32]) -> Result<f32, String> {
        let fail = |e: ort::Error| e.to_string();
        let mut input = Vec::with_capacity(CONTEXT + FRAME);
        input.extend_from_slice(&self.context);
        let gain = self.level.gain(frame);
        input.extend(frame.iter().take(FRAME).map(|sample| sample * gain));
        input.resize(CONTEXT + FRAME, 0.0);
        self.context.copy_from_slice(&input[input.len() - CONTEXT..]);
        let rate = if self.scalar_rate { Tensor::from_array(((), vec![16_000i64])) } else { Tensor::from_array(([1usize], vec![16_000i64])) }.map_err(fail)?;
        let outputs = self
            .session
            .run(ort::inputs![
                "input" => Tensor::from_array(([1usize, CONTEXT + FRAME], input)).map_err(fail)?,
                "state" => Tensor::from_array(([2usize, 1, 128], self.state.clone())).map_err(fail)?,
                "sr" => rate,
            ])
            .map_err(fail)?;
        let probability = outputs["output"].try_extract_tensor::<f32>().map_err(fail)?.1.first().copied().unwrap_or(0.0);
        self.state = outputs["stateN"].try_extract_tensor::<f32>().map_err(fail)?.1.to_vec();
        Ok(probability)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Turns probabilities into phrase starts and ends: speech after two likely
/// frames in a row, the end after `end_ms` of quiet.
pub struct Segmenter {
    speaking: bool,
    above: u32,
    below: u32,
    end_frames: u32,
    /// See `sure`.
    sure: u32,
}

impl Segmenter {
    pub fn new(end_ms: u32) -> Self {
        Self { speaking: false, above: 0, below: 0, end_frames: end_ms.div_ceil(FRAME_MS), sure: 0 }
    }

    /// From now on so much quiet ends a phrase.
    pub fn wait(&mut self, end_ms: u32) {
        self.end_frames = end_ms.div_ceil(FRAME_MS);
    }

    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// So many frames of the phrase being spoken were quiet lately, in a row.
    pub fn quiet(&self) -> u32 {
        self.below
    }

    /// So many frames of this phrase (or of the last one) were speech without doubt. A cough or
    /// a cup is loud enough for a phrase, but the detector is hardly ever sure of it.
    pub fn sure(&self) -> u32 {
        self.sure
    }

    /// The phrase ends here, in a short gap: what follows is a new one.
    pub fn cut(&mut self) {
        (self.speaking, self.above, self.below) = (false, 0, 0);
    }

    pub fn push(&mut self, probability: f32) -> Option<Edge> {
        // Counted from the first likely frame on, which is one before the phrase starts.
        if !self.speaking && self.above == 0 && probability > 0.5 {
            self.sure = 0;
        }
        if probability > SURE {
            self.sure += 1;
        }
        if self.speaking {
            if probability < 0.35 {
                self.below += 1;
                if self.below >= self.end_frames {
                    self.speaking = false;
                    self.below = 0;
                    return Some(Edge::End);
                }
            } else {
                self.below = 0;
            }
        } else if probability > 0.5 {
            self.above += 1;
            if self.above >= 2 {
                self.speaking = true;
                self.above = 0;
                return Some(Edge::Start);
            }
        } else {
            self.above = 0;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_phrases() {
        let mut segmenter = Segmenter::new(300);
        let mut edges = Vec::new();
        let probabilities = [0.1, 0.9, 0.2, 0.8, 0.9, 0.7, 0.4, 0.2, 0.2, 0.9]
            .into_iter()
            .chain(std::iter::repeat_n(0.1, 10))
            .chain([0.95, 0.95]);
        for (i, p) in probabilities.enumerate() {
            if let Some(edge) = segmenter.push(p) {
                edges.push((i, edge));
            }
        }
        // One likely frame isn't speech; two are. 300 ms of quiet (10 frames) ends it.
        assert_eq!(edges, vec![(4, Edge::Start), (19, Edge::End), (21, Edge::Start)]);
        assert!(segmenter.speaking());
    }

    #[test]
    fn a_quiet_microphone_is_made_louder_and_a_loud_one_left_alone() {
        let mut level = Level::default();
        assert_eq!(level.gain(&[0.0; FRAME]), Level::MOST, "nothing heard yet");
        assert_eq!(level.gain(&[0.01, -0.01]), Level::MOST);
        assert_eq!(level.gain(&[0.05]), 5.0);
        assert_eq!(level.gain(&[-0.6]), 1.0, "at once, or the first word would be distorted");
        assert_eq!(level.gain(&[0.01]), 1.0);
        let minute = (0..60_000 / FRAME_MS).map(|_| level.gain(&[0.01])).last().unwrap();
        assert!(minute > 4.0, "a door slammed a minute ago: {minute}");
    }

    #[test]
    fn tells_a_cough_from_a_word_and_a_gap_from_the_end() {
        let mut segmenter = Segmenter::new(300);
        let mut hear = |probabilities: &[f32]| -> Vec<Edge> { probabilities.iter().filter_map(|p| segmenter.push(*p)).collect() };
        assert_eq!(hear(&[0.6, 0.7, 0.92, 0.6, 0.4]), [Edge::Start]);
        assert_eq!(hear(&[0.1; 10]), [Edge::End]);
        assert_eq!(segmenter.sure(), 1, "a cough: still known at its end");
        let mut hear = |probabilities: &[f32]| -> Vec<Edge> { probabilities.iter().filter_map(|p| segmenter.push(*p)).collect() };
        assert_eq!(hear(&[0.95, 0.99, 0.99, 0.98, 0.97, 0.2, 0.2]), [Edge::Start]);
        assert_eq!((segmenter.sure(), segmenter.quiet()), (5, 2), "a word, counted anew");
        segmenter.cut();
        assert!(!segmenter.speaking());
        let mut hear = |probabilities: &[f32]| -> Vec<Edge> { probabilities.iter().filter_map(|p| segmenter.push(*p)).collect() };
        assert_eq!(hear(&[0.2; 12]), [], "nothing is left to end");
        assert_eq!(hear(&[0.9, 0.9]), [Edge::Start]);
    }
}
