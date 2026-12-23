//! Whether what the microphone heard is what the PC played: a video that talks, or NOVA's own
//! voice. From loudspeakers it reaches the microphone like the user does, and every sentence of
//! it would be a wish.
//!
//! What the PC plays is known (Windows hands it over). A phrase that gets louder and softer just
//! as that does, in low and in high tones, a moment later, is the PC's; and once it is known how
//! much softer it arrives, one with nothing louder in it is, too.
//!
//! Tried with recordings of people in simulated rooms, never on a real PC: of 159 sentences of a
//! talking "video" 42 still got through, and of 90 commands spoken 5 to 15 dB louder than it 9 were
//! taken for the video (without this one, but with two seconds of the video read into them).
//! With headphones nothing was lost. So a short phrase is read all the same, and a "Stopp" counts
//! (`live.rs`).

use std::collections::VecDeque;

/// In so many ranges of tones, from a low voice to its hissing sounds.
const RANGES: [(f64, f64); 4] = [(200.0, 450.0), (450.0, 900.0), (900.0, 1_800.0), (1_800.0, 3_600.0)];
type Loudness = [f32; RANGES.len()];
/// One look at the loudness every 16 ms.
const LOOK_MS: usize = 16;
/// Kept for longer than any phrase (19 s).
const KEPT: usize = 1_200;
/// The sound needs this long from Windows to the microphone, at most (half a second: a wireless
/// loudspeaker). Below nothing are the looks for a voice the PC gives back.
const DELAYS: std::ops::Range<isize> = -8..36;
/// In a shorter phrase likeness means nothing (half a second). "Stopp" is one.
pub const ENOUGH: usize = 32;
/// From here on it is alike: 1 would be the same ups and downs.
const ALIKE: f32 = 0.85;
/// And the difference in loudness stays the same but for so many decibels.
const EVEN: f32 = 4.5;
/// Louder by so many decibels than the PC can be: somebody speaks, if it is so for this many looks.
const MORE: f32 = 6.0;
const SAYS_SOMETHING: usize = 6;
/// So much earlier than the detector was sure of it, a word may have begun (a fifth of a second).
const BEFORE: usize = 12;
/// Louder than the PC was heard until now, by so many decibels.
const LOUDER: f32 = 7.0;
/// So much of the time a microphone hears only its own noise: that is where its floor is. (With a
/// fixed one, everybody with a quiet microphone was noise beside a video.)
const QUIET_PART: usize = 5;
/// How much of a sound is still in the room one look later.
const ROOM: f32 = 0.72;
/// Quieter than this, the PC plays nothing.
const PLAYS: f32 = 1e-6;

/// So many looks are taken in this time.
pub fn looks_in(ms: u32) -> usize {
    ms as usize / LOOK_MS
}

pub fn ms_of(looks: usize) -> u32 {
    (looks * LOOK_MS) as u32
}

/// Lets one range of tones through.
#[derive(Default)]
struct Filter {
    through: f64,
    back: [f64; 2],
    held: [f64; 2],
}

impl Filter {
    fn new((low, high): (f64, f64), rate: u32) -> Self {
        let edge = |tone: f64| (std::f64::consts::PI * (tone / rate as f64).min(0.49)).tan();
        let (low, high) = (edge(low), edge(high));
        let (width, middle) = (high - low, low * high);
        let whole = 1.0 + width + middle;
        Self { through: width / whole, back: [2.0 * (middle - 1.0) / whole, (1.0 - width + middle) / whole], held: [0.0; 2] }
    }

    fn pass(&mut self, sample: f64) -> f64 {
        let out = self.through * sample + self.held[0];
        self.held[0] = self.held[1] - self.back[0] * out;
        self.held[1] = -self.through * sample - self.back[1] * out;
        out
    }
}

/// How loud a sound was in each range, look after look.
#[derive(Default)]
struct Course {
    rate: u32,
    filters: [Filter; RANGES.len()],
    sums: [f64; RANGES.len()],
    /// Samples in the look that is being filled.
    samples: usize,
    looks: VecDeque<Loudness>,
    /// Looks that were forgotten already.
    gone: usize,
}

impl Course {
    fn push(&mut self, sound: &[f32], rate: u32) {
        if sound.is_empty() {
            return;
        }
        if rate != self.rate {
            self.rate = rate;
            self.filters = RANGES.map(|range| Filter::new(range, rate));
            (self.sums, self.samples) = Default::default();
        }
        let look = (rate as usize * LOOK_MS / 1_000).max(1);
        for &sample in sound {
            for (filter, sum) in self.filters.iter_mut().zip(&mut self.sums) {
                *sum += filter.pass(sample as f64).powi(2);
            }
            self.samples += 1;
            if self.samples == look {
                let loudness = self.sums.map(|sum| (sum / look as f64) as f32);
                self.add(loudness);
                (self.sums, self.samples) = Default::default();
            }
        }
    }

    fn add(&mut self, loudness: Loudness) {
        self.looks.push_back(loudness);
        if self.looks.len() > KEPT {
            self.looks.pop_front();
            self.gone += 1;
        }
    }

    fn end(&self) -> usize {
        self.gone + self.looks.len()
    }

    /// Quiet where nothing is known.
    fn at(&self, look: isize) -> Loudness {
        usize::try_from(look).ok().and_then(|look| look.checked_sub(self.gone)).and_then(|look| self.looks.get(look)).copied().unwrap_or_default()
    }
}

/// What the microphone hears beside what the PC plays.
#[derive(Default)]
pub struct Echo {
    heard: Course,
    played: Course,
    way: Option<Way>,
}

impl Echo {
    pub fn hears(&mut self, sound: &[f32], rate: u32) {
        self.heard.push(sound, rate);
    }

    /// What was played meanwhile (nothing comes while nothing plays).
    pub fn plays(&mut self, sound: &[f32], rate: u32) {
        self.played.push(sound, rate);
    }

    /// Puts both beside each other again, once everything there was has been passed on.
    pub fn align(&mut self) {
        /// Both come in portions, so they are never quite level.
        const BEHIND: usize = 3;
        const AHEAD: usize = 8;
        let (heard, played) = (self.heard.end(), self.played.end());
        if played + BEHIND < heard {
            for _ in played..heard {
                self.played.add(Loudness::default());
            }
        } else if heard + AHEAD < played {
            let more = (played - heard).min(self.played.looks.len());
            self.played.looks.truncate(self.played.looks.len() - more);
        }
    }

    /// Where the microphone is now, for `is_the_pc`.
    pub fn now(&self) -> usize {
        self.heard.end()
    }

    /// The PC plays something, and it is too early to say whether that is what is heard since `from`.
    pub fn undecided(&self, from: usize) -> bool {
        self.now() < from + ENOUGH && (from as isize - DELAYS.end..self.now() as isize).any(|look| self.played.at(look).iter().any(|loud| *loud >= PLAYS))
    }

    /// Whether a phrase came from the PC, and nobody spoke.
    pub fn is_the_pc(&mut self, from: usize, to: usize) -> bool {
        self.explains(from, to, BEFORE)
    }

    /// Whether only the PC was heard in the last so many looks.
    pub fn only_the_pc(&mut self, looks: usize) -> bool {
        self.explains(self.now().saturating_sub(looks), self.now(), 0)
    }

    fn explains(&mut self, from: usize, to: usize, before: usize) -> bool {
        let from = from.max(self.heard.gone);
        let heard: Vec<Loudness> = (from..to).map(|look| self.heard.at(look as isize).map(level)).collect();
        // In half a second many things are alike by chance: only with the delay that is known by now.
        let delays = match &self.way {
            _ if heard.len() >= 2 * ENOUGH => DELAYS,
            Some(way) if heard.len() >= ENOUGH => way.delay - 1..way.delay + 2,
            _ => 0..0,
        };
        if let Some((likeness, delay, played)) = self.most_alike(&heard, from, delays) {
            // Heard first and played after that: the user's own voice, given back by the PC (Windows'
            // "listen to this device", or a mixer). With it every word was taken for the PC's.
            if likeness >= ALIKE && delay < 0 {
                return false;
            }
            let (softer, uneven) = softer(&heard, &played);
            // Louder than the PC was until now: somebody speaks along with it, or its volume was
            // turned up. The longer it goes on, the surer it is the volume.
            let louder = self.way.as_ref().map_or(0.0, |way| mean((0..RANGES.len()).map(|range| softer[range] - way.softer[range])));
            if likeness >= ALIKE && uneven <= EVEN && (louder < LOUDER || heard.len() >= 4 * ENOUGH) {
                let softer = match &self.way {
                    // Bit by bit, as somebody may have said something into it.
                    Some(way) if way.delay.abs_diff(delay) <= 1 => std::array::from_fn(|range| way.softer[range] * 0.7 + softer[range] * 0.3),
                    _ => softer,
                };
                self.way = Some(Way { delay, softer });
                return true;
            }
        }
        if self.way.as_ref().is_some_and(|way| self.gone_quiet(way, from, to)) {
            self.way = None;
        }
        // Once it is known how the PC sounds here: is there anything more?
        self.way.as_ref().is_some_and(|way| {
            /// Also when it has just stopped.
            const LATELY: usize = 32;
            // The detector needs a moment to notice a voice: a short word is half over by then.
            let from = from.saturating_sub(before).max(self.heard.gone);
            let heard: Vec<Loudness> = (from..to).map(|look| self.heard.at(look as isize).map(level)).collect();
            let played = self.fading(from as isize - way.delay - LATELY as isize, to.max(from) as isize - way.delay);
            played.iter().flatten().any(|loud| *loud > level(PLAYS)) && more(&heard, &played[LATELY..], &way.softer, &self.noise()) < SAYS_SOMETHING
        })
    }

    /// The PC plays, but isn't heard as it was: somebody put headphones on, or turned the
    /// loudspeakers down by their knob. With what was known, everybody softer than the
    /// loudspeakers were would still be taken for them, as long as anything plays.
    fn gone_quiet(&self, way: &Way, from: usize, to: usize) -> bool {
        /// Two seconds before the phrase count too: in the phrase the user is loud.
        const LATELY: usize = 125;
        const LESS: f32 = 10.0;
        let noise = self.noise();
        let (mut there, mut missing) = (0, 0);
        for look in from.saturating_sub(LATELY).max(self.heard.gone) as isize..to as isize {
            let (heard, played) = (self.heard.at(look).map(level), self.played.at(look - way.delay).map(level));
            for range in 0..RANGES.len() {
                let expected = played[range] + way.softer[range];
                if expected > noise[range] + LESS {
                    there += 1;
                    missing += usize::from(heard[range] < expected - LESS);
                }
            }
        }
        // From the loudspeakers it was at most 0.38 of it, in headphones about two thirds.
        missing * 5 > there * 2
    }

    /// How loud the microphone is while nobody speaks.
    fn noise(&self) -> Loudness {
        std::array::from_fn(|range| {
            let mut looks: Vec<f32> = self.heard.looks.iter().map(|look| look[range]).collect();
            let quiet = looks.len() / QUIET_PART;
            if looks.is_empty() { level(0.0) } else { level(*looks.select_nth_unstable_by(quiet, f32::total_cmp).1) }
        })
    }

    /// What was played with the one of these delays at which it is most like what was heard
    /// (none: nothing was played).
    fn most_alike(&self, heard: &[Loudness], from: usize, delays: std::ops::Range<isize>) -> Option<(f32, isize, Vec<Loudness>)> {
        let (from, latest) = (from as isize, delays.end);
        let played = self.fading(from - latest, from + heard.len() as isize - delays.start);
        if !played.iter().flatten().any(|loud| *loud > level(PLAYS)) {
            return None;
        }
        let at = |delay: isize| &played[(latest - delay) as usize..][..heard.len()];
        let (likeness, delay) = delays.map(|delay| (alike(heard, at(delay)), delay)).max_by(|a, b| a.0.total_cmp(&b.0))?;
        Some((likeness, delay, at(delay).to_vec()))
    }

    /// What was played as it sounds in a room: it fades instead of stopping.
    fn fading(&self, from: isize, to: isize) -> Vec<Loudness> {
        let mut fading = Loudness::default();
        let looks = (from - 20..to).map(|look| {
            for (faded, now) in fading.iter_mut().zip(self.played.at(look)) {
                *faded = now.max(*faded * ROOM);
            }
            fading.map(level)
        });
        looks.skip(20).collect()
    }
}

/// How the PC's sound arrives at the microphone: how much later, and how much softer in each range.
struct Way {
    delay: isize,
    softer: Loudness,
}

/// Looks in which more is heard than the PC explains.
fn more(heard: &[Loudness], played: &[Loudness], softer: &Loudness, noise: &Loudness) -> usize {
    let louder = |heard: &Loudness, played: &Loudness| (0..RANGES.len()).filter(|&range| heard[range] > (played[range] + softer[range]).max(noise[range]) + MORE).count() >= 2;
    heard.iter().zip(played).filter(|(heard, played)| louder(heard, played)).count()
}

/// In decibels, with a floor where the noise of a microphone is.
fn level(energy: f32) -> f32 {
    10.0 * (energy + 1e-10).log10()
}

fn mean(values: impl Iterator<Item = f32> + Clone) -> f32 {
    values.clone().sum::<f32>() / values.count().max(1) as f32
}

/// How much two sounds go up and down together (their correlation), over all ranges.
fn alike(heard: &[Loudness], played: &[Loudness]) -> f32 {
    let one = |range: usize| {
        let (h, p) = (heard.iter().map(|look| look[range]), played.iter().map(|look| look[range]));
        let (middle_h, middle_p) = (mean(h.clone()), mean(p.clone()));
        let (mut both, mut of_h, mut of_p) = (0f32, 0f32, 0f32);
        for (h, p) in h.zip(p) {
            let (h, p) = (h - middle_h, p - middle_p);
            both += h * p;
            of_h += h * h;
            of_p += p * p;
        }
        let whole = (of_h * of_p).sqrt();
        if whole > 1e-6 { both / whole } else { 0.0 }
    };
    mean((0..RANGES.len()).map(one))
}

/// How much softer the PC is heard than it plays, where it was loud, and how much that varies.
fn softer(heard: &[Loudness], played: &[Loudness]) -> (Loudness, f32) {
    /// Below its loudest: there the room and the noise of the microphone count more.
    const LOUD: f32 = 30.0;
    let mut differences: [Vec<f32>; RANGES.len()] = Default::default();
    for (range, differences) in differences.iter_mut().enumerate() {
        let loudest = played.iter().map(|look| look[range]).fold(f32::MIN, f32::max);
        differences.extend(heard.iter().zip(played).filter(|(_, played)| played[range] > loudest - LOUD).map(|(heard, played)| heard[range] - played[range]));
    }
    let middle = mean(differences.iter().flatten().copied());
    let varies = mean(differences.iter().flatten().map(|difference| (difference - middle).powi(2))).sqrt();
    (differences.map(|differences| mean(differences.iter().copied())), varies)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const RATE: u32 = 16_000;

    fn chance(seed: u32) -> impl FnMut() -> f32 {
        let mut state = seed;
        move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1 << 24) as f32
        }
    }

    /// Something like speech: syllables of changing length, loudness, pitch and brightness.
    pub fn talk(seed: u32, seconds: f32) -> Vec<f32> {
        let mut random = chance(seed);
        let mut out = Vec::new();
        while (out.len() as f32) < seconds * RATE as f32 {
            let (length, loud) = ((0.08 + random() * 0.2) * RATE as f32, 0.05 + random() * 0.4);
            let (pitch, bright) = (110.0 + random() * 90.0, 0.4 + random());
            let tones: Vec<(f32, f32)> = (1..20).map(|n| (n as f32 * pitch, (n as f32).powf(-bright))).collect();
            for i in 0..length as usize {
                let swell = 0.1 + (std::f32::consts::PI * i as f32 / length).sin();
                out.push(0.3 * loud * swell * tones.iter().map(|(tone, part)| part * (std::f32::consts::TAU * tone * i as f32 / RATE as f32).sin()).sum::<f32>());
            }
            out.extend(std::iter::repeat_n(0.0, (random() * 0.2 * RATE as f32) as usize));
        }
        out
    }

    /// As it arrives at the microphone: later, softer and with a room around it.
    pub fn in_the_room(sound: &[f32], delay_ms: usize, soft: f32) -> Vec<f32> {
        let mut random = chance(7);
        let ms = RATE as usize / 1_000;
        let ways: Vec<(usize, f32)> = std::iter::once((0, 1.0)).chain((1..60).map(|i| (i * 4 * ms + i % 7, (random() - 0.5) * 0.6 * 0.96f32.powi(i as i32)))).collect();
        let mut out = vec![0.0; sound.len()];
        for (after, part) in ways {
            let by = delay_ms * ms + after;
            for i in by..out.len() {
                out[i] += sound[i - by] * part * soft;
            }
        }
        out
    }

    /// The PC plays `played` while the microphone hears `heard`, in portions as they come.
    fn listen(heard: &[f32], played: &[f32]) -> Echo {
        let mut echo = Echo::default();
        for (heard, played) in heard.chunks(320).zip(played.chunks(320)) {
            // Windows hands nothing over while nothing plays.
            if played.iter().any(|s| *s != 0.0) {
                echo.plays(played, RATE);
            }
            echo.hears(heard, RATE);
            echo.align();
        }
        echo
    }

    #[test]
    fn a_video_from_the_loudspeakers_is_the_pc() {
        let video = talk(4, 6.0);
        for delay in [10, 120, 400] {
            let mut echo = listen(&in_the_room(&video, delay, 0.2), &video);
            assert!(echo.is_the_pc(100, 300), "after {delay} ms");
        }
        // It begins after a long quiet, in which nothing is handed over.
        let later: Vec<f32> = std::iter::repeat_n(0.0, 48_000).chain(video.iter().copied()).collect();
        let mut echo = listen(&in_the_room(&later, 60, 0.2), &later);
        assert!(echo.is_the_pc(190, 400));
    }

    #[test]
    fn whoever_talks_is_not_the_pc() {
        let (video, user) = (talk(4, 6.0), talk(2, 6.0));
        assert!(!listen(&user, &vec![0.0; video.len()]).is_the_pc(100, 300), "nothing plays");
        assert!(!listen(&user, &video).is_the_pc(100, 300), "in headphones: it plays, but isn't heard");
        let both: Vec<f32> = in_the_room(&video, 60, 0.1).iter().zip(&user).map(|(a, b)| a + b).collect();
        assert!(!listen(&both, &video).is_the_pc(100, 300), "over it");
        assert!(!listen(&user, &vec![0.0; video.len()]).undecided(360) && listen(&user, &video).undecided(360) && !listen(&user, &video).undecided(300));
        // Too short to tell: rather a word too many than a "Stopp" too few.
        let mut echo = listen(&in_the_room(&video, 60, 0.2), &video);
        assert!(!echo.is_the_pc(100, 100 + ENOUGH - 1));
    }

    #[test]
    fn stays_level_when_one_side_falls_behind() {
        let mut echo = Echo::default();
        echo.hears(&[0.1; 16_000], RATE);
        echo.align();
        assert_eq!(echo.played.end(), echo.heard.end(), "nothing played for a second");
        echo.plays(&[0.1; 32_000], 48_000);
        echo.align();
        assert_eq!(echo.played.end(), echo.heard.end(), "the microphone was away for a moment");
        for _ in 0..30 {
            echo.hears(&[0.1; 16_000], RATE);
            echo.align();
        }
        assert!(echo.heard.looks.len() == KEPT && echo.now() == 31 * 16_000 / 256);
    }

    #[test]
    fn whoever_puts_headphones_on_is_still_heard() {
        // The video sounds from the loudspeakers for six seconds, then only in the headphones. And
        // the user is softer than the loudspeakers were.
        let (video, user) = (talk(4, 12.0), talk(2, 12.0));
        let mut room = in_the_room(&video, 60, 0.5);
        for (i, heard) in room.iter_mut().enumerate().skip(6 * 16_000) {
            *heard = if i < 9 * 16_000 { 0.0 } else { user.get(i).copied().unwrap_or(0.0) * 0.1 };
        }
        let mut echo = listen(&room, &video);
        assert!(echo.is_the_pc(100, 300), "from the loudspeakers");
        // From nine seconds on: a word, and a sentence.
        for looks in [24, 120] {
            let mut echo = Echo { way: Some(Way { delay: echo.way.as_ref().unwrap().delay, softer: echo.way.as_ref().unwrap().softer }), ..listen(&room, &video) };
            assert!(!echo.is_the_pc(563, 563 + looks), "{looks} looks");
        }
    }

    #[test]
    fn a_voice_the_pc_gives_back_is_still_the_users() {
        // "Listen to this device", or a mixer: what the PC plays is the user, a moment after it was heard.
        let user = in_the_room(&talk(2, 6.0), 0, 1.0);
        let given_back: Vec<f32> = std::iter::repeat_n(0.0, 48 * 16).chain(user.iter().map(|sample| sample * 0.5)).take(user.len()).collect();
        assert!(!listen(&user, &given_back).is_the_pc(100, 300));
    }

    #[test]
    fn a_word_counts_that_was_noticed_when_it_was_half_over() {
        let video = talk(4, 6.0);
        let mut room = in_the_room(&video, 60, 0.05);
        for (i, said) in talk(9, 0.3).iter().take(4_000).enumerate() {
            room[5 * 16_000 + i] += said * 0.3;
        }
        let mut echo = listen(&room, &video);
        assert!(echo.is_the_pc(100, 300), "how the video sounds here");
        // The word is over after 16 looks. The detector says so from the twelfth on.
        assert!(!echo.is_the_pc(324, 332));
    }

    #[test]
    fn a_short_word_beside_a_video_counts_with_a_quiet_microphone_too() {
        let video = talk(4, 6.0);
        for quieter in [1.0, 10.0] {
            let mut room = in_the_room(&video, 60, 0.05);
            // 0.3 s, too short to be compared: it is only louder than the video can be.
            for (i, said) in talk(9, 0.3).iter().take(4_800).enumerate() {
                room[5 * 16_000 + i] += said * 0.3;
            }
            room.iter_mut().for_each(|sample| *sample /= quieter);
            let mut echo = listen(&room, &video);
            assert!(echo.is_the_pc(100, 300), "how the video sounds here, {quieter}");
            assert!(!echo.is_the_pc(312, 331), "{quieter}");
            assert!(echo.is_the_pc(280, 299), "a short part of the video, {quieter}");
        }
    }
}
