//! Live information: weather (Open-Meteo, no account or key needed) and news
//! from RSS/Atom feeds the user adds. Nothing here runs unless the user has
//! configured a location or a feed.

use std::time::Duration;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;
use serde_json::Value;

use crate::http;

type CommandResult<T> = Result<T, String>;

const MAX_FEED_BYTES: usize = 3 * 1024 * 1024;
const MAX_FEED_ITEMS: usize = 30;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    name: String,
    region: String,
    country: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentWeather {
    temperature: f64,
    apparent_temperature: f64,
    humidity: f64,
    wind_speed: f64,
    weather_code: i64,
    is_day: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyWeather {
    date: String,
    weather_code: i64,
    max: f64,
    min: f64,
    precipitation_probability: Option<f64>,
    sunrise: Option<String>,
    sunset: Option<String>,
}

/// One hour of the forecast (the dock's weather card draws them as a curve).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HourlyWeather {
    /// The place's own wall time, "2026-11-01T14:00".
    time: String,
    /// The same moment in Unix ms.
    at_ms: u64,
    temperature: f64,
    weather_code: i64,
    precipitation_probability: Option<f64>,
    /// mm in the hour before `time`.
    precipitation: Option<f64>,
    is_day: bool,
}

/// A quarter of an hour: what falls in the 15 minutes before `time` (mm), for "Regen in der
/// nächsten Stunde?".
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarterHour {
    time: String,
    at_ms: u64,
    precipitation: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    current: CurrentWeather,
    daily: Vec<DailyWeather>,
    temperature_unit: String,
    wind_unit: String,
    fetched_at_ms: u64,
    /// From the current hour on, 25 hours (empty when the service sent none).
    hourly: Vec<HourlyWeather>,
    /// The next two hours in quarters (empty when the service sent none).
    minutely: Vec<QuarterHour>,
    /// The place's offset from UTC: its wall time is `at_ms + utc_offset_seconds * 1000`.
    utc_offset_seconds: i64,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FeedItem {
    title: String,
    link: Option<String>,
    published: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    title: String,
    items: Vec<FeedItem>,
}

async fn get_json(url: url::Url) -> CommandResult<Value> {
    let response = http::client().get(url).timeout(Duration::from_secs(15)).send().await.map_err(http::describe)?;
    let status = response.status();
    let body = http::read_limited(response, 1024 * 1024).await?;
    if !status.is_success() {
        return Err(format!("Der Wetterdienst antwortet mit HTTP {}", status.as_u16()));
    }
    serde_json::from_slice(&body).map_err(|_| "Der Wetterdienst hat etwas Unerwartetes geantwortet".to_string())
}

pub fn parse_places(value: &Value) -> Vec<Place> {
    value["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Place {
                name: r["name"].as_str()?.to_string(),
                region: r["admin1"].as_str().unwrap_or_default().to_string(),
                country: r["country"].as_str().unwrap_or_default().to_string(),
                latitude: r["latitude"].as_f64()?,
                longitude: r["longitude"].as_f64()?,
            })
        })
        .collect()
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's days_from_civil).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// "2026-11-01T14:00" (a wall time `offset_seconds` ahead of UTC) as Unix ms.
pub fn wall_time_ms(text: &str, offset_seconds: i64) -> Option<u64> {
    let (date, time) = text.split_once('T')?;
    let mut date = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let mut time = time.splitn(3, ':').map(|part| part.parse::<i64>().ok());
    let (hour, minute) = (time.next()??, time.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return None;
    }
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 - offset_seconds;
    u64::try_from(seconds).ok().map(|s| s * 1000)
}

/// Open-Meteo's hourly series (`hourly` from `forecast_hours`), as far as each hour is complete.
fn parse_hourly(value: &Value, offset: i64) -> Vec<HourlyWeather> {
    let hourly = &value["hourly"];
    let at = |key: &str, i: usize| hourly[key].get(i).cloned().unwrap_or(Value::Null);
    hourly["time"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, time)| {
            let time = time.as_str()?;
            Some(HourlyWeather {
                time: time.to_string(),
                at_ms: wall_time_ms(time, offset)?,
                temperature: at("temperature_2m", i).as_f64()?,
                weather_code: at("weather_code", i).as_i64().unwrap_or(-1),
                precipitation_probability: at("precipitation_probability", i).as_f64(),
                precipitation: at("precipitation", i).as_f64(),
                is_day: at("is_day", i).as_i64().unwrap_or(1) == 1,
            })
        })
        .collect()
}

/// Open-Meteo's quarter hours (`minutely_15`).
fn parse_minutely(value: &Value, offset: i64) -> Vec<QuarterHour> {
    let quarters = &value["minutely_15"];
    quarters["time"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, time)| {
            let time = time.as_str()?;
            Some(QuarterHour { time: time.to_string(), at_ms: wall_time_ms(time, offset)?, precipitation: quarters["precipitation"].get(i)?.as_f64()? })
        })
        .collect()
}

pub fn parse_forecast(value: &Value, now_ms: u64) -> CommandResult<Forecast> {
    let current = &value["current"];
    let num = |v: &Value| v.as_f64().ok_or_else(|| "Die Wetterdaten sind unvollständig".to_string());
    let daily = &value["daily"];
    let dates = daily["time"].as_array().cloned().unwrap_or_default();
    let at = |key: &str, i: usize| daily[key].get(i).cloned().unwrap_or(Value::Null);
    let offset = value["utc_offset_seconds"].as_i64().unwrap_or(0);
    Ok(Forecast {
        current: CurrentWeather {
            temperature: num(&current["temperature_2m"])?,
            apparent_temperature: num(&current["apparent_temperature"])?,
            humidity: num(&current["relative_humidity_2m"])?,
            wind_speed: num(&current["wind_speed_10m"])?,
            weather_code: current["weather_code"].as_i64().unwrap_or(-1),
            is_day: current["is_day"].as_i64().unwrap_or(1) == 1,
        },
        daily: dates
            .iter()
            .enumerate()
            .filter_map(|(i, date)| {
                Some(DailyWeather {
                    date: date.as_str()?.to_string(),
                    weather_code: at("weather_code", i).as_i64().unwrap_or(-1),
                    max: at("temperature_2m_max", i).as_f64()?,
                    min: at("temperature_2m_min", i).as_f64()?,
                    precipitation_probability: at("precipitation_probability_max", i).as_f64(),
                    sunrise: at("sunrise", i).as_str().map(str::to_string),
                    sunset: at("sunset", i).as_str().map(str::to_string),
                })
            })
            .collect(),
        temperature_unit: value["current_units"]["temperature_2m"].as_str().unwrap_or("°C").to_string(),
        wind_unit: value["current_units"]["wind_speed_10m"].as_str().unwrap_or("km/h").to_string(),
        fetched_at_ms: now_ms,
        hourly: parse_hourly(value, offset),
        minutely: parse_minutely(value, offset),
        utc_offset_seconds: offset,
    })
}

fn decode_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        "auml" => Some('ä'),
        "ouml" => Some('ö'),
        "uuml" => Some('ü'),
        "Auml" => Some('Ä'),
        "Ouml" => Some('Ö'),
        "Uuml" => Some('Ü'),
        "szlig" => Some('ß'),
        "eacute" => Some('é'),
        "egrave" => Some('è'),
        "agrave" => Some('à'),
        "ccedil" => Some('ç'),
        "ntilde" => Some('ñ'),
        "hellip" => Some('…'),
        "ndash" => Some('–'),
        "mdash" => Some('—'),
        "lsquo" => Some('‘'),
        "rsquo" => Some('’'),
        "ldquo" => Some('“'),
        "rdquo" => Some('”'),
        "euro" => Some('€'),
        "copy" => Some('©'),
        "reg" => Some('®'),
        "trade" => Some('™'),
        _ => {
            let code = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16));
            let code = code.or_else(|| name.strip_prefix('#').map(|d| d.parse::<u32>()));
            code.and_then(Result::ok).and_then(char::from_u32)
        }
    }
}

/// One pass of entity decoding. Feeds often escape titles twice or put HTML in
/// CDATA; unknown names stay as they are instead of vanishing.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 12).and_then(|end| decode_entity(&rest[1..end]).map(|c| (c, end)));
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A feed's bytes as text: UTF-8, or else Latin-1 as older feeds declare it.
fn feed_text(bytes: &[u8]) -> String {
    http::decode_text(bytes)
}

/// Parses RSS 2.0, RSS 1.0 (RDF) and Atom feeds into a common shape.
pub fn parse_feed(xml: &str) -> CommandResult<Feed> {
    // No text trimming: it would also drop the spaces around entity references
    // ("Tech &amp; Code" → "Tech&Code"); values are trimmed when an element ends.
    let mut reader = Reader::from_str(xml);

    let mut path: Vec<String> = Vec::new();
    let mut feed_title = String::new();
    let mut items: Vec<FeedItem> = Vec::new();
    let mut current: Option<FeedItem> = None;
    let mut text = String::new();

    loop {
        match reader.read_event().map_err(|e| format!("Das ist kein gültiger RSS- oder Atom-Feed ({e})"))? {
            Event::Start(e) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                if name == "item" || name == "entry" {
                    current = Some(FeedItem { title: String::new(), link: None, published: None });
                }
                if name == "link" {
                    if let (Some(item), Some(href)) = (current.as_mut(), attribute(&e, "href")) {
                        if item.link.is_none() && attribute(&e, "rel").is_none_or(|rel| rel == "alternate") {
                            item.link = Some(href);
                        }
                    }
                }
                // Markup inside a title (Atom's type="xhtml") is part of the title.
                if !path.iter().any(|p| p == "title") {
                    text.clear();
                }
                path.push(name);
            }
            Event::Empty(e) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                if name == "link" {
                    if let (Some(item), Some(href)) = (current.as_mut(), attribute(&e, "href")) {
                        if item.link.is_none() && attribute(&e, "rel").is_none_or(|rel| rel == "alternate") {
                            item.link = Some(href);
                        }
                    }
                }
            }
            Event::Text(t) => text.push_str(&t.xml10_content()),
            Event::CData(t) => text.push_str(&t.xml10_content()),
            Event::GeneralRef(r) => {
                let name = r.into_inner();
                match decode_entity(&name) {
                    Some(c) => text.push(c),
                    None => {
                        text.push('&');
                        text.push_str(&name);
                        text.push(';');
                    }
                }
            }
            Event::End(_) => {
                let name = path.pop().unwrap_or_default();
                if path.iter().any(|p| p == "title") {
                    continue;
                }
                let value = decode_entities(text.trim());
                match (current.as_mut(), name.as_str()) {
                    (Some(item), "title") if item.title.is_empty() => item.title = value,
                    (Some(item), "link") if item.link.is_none() && !value.is_empty() => item.link = Some(value),
                    (Some(item), "pubdate" | "published" | "updated" | "date") if item.published.is_none() => item.published = Some(value),
                    (Some(_), "item" | "entry") => {
                        if let Some(item) = current.take().filter(|i| !i.title.is_empty()) {
                            items.push(item);
                        }
                        if items.len() >= MAX_FEED_ITEMS {
                            break;
                        }
                    }
                    (None, "title") if feed_title.is_empty() => feed_title = value,
                    _ => {}
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if items.is_empty() && feed_title.is_empty() {
        return Err("Unter dieser Adresse gibt es keine Einträge".into());
    }
    // Only web links are kept; anything else (javascript:, file:) is dropped.
    for item in &mut items {
        item.link = item.link.take().filter(|l| l.starts_with("https://") || l.starts_with("http://"));
    }
    Ok(Feed { title: feed_title, items })
}

fn attribute(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == key)
        .map(|a| decode_entities(&a.value))
}

pub fn validate_feed_url(raw: &str) -> CommandResult<url::Url> {
    let url = url::Url::parse(raw.trim()).map_err(|_| "Gib die ganze Adresse des Feeds ein, z. B. https://example.com/feed.xml".to_string())?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() {
        return Err("Es gehen nur Feeds mit http oder https".into());
    }
    Ok(url)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[tauri::command]
pub async fn weather_search(query: String) -> CommandResult<Vec<Place>> {
    let query = query.trim();
    if query.chars().count() < 2 || query.chars().count() > 80 {
        return Ok(Vec::new());
    }
    let url = url::Url::parse_with_params(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", query), ("count", "6"), ("language", "en"), ("format", "json")],
    )
    .map_err(|e| e.to_string())?;
    Ok(parse_places(&get_json(url).await?))
}

#[tauri::command]
pub async fn weather_forecast(latitude: f64, longitude: f64, fahrenheit: bool) -> CommandResult<Forecast> {
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return Err("Ungültige Koordinaten".into());
    }
    let (lat, lon) = (format!("{latitude:.4}"), format!("{longitude:.4}"));
    let mut params = vec![
        ("latitude", lat.as_str()),
        ("longitude", lon.as_str()),
        ("current", "temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day"),
        ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset"),
        ("timezone", "auto"),
        ("forecast_days", "7"),
        // From the current hour on (the dock's curve), and the next two hours in quarters.
        ("hourly", "temperature_2m,weather_code,precipitation_probability,precipitation,is_day"),
        ("forecast_hours", "25"),
        ("minutely_15", "precipitation"),
        ("forecast_minutely_15", "8"),
    ];
    if fahrenheit {
        params.push(("temperature_unit", "fahrenheit"));
        params.push(("wind_speed_unit", "mph"));
    }
    let url = url::Url::parse_with_params("https://api.open-meteo.com/v1/forecast", &params).map_err(|e| e.to_string())?;
    parse_forecast(&get_json(url).await?, now_ms())
}

#[tauri::command]
pub async fn news_fetch(url: String) -> CommandResult<Feed> {
    let url = validate_feed_url(&url)?;
    let response = http::client().get(url).timeout(Duration::from_secs(15)).send().await.map_err(http::describe)?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Der Feed antwortet mit HTTP {}", status.as_u16()));
    }
    let body = http::read_limited(response, MAX_FEED_BYTES).await?;
    parse_feed(&feed_text(&body))
}

/// Opens an http(s) link in the default browser.
#[tauri::command]
pub async fn open_url(url: String) -> CommandResult<()> {
    let url = validate_feed_url(&url)?;
    tauri::async_runtime::spawn_blocking(move || crate::shell::open_url(url.as_str())).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rss_with_entities_and_cdata() {
        let xml = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Tech &amp; Code</title>
            <item><title><![CDATA[Rust 2.0 <released>]]></title><link>https://example.com/a</link><pubDate>Sun, 01 Nov 2026 10:00:00 GMT</pubDate></item>
            <item><title>Caf&#233; news</title><link>javascript:alert(1)</link></item>
            <item><link>https://example.com/no-title</link></item>
            </channel></rss>"#;
        let feed = parse_feed(xml).unwrap();
        assert_eq!(feed.title, "Tech & Code");
        assert_eq!(feed.items.len(), 2);
        assert_eq!(feed.items[0].title, "Rust 2.0 <released>");
        assert_eq!(feed.items[0].link.as_deref(), Some("https://example.com/a"));
        assert_eq!(feed.items[1].title, "Café news");
        assert_eq!(feed.items[1].link, None, "non-web links are dropped");
    }

    #[test]
    fn decodes_titles_escaped_twice_and_marked_up() {
        let xml = r#"<rss><channel><title>News</title>
            <item><title><![CDATA[It&#8217;s &uuml;ber &unknown; 5 & 6]]></title><link>https://example.com/a?x=1&amp;y=2</link></item>
            <item><title>M&uuml;nchen</title></item>
            </channel></rss>"#;
        let feed = parse_feed(xml).unwrap();
        assert_eq!(feed.items[0].title, "It’s über &unknown; 5 & 6");
        assert_eq!(feed.items[0].link.as_deref(), Some("https://example.com/a?x=1&y=2"));
        assert_eq!(feed.items[1].title, "München");
        let atom = r#"<feed><entry><title type="xhtml"><div>Hallo <b>Welt</b></div></title><link href="https://e.xyz/?a=1&#38;b=2"/></entry></feed>"#;
        let feed = parse_feed(atom).unwrap();
        assert_eq!(feed.items[0].title, "Hallo Welt");
        assert_eq!(feed.items[0].link.as_deref(), Some("https://e.xyz/?a=1&b=2"));
        assert_eq!(feed_text(&[0x4D, 0xFC, 0x6E]), "Mün", "Latin-1 feeds keep their umlauts");
    }

    #[test]
    fn parses_atom_links_from_attributes() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Blog</title>
            <entry><title>Post</title><link rel="alternate" href="https://blog.example/post"/><updated>2026-11-01T10:00:00Z</updated></entry></feed>"#;
        let feed = parse_feed(xml).unwrap();
        assert_eq!(feed.items[0].link.as_deref(), Some("https://blog.example/post"));
        assert_eq!(feed.items[0].published.as_deref(), Some("2026-11-01T10:00:00Z"));
    }

    #[test]
    fn rejects_non_feeds() {
        assert!(parse_feed("<html><body>Not a feed</body></html>").is_err());
    }

    #[test]
    fn validates_feed_urls() {
        assert!(validate_feed_url("https://example.com/feed").is_ok());
        assert!(validate_feed_url("file:///C:/secret.xml").is_err());
        assert!(validate_feed_url("javascript:alert(1)").is_err());
        assert!(validate_feed_url("example.com").is_err());
    }

    #[test]
    fn parses_open_meteo_payloads() {
        let places = parse_places(&json!({ "results": [{ "name": "Berlin", "admin1": "Berlin", "country": "Germany", "latitude": 52.52, "longitude": 13.41 }] }));
        assert_eq!(places[0].name, "Berlin");

        let forecast = parse_forecast(
            &json!({
                "current_units": { "temperature_2m": "°C", "wind_speed_10m": "km/h" },
                "current": { "temperature_2m": 8.5, "apparent_temperature": 6.1, "relative_humidity_2m": 81, "weather_code": 3, "wind_speed_10m": 12.4, "is_day": 0 },
                "daily": { "time": ["2026-11-01", "2026-11-02"], "weather_code": [3, 61], "temperature_2m_max": [10.1, 9.0],
                           "temperature_2m_min": [4.2, 5.5], "precipitation_probability_max": [10, 80], "sunrise": ["2026-11-01T07:05", "2026-11-02T07:07"], "sunset": ["2026-11-01T16:40", "2026-11-02T16:38"] }
            }),
            1,
        )
        .unwrap();
        assert!(!forecast.current.is_day);
        assert_eq!(forecast.daily.len(), 2);
        assert_eq!(forecast.daily[1].precipitation_probability, Some(80.0));
        assert!(forecast.hourly.is_empty() && forecast.minutely.is_empty(), "an answer without hours still parses");
        assert!(parse_forecast(&json!({}), 1).is_err());
    }

    #[test]
    fn reads_hours_and_quarters_in_the_places_own_time() {
        // Berlin in winter (UTC+1): 17:00 there is 16:00 UTC.
        assert_eq!(wall_time_ms("2026-12-14T17:00", 3_600), Some(1_797_264_000_000));
        assert_eq!(wall_time_ms("1970-01-01T00:00", 0), Some(0));
        assert_eq!(wall_time_ms("2024-02-29T12:30", 0), Some(1_709_209_800_000));
        assert_eq!(wall_time_ms("2026-13-01T00:00", 0), None);
        assert_eq!(wall_time_ms("kaputt", 0), None);
        let forecast = parse_forecast(
            &json!({
                "utc_offset_seconds": 3600,
                "current_units": { "temperature_2m": "°C", "wind_speed_10m": "km/h" },
                "current": { "temperature_2m": 0.6, "apparent_temperature": -3.0, "relative_humidity_2m": 90, "weather_code": 71, "wind_speed_10m": 9.0, "is_day": 0 },
                "daily": { "time": ["2026-12-14"], "weather_code": [71], "temperature_2m_max": [2.2], "temperature_2m_min": [-1.0] },
                "hourly": { "time": ["2026-12-14T17:00", "2026-12-14T18:00", "2026-12-14T19:00"], "temperature_2m": [0.6, 0.5, null],
                            "weather_code": [61, 71, 61], "precipitation_probability": [45, 73, 88], "precipitation": [0.4, 0.4, 0.3], "is_day": [0, 0, 0] },
                "minutely_15": { "time": ["2026-12-14T17:15", "2026-12-14T17:30"], "precipitation": [0.1, 0.0] }
            }),
            1,
        )
        .unwrap();
        assert_eq!(forecast.utc_offset_seconds, 3_600);
        assert_eq!(forecast.hourly.len(), 2, "an hour without a temperature is left out");
        assert_eq!(forecast.hourly[1].at_ms, 1_797_267_600_000);
        assert_eq!((forecast.hourly[1].weather_code, forecast.hourly[1].precipitation_probability, forecast.hourly[1].is_day), (71, Some(73.0), false));
        assert_eq!(forecast.minutely.len(), 2);
        assert_eq!(forecast.minutely[0].precipitation, 0.1);
        assert_eq!(forecast.minutely[1].at_ms, 1_797_265_800_000);
    }

    /// Against Open-Meteo (Berlin): `cargo test --offline --lib live::tests::forecast_live -- --ignored`
    #[test]
    #[ignore]
    fn forecast_live() {
        let forecast = tauri::async_runtime::block_on(weather_forecast(52.52, 13.41, false)).unwrap();
        assert_eq!(forecast.daily.len(), 7);
        assert!(forecast.hourly.len() >= 24, "{} hours", forecast.hourly.len());
        assert!(forecast.minutely.len() >= 4, "{} quarters", forecast.minutely.len());
        let hour = 3_600_000;
        assert!(forecast.hourly[0].at_ms <= forecast.fetched_at_ms && forecast.fetched_at_ms < forecast.hourly[0].at_ms + hour, "starts with the current hour");
    }
}
