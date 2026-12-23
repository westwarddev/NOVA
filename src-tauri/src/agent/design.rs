//! The AI field in "Gestalten" (NOVA 2.0): the user says what they want to change, the model
//! answers with a change in NOVA's own terms, or with two or three to choose from. It is a
//! small conversation of its own, apart from the assistant's: it knows only the design, and its
//! one tool writes down a change. The page checks every value again (`designChange.ts`) and puts
//! it on; nothing here touches the PC.

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use super::provider::{self, Accumulator, Effort, Message, Part, Request, Role, Stop, ToolSpec};
use crate::ai::{Provider, SseParser};
use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

const MAX_WISH: usize = 1_000;
const MAX_STATE: usize = 24 * 1024;
/// What was said before that still counts ("noch etwas dunkler").
const MAX_PAST: usize = 6;
const MAX_OPTIONS: usize = 3;
const PATIENCE: Duration = Duration::from_secs(60);

/// One earlier exchange in the field.
#[derive(Debug, Clone, Deserialize)]
pub struct Past {
    wish: String,
    answer: String,
}

/// One change to put on; the page knows its fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub name: String,
    pub change: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    /// What NOVA says about it, a sentence or two.
    pub say: String,
    /// None: a question was answered. One: put on at once. More: the user chooses.
    pub options: Vec<Choice>,
}

const SYSTEM: &str = "You are NOVA's designer. NOVA is an app that dresses a Windows PC: its own window, the \"Island\" (a small pill at the top of the screen that shows music, calls and the assistant) and the \"Dock\" (NOVA's bar with the user's apps, in the taskbar's place). The user says what they want in their own words; you turn it into a change with the tool change_design.\n\
\n\
Every message starts with the design as it is now, in the same fields the tool takes, and the dock widgets there are.\n\
\n\
How to work:\n\
- A clear wish (\"Dock kleiner\", \"Akzent rot\") gets exactly one option that changes only what was asked; leave out every other field. Relative wishes start from the current value and make a step one can see (about 15-25 %).\n\
- A mood or theme (\"gemütlich\", \"wie Cyberpunk\", \"für den Winter\") gets two or three options that clearly differ, each a whole design that holds together: accent, background, material, corners, motion, and island and dock where they add to it. If the user asks for one, give one.\n\
- Colours: backgrounds are dark (three or four colours, lightness below about 35 %) so that white text stays readable; the accent is light or vivid enough to read on them. Use \"mesh\" unless something else fits better.\n\
- material sets the whole surface everywhere: glass (wallpaper through fog), frost (matt, lighter), black (solid). Set glass, island or dock fields only for what goes beyond the shared choices.\n\
- Don't move the dock or add and remove widgets, clock or search unless the user asks for it.\n\
- When something can't be done with these fields (Windows' own taskbar, desktop icons, the desktop clock, the wallpaper picture itself), say so in one sentence and name the tab in \"Gestalten\" where it is, if there is one: \"Dock → Windows-Taskleiste\", \"Desktop\". Don't call the tool then.\n\
- A question gets a short answer without the tool. Anything that has nothing to do with the design: say kindly that here it's about the look, and that the Island answers everything else.\n\
\n\
`say` is what the user reads: one or two short, warm sentences in their language (German with \"du\" unless they write something else) about what is different now. No lists, no field names, no numbers unless asked, no exclamation after exclamation.";

fn tool() -> ToolSpec {
    let hex = |what: &str| json!({ "type": "string", "description": format!("{what}, as #rrggbb") });
    let pick = |values: &[&str]| json!({ "type": "string", "enum": values });
    let size = |min: i32, max: i32, what: &str| json!({ "type": "integer", "minimum": min, "maximum": max, "description": what });
    let switch = |what: &str| json!({ "type": "boolean", "description": what });
    // In parts: one `json!` with all of it is more than the macro expands.
    let island = json!({
        "theme": { "type": "string", "enum": ["black", "white", "glass", "custom"], "description": "custom uses background, opacity and frost" },
        "edge": switch("Hangs from the screen's edge (true) or floats below it"),
        "scale": size(80, 130, "Size, percent"),
        "radius": size(6, 30, "px"),
        "closedHeight": size(30, 46, "px"),
        "background": hex("For custom"),
        "opacity": size(30, 100, "Percent, for custom"),
        "frost": size(0, 100, "How matt, percent, for custom"),
        "border": pick(&["off", "fine", "glow"]),
        "shadow": size(0, 100, "Percent"),
        "speed": size(50, 200, "Tempo of its motion, percent"),
    });
    let mut dock = json!({
        "form": pick(&["floating", "edge"]),
        "material": pick(&["glass", "frost", "black"]),
        "iconSize": size(30, 56, "px"),
        "magnify": size(0, 80, "How much icons grow towards the pointer, percent"),
        "reach": size(15, 40, "How far that spreads, tenths of an icon"),
        "radius": size(6, 44, "px"),
        "spacing": size(2, 14, "Between icons, px"),
        "padding": size(4, 16, "Around the icons, px"),
        "gap": size(0, 32, "To the screen's edge, px"),
        "indicator": { "type": "string", "enum": ["dot", "line", "glow", "none"], "description": "Marks open apps" },
        "tint": { "type": "string", "description": "A colour over the pane: \"\" for none, \"accent\", or #rrggbb" },
        "tintStrength": size(5, 60, "Percent"),
        "opacity": size(40, 100, "Percent"),
        "rim": switch("A rim of light in the accent colour"),
        "shadow": pick(&["none", "soft", "strong"]),
    });
    let setup = json!({
        "position": pick(&["bottom", "left", "right"]),
        "align": pick(&["center", "start"]),
        "labels": switch("App names under the icons"),
        "iconShadow": switch("A shadow under each icon"),
        "reflection": switch("Icons mirrored on the bar"),
        "monochrome": switch("Icons grey until the pointer comes"),
        "search": switch("The search field"),
        "clock": switch("Time and date"),
        "status": switch("Network, volume, battery"),
        "startIcon": pick(&["nova", "windows"]),
        "seconds": switch("In the clock"),
        "hour12": switch("12-hour clock"),
        "date": pick(&["full", "short", "none"]),
        "hop": switch("Icons hop on a click"),
        "glide": { "type": "string", "enum": ["off", "fast", "normal", "slow"], "description": "Windows glide out of their icon" },
        "music": switch("Now playing"),
        "weather": switch("Weather"),
        "downloads": switch("Newest downloads"),
        "trash": switch("Recycle bin"),
    });
    if let (Some(dock), Some(setup)) = (dock.as_object_mut(), setup.as_object()) {
        dock.extend(setup.clone());
    }
    let change = json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "A short name for this option in the user's language, two or three words" },
            "preset": { "type": "string", "enum": ["nova2", "nebelglas", "graphit", "kiln", "aurora", "classic"], "description": "Start from one of NOVA's own designs; the other fields change it further" },
            "accent": hex("The one accent colour, everywhere"),
            "accentFromWallpaper": switch("The accent follows the wallpaper"),
            "material": pick(&["glass", "frost", "black"]),
            "corners": size(60, 150, "Roundness everywhere, percent; 100 is normal"),
            "motion": pick(&["springy", "soft", "minimal"]),
            "background": { "type": "object", "description": "Behind NOVA's window", "properties": {
                "wallpaper": switch("Show the desktop's wallpaper"),
                "colors": { "type": "array", "items": { "type": "string" }, "description": "Two to four colours, each #rrggbb" },
                "style": pick(&["linear", "mesh", "swirl"]),
                "angle": size(0, 359, "Degrees"),
                "dim": size(0, 85, "Darkens it, percent"),
                "blur": size(0, 40, "Only for pictures, px"),
            } },
            "glass": { "type": "object", "description": "The panes in NOVA's window", "properties": { "opacity": size(20, 90, "Percent; more is calmer and easier to read"), "tint": hex("Their colour") } },
            "font": pick(&["inter", "segoe", "bahnschrift", "consolas", "comic"]),
            "island": { "type": "object", "properties": island },
            "dock": { "type": "object", "properties": dock },
            "dockWidgets": { "type": "object", "description": "Widgets in the dock, by the kinds listed in the message", "properties": {
                "add": { "type": "array", "items": { "type": "string" } },
                "remove": { "type": "array", "items": { "type": "string" } },
            } },
        },
        "required": ["name"],
    });
    ToolSpec {
        name: "change_design",
        description: "Writes down the change to NOVA's look: one option that is put on at once, or two or three for the user to choose from. Leave out every field that stays as it is. Call it once.",
        schema: json!({
            "type": "object",
            "properties": {
                "say": { "type": "string", "description": "One or two short sentences to the user" },
                "options": { "type": "array", "items": change, "minItems": 1, "maxItems": MAX_OPTIONS },
            },
            "required": ["say", "options"],
        }),
    }
}

/// The conversation for the model: what was said, then the design as it is now and the wish.
fn messages(wish: &str, state: &str, past: &[Past]) -> Vec<Message> {
    let text = |text: String| vec![Part::Text(text)];
    let recent = &past[past.len().saturating_sub(MAX_PAST)..];
    let mut out: Vec<Message> = recent
        .iter()
        .filter(|p| !p.wish.trim().is_empty() && !p.answer.trim().is_empty())
        .flat_map(|p| [Message::user(text(short(&p.wish, MAX_WISH))), Message { role: Role::Assistant, parts: text(short(&p.answer, MAX_WISH)), native: None }])
        .collect();
    out.push(Message::user(text(format!("[The design now: {state}]\n\n{wish}"))));
    out
}

fn short(text: &str, most: usize) -> String {
    text.trim().chars().take(most).collect()
}

/// The tool's input (or plain words) as an answer.
fn answer(text: &str, input: Option<&Value>) -> CommandResult<Answer> {
    let options: Vec<Choice> = input
        .and_then(|input| input["options"].as_array())
        .into_iter()
        .flatten()
        .filter(|change| change.as_object().is_some_and(|fields| fields.keys().any(|key| key != "name")))
        .take(MAX_OPTIONS)
        .enumerate()
        .map(|(at, change)| Choice { name: change["name"].as_str().map(|n| short(n, 40)).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Vorschlag {}", at + 1)), change: change.clone() })
        .collect();
    let said = input.and_then(|input| input["say"].as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(text.trim());
    if options.is_empty() && said.is_empty() {
        return Err("Daraus ist nichts geworden. Sag es nochmal etwas anders.".into());
    }
    Ok(Answer { say: if said.is_empty() { "Schon passiert.".into() } else { short(said, 600) }, options })
}

/// What went wrong on the way, in words for the page.
pub(super) fn in_german(error: &str) -> String {
    let low = error.to_lowercase();
    if low.contains("timed out") || low.contains("zu lange gedauert") {
        "Das hat zu lange gedauert. Versuch es nochmal.".into()
    } else if low.contains("401") || low.contains("authentication") || low.contains("api key") || low.contains("x-api-key") {
        "Der KI-Schlüssel wird nicht angenommen. Prüf ihn in den Einstellungen.".into()
    } else if low.contains("429") || low.contains("rate limit") || low.contains("overloaded") || low.contains("529") {
        "Die KI hat gerade viel zu tun. Versuch es gleich nochmal.".into()
    } else if low.contains("credit") || low.contains("billing") || low.contains("quota") {
        "Dein Guthaben beim KI-Anbieter ist aufgebraucht.".into()
    } else if low.contains("connect") || low.contains("keine verbindung") || low.contains("netzwerk") || low.contains("dns") || low.contains("network") {
        "Keine Verbindung zur KI. Bist du online?".into()
    } else {
        format!("Das hat nicht geklappt: {error}")
    }
}

async fn ask<R: Runtime>(app: &AppHandle<R>, wish: &str, state: &str, past: &[Past]) -> CommandResult<Answer> {
    let prefs = super::prefs(app);
    let db = app.state::<Database>();
    let (provider, model, key): (Provider, String, String) = super::resolve_provider(&db, &prefs).ok_or("NOVA hat noch keine KI. Richte sie in den Einstellungen ein.")?;
    if let Some(limit) = prefs.monthly_limit_usd {
        let spent = db.with(|c| storage::usage::totals_since(c, super::month_start_millis()))?.cost_micros as f64 / 1_000_000.0;
        if spent >= limit {
            return Err("Dein Monatslimit für NOVA AI ist erreicht. Du kannst es in den Einstellungen anheben.".into());
        }
    }
    let messages = messages(wish, state, past);
    let tools = [tool()];
    let request = Request { provider, key: &key, model: &model, system: SYSTEM, messages: &messages, tools: &tools, effort: Effort::Low, web: false };
    let turn = tokio::time::timeout(PATIENCE, ask_once(&request)).await.map_err(|_| "Das hat zu lange gedauert. Versuch es nochmal.".to_string())?.map_err(|e| in_german(&e))?;
    let served = turn.model.clone().unwrap_or_else(|| model.clone());
    let cost = provider::estimate_cost_micros(provider, &served, turn.usage);
    let _ = db.with(|c| storage::usage::record(c, &storage::usage::UsageRecord { provider: provider.id(), model: &served, input_tokens: turn.usage.prompt(), output_tokens: turn.usage.output, cost_micros: cost }));
    if let Stop::Refusal(_) = turn.stop {
        return Err("Das möchte die KI nicht umsetzen. Sag es anders.".into());
    }
    let call = turn.calls.iter().find(|call| call.name == "change_design");
    if call.is_some_and(|call| call.input.is_err()) {
        return Err("Die Antwort kam nicht ganz an. Versuch es nochmal.".into());
    }
    answer(&turn.text, call.and_then(|call| call.input.as_ref().ok()))
}

/// Asks, and once more in the way the model wants it if it refused the first (`provider::adapts`).
pub(super) async fn ask_once(request: &Request<'_>) -> Result<provider::Turn, String> {
    loop {
        match read(provider::build(request), request.provider).await {
            Err(error) if provider::adapts(request.provider, request.model, &error) => {}
            answer => return answer,
        }
    }
}

async fn read(request: reqwest::RequestBuilder, provider: Provider) -> Result<provider::Turn, String> {
    let mut response = request.timeout(PATIENCE).send().await.map_err(crate::http::describe)?;
    let code = response.status();
    if !code.is_success() {
        let body = crate::http::read_limited(response, 256 * 1024).await.unwrap_or_default();
        return Err(format!("{} {}", code.as_u16(), crate::http::api_error_message(code, &String::from_utf8_lossy(&body))));
    }
    let mut parser = SseParser::default();
    let mut turn = Accumulator::new(provider);
    while let Some(chunk) = response.chunk().await.map_err(crate::http::describe)? {
        for event in parser.push(&chunk) {
            turn.push(&event)?;
        }
    }
    for event in parser.finish() {
        turn.push(&event)?;
    }
    if let Some(problem) = turn.broke_off() {
        return Err(problem);
    }
    Ok(turn.finish())
}

/// The AI field: what the user wants, the design as it is (and the widgets there are), and
/// what was said before.
#[tauri::command]
pub async fn design_ask<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, wish: String, state: Value, past: Vec<Past>) -> CommandResult<Answer> {
    if window.label() != "main" {
        return Err("Das geht nur in NOVAs Fenster.".into());
    }
    let wish = short(&wish, MAX_WISH);
    if wish.is_empty() {
        return Err("Sag zuerst, was du ändern willst.".into());
    }
    let state = state.to_string();
    if state.len() > MAX_STATE {
        return Err("Das Design ist zu groß zum Vorlesen.".into());
    }
    ask(&app, &wish, &state, &past).await
}

/// A wish said to the assistant ("mach das Dock kleiner"), waiting for the studio to take it.
static WAITING: Mutex<Option<String>> = Mutex::new(None);

/// Hands a wish said elsewhere to "Gestalten": the page opens and does it before the user's
/// eyes, where it can be taken back. It may not be there yet, so the wish waits for it.
pub fn hand_to_studio<R: Runtime>(app: &AppHandle<R>, wish: &str) -> CommandResult<()> {
    let wish = short(wish, MAX_WISH);
    if wish.is_empty() {
        return Err("Es fehlt, was anders aussehen soll.".into());
    }
    *WAITING.lock().unwrap_or_else(|p| p.into_inner()) = Some(wish);
    crate::desktop::open_main_at(app, "design", "");
    let _ = app.emit_to("main", "design://wish", ());
    Ok(())
}

/// The studio takes the waiting wish, once.
#[tauri::command]
pub async fn design_wish_take<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<Option<String>> {
    if window.label() != "main" {
        return Err("Das geht nur in NOVAs Fenster.".into());
    }
    Ok(WAITING.lock().unwrap_or_else(|p| p.into_inner()).take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_options_and_names_the_nameless() {
        let input = json!({ "say": " Wärmer und runder. ", "options": [{ "name": "Kamin", "accent": "#ffaa66" }, { "corners": 120 }, { "name": "leer" }, "quatsch", { "name": "Vier", "corners": 90 }, { "name": "Fünf", "corners": 80 }] });
        let got = answer("unused", Some(&input)).unwrap();
        assert_eq!(got.say, "Wärmer und runder.");
        assert_eq!(got.options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Kamin", "Vorschlag 2", "Vier"]);
        assert_eq!(got.options[0].change["accent"], "#ffaa66");
    }

    #[test]
    fn answers_a_question_in_words_and_refuses_silence() {
        assert_eq!(answer(" Das Dock ist die Leiste unten. ", None).unwrap(), Answer { say: "Das Dock ist die Leiste unten.".into(), options: vec![] });
        assert!(answer("  ", Some(&json!({ "say": "", "options": [] }))).is_err());
    }

    #[test]
    fn sends_the_newest_exchanges_and_the_design_with_the_wish() {
        let past: Vec<Past> = (0..9).map(|n| Past { wish: format!("w{n}"), answer: format!("a{n}") }).chain([Past { wish: "w9".into(), answer: " ".into() }]).collect();
        let sent = messages("dunkler", "{\"corners\":100}", &past);
        // Six at most, the unanswered one left out; roles alternate and the user has the last word.
        assert_eq!(sent.len(), 5 * 2 + 1);
        assert_eq!(sent[0].parts, vec![Part::Text("w4".into())]);
        assert!(sent.windows(2).all(|pair| pair[0].role != pair[1].role));
        assert_eq!(sent.last().unwrap().parts, vec![Part::Text("[The design now: {\"corners\":100}]\n\ndunkler".into())]);
    }

    #[test]
    fn asks_without_web_search_and_says_errors_in_german() {
        let tools = [tool()];
        let sent = messages("rot", "{}", &[]);
        let request = provider::build(&Request { provider: Provider::Anthropic, key: "k", model: "claude-haiku-5-5", system: SYSTEM, messages: &sent, tools: &tools, effort: Effort::Low, web: false }).build().unwrap();
        let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
        assert_eq!(body["tools"][0]["input_schema"]["properties"]["options"]["items"]["required"], json!(["name"]));
        assert!(in_german("401 Unauthorized: invalid x-api-key").contains("Schlüssel"));
        assert!(in_german("Das hat zu lange gedauert").starts_with("Das hat zu lange"));
    }

    /// The real thing, with the key NOVA has: `cargo test --lib design_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "asks the AI provider for real"]
    async fn design_live() {
        let key = Provider::Anthropic.api_key().expect("a key");
        let state = json!({ "accent": "#8fb6ff", "material": "glass", "corners": 112, "motion": "springy", "dock": { "iconSize": 42 }, "dockWidgetKinds": { "timer": "Timer", "note": "Notizen" } }).to_string();
        for wish in ["Mach das Dock etwas kleiner", "Mach alles gemütlicher, wie ein Abend am Kamin", "Pack mir einen Timer ins Dock", "Wie wird das Wetter?", "Mach die Pfeile an den Icons weg"] {
            let started = std::time::Instant::now();
            let sent = messages(wish, &state, &[]);
            let tools = [tool()];
            let request = provider::build(&Request { provider: Provider::Anthropic, key: &key, model: crate::devkey::LOCKED_MODEL, system: SYSTEM, messages: &sent, tools: &tools, effort: Effort::Low, web: false });
            let turn = read(request, Provider::Anthropic).await.unwrap();
            let call = turn.calls.first().and_then(|call| call.input.as_ref().ok());
            println!("— {wish} ({:?}, {:?} micro-dollars)\n{:#?}", started.elapsed(), provider::estimate_cost_micros(Provider::Anthropic, crate::devkey::LOCKED_MODEL, turn.usage), answer(&turn.text, call));
        }
    }
}
