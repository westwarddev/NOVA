//! Lets NOVA draw a house into the fake Paint, once for each way of being slow, and take it back.
//! Beside each case stands how many pixels differ from the house a quick PC gets, and how many are
//! left after taking all of it back. (How to start it: `lib.rs`.)

#[cfg(not(windows))]
fn main() {
    eprintln!("The window needs Windows, or Wine. The drawing's own tests run here: cargo test --lib draw::");
}

#[cfg(windows)]
fn main() {
    use std::time::Instant;

    use fake_paint::control::{draw, input};
    use fake_paint::window::{self, Slow, H, W};
    use serde_json::json;

    /// Pixels that may differ: a rounder corner, a softer edge (along every line, with soft pens).
    const FEW: usize = 3000;
    const SOFT: usize = 5000;
    let house = json!([
        { "rect": [0, 0, 1000, 420], "fill": "light_blue" },
        { "rect": [0, 420, 1000, 180], "fill": "green" },
        { "ellipse": [860, 100, 55, 55], "fill": "yellow" },
        { "rect": [330, 260, 340, 230], "fill": "light_yellow", "color": "black" },
        { "polygon": [[290, 260], [500, 110], [710, 260]], "fill": "dark_red", "color": "black" },
        { "rect": [465, 370, 70, 120], "fill": "brown", "color": "black" },
        { "rect": [370, 310, 65, 60], "fill": "white", "color": "black" },
        { "curve": [[100, 200], [150, 170], [200, 200], [150, 230], [100, 200]], "fill": "white" },
        { "ellipse": [400, 340, 5, 5], "fill": "black" },
        { "line": [[60, 560], [80, 500], [100, 560], [120, 500], [140, 560]], "color": "dark_red", "width": 5 },
    ]);
    let cases = [
        ("quick", Slow::default()),
        ("shows after 120 ms", Slow { lag: 120, ..Default::default() }),
        ("shows after 350 ms", Slow { lag: 350, ..Default::default() }),
        ("moves take 45 ms", Slow { busy: 45, lag: 40, ..Default::default() }),
        ("tools take 90 ms", Slow { tools: 90, lag: 30, ..Default::default() }),
        ("every 7th lost", Slow { lose: 7, lag: 16, ..Default::default() }),
        ("slow all over", Slow { lag: 200, busy: 30, tools: 60, lose: 9, ..Default::default() }),
        ("soft at 100", Slow { zoom: 100, ..Default::default() }),
        ("soft at 92", Slow { zoom: 92, lag: 16, ..Default::default() }),
        ("soft at 107", Slow { zoom: 107, lag: 16, ..Default::default() }),
    ];
    // Soft edges are never the same: what anybody would see.
    let far = |a: u32, b: u32| [16, 8, 0].iter().any(|shift| (a >> shift & 0xff).abs_diff(b >> shift & 0xff) > 100);
    let mut words = std::env::args().skip(1);
    let out = std::path::PathBuf::from(words.next().unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&out).expect("a directory for the pictures");
    let wanted: Vec<String> = words.collect();
    let draw = |call: serde_json::Value| draw::read(&call).and_then(|job| draw::finish(&tauri::app(), &job)).map_or_else(|why| format!("ERROR {why}"), |done| done.text.chars().take(260).collect());
    let mut ideal: Option<Vec<u32>> = None;
    let mut wrong = 0;
    for (name, slow) in cases {
        // The quick one is what the others are compared with.
        if ideal.is_some() && !wanted.is_empty() && !wanted.iter().any(|word| name.contains(word.as_str())) {
            continue;
        }
        window::start(slow);
        window::take_log();
        input::reset();
        input::begin_takeover();
        input::set_quick(true);
        let since = Instant::now();
        let said = draw(json!({ "what": "Haus", "shapes": house }));
        let took = since.elapsed();
        let (pixels, steps, strokes) = window::result();
        let off = ideal.get_or_insert_with(|| pixels.clone()).iter().zip(&pixels).filter(|(a, b)| if slow.zoom > 0 { far(**a, **b) } else { a != b }).count();
        println!("== {name}: {took:.1?}, {off} pixels are different, {strokes} strokes, {steps} steps\n   {said}");
        let file = |end: &str| out.join(format!("{}{end}", name.replace(' ', "_")));
        let mut picture = format!("P6 {W} {H} 255\n").into_bytes();
        picture.extend(pixels.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]));
        std::fs::write(file(".ppm"), picture).expect("room for a picture");
        std::fs::write(file(".log"), window::take_log()).expect("room for a log");
        let since = Instant::now();
        let back = draw(json!({ "what": "zurück", "undo": 10 }));
        let (pixels, steps, _) = window::result();
        let left = pixels.iter().filter(|c| **c != 0xffffff).count();
        println!("   back in {:.1?}: {left} pixels and {steps} steps left: {back}", since.elapsed());
        std::fs::write(file("-back.log"), window::take_log()).expect("room for a log");
        input::end_takeover();
        wrong += usize::from(off > if slow.zoom > 0 { SOFT } else { FEW } || left > 0 || !said.starts_with("10 shapes drawn, every stroke"));
    }
    println!("{wrong} went wrong");
    std::process::exit(i32::from(wrong > 0));
}
