//! Provider-independent conversation model for NOVA AI, with request builders
//! and streaming parsers for Anthropic, OpenAI and Google Gemini that support
//! tool calls, images and usage reporting.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde_json::{json, Value};

use crate::ai::{JsonBody, Provider, SseEvent};

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// Only in a `Role::Control` message: the effort from here on (Anthropic).
    Effort(Effort),
    Text(String),
    Image { media_type: String, data: String },
    ToolCall { id: String, name: String, input: Value },
    ToolResult { id: String, name: String, content: String, is_error: bool, image: Option<(String, String)> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    /// An instruction for the provider between turns (an effort change);
    /// only Anthropic understands it, the others skip it.
    Control,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
    /// The provider's own assistant content (thinking blocks, signatures),
    /// echoed back unchanged when the same provider continues the conversation.
    pub native: Option<(Provider, Value)>,
}

impl Message {
    pub fn user(parts: Vec<Part>) -> Self {
        Self { role: Role::User, parts, native: None }
    }
}

pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    #[default]
    Medium,
    High,
}

impl Effort {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
        }
    }
}

pub struct Request<'a> {
    pub provider: Provider,
    pub key: &'a str,
    pub model: &'a str,
    pub system: &'a str,
    pub messages: &'a [Message],
    pub tools: &'a [ToolSpec],
    pub effort: Effort,
    /// The model may search the web on the provider's side (where it can).
    pub web: bool,
}

/// The models Anthropic's `output_config.effort` applies to.
fn anthropic_supports_effort(model: &str) -> bool {
    ["claude-fable-5", "claude-mythos-5", "claude-opus-5", "claude-sonnet-5", "claude-haiku-5", "claude-opus-4-8", "claude-opus-4-7", "claude-opus-4-6", "claude-opus-4-5", "claude-sonnet-4-6"]
        .iter()
        .any(|p| model.starts_with(p))
}

/// The models that can search the web on Anthropic's side.
fn anthropic_supports_web_search(model: &str) -> bool {
    anthropic_supports_effort(model) || model.starts_with("claude-haiku-4-5")
}

/// Searches per request; each one costs extra (see `WEB_SEARCH_MICROS`).
const MAX_WEB_SEARCHES: u32 = 3;

/// Models that accept server-side refusal fallbacks (`fallbacks: "default"`).
fn anthropic_supports_fallbacks(model: &str) -> bool {
    ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-6", "claude-sonnet-5-5"].contains(&model)
}

pub const ANTHROPIC_FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Effort changes inside the conversation (keep the prompt cache).
pub const ANTHROPIC_MESSAGE_EFFORT_BETA: &str = "mid-conversation-output-config-2026-07-01";

/// Models that take an effort change as a message (with adaptive thinking, NOVA's default).
pub fn anthropic_supports_message_effort(model: &str) -> bool {
    ["claude-fable-5-2", "claude-fable-5-1", "claude-mythos-5-2", "claude-mythos-5-1", "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-6", "claude-sonnet-5-5", "claude-haiku-5-5"].iter().any(|p| model == *p || model.starts_with(&format!("{p}-")))
}

/// Cache breakpoint: the provider keeps everything up to here for a few minutes.
fn ephemeral() -> Value {
    json!({ "type": "ephemeral" })
}

/// Debug builds only: `NOVA_DEV_ANTHROPIC_URL` points NOVA AI at a local mock
/// server for end-to-end tests without a real key. Release builds ignore it.
pub fn dev_endpoint() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("NOVA_DEV_ANTHROPIC_URL").ok().filter(|u| u.starts_with("http://127.0.0.1:"))
    } else {
        None
    }
}

/// What a picture is by its first bytes, for the kinds every provider takes. Not by its name: many
/// a "photo.jpg" from the web is a WebP, and a request that calls it a JPEG is refused.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

fn data_url(media_type: &str, data: &str) -> String {
    format!("data:{media_type};base64,{data}")
}

pub fn build(request: &Request<'_>) -> reqwest::RequestBuilder {
    let client = crate::http::client();
    match request.provider {
        Provider::Anthropic => {
            let mut body = anthropic_body(request);
            body["stream"] = json!(true);
            // Tools and system prompt stay cached (explicit breakpoint), and the
            // conversation so far too (automatic breakpoint on the newest block).
            body["cache_control"] = ephemeral();
            let mut betas = anthropic_betas(request);
            if anthropic_supports_fallbacks(request.model) {
                body["fallbacks"] = json!("default");
                betas.push(ANTHROPIC_FALLBACK_BETA);
            }
            anthropic_request(client, request.key, &betas).json_body(&body)
        }
        Provider::Openai => {
            let (tools, rest) = openai_tools(request.tools);
            let way = openai_ways().get(request.model).copied();
            if way == Some(OpenaiWay::Responses) {
                return client.post("https://api.openai.com/v1/responses").bearer_auth(request.key).json_body(&openai_response_body(request, tools, &rest));
            }
            let mut messages = vec![json!({ "role": "system", "content": format!("{}{rest}", request.system) })];
            messages.extend(openai_messages(request.messages));
            let mut body = json!({
                "model": request.model,
                "messages": messages,
                "stream": true,
                "stream_options": { "include_usage": true },
            });
            if !tools.is_empty() {
                body["tools"] = Value::Array(tools);
            }
            if way == Some(OpenaiWay::WithoutThinking) && !request.tools.is_empty() {
                body["reasoning_effort"] = json!("none");
            } else if request.effort == Effort::Low && openai_thinks_by_itself(request.model) {
                body["reasoning_effort"] = json!("low");
            }
            client.post("https://api.openai.com/v1/chat/completions").bearer_auth(request.key).json_body(&body)
        }
        Provider::Gemini => {
            let model = request.model.strip_prefix("models/").unwrap_or(request.model);
            // No limit of NOVA's own: thinking counts as output here, and a big drawing after it
            // broke off half way. Left out, it is what the model can do.
            let mut body = json!({
                "contents": gemini_contents(request.messages),
                "systemInstruction": { "parts": [{ "text": request.system }] },
            });
            if !request.tools.is_empty() {
                let parameters = if OPEN_OBJECTS.load(Ordering::Relaxed) { "parametersJsonSchema" } else { "parameters" };
                body["tools"] = json!([{ "functionDeclarations": request
                    .tools
                    .iter()
                    .map(|t| {
                        // Gemini rejects an object schema without properties; a tool without arguments has none.
                        if t.schema["properties"].as_object().is_some_and(|p| p.is_empty()) {
                            json!({ "name": t.name, "description": t.description })
                        } else {
                            json!({ "name": t.name, "description": t.description, parameters: t.schema })
                        }
                    })
                    .collect::<Vec<_>>() }]);
            }
            if request.effort == Effort::Low && gemini_takes_a_level(model) && !gemini_without_level().contains(model) {
                body["generationConfig"] = json!({ "thinkingConfig": { "thinkingLevel": "LOW" } });
            }
            client
                .post(format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse"))
                .header("x-goog-api-key", request.key)
                .json_body(&body)
        }
    }
}

/// OpenAI refuses a request with a longer tool description ("string too long. Expected a string
/// with maximum length 1024"), and with it everything the user asks for.
const OPENAI_DESCRIPTION: usize = 1024;

/// The tools as OpenAI takes them, and what didn't fit into their descriptions for the system prompt.
fn openai_tools(tools: &[ToolSpec]) -> (Vec<Value>, String) {
    let mut rest = String::new();
    let tools = tools
        .iter()
        .map(|t| {
            let mut description = t.description;
            if let Some((limit, _)) = description.char_indices().nth(OPENAI_DESCRIPTION) {
                let end = description[..limit].rfind(". ").map_or(limit, |stop| stop + 1);
                rest.push_str(&format!("\n\nMore about the tool {}: {}", t.name, description[end..].trim()));
                description = &description[..end];
            }
            json!({ "type": "function", "function": { "name": t.name, "description": description, "parameters": t.schema } })
        })
        .collect();
    (tools, rest)
}

/// How a model of OpenAI's has to be asked that refused a request with tools the usual way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenaiWay {
    /// It takes tools there only if it doesn't think first.
    WithoutThinking,
    /// It always thinks, and takes tools only at OpenAI's newer address (`/v1/responses`).
    Responses,
}

fn openai_ways() -> MutexGuard<'static, BTreeMap<String, OpenaiWay>> {
    static WAYS: Mutex<BTreeMap<String, OpenaiWay>> = Mutex::new(BTreeMap::new());
    WAYS.lock().unwrap_or_else(|p| p.into_inner())
}

/// OpenAI's models that think at "medium" unless told otherwise. Those before them don't think at
/// all by themselves, so "low" would only make them slower.
fn openai_thinks_by_itself(model: &str) -> bool {
    ["gpt-5.5", "gpt-5.6", "gpt-6"].iter().any(|p| model.starts_with(p))
}

/// Gemini's models that can be told to think less (from 3 on; the ones before refuse the field).
/// The "lite" ones do the least by themselves already.
fn gemini_takes_a_level(model: &str) -> bool {
    ["gemini-3", "gemini-4", "gemini-helium", "gemini-flash-latest", "gemini-pro-latest"].iter().any(|p| model.starts_with(p)) && !["lite", "image", "banana"].iter().any(|p| model.contains(p))
}

/// Gemini's models that didn't take the level after all.
fn gemini_without_level() -> MutexGuard<'static, BTreeSet<String>> {
    static MODELS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    MODELS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Whether the same request, built again, goes through now, because NOVA leaves out from here on
/// what was refused; true only the first time. The newer OpenAI models answer "Function tools with
/// reasoning_effort are not supported for … use /v1/responses or set reasoning_effort to 'none'",
/// also when nobody set one, and the newest don't take "none" either. And whoever switched the web search off in their Anthropic account gets no answer at all to
/// a request that offers it ("web search is not enabled"). Some of Gemini's take no arguments that
/// are objects of any kind (`steps`), unless they are described another way.
pub fn adapts(provider: Provider, model: &str, error: &str) -> bool {
    match provider {
        Provider::Openai => {
            let about_thinking = error.contains("reasoning_effort") && error.contains("none");
            let elsewhere = error.contains("v1/responses");
            let mut ways = openai_ways();
            let next = match ways.get(model) {
                None if about_thinking => OpenaiWay::WithoutThinking,
                None | Some(OpenaiWay::WithoutThinking) if about_thinking || elsewhere => OpenaiWay::Responses,
                _ => return false,
            };
            ways.insert(model.to_string(), next);
            true
        }
        Provider::Anthropic => web_search_is_off(error) && !NO_WEB_SEARCH.swap(true, Ordering::Relaxed),
        Provider::Gemini if error.to_lowercase().replace(['_', ' '], "").contains("thinkinglevel") => gemini_without_level().insert(model.strip_prefix("models/").unwrap_or(model).to_string()),
        Provider::Gemini => error.contains("non-empty for OBJECT type") && !OPEN_OBJECTS.swap(true, Ordering::Relaxed),
    }
}

static NO_WEB_SEARCH: AtomicBool = AtomicBool::new(false);
static OPEN_OBJECTS: AtomicBool = AtomicBool::new(false);

fn web_search_is_off(error: &str) -> bool {
    let error = error.to_lowercase().replace('_', " ");
    error.contains("web search") && error.contains("not enabled")
}

/// The parts every Anthropic request shares, so a prewarm and the real request
/// cache the same prefix byte for byte.
fn anthropic_body(request: &Request<'_>) -> Value {
    let mut body = json!({
        "model": request.model,
        "max_tokens": 32000,
        "system": [{ "type": "text", "text": request.system, "cache_control": ephemeral() }],
        "messages": anthropic_messages(request.messages, anthropic_supports_message_effort(request.model)),
    });
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.schema, "eager_input_streaming": true }))
            .chain((request.web && anthropic_supports_web_search(request.model) && !NO_WEB_SEARCH.load(Ordering::Relaxed)).then(|| json!({ "type": "web_search_20250305", "name": "web_search", "max_uses": MAX_WEB_SEARCHES })))
            .collect();
    }
    if anthropic_supports_effort(request.model) {
        body["output_config"] = json!({ "effort": request.effort.as_str() });
    }
    body
}

fn anthropic_betas(request: &Request<'_>) -> Vec<&'static str> {
    let mut betas = Vec::new();
    if anthropic_supports_message_effort(request.model) && request.messages.iter().any(|m| m.role == Role::Control) {
        betas.push(ANTHROPIC_MESSAGE_EFFORT_BETA);
    }
    betas
}

fn anthropic_request(client: &reqwest::Client, key: &str, betas: &[&str]) -> reqwest::RequestBuilder {
    let endpoint = dev_endpoint().unwrap_or_else(|| "https://api.anthropic.com/v1/messages".into());
    let mut builder = client.post(endpoint).header("x-api-key", key).header("anthropic-version", "2023-06-01");
    if !betas.is_empty() {
        builder = builder.header("anthropic-beta", betas.join(","));
    }
    builder
}

/// A request that only fills Anthropic's prompt cache (no reply, max_tokens 0),
/// sent while the user is still speaking so the real request starts warm. It
/// marks the system prompt and the newest earlier message; the placeholder
/// question after them is read but never answered.
pub fn build_prewarm(request: &Request<'_>) -> Option<reqwest::RequestBuilder> {
    if request.provider != Provider::Anthropic {
        return None;
    }
    let mut body = anthropic_body(request);
    body["max_tokens"] = json!(0);
    if let Some(messages) = body["messages"].as_array_mut() {
        if let Some(blocks) = messages.last_mut().and_then(|m| m["content"].as_array_mut()) {
            // Thinking blocks can't carry a breakpoint; the newest other block can.
            if let Some(block) = blocks.iter_mut().rev().find(|b| !is_thinking(b) && !matches!(b["type"].as_str(), Some("server_tool_use" | "web_search_tool_result"))) {
                block["cache_control"] = ephemeral();
            }
        }
        messages.push(json!({ "role": "user", "content": [{ "type": "text", "text": "." }] }));
    }
    Some(anthropic_request(crate::http::client(), request.key, &anthropic_betas(request)).json_body(&body))
}

/// Usage from a non-streamed Anthropic response (a prewarm).
pub fn anthropic_usage(body: &Value) -> Usage {
    let usage = &body["usage"];
    Usage {
        input: usage["input_tokens"].as_u64().unwrap_or(0),
        output: usage["output_tokens"].as_u64().unwrap_or(0),
        cache_read: usage["cache_read_input_tokens"].as_u64().unwrap_or(0),
        cache_write: usage["cache_creation_input_tokens"].as_u64().unwrap_or(0),
        web_searches: 0,
    }
}

/// Anthropic refuses a request with an empty text, or one of nothing but spaces, anywhere in it.
fn says_something(text: &str) -> bool {
    !text.trim().is_empty()
}

fn anthropic_image(media_type: &str, data: &str) -> Value {
    json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } })
}

fn is_thinking(block: &Value) -> bool {
    matches!(block["type"].as_str(), Some("thinking" | "redacted_thinking" | "reasoning"))
}

/// Whoever changes or drops earlier messages calls this: a model's thinking is only taken back
/// while everything before it is as it was, else this request and every later one of the
/// conversation is refused. What it said and did stays. True if there was any.
pub fn forget_thinking(messages: &mut [Message]) -> bool {
    let mut any = false;
    for message in messages {
        if let Some((Provider::Anthropic | Provider::Openai, Value::Array(blocks))) = &mut message.native {
            let before = blocks.len();
            blocks.retain(|block| !is_thinking(block));
            any |= blocks.len() != before;
        }
    }
    any
}

/// The provider doesn't take the thinking in the conversation back (see `forget_thinking`).
pub fn refuses_thinking(error: &str) -> bool {
    let error = error.to_lowercase();
    error.contains("bound to a different conversation") || error.contains("encrypted content") || error.contains("encrypted_content") || (error.contains("thinking") && (error.contains("cannot be modified") || error.contains("signature")))
}

/// `effort_messages`: the model takes effort changes as messages. The conversation can hold some
/// from another model that did.
fn anthropic_messages(messages: &[Message], effort_messages: bool) -> Vec<Value> {
    let mut out = Vec::new();
    for message in messages {
        match message.role {
            Role::Control if !effort_messages => {}
            Role::Control => {
                for part in &message.parts {
                    if let Part::Effort(effort) = part {
                        out.push(json!({ "role": "system", "content": [], "output_config": { "effort": effort.as_str() } }));
                    }
                }
            }
            Role::Assistant => {
                let content = match &message.native {
                    Some((Provider::Anthropic, native)) => native.clone(),
                    _ => Value::Array(
                        message
                            .parts
                            .iter()
                            .filter_map(|p| match p {
                                Part::Text(t) if says_something(t) => Some(json!({ "type": "text", "text": t })),
                                Part::ToolCall { id, name, input } => Some(json!({ "type": "tool_use", "id": id, "name": name, "input": input })),
                                _ => None,
                            })
                            .collect(),
                    ),
                };
                if content.as_array().is_some_and(|a| !a.is_empty()) {
                    out.push(json!({ "role": "assistant", "content": content }));
                }
            }
            Role::User => {
                // Tool results first, as the API requires.
                let mut content: Vec<Value> = message
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        Part::ToolResult { id, content, is_error, image, .. } => {
                            let mut blocks = vec![json!({ "type": "text", "text": if says_something(content) { content.as_str() } else { "(no output)" } })];
                            // Only words in one that failed, or the whole request is refused
                            // ("all content must be type text"): its picture comes after them all.
                            if let Some((media_type, data)) = image.as_ref().filter(|_| !is_error) {
                                blocks.push(anthropic_image(media_type, data));
                            }
                            Some(json!({ "type": "tool_result", "tool_use_id": id, "content": blocks, "is_error": is_error }))
                        }
                        _ => None,
                    })
                    .collect();
                content.extend(message.parts.iter().filter_map(|p| match p {
                    Part::Image { media_type, data } | Part::ToolResult { is_error: true, image: Some((media_type, data)), .. } => Some(anthropic_image(media_type, data)),
                    Part::Text(t) if says_something(t) => Some(json!({ "type": "text", "text": t })),
                    _ => None,
                }));
                if !content.is_empty() {
                    out.push(json!({ "role": "user", "content": content }));
                }
            }
        }
    }
    out
}

fn openai_messages(messages: &[Message]) -> Vec<Value> {
    let mut out = Vec::new();
    for message in messages {
        match message.role {
            Role::Control => {}
            Role::Assistant => {
                let text: String = message.parts.iter().filter_map(|p| if let Part::Text(t) = p { Some(t.as_str()) } else { None }).collect();
                let calls: Vec<Value> = message
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        Part::ToolCall { id, name, input } => {
                            Some(json!({ "id": id, "type": "function", "function": { "name": name, "arguments": input.to_string() } }))
                        }
                        _ => None,
                    })
                    .collect();
                let mut m = json!({ "role": "assistant", "content": if text.is_empty() { Value::Null } else { Value::String(text) } });
                if !calls.is_empty() {
                    m["tool_calls"] = Value::Array(calls);
                }
                if !m["content"].is_null() || m.get("tool_calls").is_some() {
                    out.push(m);
                }
            }
            Role::User => {
                let mut tool_images = Vec::new();
                for part in &message.parts {
                    if let Part::ToolResult { id, name, content, image, .. } = part {
                        out.push(json!({ "role": "tool", "tool_call_id": id, "content": content }));
                        if let Some((media_type, data)) = image {
                            // Whose picture it is: the sheet that `draw` returns has other coordinates than a screenshot.
                            tool_images.push(json!({ "type": "text", "text": format!("Picture returned by the {name} tool:") }));
                            tool_images.push(json!({ "type": "image_url", "image_url": { "url": data_url(media_type, data) } }));
                        }
                    }
                }
                let mut content: Vec<Value> = tool_images;
                for part in &message.parts {
                    match part {
                        Part::Text(t) if !t.is_empty() => content.push(json!({ "type": "text", "text": t })),
                        Part::Image { media_type, data } => content.push(json!({ "type": "image_url", "image_url": { "url": data_url(media_type, data) } })),
                        _ => {}
                    }
                }
                if !content.is_empty() {
                    out.push(json!({ "role": "user", "content": content }));
                }
            }
        }
    }
    out
}

/// The same request for OpenAI's newer address. NOVA keeps the conversation itself (`store`), so
/// the model's thinking comes along encrypted and goes back with it.
fn openai_response_body(request: &Request<'_>, mut tools: Vec<Value>, rest: &str) -> Value {
    // There a tool is described without the box around it, and squeezed into a stricter form unless one says no.
    for tool in &mut tools {
        let mut function = tool["function"].take();
        function["type"] = json!("function");
        function["strict"] = json!(false);
        *tool = function;
    }
    let mut body = json!({
        "model": request.model,
        "instructions": format!("{}{rest}", request.system),
        "input": openai_items(request.messages),
        "reasoning": { "effort": request.effort.as_str() },
        "include": ["reasoning.encrypted_content"],
        "store": false,
        "stream": true,
    });
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
    }
    body
}

fn openai_items(messages: &[Message]) -> Vec<Value> {
    let image = |media_type: &str, data: &str| json!({ "type": "input_image", "image_url": data_url(media_type, data) });
    let mut out = Vec::new();
    for message in messages {
        match (message.role, &message.native) {
            (Role::Control, _) => {}
            (Role::Assistant, Some((Provider::Openai, Value::Array(items)))) => out.extend(items.iter().cloned()),
            (Role::Assistant, _) => out.extend(message.parts.iter().filter_map(|p| match p {
                Part::Text(t) if says_something(t) => Some(json!({ "role": "assistant", "content": t })),
                Part::ToolCall { id, name, input } => Some(json!({ "type": "function_call", "call_id": id, "name": name, "arguments": input.to_string() })),
                _ => None,
            })),
            (Role::User, _) => {
                for part in &message.parts {
                    if let Part::ToolResult { id, content, image: picture, .. } = part {
                        let output = match picture {
                            Some((media_type, data)) => json!([{ "type": "input_text", "text": content }, image(media_type, data)]),
                            None => json!(content),
                        };
                        out.push(json!({ "type": "function_call_output", "call_id": id, "output": output }));
                    }
                }
                let content: Vec<Value> = message
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        Part::Text(t) if says_something(t) => Some(json!({ "type": "input_text", "text": t })),
                        Part::Image { media_type, data } => Some(image(media_type, data)),
                        _ => None,
                    })
                    .collect();
                if !content.is_empty() {
                    out.push(json!({ "role": "user", "content": content }));
                }
            }
        }
    }
    out
}

/// One piece of an answer from OpenAI's newer address the way it is sent back: without its id,
/// which only means something to those who let OpenAI keep the conversation.
fn openai_item_back(item: &Value) -> Option<Value> {
    let mut back = match item["type"].as_str()? {
        "message" => {
            let content: Vec<Value> = item["content"]
                .as_array()?
                .iter()
                .filter_map(|part| match part["type"].as_str()? {
                    "output_text" => Some(json!({ "type": "output_text", "text": part["text"] })).filter(|_| says_something(part["text"].as_str().unwrap_or_default())),
                    "refusal" => Some(json!({ "type": "refusal", "refusal": part["refusal"] })),
                    _ => None,
                })
                .collect();
            if content.is_empty() {
                return None;
            }
            json!({ "type": "message", "role": "assistant", "content": content })
        }
        "reasoning" => json!({ "type": "reasoning", "summary": item["summary"].as_array().cloned().unwrap_or_default(), "encrypted_content": item["encrypted_content"].as_str()? }),
        "function_call" => {
            // Half a call can't go back as it is.
            let arguments = item["arguments"].as_str().filter(|raw| serde_json::from_str::<Value>(raw).is_ok_and(|v| v.is_object())).unwrap_or("{}");
            json!({ "type": "function_call", "call_id": item["call_id"], "name": item["name"], "arguments": arguments })
        }
        _ => return None,
    };
    if let Some(phase) = item["phase"].as_str() {
        back["phase"] = json!(phase);
    }
    Some(back)
}

fn gemini_contents(messages: &[Message]) -> Vec<Value> {
    let mut out = Vec::new();
    // The calls Gemini gave an id of its own: it wants it back with the result.
    let mut its_ids = BTreeSet::new();
    for message in messages {
        let parts: Vec<Value> = match (message.role, &message.native) {
            (Role::Control, _) => continue,
            (Role::Assistant, Some((Provider::Gemini, Value::Array(native)))) => {
                its_ids.extend(native.iter().filter_map(|part| part["functionCall"]["id"].as_str()));
                native.clone()
            }
            (Role::Assistant, _) => message
                .parts
                .iter()
                .filter_map(|p| match p {
                    Part::Text(t) if !t.is_empty() => Some(json!({ "text": t })),
                    Part::ToolCall { name, input, .. } => Some(json!({ "functionCall": { "name": name, "args": input } })),
                    _ => None,
                })
                .collect(),
            (Role::User, _) => {
                let mut parts = Vec::new();
                for part in &message.parts {
                    if let Part::ToolResult { id, name, content, is_error, .. } = part {
                        let mut response = json!({ "name": name, "response": { "content": content, "is_error": is_error } });
                        if its_ids.contains(id.as_str()) {
                            response["id"] = json!(id);
                        }
                        parts.push(json!({ "functionResponse": response }));
                    }
                }
                for part in &message.parts {
                    match part {
                        Part::ToolResult { image: Some((media_type, data)), .. } | Part::Image { media_type, data } => {
                            parts.push(json!({ "inlineData": { "mimeType": media_type, "data": data } }));
                        }
                        Part::Text(t) if !t.is_empty() => parts.push(json!({ "text": t })),
                        _ => {}
                    }
                }
                parts
            }
        };
        if !parts.is_empty() {
            out.push(json!({ "role": if message.role == Role::User { "user" } else { "model" }, "parts": parts }));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Streaming responses
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// Prompt tokens read fresh (without the cached ones below).
    pub input: u64,
    pub output: u64,
    /// Prompt tokens served from the provider's cache (much cheaper).
    pub cache_read: u64,
    /// Prompt tokens written to the cache (a little dearer).
    pub cache_write: u64,
    /// Web searches the provider ran for this reply.
    pub web_searches: u64,
}

impl Usage {
    /// All prompt tokens, cached or not.
    pub fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    EndTurn,
    ToolUse,
    MaxTokens,
    /// The model or a safety system declined; with a category when known.
    Refusal(Option<String>),
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The parsed arguments, or the raw text when it wasn't valid JSON.
    pub input: Result<Value, String>,
}

#[derive(Debug, Clone)]
pub struct Turn {
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub native: Option<(Provider, Value)>,
    pub stop: Stop,
    pub usage: Usage,
    pub model: Option<String>,
}

impl Turn {
    pub fn message(&self) -> Message {
        let mut parts = Vec::new();
        if !self.text.is_empty() {
            parts.push(Part::Text(self.text.clone()));
        }
        for call in &self.calls {
            parts.push(Part::ToolCall { id: call.id.clone(), name: call.name.clone(), input: call.input.clone().unwrap_or_else(|_| json!({})) });
        }
        Message { role: Role::Assistant, parts, native: self.native.clone() }
    }
}

/// Collects one streamed reply.
pub struct Accumulator {
    provider: Provider,
    text: String,
    stop: Option<Stop>,
    usage: Usage,
    model: Option<String>,
    // Anthropic
    blocks: Vec<Value>,
    partial_json: BTreeMap<usize, String>,
    invalid_inputs: BTreeMap<usize, String>,
    web_search_started: bool,
    // OpenAI: index → (id, name, arguments)
    openai_calls: BTreeMap<u64, (String, String, String)>,
    // OpenAI's newer address: the finished pieces of the answer, by their place in it.
    openai_items: BTreeMap<u64, Value>,
    // Gemini
    gemini_parts: Vec<Value>,
    gemini_calls: Vec<ToolCall>,
}

impl Accumulator {
    pub fn new(provider: Provider) -> Self {
        Self {
            provider,
            text: String::new(),
            stop: None,
            usage: Usage::default(),
            model: None,
            blocks: Vec::new(),
            partial_json: BTreeMap::new(),
            invalid_inputs: BTreeMap::new(),
            web_search_started: false,
            openai_calls: BTreeMap::new(),
            openai_items: BTreeMap::new(),
            gemini_parts: Vec::new(),
            gemini_calls: Vec::new(),
        }
    }

    /// True once after the provider began a web search, so the panel can say so.
    pub fn take_web_search_started(&mut self) -> bool {
        std::mem::take(&mut self.web_search_started)
    }

    /// Handles one event; returns text to show, or the provider's error.
    pub fn push(&mut self, event: &SseEvent) -> Result<Option<String>, String> {
        if event.data == "[DONE]" {
            return Ok(None);
        }
        let Ok(value) = serde_json::from_str::<Value>(&event.data) else { return Ok(None) };
        if let Some(message) = value["error"]["message"].as_str() {
            return Err(message.to_string());
        }
        let shown = match self.provider {
            Provider::Anthropic => self.anthropic(&value),
            Provider::Openai if value["type"].is_string() => self.openai_response(&value)?,
            Provider::Openai => self.openai(&value),
            Provider::Gemini => self.gemini(&value)?,
        };
        if let Some(text) = &shown {
            self.text.push_str(text);
        }
        Ok(shown)
    }

    /// What came can't be used, once the stream is over, and why: the connection was closed before
    /// the end (its last tool call may be half a one), or the model's own call came out garbled.
    /// The same request can work a moment later.
    pub fn broke_off(&self) -> Option<String> {
        let why = match &self.stop {
            // Gemini's parts are whole ones, so what there is of them can be used.
            None if self.provider != Provider::Gemini || (self.text.is_empty() && self.gemini_calls.is_empty()) => "Verbindung",
            Some(Stop::Other(reason)) if self.gemini_calls.is_empty() && ["MALFORMED_FUNCTION_CALL", "MALFORMED_RESPONSE", "UNEXPECTED_TOOL_CALL"].contains(&reason.as_str()) => reason.as_str(),
            _ => return None,
        };
        Some(format!("Die KI hat mittendrin aufgehört ({why}). Versuch es noch mal."))
    }

    /// The input of a call of `tool` that is just being written, if it is the first call of this
    /// answer: nothing else has to happen before it.
    pub fn writing(&self, tool: &str) -> Option<&str> {
        if self.provider == Provider::Openai {
            return self.openai_calls.values().next().filter(|(_, name, _)| name == tool).map(|(_, _, arguments)| arguments.as_str());
        }
        let first = self.blocks.iter().position(|block| block["type"] == "tool_use")?;
        (self.blocks[first]["name"] == tool).then(|| self.partial_json.get(&first).map(String::as_str))?
    }

    fn anthropic(&mut self, value: &Value) -> Option<String> {
        match value["type"].as_str()? {
            "message_start" => {
                let usage = &value["message"]["usage"];
                self.usage.input = usage["input_tokens"].as_u64().unwrap_or(0);
                self.usage.cache_read = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
                self.usage.cache_write = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                self.model = value["message"]["model"].as_str().map(str::to_string);
                None
            }
            "content_block_start" => {
                let index = value["index"].as_u64()? as usize;
                if self.blocks.len() <= index {
                    self.blocks.resize(index + 1, Value::Null);
                }
                self.blocks[index] = value["content_block"].clone();
                // The input of a server tool goes back in the conversation like any other.
                if matches!(self.blocks[index]["type"].as_str(), Some("tool_use" | "server_tool_use")) {
                    self.partial_json.insert(index, String::new());
                }
                if self.blocks[index]["type"] == "server_tool_use" {
                    self.web_search_started = true;
                }
                None
            }
            "content_block_delta" => {
                let index = value["index"].as_u64()? as usize;
                let delta = &value["delta"];
                let block = self.blocks.get_mut(index)?;
                match delta["type"].as_str()? {
                    "text_delta" => {
                        let text = delta["text"].as_str()?.to_string();
                        let joined = format!("{}{}", block["text"].as_str().unwrap_or(""), text);
                        block["text"] = Value::String(joined);
                        return Some(text);
                    }
                    "thinking_delta" => {
                        let joined = format!("{}{}", block["thinking"].as_str().unwrap_or(""), delta["thinking"].as_str().unwrap_or(""));
                        block["thinking"] = Value::String(joined);
                    }
                    "signature_delta" => block["signature"] = delta["signature"].clone(),
                    "citations_delta" => match block["citations"].as_array_mut() {
                        Some(citations) => citations.push(delta["citation"].clone()),
                        None => block["citations"] = json!([delta["citation"]]),
                    },
                    "input_json_delta" => {
                        if let Some(partial) = self.partial_json.get_mut(&index) {
                            partial.push_str(delta["partial_json"].as_str().unwrap_or(""));
                        }
                    }
                    _ => {}
                }
                None
            }
            "content_block_stop" => {
                let index = value["index"].as_u64()? as usize;
                if let Some(raw) = self.partial_json.remove(&index) {
                    // Eager input streaming: the API doesn't validate the JSON, so parse strictly.
                    let parsed = if raw.trim().is_empty() { Ok(json!({})) } else { serde_json::from_str::<Value>(&raw) };
                    match parsed {
                        Ok(input) if input.is_object() => self.blocks[index]["input"] = input,
                        _ => {
                            self.blocks[index]["input"] = json!({});
                            self.invalid_inputs.insert(index, raw);
                        }
                    }
                }
                None
            }
            "message_delta" => {
                if let Some(output) = value["usage"]["output_tokens"].as_u64() {
                    self.usage.output = output;
                }
                if let Some(input) = value["usage"]["input_tokens"].as_u64() {
                    self.usage.input = self.usage.input.max(input);
                }
                if let Some(read) = value["usage"]["cache_read_input_tokens"].as_u64() {
                    self.usage.cache_read = self.usage.cache_read.max(read);
                }
                if let Some(write) = value["usage"]["cache_creation_input_tokens"].as_u64() {
                    self.usage.cache_write = self.usage.cache_write.max(write);
                }
                if let Some(searches) = value["usage"]["server_tool_use"]["web_search_requests"].as_u64() {
                    self.usage.web_searches = self.usage.web_searches.max(searches);
                }
                if let Some(reason) = value["delta"]["stop_reason"].as_str() {
                    self.stop = Some(match reason {
                        "end_turn" | "stop_sequence" => Stop::EndTurn,
                        "tool_use" => Stop::ToolUse,
                        "max_tokens" | "model_context_window_exceeded" => Stop::MaxTokens,
                        "refusal" => Stop::Refusal(value["delta"]["stop_details"]["category"].as_str().map(str::to_string)),
                        other => Stop::Other(other.to_string()),
                    });
                }
                None
            }
            _ => None,
        }
    }

    fn openai(&mut self, value: &Value) -> Option<String> {
        if let Some(model) = value["model"].as_str() {
            self.model = Some(model.to_string());
        }
        if let Some(usage) = value.get("usage").filter(|u| u.is_object()) {
            self.usage = Usage { input: usage["prompt_tokens"].as_u64().unwrap_or(0), output: usage["completion_tokens"].as_u64().unwrap_or(0), ..Usage::default() };
        }
        let choice = &value["choices"][0];
        if let Some(calls) = choice["delta"]["tool_calls"].as_array() {
            for call in calls {
                let index = call["index"].as_u64().unwrap_or(0);
                let entry = self.openai_calls.entry(index).or_default();
                if let Some(id) = call["id"].as_str() {
                    entry.0 = id.to_string();
                }
                if let Some(name) = call["function"]["name"].as_str() {
                    entry.1.push_str(name);
                }
                if let Some(arguments) = call["function"]["arguments"].as_str() {
                    entry.2.push_str(arguments);
                }
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.stop = Some(match reason {
                "stop" => Stop::EndTurn,
                "tool_calls" | "function_call" => Stop::ToolUse,
                "length" => Stop::MaxTokens,
                "content_filter" => Stop::Refusal(Some("content_filter".into())),
                other => Stop::Other(other.to_string()),
            });
        }
        // A refusal in the model's own words comes in a field of its own.
        ["content", "refusal"].iter().find_map(|field| choice["delta"][field].as_str().filter(|t| !t.is_empty())).map(str::to_string)
    }

    /// The stream of OpenAI's newer address.
    fn openai_response(&mut self, value: &Value) -> Result<Option<String>, String> {
        let kind = value["type"].as_str().unwrap_or_default();
        let response = &value["response"];
        match kind {
            "error" => return Err(value["message"].as_str().unwrap_or("Die KI hat einen Fehler gemeldet.").to_string()),
            "response.failed" => return Err(response["error"]["message"].as_str().unwrap_or("Die KI hat einen Fehler gemeldet.").to_string()),
            "response.output_text.delta" | "response.refusal.delta" => return Ok(value["delta"].as_str().filter(|t| !t.is_empty()).map(str::to_string)),
            "response.output_item.done" => {
                self.openai_items.insert(value["output_index"].as_u64().unwrap_or(self.openai_items.len() as u64), value["item"].clone());
            }
            "response.completed" | "response.incomplete" => {
                let usage = &response["usage"];
                self.usage = Usage { input: usage["input_tokens"].as_u64().unwrap_or(0), output: usage["output_tokens"].as_u64().unwrap_or(0), ..Usage::default() };
                self.model = response["model"].as_str().map(str::to_string);
                self.stop = Some(match response["incomplete_details"]["reason"].as_str() {
                    None => Stop::EndTurn,
                    Some("max_output_tokens") => Stop::MaxTokens,
                    Some("content_filter") => Stop::Refusal(Some("content_filter".into())),
                    Some(other) => Stop::Other(other.to_string()),
                });
            }
            _ => {}
        }
        Ok(None)
    }

    fn gemini(&mut self, value: &Value) -> Result<Option<String>, String> {
        if let Some(reason) = value["promptFeedback"]["blockReason"].as_str() {
            return Err(format!("Gemini hat diese Bitte blockiert ({reason})"));
        }
        if let Some(model) = value["modelVersion"].as_str() {
            self.model = Some(model.to_string());
        }
        let usage = &value["usageMetadata"];
        if usage.is_object() {
            self.usage = Usage {
                input: usage["promptTokenCount"].as_u64().unwrap_or(0),
                output: usage["candidatesTokenCount"].as_u64().unwrap_or(0) + usage["thoughtsTokenCount"].as_u64().unwrap_or(0),
                ..Usage::default()
            };
        }
        let candidate = &value["candidates"][0];
        let mut shown = String::new();
        for part in candidate["content"]["parts"].as_array().into_iter().flatten() {
            // It often ends with an empty text, and doesn't take one back unless a signature is on it.
            if part["text"] != "" || part.get("thoughtSignature").is_some() {
                self.gemini_parts.push(part.clone());
            }
            if let Some(call) = part.get("functionCall") {
                // Gemini often sends no id; ours must stay unique across replies, because tool cards are found by id.
                static NEXT_CALL: AtomicU64 = AtomicU64::new(1);
                let id = call["id"].as_str().map(str::to_string).unwrap_or_else(|| format!("gemini-call-{}", NEXT_CALL.fetch_add(1, Ordering::Relaxed)));
                let input = call.get("args").cloned().unwrap_or_else(|| json!({}));
                self.gemini_calls.push(ToolCall { id, name: call["name"].as_str().unwrap_or_default().to_string(), input: Ok(input) });
            } else if part["thought"] != true {
                if let Some(text) = part["text"].as_str() {
                    shown.push_str(text);
                }
            }
        }
        if let Some(reason) = candidate["finishReason"].as_str() {
            self.stop = Some(match reason {
                "STOP" => Stop::EndTurn,
                "MAX_TOKENS" => Stop::MaxTokens,
                "SAFETY" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" | "RECITATION" => Stop::Refusal(Some(reason.to_lowercase())),
                other => Stop::Other(other.to_string()),
            });
        }
        Ok((!shown.is_empty()).then_some(shown))
    }

    pub fn finish(mut self) -> Turn {
        let (calls, native) = match self.provider {
            Provider::Anthropic => {
                // An input without its end is half a one, never one without arguments.
                self.invalid_inputs.append(&mut self.partial_json);
                // After a mid-reply fallback, drop what the declined attempt left
                // before the last `fallback` marker except its text (API rule).
                let fallback = self.blocks.iter().rposition(|b| b["type"] == "fallback").unwrap_or(0);
                let mut calls = Vec::new();
                let mut blocks = Vec::new();
                let mut left_out = false;
                for (index, mut block) in self.blocks.into_iter().enumerate() {
                    let declined = index < fallback && !matches!(block["type"].as_str(), Some("text" | "fallback"));
                    if block.is_null() || declined {
                        continue;
                    }
                    // The model writes a text of nothing but line breaks before a tool call now and
                    // then, and the API doesn't take it back; nor the thinking after it without it.
                    if block["type"] == "text" && !says_something(block["text"].as_str().unwrap_or_default()) {
                        left_out = true;
                        continue;
                    }
                    if left_out && is_thinking(&block) {
                        continue;
                    }
                    if block["type"] == "tool_use" {
                        calls.push(ToolCall {
                            id: block["id"].as_str().unwrap_or_default().to_string(),
                            name: block["name"].as_str().unwrap_or_default().to_string(),
                            input: self.invalid_inputs.remove(&index).map_or_else(|| Ok(block["input"].clone()), Err),
                        });
                    }
                    // Text blocks start with `citations: null`, which the API doesn't take back.
                    if block["citations"].is_null() {
                        if let Some(fields) = block.as_object_mut() {
                            fields.remove("citations");
                        }
                    }
                    blocks.push(block);
                }
                (calls, Some((Provider::Anthropic, Value::Array(blocks))))
            }
            Provider::Openai => {
                let mut native: Vec<Value> = self.openai_items.values().filter_map(openai_item_back).collect();
                // Thinking that nothing came of isn't taken back.
                while native.last().is_some_and(is_thinking) {
                    native.pop();
                }
                for item in self.openai_items.into_values().filter(|item| item["type"] == "function_call") {
                    let text = |field: &str| item[field].as_str().unwrap_or_default().to_string();
                    self.openai_calls.insert(self.openai_calls.len() as u64, (text("call_id"), text("name"), text("arguments")));
                }
                let calls = self
                    .openai_calls
                    .into_values()
                    .map(|(id, name, arguments)| ToolCall {
                        id,
                        name,
                        input: if arguments.trim().is_empty() {
                            Ok(json!({}))
                        } else {
                            serde_json::from_str::<Value>(&arguments).ok().filter(Value::is_object).ok_or(arguments)
                        },
                    })
                    .collect();
                (calls, (!native.is_empty()).then_some((Provider::Openai, Value::Array(native))))
            }
            Provider::Gemini => (self.gemini_calls, Some((Provider::Gemini, Value::Array(self.gemini_parts)))),
        };
        let stop = match self.stop {
            Some(Stop::EndTurn) | None if !calls.is_empty() => Stop::ToolUse,
            Some(stop) => stop,
            None => Stop::EndTurn,
        };
        Turn { text: self.text, calls, native, stop, usage: self.usage, model: self.model }
    }
}

// ---------------------------------------------------------------------------
// Prices
// ---------------------------------------------------------------------------

/// US dollars per million input / output / cache-read tokens, from
/// Anthropic's published prices (as of 2026-12-10; cache writes cost 1.25x
/// input). Other providers' prices change too often to hard-code, so NOVA
/// shows their token counts without a cost estimate.
const ANTHROPIC_PRICES: &[(&str, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.0, 40.0, 0.20),
    ("claude-fable-5-1", 10.0, 50.0, 0.25),
    ("claude-fable-5", 10.0, 50.0, 1.0),
    ("claude-opus-5-6", 4.0, 20.0, 0.20),
    ("claude-opus-5-5", 4.0, 20.0, 0.20),
    ("claude-opus-5", 5.0, 25.0, 0.50),
    ("claude-opus-4-8", 5.0, 25.0, 0.50),
    ("claude-opus-4-7", 5.0, 25.0, 0.50),
    ("claude-opus-4-6", 5.0, 25.0, 0.50),
    ("claude-sonnet-5-6", 2.0, 10.0, 0.10),
    ("claude-sonnet-5-5", 2.0, 10.0, 0.10),
    ("claude-sonnet-5", 2.0, 10.0, 0.20),
    ("claude-sonnet-4-6", 3.0, 15.0, 0.30),
    ("claude-haiku-5-5", 0.10, 0.50, 0.01),
    ("claude-haiku-4-5", 1.0, 5.0, 0.10),
];
/// Writing a prompt to the cache (5-minute lifetime) costs this much more than reading it fresh.
const CACHE_WRITE_FACTOR: f64 = 1.25;
/// One web search on Anthropic's side: $10 per 1,000, on top of the tokens.
const WEB_SEARCH_MICROS: f64 = 10_000.0;

/// Estimated cost in millionths of a US dollar, when NOVA knows the model's price.
pub fn estimate_cost_micros(provider: Provider, model: &str, usage: Usage) -> Option<i64> {
    if provider != Provider::Anthropic {
        return None;
    }
    // Exact id, or a dated snapshot of it (claude-haiku-4-5-20251001).
    let (_, mut input, mut output, mut read) = *ANTHROPIC_PRICES
        .iter()
        .find(|(id, ..)| model == *id || model.strip_prefix(id).is_some_and(|rest| rest.starts_with("-20")))?;
    if model.starts_with("claude-haiku-5-5") && usage.prompt() > 100_000 {
        // Long prompts on Haiku 5.5 are billed at a higher rate.
        (input, output, read) = (0.50, 2.50, 0.05);
    }
    // $ per million tokens = micro-dollars per token.
    let cost = usage.input as f64 * input + usage.cache_write as f64 * input * CACHE_WRITE_FACTOR + usage.cache_read as f64 * read + usage.output as f64 * output + usage.web_searches as f64 * WEB_SEARCH_MICROS;
    Some(cost.round() as i64)
}

/// When nobody picked one, also with the developer key: the fast one (Luca, 2026-12-17:
/// "erstmal soll es mit Haiku laufen"). Opus and Sonnet stay a choice in the settings.
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-haiku-5-5";

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(provider: Provider, events: &[&str]) -> (Vec<String>, Turn) {
        let mut acc = Accumulator::new(provider);
        let mut shown = Vec::new();
        for data in events {
            if let Some(text) = acc.push(&SseEvent { event: None, data: data.to_string() }).unwrap() {
                shown.push(text);
            }
        }
        (shown, acc.finish())
    }

    #[test]
    fn parses_anthropic_text_thinking_and_tool_use() {
        let (shown, turn) = feed(
            Provider::Anthropic,
            &[
                r#"{"type":"message_start","message":{"model":"claude-opus-5-5","usage":{"input_tokens":120,"cache_read_input_tokens":30}}}"#,
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig=="}}"#,
                r#"{"type":"content_block_stop","index":0}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Ich suche "}}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"danach."}}"#,
                r#"{"type":"content_block_stop","index":1}"#,
                r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"search_files","input":{}}}"#,
                r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"text\": \"le"}}"#,
                r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"go\"}"}}"#,
                r#"{"type":"content_block_stop","index":2}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":42}}"#,
                r#"{"type":"message_stop"}"#,
            ],
        );
        assert_eq!(shown, ["Ich suche ", "danach."]);
        assert_eq!(turn.text, "Ich suche danach.");
        assert_eq!(turn.stop, Stop::ToolUse);
        assert_eq!(turn.usage, Usage { input: 120, output: 42, cache_read: 30, ..Usage::default() });
        assert_eq!(turn.usage.prompt(), 150);
        assert_eq!(turn.calls, vec![ToolCall { id: "toolu_1".into(), name: "search_files".into(), input: Ok(json!({ "text": "lego" })) }]);
        let native = &turn.native.as_ref().unwrap().1;
        assert_eq!(native[0]["signature"], "sig==", "thinking blocks are kept for replay");
        assert_eq!(native[2]["input"], json!({ "text": "lego" }));
    }

    #[test]
    fn flags_invalid_tool_json_and_refusals() {
        let (_, turn) = feed(
            Provider::Anthropic,
            &[
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"open_file","input":{}}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"path\": \"C:\\x"}}"#,
                r#"{"type":"content_block_stop","index":0}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":5}}"#,
            ],
        );
        assert!(turn.calls[0].input.is_err());
        assert_eq!(turn.stop, Stop::MaxTokens);
        let (_, refused) = feed(
            Provider::Anthropic,
            &[r#"{"type":"message_delta","delta":{"stop_reason":"refusal","stop_details":{"category":"cyber"}},"usage":{"output_tokens":0}}"#],
        );
        assert_eq!(refused.stop, Stop::Refusal(Some("cyber".into())));
    }

    #[test]
    fn drops_declined_blocks_before_a_fallback_marker() {
        let (_, turn) = feed(
            Provider::Anthropic,
            &[
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":"Teil"}}"#,
                r#"{"type":"content_block_start","index":2,"content_block":{"type":"fallback","model":"claude-opus-4-8"}}"#,
                r#"{"type":"content_block_start","index":3,"content_block":{"type":"text","text":""}}"#,
                r#"{"type":"content_block_delta","index":3,"delta":{"type":"text_delta","text":" Rest"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}"#,
            ],
        );
        let types: Vec<&str> = turn.native.as_ref().unwrap().1.as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap()).collect();
        assert_eq!(types, ["text", "fallback", "text"]);
    }

    #[test]
    fn parses_openai_tool_calls_across_chunks() {
        let (shown, turn) = feed(
            Provider::Openai,
            &[
                r#"{"model":"gpt-x","choices":[{"delta":{"role":"assistant","content":"Okay. "}}]}"#,
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"open_app","arguments":"{\"na"}}]}}]}"#,
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"me\":\"Spotify\"}"}}]}}]}"#,
                r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                r#"{"choices":[],"usage":{"prompt_tokens":80,"completion_tokens":12}}"#,
                "[DONE]",
            ],
        );
        assert_eq!(shown, ["Okay. "]);
        assert_eq!(turn.stop, Stop::ToolUse);
        assert_eq!(turn.usage, Usage { input: 80, output: 12, ..Usage::default() });
        assert_eq!(turn.calls[0].input, Ok(json!({ "name": "Spotify" })));
        assert_eq!(turn.model.as_deref(), Some("gpt-x"));
    }

    #[test]
    fn a_call_can_be_followed_while_it_is_written() {
        let call = |index: u32, name: &str, arguments: &str| json!({ "choices": [{ "delta": { "tool_calls": [{ "index": index, "id": format!("call_{index}"), "function": { "name": name, "arguments": arguments } }] } }] }).to_string();
        let mut acc = Accumulator::new(Provider::Openai);
        let mut push = |data: String| {
            acc.push(&SseEvent { event: None, data }).unwrap();
            acc.writing("draw").map(str::to_string)
        };
        assert_eq!(push(json!({ "choices": [{ "delta": { "content": "Okay." } }] }).to_string()), None);
        assert_eq!(push(call(0, "draw", "{\"clear\": true, ")).as_deref(), Some("{\"clear\": true, "));
        assert_eq!(push(call(0, "", "\"shapes\": [")).as_deref(), Some("{\"clear\": true, \"shapes\": ["));
        // Only what comes first: something else has to happen before a second call.
        let mut acc = Accumulator::new(Provider::Openai);
        acc.push(&SseEvent { event: None, data: call(0, "open_app", "{}") }).unwrap();
        acc.push(&SseEvent { event: None, data: call(1, "draw", "{") }).unwrap();
        assert_eq!(acc.writing("draw"), None);
    }

    #[test]
    fn a_picture_says_which_tool_it_came_from() {
        let result = |name: &str| Part::ToolResult { id: name.into(), name: name.into(), content: "Done".into(), is_error: false, image: Some(("image/jpeg".into(), "AAAA".into())) };
        let body = Value::Array(openai_messages(&[Message::user(vec![result("look_at_screen"), result("draw")])]));
        let words: Vec<&str> = body[2]["content"].as_array().unwrap().iter().filter_map(|part| part["text"].as_str()).collect();
        assert_eq!(words, ["Picture returned by the look_at_screen tool:", "Picture returned by the draw tool:"]);
    }

    #[test]
    fn parses_gemini_function_calls_and_keeps_raw_parts() {
        let (shown, turn) = feed(
            Provider::Gemini,
            &[
                r#"{"candidates":[{"content":{"parts":[{"text":"Moment."}],"role":"model"}}]}"#,
                r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"search_files","args":{"text":"drucker"}},"thoughtSignature":"abc"}],"role":"model"},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":50,"candidatesTokenCount":7,"thoughtsTokenCount":3}}"#,
                r#"{"candidates":[{"content":{"parts":[{"text":""},{"text":"","thoughtSignature":"end"}],"role":"model"}}]}"#,
            ],
        );
        assert_eq!(turn.native.as_ref().unwrap().1.as_array().unwrap().len(), 3, "an empty text goes back only with a signature");
        assert_eq!(shown, ["Moment."]);
        assert_eq!(turn.stop, Stop::ToolUse, "a function call means tool use even with STOP");
        assert_eq!(turn.usage, Usage { input: 50, output: 10, ..Usage::default() });
        assert_eq!(turn.native.as_ref().unwrap().1[1]["thoughtSignature"], "abc");
    }

    fn sample_history() -> Vec<Message> {
        vec![
            Message::user(vec![Part::Image { media_type: "image/png".into(), data: "AAAA".into() }, Part::Text("Was siehst du?".into())]),
            Message {
                role: Role::Assistant,
                parts: vec![Part::Text("Ich schaue.".into()), Part::ToolCall { id: "c1".into(), name: "search_files".into(), input: json!({ "text": "x" }) }],
                native: None,
            },
            Message::user(vec![Part::ToolResult { id: "c1".into(), name: "search_files".into(), content: "2 files".into(), is_error: false, image: None }]),
        ]
    }

    #[test]
    fn builds_requests_for_every_provider_without_keys_in_urls() {
        let tools = [ToolSpec { name: "search_files", description: "Search", schema: json!({ "type": "object", "properties": {} }) }];
        let history = sample_history();
        for provider in Provider::ALL {
            let request = build(&Request { provider, key: "secret-key-1", model: "claude-opus-5-5", system: "Be NOVA", messages: &history, tools: &tools, effort: Effort::Low, web: true })
                .build()
                .unwrap();
            assert!(!request.url().as_str().contains("secret-key-1"));
            let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
            let text = body.to_string();
            assert!(text.contains("Be NOVA") && text.contains("search_files") && text.contains("AAAA"), "{provider:?}: {text}");
            match provider {
                Provider::Anthropic => {
                    assert_eq!(body["output_config"]["effort"], "low");
                    assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral", "tools and system prompt are cached");
                    assert_eq!(body["cache_control"]["type"], "ephemeral", "and the conversation so far");
                    assert_eq!(body["fallbacks"], "default");
                    assert_eq!(request.headers()["anthropic-beta"], ANTHROPIC_FALLBACK_BETA);
                    assert_eq!(body["tools"][0]["eager_input_streaming"], true);
                    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
                }
                Provider::Openai => {
                    assert_eq!(body["messages"][3]["role"], "tool");
                    assert_eq!(body["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"text\":\"x\"}");
                }
                Provider::Gemini => {
                    assert_eq!(body["contents"][1]["parts"][1]["functionCall"]["name"], "search_files");
                    assert_eq!(body["contents"][2]["parts"][0]["functionResponse"]["name"], "search_files");
                }
            }
        }
    }

    #[test]
    fn prewarm_marks_the_shared_prefix_and_asks_for_nothing() {
        let tools = [ToolSpec { name: "search_files", description: "Search", schema: json!({ "type": "object", "properties": {} }) }];
        let mut history = sample_history();
        history.push(Message { role: Role::Assistant, parts: vec![Part::Text("Zwei Dateien.".into())], native: None });
        let request = Request { provider: Provider::Anthropic, key: "k", model: "claude-haiku-5-5", system: "Be NOVA", messages: &history, tools: &tools, effort: Effort::Medium, web: true };
        let prewarm = build_prewarm(&request).unwrap().build().unwrap();
        let body: Value = serde_json::from_slice(prewarm.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body["max_tokens"], 0);
        assert!(body.get("stream").is_none() && body.get("cache_control").is_none() && body.get("fallbacks").is_none());
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages[messages.len() - 2]["content"][0]["cache_control"]["type"], "ephemeral", "the newest real message is marked");
        assert_eq!(messages.last().unwrap()["content"][0]["text"], ".");
        // The real request shares tools and system byte for byte.
        let real = build(&request).build().unwrap();
        let real: Value = serde_json::from_slice(real.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(real["tools"], body["tools"]);
        assert_eq!(real["system"], body["system"]);
        assert!(build_prewarm(&Request { provider: Provider::Openai, ..request }).is_none());
    }

    #[test]
    fn effort_changes_become_system_messages_for_anthropic_only() {
        let history = vec![
            Message::user(vec![Part::Text("a".into())]),
            Message { role: Role::Assistant, parts: vec![Part::Text("b".into())], native: None },
            Message { role: Role::Control, parts: vec![Part::Effort(Effort::Low)], native: None },
            Message::user(vec![Part::Text("c".into())]),
        ];
        let body_of = |provider| {
            let request = build(&Request { provider, key: "k", model: "claude-haiku-5-5", system: "s", messages: &history, tools: &[], effort: Effort::Medium, web: true }).build().unwrap();
            let beta = request.headers().get("anthropic-beta").map(|h| h.to_str().unwrap().to_string());
            (serde_json::from_slice::<Value>(request.body().unwrap().as_bytes().unwrap()).unwrap(), beta)
        };
        let (anthropic, beta) = body_of(Provider::Anthropic);
        assert_eq!(anthropic["messages"][2], json!({ "role": "system", "content": [], "output_config": { "effort": "low" } }));
        assert_eq!(beta.as_deref(), Some(ANTHROPIC_MESSAGE_EFFORT_BETA));
        assert_eq!(body_of(Provider::Openai).0["messages"].as_array().unwrap().len(), 4, "system prompt + 3 turns");
        assert_eq!(body_of(Provider::Gemini).0["contents"].as_array().unwrap().len(), 3);
        assert!(anthropic_supports_message_effort("claude-haiku-5-5") && !anthropic_supports_message_effort("claude-haiku-4-5"));
    }

    #[test]
    fn older_anthropic_models_get_no_effort_or_fallbacks() {
        let request = build(&Request { provider: Provider::Anthropic, key: "k", model: "claude-haiku-4-5", system: "s", messages: &[], tools: &[], effort: Effort::High, web: true })
            .build()
            .unwrap();
        let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(body.get("output_config").is_none() && body.get("fallbacks").is_none() && body.get("tools").is_none());
        assert!(request.headers().get("anthropic-beta").is_none());
    }

    #[test]
    fn keeps_web_searches_for_the_next_request() {
        let mut acc = Accumulator::new(Provider::Anthropic);
        for data in [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srv_1","name":"web_search","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"KFC\"}"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"web_search_tool_result","tool_use_id":"srv_1","content":[{"type":"web_search_result","url":"https://kfc.de","title":"KFC","encrypted_content":"abc"}]}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"text","text":"","citations":null}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Plain"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"content_block_start","index":3,"content_block":{"type":"text","text":"","citations":null}}"#,
            r#"{"type":"content_block_delta","index":3,"delta":{"type":"citations_delta","citation":{"type":"web_search_result_location","url":"https://kfc.de"}}}"#,
            r#"{"type":"content_block_delta","index":3,"delta":{"type":"text_delta","text":" cited"}}"#,
            r#"{"type":"content_block_stop","index":3}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9,"server_tool_use":{"web_search_requests":1}}}"#,
        ] {
            acc.push(&SseEvent { event: None, data: data.into() }).unwrap();
        }
        assert!(acc.take_web_search_started());
        assert!(!acc.take_web_search_started());
        let turn = acc.finish();
        assert_eq!(turn.text, "Plain cited");
        assert!(turn.calls.is_empty(), "the provider ran the search, not NOVA");
        assert_eq!(turn.stop, Stop::EndTurn);
        assert_eq!(turn.usage.web_searches, 1);
        let (_, native) = turn.native.unwrap();
        assert_eq!(native[0]["input"]["query"], "KFC");
        assert_eq!(native[1]["content"][0]["encrypted_content"], "abc");
        assert!(native[2].get("citations").is_none());
        assert_eq!(native[3]["citations"][0]["url"], "https://kfc.de");
    }

    #[test]
    fn offers_web_search_only_on_anthropic_models_that_have_it() {
        let tools = [ToolSpec { name: "t", description: "d", schema: json!({ "type": "object" }) }];
        let body = |model: &str| anthropic_body(&Request { provider: Provider::Anthropic, key: "k", model, system: "s", messages: &[], tools: &tools, effort: Effort::Medium, web: true });
        assert_eq!(body("claude-haiku-5-5")["tools"][1]["type"], "web_search_20250305");
        assert!(body("claude-3-haiku")["tools"].as_array().unwrap().len() == 1);
    }

    fn sent(provider: Provider, model: &str, messages: &[Message], tools: &[ToolSpec]) -> Value {
        let request = build(&Request { provider, key: "k", model, system: "s", messages, tools, effort: Effort::Medium, web: false }).build().unwrap();
        serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap()
    }

    #[test]
    fn a_picture_with_a_failed_result_goes_beside_it() {
        let result = |id: &str, is_error| Part::ToolResult { id: id.into(), name: "mouse".into(), content: "x".into(), is_error, image: Some(("image/jpeg".into(), id.into())) };
        let history = [Message::user(vec![result("a", true), result("b", false), Part::Text("weiter".into())])];
        let body = sent(Provider::Anthropic, "claude-haiku-5-5", &history, &[]);
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["content"], json!([{ "type": "text", "text": "x" }]), "only words, or everything is refused");
        assert_eq!(content[1]["content"][1]["type"], "image");
        assert_eq!((content[2]["type"].as_str(), content[2]["source"]["data"].as_str()), (Some("image"), Some("a")), "after all results");
        assert_eq!(content[3]["text"], "weiter");
    }

    #[test]
    fn nothing_empty_is_sent_to_anthropic() {
        let empty = Part::ToolResult { id: "t".into(), name: "read_clipboard".into(), content: "\n".into(), is_error: false, image: None };
        let history = [Message::user(vec![Part::Text(" ".into()), Part::Text("a".into())]), Message { role: Role::Assistant, parts: vec![Part::Text("\n\n".into())], native: None }, Message::user(vec![empty])];
        let body = sent(Provider::Anthropic, "claude-haiku-5-5", &history, &[]);
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0]["content"], json!([{ "type": "text", "text": "a" }]));
        assert_eq!(body["messages"][1]["content"][0]["content"][0]["text"], "(no output)");
    }

    #[test]
    fn a_text_of_line_breaks_before_a_tool_call_is_not_sent_back() {
        let (_, turn) = feed(
            Provider::Anthropic,
            &[
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":"one"}}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"\n\n"}}"#,
                r#"{"type":"content_block_stop","index":1}"#,
                r#"{"type":"content_block_start","index":2,"content_block":{"type":"thinking","thinking":"","signature":"two"}}"#,
                r#"{"type":"content_block_start","index":3,"content_block":{"type":"tool_use","id":"t","name":"open_app","input":{}}}"#,
                r#"{"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":"{\"name\":\"Paint\"}"}}"#,
                r#"{"type":"content_block_stop","index":3}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}"#,
            ],
        );
        assert_eq!(turn.calls[0].input, Ok(json!({ "name": "Paint" })));
        let native = turn.native.unwrap().1;
        assert_eq!(native.as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap()).collect::<Vec<_>>(), ["thinking", "tool_use"]);
        assert_eq!(native[0]["signature"], "one", "the second one was thought with that text before it");
    }

    #[test]
    fn half_an_answer_is_known_and_half_a_call_never_runs() {
        let half = [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"draw","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"shapes\":[{\"re"}}"#,
        ];
        let mut acc = Accumulator::new(Provider::Anthropic);
        for data in half {
            acc.push(&SseEvent { event: None, data: data.into() }).unwrap();
        }
        assert!(acc.broke_off().unwrap().contains("mittendrin aufgehört"));
        assert!(acc.finish().calls[0].input.is_err());
        let after = |provider, data: &str| {
            let mut acc = Accumulator::new(provider);
            acc.push(&SseEvent { event: None, data: data.into() }).unwrap();
            acc.broke_off()
        };
        assert_eq!(after(Provider::Anthropic, r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#), None);
        assert!(after(Provider::Openai, r#"{"choices":[{"delta":{"content":"Hal"}}]}"#).is_some());
        assert_eq!(after(Provider::Openai, r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#), None);
        assert_eq!(after(Provider::Gemini, r#"{"candidates":[{"content":{"parts":[{"text":"Hallo"}]}}]}"#), None, "its parts are whole");
        assert!(after(Provider::Gemini, r#"{"candidates":[{"content":{},"finishReason":"MALFORMED_FUNCTION_CALL"}]}"#).is_some());
    }

    #[test]
    fn a_broken_call_after_a_fallback_is_still_a_broken_one() {
        let (_, turn) = feed(
            Provider::Anthropic,
            &[
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"fallback"}}"#,
                r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t","name":"open_file","input":{}}}"#,
                r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\": "}}"#,
                r#"{"type":"content_block_stop","index":2}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}"#,
            ],
        );
        assert!(turn.calls[0].input.is_err());
    }

    #[test]
    fn a_picture_is_what_its_bytes_say_and_not_its_name() {
        assert_eq!(image_type(b"RIFF\x10\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(&[0xFF, 0xD8, 0xFF, 0xE0, 0]), Some("image/jpeg"));
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
        assert_eq!(image_type(b"GIF89a"), Some("image/gif"));
        assert_eq!(image_type(b"\0\0\0\x1cftypavif"), None);
        assert_eq!(image_type(b""), None);
    }

    #[test]
    fn thinking_is_forgotten_without_what_was_said_and_done() {
        let native = json!([{ "type": "thinking", "thinking": "", "signature": "s" }, { "type": "redacted_thinking", "data": "x" }, { "type": "text", "text": "Ja." }, { "type": "tool_use", "id": "t", "name": "mouse", "input": {} }]);
        let mut messages = vec![Message::user(vec![Part::Text("a".into())]), Message { role: Role::Assistant, parts: vec![], native: Some((Provider::Anthropic, native)) }];
        assert!(forget_thinking(&mut messages));
        assert_eq!(messages[1].native.as_ref().unwrap().1.as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap()).collect::<Vec<_>>(), ["text", "tool_use"]);
        assert!(!forget_thinking(&mut messages), "nothing left: asking again wouldn't help");
        assert!(refuses_thinking("messages.3.content.0: The block is bound to a different conversation"));
        assert!(!refuses_thinking("Overloaded"));
    }

    #[test]
    fn effort_messages_of_another_model_stay_behind() {
        let history = [Message { role: Role::Control, parts: vec![Part::Effort(Effort::Low)], native: None }, Message::user(vec![Part::Text("a".into())])];
        assert_eq!(sent(Provider::Anthropic, "claude-haiku-5-5", &history, &[])["messages"].as_array().unwrap().len(), 2);
        let request = build(&Request { provider: Provider::Anthropic, key: "k", model: "claude-haiku-4-5", system: "s", messages: &history, tools: &[], effort: Effort::Low, web: false }).build().unwrap();
        assert!(request.headers().get("anthropic-beta").is_none());
        assert_eq!(sent(Provider::Anthropic, "claude-haiku-4-5", &history, &[])["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn long_tool_descriptions_fit_openai_and_lose_nothing() {
        let tools = crate::agent::tools::definitions();
        let body = sent(Provider::Openai, "gpt-x", &[], &tools);
        let system = body["messages"][0]["content"].as_str().unwrap();
        for (tool, sent) in tools.iter().zip(body["tools"].as_array().unwrap()) {
            let description = sent["function"]["description"].as_str().unwrap();
            assert!(description.chars().count() <= OPENAI_DESCRIPTION, "{}", tool.name);
            let rest = tool.description.strip_prefix(description).unwrap().trim();
            assert!(system.contains(rest), "{}", tool.name);
        }
        assert!(system.contains("More about the tool draw: "));
        assert_eq!(sent(Provider::Anthropic, "claude-haiku-5-5", &[], &tools)["system"][0]["text"], "s");
    }

    #[test]
    fn an_openai_model_that_always_thinks_is_asked_at_the_newer_address() {
        let tools = [ToolSpec { name: "draw", description: "Draws.", schema: json!({ "type": "object", "properties": { "steps": { "type": "array" } } }) }];
        let model = "gpt-test-3";
        assert!(adapts(Provider::Openai, model, "Function tools with reasoning_effort are not supported for gpt-test-3 in /v1/chat/completions. To use function tools, use /v1/responses or set reasoning_effort to 'none'."));
        assert!(adapts(Provider::Openai, model, "Unsupported value: 'reasoning_effort' does not support 'none' with this model. Supported values are: 'low', 'medium', 'high', and 'xhigh'."));
        assert!(!adapts(Provider::Openai, model, "Unsupported value: 'reasoning_effort' does not support 'none'"), "nothing else to try");
        assert!(adapts(Provider::Openai, "gpt-test-4", "Function tools are not supported for gpt-test-4 in /v1/chat/completions. Use /v1/responses."));
        // What came before from another model goes along, a picture with the result it belongs to.
        let mut history = vec![
            Message::user(vec![Part::Text("Mal eine Katze".into())]),
            Message { role: Role::Assistant, parts: vec![Part::Text("Gern.".into()), Part::ToolCall { id: "toolu_1".into(), name: "draw".into(), input: json!({ "steps": [] }) }], native: Some((Provider::Anthropic, json!([{ "type": "thinking" }]))) },
            Message::user(vec![Part::ToolResult { id: "toolu_1".into(), name: "draw".into(), content: "Done.".into(), is_error: false, image: Some(("image/png".into(), "AAAA".into())) }, Part::Text("Weiter".into())]),
        ];
        let (shown, turn) = feed(
            Provider::Openai,
            &[
                r#"{"type":"response.created","response":{"id":"resp_1","model":"gpt-test-3","error":null}}"#,
                r#"{"type":"response.output_item.done","output_index":0,"item":{"id":"rs_1","type":"reasoning","summary":[],"encrypted_content":"geheim"}}"#,
                r#"{"type":"response.output_item.added","output_index":1,"item":{"id":"msg_1","type":"message","status":"in_progress","role":"assistant","content":[]}}"#,
                r#"{"type":"response.output_text.delta","item_id":"msg_1","output_index":1,"content_index":0,"delta":"Ich "}"#,
                r#"{"type":"response.output_text.delta","item_id":"msg_1","output_index":1,"content_index":0,"delta":"male."}"#,
                r#"{"type":"response.output_item.done","output_index":1,"item":{"id":"msg_1","type":"message","status":"completed","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Ich male.","annotations":[]}]}}"#,
                r#"{"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":2,"delta":"{\"steps\":"}"#,
                r#"{"type":"response.output_item.done","output_index":2,"item":{"id":"fc_1","type":"function_call","status":"completed","call_id":"call_1","name":"draw","arguments":"{\"steps\":[1]}"}}"#,
                r#"{"type":"response.output_item.done","output_index":3,"item":{"id":"rs_2","type":"reasoning","summary":[],"encrypted_content":"rest"}}"#,
                r#"{"type":"response.completed","response":{"model":"gpt-test-3-2026","status":"completed","incomplete_details":null,"usage":{"input_tokens":50,"output_tokens":9}}}"#,
            ],
        );
        assert_eq!(shown, ["Ich ", "male."]);
        assert_eq!((turn.stop.clone(), turn.usage.input, turn.usage.output, turn.model.as_deref()), (Stop::ToolUse, 50, 9, Some("gpt-test-3-2026")));
        assert_eq!(turn.calls, [ToolCall { id: "call_1".into(), name: "draw".into(), input: Ok(json!({ "steps": [1] })) }]);
        history.push(turn.message());
        history.push(Message::user(vec![Part::ToolResult { id: "call_1".into(), name: "draw".into(), content: "Done.".into(), is_error: false, image: None }]));
        let request = build(&Request { provider: Provider::Openai, key: "k", model, system: "Be NOVA", messages: &history, tools: &tools, effort: Effort::Low, web: true }).build().unwrap();
        assert_eq!(request.url().as_str(), "https://api.openai.com/v1/responses");
        let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!((&body["instructions"], &body["reasoning"], &body["store"], &body["stream"]), (&json!("Be NOVA"), &json!({ "effort": "low" }), &json!(false), &json!(true)));
        assert_eq!(body["tools"], json!([{ "type": "function", "name": "draw", "description": "Draws.", "parameters": tools[0].schema, "strict": false }]));
        assert_eq!(
            body["input"],
            json!([
                { "role": "user", "content": [{ "type": "input_text", "text": "Mal eine Katze" }] },
                { "role": "assistant", "content": "Gern." },
                { "type": "function_call", "call_id": "toolu_1", "name": "draw", "arguments": "{\"steps\":[]}" },
                { "type": "function_call_output", "call_id": "toolu_1", "output": [{ "type": "input_text", "text": "Done." }, { "type": "input_image", "image_url": "data:image/png;base64,AAAA" }] },
                { "role": "user", "content": [{ "type": "input_text", "text": "Weiter" }] },
                { "type": "reasoning", "summary": [], "encrypted_content": "geheim" },
                { "type": "message", "role": "assistant", "phase": "commentary", "content": [{ "type": "output_text", "text": "Ich male." }] },
                { "type": "function_call", "call_id": "call_1", "name": "draw", "arguments": "{\"steps\":[1]}" },
                { "type": "function_call_output", "call_id": "call_1", "output": "Done." },
            ])
        );
        assert!(refuses_thinking("The encrypted content for item rs_1 could not be verified."));
        assert!(forget_thinking(&mut history));
        assert_eq!(openai_items(&history).iter().filter(|item| item["type"] == "reasoning").count(), 0);
    }

    #[test]
    fn an_answer_from_the_newer_address_that_fails_or_stops_says_so() {
        let push = |data: &str| {
            let mut acc = Accumulator::new(Provider::Openai);
            let pushed = acc.push(&SseEvent { event: None, data: data.into() });
            (pushed, acc.broke_off().is_some(), acc.finish().stop)
        };
        assert_eq!(push(r#"{"type":"error","code":"rate_limit_exceeded","message":"Rate limit reached","param":null}"#).0, Err("Rate limit reached".into()));
        assert_eq!(push(r#"{"type":"response.failed","response":{"error":{"code":"server_error","message":"The server had an error"}}}"#).0, Err("The server had an error".into()));
        assert_eq!(push(r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#), (Ok(None), false, Stop::MaxTokens));
        assert_eq!(push(r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"content_filter"}}}"#).2, Stop::Refusal(Some("content_filter".into())));
        assert!(push(r#"{"type":"response.output_text.delta","delta":"Ich"}"#).1, "closed before its end");
    }

    #[test]
    fn only_models_that_know_it_are_told_to_think_less() {
        let body = |provider, model: &str, effort| {
            let request = build(&Request { provider, key: "k", model, system: "s", messages: &[], tools: &[], effort, web: false }).build().unwrap();
            serde_json::from_slice::<Value>(request.body().unwrap().as_bytes().unwrap()).unwrap()
        };
        let openai = |model, effort| body(Provider::Openai, model, effort).get("reasoning_effort").cloned();
        assert_eq!(openai("gpt-5.5", Effort::Low), Some(json!("low")));
        assert_eq!(openai("gpt-5.5", Effort::Medium), None, "as the model likes it");
        for model in ["gpt-4o", "gpt-4.1-mini", "gpt-5.1", "gpt-5.4"] {
            assert_eq!(openai(model, Effort::Low), None, "{model} doesn't think by itself");
        }
        let gemini = |model, effort| body(Provider::Gemini, model, effort)["generationConfig"]["thinkingConfig"]["thinkingLevel"].clone();
        for model in ["gemini-3.6-flash", "models/gemini-3.1-pro-preview", "gemini-4-carbon", "gemini-flash-latest"] {
            assert_eq!((gemini(model, Effort::Low), gemini(model, Effort::Medium)), (json!("LOW"), Value::Null), "{model}");
        }
        for model in ["gemini-2.5-flash", "gemini-2.5-pro", "gemini-3.5-flash-lite", "gemini-3.1-flash-image"] {
            assert_eq!(gemini(model, Effort::Low), Value::Null, "{model}");
        }
        assert!(adapts(Provider::Gemini, "gemini-3-test", "Thinking level LOW is not supported for this model."));
        assert!(!adapts(Provider::Gemini, "gemini-3-test", "Thinking level LOW is not supported for this model."));
        assert_eq!(gemini("gemini-3-test", Effort::Low), Value::Null);
    }

    #[test]
    fn an_openai_model_that_wants_no_thinking_with_tools_gets_none() {
        let tools = [ToolSpec { name: "t", description: "d", schema: json!({ "type": "object" }) }];
        let error = "Function tools with reasoning_effort are not supported for gpt-test-1 in /v1/chat/completions. To use function tools, use /v1/responses or set reasoning_effort to 'none'.";
        assert!(sent(Provider::Openai, "gpt-test-1", &[], &tools).get("reasoning_effort").is_none());
        assert!(!adapts(Provider::Openai, "gpt-test-1", "Overloaded"));
        assert!(adapts(Provider::Openai, "gpt-test-1", error));
        assert_eq!(sent(Provider::Openai, "gpt-test-1", &[], &tools)["reasoning_effort"], "none");
        assert!(adapts(Provider::Openai, "gpt-test-1", error) && !adapts(Provider::Openai, "gpt-test-1", error), "the newer address is left to try, then nothing");
        assert!(sent(Provider::Openai, "gpt-test-2", &[], &tools).get("reasoning_effort").is_none());
    }

    #[test]
    fn knows_when_an_account_has_the_web_search_switched_off() {
        // Not through `adapts`: it is remembered for the whole program, and other tests look for the search.
        assert!(web_search_is_off("Web search is not enabled for this organization."));
        assert!(web_search_is_off("tools.78: web_search_20250305 is not enabled"));
        assert!(!web_search_is_off("messages.3.content.1.web_search_tool_result.content: Field required"));
        assert!(!adapts(Provider::Anthropic, "claude-haiku-5-5", "Overloaded"));
    }

    #[test]
    fn a_gemini_that_takes_no_open_objects_gets_them_described_another_way() {
        let tools = [ToolSpec { name: "t", description: "d", schema: json!({ "type": "object", "properties": { "input": { "type": "object" } } }) }];
        let declared = || sent(Provider::Gemini, "gemini-x", &[], &tools)["tools"][0]["functionDeclarations"][0].clone();
        assert!(declared()["parameters"].is_object());
        let error = "* GenerateContentRequest.tools[0].function_declarations[60].parameters.properties[steps].items.properties: should be non-empty for OBJECT type";
        assert!(adapts(Provider::Gemini, "gemini-x", error) && !adapts(Provider::Gemini, "gemini-x", error));
        assert!(declared().get("parameters").is_none() && declared()["parametersJsonSchema"].is_object());
    }

    #[test]
    fn gemini_gets_its_own_call_ids_back_and_no_limit() {
        let result = |id: &str| Part::ToolResult { id: id.into(), name: "mouse".into(), content: "ok".into(), is_error: false, image: None };
        let native = json!([{ "functionCall": { "id": "its-own", "name": "mouse", "args": {} } }, { "functionCall": { "name": "mouse", "args": {} } }]);
        let history = [Message { role: Role::Assistant, parts: vec![], native: Some((Provider::Gemini, native)) }, Message::user(vec![result("its-own"), result("gemini-call-1")])];
        let body = sent(Provider::Gemini, "gemini-x", &history, &[]);
        assert_eq!(body["contents"][1]["parts"][0]["functionResponse"]["id"], "its-own");
        assert!(body["contents"][1]["parts"][1]["functionResponse"].get("id").is_none(), "NOVA's, it never saw that one");
        assert!(body.pointer("/generationConfig/maxOutputTokens").is_none());
    }

    #[test]
    fn openai_declining_in_its_own_words_is_not_silence() {
        let (shown, _) = feed(Provider::Openai, &[r#"{"choices":[{"delta":{"content":null,"refusal":"Dabei helfe ich nicht."}}]}"#, r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#]);
        assert_eq!(shown, ["Dabei helfe ich nicht."]);
    }

    #[test]
    fn the_newest_models_have_a_price_and_quick_answers() {
        let usage = Usage { input: 1_000_000, output: 100_000, ..Usage::default() };
        for (model, cost) in [("claude-fable-5-2", 12_000_000), ("claude-opus-5-6", 6_000_000), ("claude-sonnet-5-6", 3_000_000)] {
            assert_eq!(estimate_cost_micros(Provider::Anthropic, model, usage), Some(cost), "or the monthly limit never comes");
            assert!(anthropic_supports_message_effort(model) && anthropic_supports_fallbacks(model), "{model}");
        }
    }

    #[test]
    fn estimates_costs_only_for_known_prices() {
        let usage = Usage { input: 1_000_000, output: 100_000, ..Usage::default() };
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-opus-5-5", usage), Some(6_000_000));
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-opus-5", usage), Some(7_500_000));
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-haiku-4-5-20251001", usage), Some(1_500_000));
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-haiku-5-5", Usage { input: 200_000, ..Usage::default() }), Some(100_000));
        // Cached prompt tokens: reads at a tenth, writes at 1.25x.
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-haiku-5-5", Usage { web_searches: 2, ..Usage::default() }), Some(20_000));
        let cached = Usage { input: 100, output: 50, cache_read: 10_000, cache_write: 2_000, ..Usage::default() };
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-haiku-5-5", cached), Some((100.0 * 0.1 + 2_000.0 * 0.125 + 10_000.0 * 0.01 + 50.0 * 0.5_f64).round() as i64));
        assert_eq!(estimate_cost_micros(Provider::Anthropic, "claude-unknown", usage), None);
        assert_eq!(estimate_cost_micros(Provider::Openai, "gpt-x", usage), None);
    }
}
