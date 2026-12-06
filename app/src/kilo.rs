//! Kilo AI Gateway. The window never sees these URLs or the token.
//!
//! Base URL matches https://kilo.ai/docs/gateway — OpenAI-compatible `/api/v1`.

use std::sync::Arc;
use std::time::Duration;

use core_domain::{ChangeKind, DomainError};
use gui_app::{CommitSuggester, CommitSuggestion, ModelList, ModelLister, ProviderExchange, SuggestionRequest};

const MODELS_URL: &str = "https://ai-gateway.kilo.ai/api/v1/models";
const COMPLETIONS_URL: &str = "https://ai-gateway.kilo.ai/api/v1/chat/completions";
/// The reply's token budget. A model that thinks first spends its reasoning from this too:
/// 120, then 400, left z-ai/glm-5.4 cut off mid-message or with no message at all. A model that
/// does not think stops at the end of the message, so the headroom costs it nothing.
const MAX_TOKENS: u32 = 4_000;
/// A subject longer than this is clipped; the body is kept as written.
const SUBJECT_LIMIT: usize = 72;
const SYSTEM_PROMPT: &str = "You write git commit messages. Reply with the message only: a subject line of at most 72 characters, \
in the style of the repository's recent subjects given below (their prefixes, case and tense). Then, only if the change needs \
explaining, a blank line and a body wrapped at 72 characters that says what changed and why. No markdown, no quotes, no preamble, \
no sign-off.";
/// Free / auto models can be slow on a cold route; 45s was timing out as WSAETIMEDOUT.
const HTTP_TIMEOUT: Duration = Duration::from_secs(90);

pub fn lister() -> ModelLister {
    Arc::new(|token| list_models(&token))
}

pub fn suggester() -> CommitSuggester {
    Arc::new(|token, model, request| suggest(&token, &model, &request))
}

fn list_models(token: &str) -> ModelList {
    match get(MODELS_URL, token) {
        Ok(body) => ModelList {
            ids: parse_model_ids(&body),
            exchange: reply("GET", MODELS_URL, 200, &body, token),
        },
        Err(failure) => ModelList {
            ids: Err(failure.error),
            exchange: reply("GET", MODELS_URL, failure.status, &failure.detail, token),
        },
    }
}

fn suggest(token: &str, model: &str, request: &SuggestionRequest) -> CommitSuggestion {
    let model = model.trim();
    if model.is_empty() {
        return CommitSuggestion {
            message: Err(DomainError::Unknown(
                "Choose a model under Settings.".to_string(),
            )),
            note: None,
            exchange: ProviderExchange::kilo("Choose a model under Settings."),
        };
    }
    match post(COMPLETIONS_URL, token, completion_request(model, request)) {
        Ok(body) => {
            let parsed = parse_commit_message(&body);
            let note = matches!(&parsed, Ok(reply) if reply.cut).then(|| CUT_OFF_NOTE.to_string());
            CommitSuggestion {
                message: parsed.map(|reply| reply.message),
                note,
                exchange: reply("POST", COMPLETIONS_URL, 200, &body, token),
            }
        }
        Err(failure) => CommitSuggestion {
            message: Err(failure.error),
            note: None,
            exchange: reply(
                "POST",
                COMPLETIONS_URL,
                failure.status,
                &failure.detail,
                token,
            ),
        },
    }
}

/// The chat completion body sent to the gateway for `request`.
pub(crate) fn completion_request(model: &str, request: &SuggestionRequest) -> serde_json::Value {
    let (system, user) = prompt(request);
    serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "max_tokens": MAX_TOKENS,
        "stream": false,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ]
    })
}

/// The system and user messages for `request`: the branch, the recent subjects to copy the
/// style of, every file with its kind and counts, then the capped diff.
pub(crate) fn prompt(request: &SuggestionRequest) -> (String, String) {
    let mut user = String::new();
    if request.amending {
        user.push_str("This message replaces the last commit's: describe the last commit and the staged changes together.\n\n");
    }
    if let Some(branch) = &request.branch {
        user.push_str(&format!("Branch: {branch}\n\n"));
    }
    if !request.recent_subjects.is_empty() {
        user.push_str("Recent subjects, newest first:\n");
        for subject in &request.recent_subjects {
            user.push_str(subject);
            user.push('\n');
        }
        user.push('\n');
    }
    user.push_str("Files:\n");
    for file in &request.files {
        let counts = match (file.lines, file.binary) {
            (_, true) => "binary".to_string(),
            (Some((added, removed)), false) => format!("+{added} \u{2212}{removed}"),
            (None, false) => "not counted".to_string(),
        };
        user.push_str(&format!("{} {} ({counts})\n", kind_letter(file.kind), file.path));
    }
    if request.more_files > 0 {
        user.push_str(&format!("\u{2026} and {} more files\n", request.more_files));
    }
    user.push_str("\nDiff:\n");
    user.push_str(&request.diff);
    (SYSTEM_PROMPT.to_string(), user)
}

fn kind_letter(kind: ChangeKind) -> char {
    match kind {
        ChangeKind::Added => 'A',
        ChangeKind::Modified => 'M',
        ChangeKind::Deleted => 'D',
        ChangeKind::Renamed => 'R',
        ChangeKind::Conflicted => 'C',
        ChangeKind::Untracked => 'U',
    }
}

struct HttpFailure {
    status: u16,
    detail: String,
    error: DomainError,
}

fn reply(method: &str, url: &str, status: u16, body: &str, token: &str) -> ProviderExchange {
    let body = redact(&clip(body, 4_000), token);
    ProviderExchange::kilo(format!("{method} {url}\nstatus {status}\n{body}"))
}

fn get(url: &str, token: &str) -> Result<String, HttpFailure> {
    let response = authorize(agent().get(url), token)
        .call()
        .map_err(|error| http_failure(error, token))?;
    response.into_string().map_err(|error| HttpFailure {
        status: 0,
        detail: error.to_string(),
        error: DomainError::Unknown(error.to_string()),
    })
}

fn post(url: &str, token: &str, payload: serde_json::Value) -> Result<String, HttpFailure> {
    let response = authorize(agent().post(url), token)
        .send_json(payload)
        .map_err(|error| http_failure(error, token))?;
    response.into_string().map_err(|error| HttpFailure {
        status: 0,
        detail: error.to_string(),
        error: DomainError::Unknown(error.to_string()),
    })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(HTTP_TIMEOUT)
        .user_agent("GitCthulhu/0.1")
        .build()
}

fn authorize(request: ureq::Request, token: &str) -> ureq::Request {
    let token = token.trim();
    if token.is_empty() {
        request
    } else {
        request.set("Authorization", &format!("Bearer {token}"))
    }
}

fn http_failure(error: ureq::Error, token: &str) -> HttpFailure {
    match error {
        ureq::Error::Status(code, response) => {
            let body = redact(&response.into_string().unwrap_or_default(), token);
            let message = api_message(&body).unwrap_or_else(|| format!("Kilo returned {code}."));
            let error = if code == 401 {
                DomainError::AuthenticationFailed
            } else {
                DomainError::Unknown(clip(&message, 300))
            };
            HttpFailure {
                status: code,
                detail: body,
                error,
            }
        }
        ureq::Error::Transport(error) => {
            let detail = redact(&error.to_string(), token);
            let message = transport_hint(&detail);
            HttpFailure {
                status: 0,
                error: DomainError::Unknown(message),
                detail,
            }
        }
    }
}

/// Turn opaque WSAETIMEDOUT / DNS failures into an actionable Settings hint.
fn transport_hint(detail: &str) -> String {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("timed out")
        || lower.contains("10060")
        || lower.contains("failed to respond")
        || lower.contains("network error")
    {
        return format!(
            "Could not reach the Kilo gateway (timed out). Check your network or proxy, then retry. Details: {detail}"
        );
    }
    if lower.contains("dns") || lower.contains("name resolution") || lower.contains("no such host")
    {
        return format!(
            "Could not resolve ai-gateway.kilo.ai. Check DNS or VPN. Details: {detail}"
        );
    }
    format!("Kilo gateway network error: {detail}")
}

fn redact(text: &str, token: &str) -> String {
    let token = token.trim();
    if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, "[token]")
    }
}

pub(crate) fn parse_model_ids(body: &str) -> Result<Vec<String>, DomainError> {
    let parsed: serde_json::Value =
        serde_json::from_str(body).map_err(|error| DomainError::Unknown(error.to_string()))?;
    let rows = parsed
        .get("data")
        .and_then(|value| value.as_array())
        .ok_or_else(|| DomainError::Unknown("Kilo returned no model list.".to_string()))?;
    let mut ids = Vec::new();
    for row in rows {
        if let Some(id) = row.get("id").and_then(|value| value.as_str()) {
            let id = id.trim();
            if !id.is_empty() && !ids.iter().any(|existing: &String| existing == id) {
                ids.push(id.to_string());
            }
        }
    }
    if ids.is_empty() {
        Err(DomainError::Unknown(
            "Kilo returned no model list.".to_string(),
        ))
    } else {
        Ok(ids)
    }
}

/// What a completion yielded: the message, and whether the reply was cut off by the token limit
/// (so the message is the subject alone, its unfinished body dropped).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reply {
    pub message: String,
    pub cut: bool,
}

/// The error when the token limit cut the reply before its subject line ended.
const CUT_IN_SUBJECT: &str =
    "Kilo's reply was cut off before the subject was finished. Try again, or choose another model under Settings.";

/// Said in the status bar when a cut-off reply kept only its subject.
const CUT_OFF_NOTE: &str = "Kilo's reply was cut off: kept the subject, dropped the unfinished body.";

/// The whole message from a completion: a subject (clipped to [`SUBJECT_LIMIT`], quotes and
/// list marks stripped), then the body as written. One surrounding code fence is dropped. An
/// empty reply, or one that is only the model's reasoning or a refusal, is an error. A reply cut
/// off by the token limit keeps its subject if that line was finished, and is an error if not:
/// an unfinished message is never shown as if it were whole.
pub(crate) fn parse_commit_message(body: &str) -> Result<Reply, DomainError> {
    let parsed: serde_json::Value =
        serde_json::from_str(body).map_err(|error| DomainError::Unknown(error.to_string()))?;
    if let Some(message) = gateway_error_message(&parsed) {
        return Err(DomainError::Unknown(clip(&message, 300)));
    }
    let content = extract_assistant_text(&parsed);
    if content.is_none() {
        if let Some(refusal) = parsed.pointer("/choices/0/message/refusal").and_then(value_as_text) {
            return Err(DomainError::Unknown(clip(&format!("Kilo declined: {refusal}"), 300)));
        }
    }
    let content = content.ok_or_else(|| {
        let reason = parsed
            .pointer("/choices/0/finish_reason")
            .and_then(|value| value.as_str())
            .unwrap_or("unknown");
        DomainError::Unknown(format!(
            "Kilo returned no commit message (finish_reason={reason}). Try another model under Settings."
        ))
    })?;
    let cut = parsed.pointer("/choices/0/finish_reason").and_then(|value| value.as_str()) == Some("length");
    if cut {
        // An opening fence may be all the model wrote before the subject.
        let start = content.trim_start();
        let start = if start.starts_with("```") { start.split_once('\n').map_or("", |(_, rest)| rest) } else { start };
        let Some((first, _)) = start.split_once('\n') else {
            return Err(DomainError::Unknown(CUT_IN_SUBJECT.to_string()));
        };
        let subject = clean_subject(first);
        if subject.is_empty() {
            return Err(DomainError::Unknown(CUT_IN_SUBJECT.to_string()));
        }
        return Ok(Reply { message: clip(subject, SUBJECT_LIMIT), cut: true });
    }
    let text = unfence(content.trim());
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let subject = clean_subject(first);
    if subject.is_empty() {
        return Err(DomainError::Unknown(
            "Kilo returned an empty commit message. Try another model under Settings.".to_string(),
        ));
    }
    let body = rest.trim_end();
    let subject = clip(subject, SUBJECT_LIMIT);
    let message = if body.trim().is_empty() { subject } else { format!("{subject}\n{body}") };
    Ok(Reply { message, cut: false })
}

/// A subject line without the quotes, backticks and list marks models wrap it in.
fn clean_subject(line: &str) -> &str {
    let subject = line.trim().trim_matches(|ch| ch == '"' || ch == '\'' || ch == '`');
    subject.trim().trim_start_matches(['*', '-', '#']).trim()
}

/// `text` without one code fence round all of it (```` ``` ```` or ```` ```text ````).
fn unfence(text: &str) -> &str {
    let Some(inner) = text.strip_prefix("```").and_then(|rest| rest.strip_suffix("```")) else {
        return text;
    };
    // The opening fence's line may carry a language name.
    inner.split_once('\n').map_or(inner, |(_, body)| body).trim()
}

fn gateway_error_message(parsed: &serde_json::Value) -> Option<String> {
    if let Some(message) = parsed
        .pointer("/error/message")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        return Some(message.to_string());
    }
    // Some gateway failures are a flat `{ "error": "...", "message": "..." }`.
    if let Some(message) = parsed
        .get("message")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        if parsed.get("error").is_some() || parsed.get("error_type").is_some() {
            return Some(message.to_string());
        }
    }
    if let Some(error) = parsed
        .get("error")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        return Some(error.to_string());
    }
    None
}

/// OpenAI-compatible content may be a string or an array of text parts.
fn extract_assistant_text(parsed: &serde_json::Value) -> Option<String> {
    let message = parsed.pointer("/choices/0/message")?;
    if let Some(text) = message.get("content").and_then(value_as_text) {
        return Some(text);
    }
    // A fallback some gateway models use. Never `reasoning`: that is the model thinking, and
    // taking it gave subjects like "We need to write a subject for this diff".
    if let Some(text) = message.get("text").and_then(value_as_text) {
        return Some(text);
    }
    parsed
        .pointer("/choices/0/text")
        .and_then(value_as_text)
}

fn value_as_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        }
        serde_json::Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part
                    .get("text")
                    .and_then(|value| value.as_str())
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(text);
                    continue;
                }
                if part.get("type").and_then(|value| value.as_str()) == Some("text") {
                    if let Some(text) = part
                        .get("text")
                        .and_then(|value| value.as_str())
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                    {
                        if !out.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(text);
                    }
                }
            }
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

fn api_message(body: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(body).ok()?;
    parsed
        .pointer("/error/message")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(max).collect();
    clipped.push('…');
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{AppSettings, ChangeKind};
    use gui_app::{SuggestionFile, SuggestionRequest};

    #[test]
    fn model_ids_come_from_the_data_array() {
        let body = r#"{"data":[{"id":"kilo-auto/free","name":"Free"},{"id":" "},{"id":"kilo-auto/free"}]}"#;
        assert_eq!(
            parse_model_ids(body).expect("models"),
            vec![AppSettings::DEFAULT_AGENT_MODEL.to_string()]
        );
    }

    fn request() -> SuggestionRequest {
        SuggestionRequest {
            files: vec![
                SuggestionFile { path: "src/x.rs".into(), kind: ChangeKind::Modified, lines: Some((3, 1)), binary: false },
                SuggestionFile { path: "logo.png".into(), kind: ChangeKind::Added, lines: None, binary: true },
                SuggestionFile { path: "dump.log".into(), kind: ChangeKind::Untracked, lines: None, binary: false },
            ],
            more_files: 2,
            diff: "# src/x.rs\n@@ -1 +1 @@\n+new\n".into(),
            recent_subjects: vec!["feat(gui): one".into(), "fix(app): two".into()],
            branch: Some("main".into()),
            amending: false,
        }
    }

    fn completion(content: &str) -> String {
        serde_json::json!({ "choices": [{ "message": { "content": content } }] }).to_string()
    }

    #[test]
    fn the_prompt_carries_the_branch_subjects_files_and_diff() {
        let (system, user) = prompt(&request());
        assert!(system.contains("72") && system.contains("blank line"), "{system}");
        assert!(user.contains("Branch: main"), "{user}");
        assert!(user.lines().any(|line| line == "feat(gui): one"));
        assert!(user.lines().any(|line| line == "fix(app): two"));
        assert!(user.contains("M src/x.rs (+3 \u{2212}1)"), "{user}");
        assert!(user.contains("A logo.png (binary)"), "{user}");
        assert!(user.contains("U dump.log (not counted)"), "{user}");
        assert!(user.contains("\u{2026} and 2 more files"), "{user}");
        assert!(user.contains("# src/x.rs\n@@ -1 +1 @@\n+new"), "{user}");
        assert!(!user.contains("replaces"), "not amending");

        let (_, amend) = prompt(&SuggestionRequest { amending: true, ..request() });
        assert!(amend.contains("replaces the last commit"), "{amend}");
    }

    #[test]
    fn the_reply_budget_leaves_room_for_a_model_that_thinks_first() {
        // A thinking model's reasoning counts against max_tokens: 400 left z-ai/glm-5.4 cut off
        // mid-body on one file and with nothing at all on an amend.
        let payload = completion_request("z-ai/glm-5.4", &request());
        assert_eq!(payload["max_tokens"], 4_000);
        assert_eq!(payload["model"], "z-ai/glm-5.4");
        assert_eq!(payload["messages"][0]["role"], "system");
        assert_eq!(payload["messages"][1]["role"], "user");
    }

    fn cut_off(content: &str) -> String {
        serde_json::json!({ "choices": [{ "message": { "content": content }, "finish_reason": "length" }] }).to_string()
    }

    #[test]
    fn a_cut_off_reply_keeps_the_subject_and_drops_the_unfinished_body() {
        let reply = parse_commit_message(&cut_off("chore(vam): remove VAM web host\n\nDrop the project; it does not belong"))
            .expect("the subject is whole");
        assert_eq!(reply.message, "chore(vam): remove VAM web host");
        assert!(reply.cut);
    }

    #[test]
    fn a_reply_cut_inside_the_subject_is_an_error() {
        let error = parse_commit_message(&cut_off("chore(vam): remove VA")).expect_err("no whole subject");
        assert!(matches!(&error, DomainError::Unknown(text) if text.contains("cut off")), "{error:?}");
    }

    #[test]
    fn a_finished_reply_is_not_marked_cut() {
        assert!(!parse_commit_message(&completion("Add x\n\nWhy.")).expect("message").cut);
    }

    #[test]
    fn a_reply_with_a_body_is_kept_whole() {
        let message = parse_commit_message(&completion("Add x\n\nWhy it matters.")).expect("message").message;
        assert_eq!(message, "Add x\n\nWhy it matters.");
    }

    #[test]
    fn only_the_subject_is_clipped() {
        let body = format!("Body stays {}.", "b".repeat(90));
        let message = parse_commit_message(&completion(&format!("{}\n\n{body}", "s".repeat(80)))).expect("message").message;
        let (first, rest) = message.split_once('\n').expect("a body");
        assert_eq!(first, format!("{}\u{2026}", "s".repeat(72)));
        assert_eq!(rest, format!("\n{body}"));
    }

    #[test]
    fn a_fenced_reply_is_unwrapped() {
        let message = parse_commit_message(&completion("```\n\"Add x\"\n\nBody\n```")).expect("message").message;
        assert_eq!(message, "Add x\n\nBody");
    }

    #[test]
    fn a_reasoning_only_reply_is_an_error() {
        let body = r#"{"choices":[{"message":{"content":"","reasoning":"We need to"},"finish_reason":"length"}]}"#;
        let error = parse_commit_message(body).expect_err("no message");
        assert!(matches!(&error, DomainError::Unknown(text) if text.contains("finish_reason=length")), "{error:?}");
    }

    #[test]
    fn a_refusal_is_an_error() {
        let body = r#"{"choices":[{"message":{"content":null,"refusal":"I can't help with that."}}]}"#;
        let error = parse_commit_message(body).expect_err("declined");
        assert!(matches!(&error, DomainError::Unknown(text) if text.contains("I can't help with that.")), "{error:?}");
    }

    #[test]
    fn a_completion_drops_quotes_round_the_subject() {
        let body = r#"{"choices":[{"message":{"content":"\"Record the open folder.\"\nmore"}}]}"#;
        assert_eq!(
            parse_commit_message(body).expect("message").message,
            "Record the open folder.\nmore"
        );
    }

    #[test]
    fn a_completion_accepts_array_content_parts() {
        let body = r#"{"choices":[{"message":{"content":[{"type":"text","text":"Update the packages"}]}}]}"#;
        assert_eq!(
            parse_commit_message(body).expect("subject").message,
            "Update the packages"
        );
    }

    #[test]
    fn a_flat_gateway_error_is_surfaced() {
        let body = r#"{"error":"The upstream provider was unable to process the request","error_type":"upstream_error","message":"The upstream provider was unable to process the request"}"#;
        let error = parse_commit_message(body).expect_err("error");
        assert!(matches!(
            error,
            DomainError::Unknown(message) if message.contains("upstream provider")
        ));
    }

    #[test]
    fn the_token_is_not_left_in_a_reply() {
        let exchange = reply(
            "POST",
            COMPLETIONS_URL,
            401,
            "rejected secret-token",
            "secret-token",
        );
        assert!(!exchange.text.contains("secret-token"));
        assert!(exchange.text.contains("[token]"));
        assert_eq!(exchange.source, "Kilo");
    }

    #[test]
    fn an_error_body_is_the_message() {
        let body = r#"{"error":{"message":"Rate limit exceeded"}}"#;
        let error = parse_commit_message(body).expect_err("error");
        assert_eq!(
            error,
            DomainError::Unknown("Rate limit exceeded".to_string())
        );
    }

    #[test]
    fn transport_timeout_gets_a_clear_hint() {
        let hint = transport_hint("Network Error: ... 10060 ... failed to respond");
        assert!(hint.contains("timed out"));
        assert!(hint.contains("proxy"));
    }

    #[test]
    fn gateway_urls_use_the_documented_host() {
        assert!(MODELS_URL.starts_with("https://ai-gateway.kilo.ai/api/v1/"));
        assert!(COMPLETIONS_URL.starts_with("https://ai-gateway.kilo.ai/api/v1/"));
    }
}
