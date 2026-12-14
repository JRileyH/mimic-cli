//! Requests to the server (https://mimic.unlaunched.dev/docs/api): JSON in and out, the key on
//! each one, and the server's problems turned into errors that say what to do.

use std::time::Duration;

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::VERSION;

/// Every route the command line uses, as the OpenAPI spec names it. The contract tests check each
/// one is in `tests/fixtures/openapi.json`, so a renamed route fails a test, not a person.
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/api"),
    ("GET", "/api/health"),
    ("GET", "/api/records"),
    ("GET", "/api/records/{record_id}"),
    ("PUT", "/api/records/{record_id}"),
    ("DELETE", "/api/records/{record_id}"),
    ("POST", "/api/check"),
    ("POST", "/api/renders"),
    ("GET", "/api/artifacts/{key}/{name}"),
    ("POST", "/api/previews"),
    ("PUT", "/api/previews/{preview_id}"),
    ("POST", "/api/flows/{flow}"),
];

/// What's left alone in a path segment: ids and slugs pass through as they are.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// One part of a path, percent-encoded.
pub fn segment(text: &str) -> String {
    utf8_percent_encode(text, SEGMENT).to_string()
}

pub struct Client {
    host: String,
    key: Option<String>,
    agent: ureq::Agent,
}

/// An answer: its status, its ETag, and its body as sent.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub etag: Option<String>,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Result<Value> {
        if self.body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&self.body).map_err(|_| {
            Error::msg(format!(
                "the server's answer ({}) wasn't JSON: is the host right? (mimic config)",
                self.status
            ))
        })
    }

    pub fn parse<T: DeserializeOwned>(&self) -> Result<T> {
        parse(self.json()?)
    }

    pub fn is_json(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|kind| kind.contains("json"))
    }
}

/// A JSON value as one of the API's types.
pub fn parse<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| {
        Error::msg(format!(
            "the server answered in a way this mimic doesn't understand ({error}): update mimic"
        ))
    })
}

impl Client {
    pub fn new(host: &str, key: Option<String>, timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .user_agent(format!("mimic-cli/{VERSION}"))
            .build();
        Client {
            host: host.trim_end_matches('/').to_string(),
            key,
            agent: ureq::Agent::new_with_config(config),
        }
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else {
            format!("{}{}", self.host, path)
        }
    }

    /// One request, whatever its answer. `body` is its bytes and their media type.
    pub fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<(Vec<u8>, &str)>,
        headers: &[(String, String)],
    ) -> Result<Reply> {
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(self.url(path));
        request = request.header("Accept", "application/json");
        if let Some(key) = &self.key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        if let Some((_, media_type)) = &body {
            if !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            {
                request = request.header("Content-Type", *media_type);
            }
        }
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let unreachable = |error: &dyn std::fmt::Display| {
            Error::msg(format!("can't reach the server at {}: {error}", self.host))
        };
        let sent = match body {
            Some((bytes, _)) => {
                let request = request.body(bytes).map_err(|error| unreachable(&error))?;
                self.agent.run(request)
            }
            None => {
                let request = request.body(()).map_err(|error| unreachable(&error))?;
                self.agent.run(request)
            }
        };
        let mut response = sent.map_err(|error| unreachable(&error))?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let etag = header("etag");
        let content_type = header("content-type");
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(u64::MAX)
            .read_to_vec()
            .map_err(|error| unreachable(&error))?;
        Ok(Reply {
            status,
            etag,
            content_type,
            body,
        })
    }

    /// One request. A status of 400 or more is an error, unless it's in `ok`.
    pub fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        headers: &[(String, String)],
        ok: &[u16],
    ) -> Result<Reply> {
        let body = body.map(|value| (serde_json::to_vec(value).expect("JSON"), "application/json"));
        let reply = self.send(method, path, body, headers)?;
        if reply.status >= 400 && !ok.contains(&reply.status) {
            return Err(problem_error(&reply, &self.host));
        }
        Ok(reply)
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.call("GET", path, None, &[], &[])?.parse()
    }

    pub fn get_json(&self, path: &str) -> Result<Value> {
        self.call("GET", path, None, &[], &[])?.json()
    }

    pub fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T> {
        self.call("POST", path, Some(body), &[], &[])?.parse()
    }
}

/// The texts of a body's problems: `{"problems": [{"text": ...}]}`, or FastAPI's own
/// `{"detail": [{"loc": [...], "msg": ...}]}` for a body that doesn't fit the spec at all.
pub fn problems_of(body: &Value) -> Vec<String> {
    if let Some(problems) = body.get("problems").and_then(Value::as_array) {
        return problems
            .iter()
            .filter_map(|problem| match problem {
                Value::String(text) => Some(text.clone()),
                other => other
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            })
            .collect();
    }
    match body.get("detail") {
        Some(Value::String(text)) => vec![text.clone()],
        Some(Value::Array(details)) => details
            .iter()
            .map(|detail| {
                let message = detail
                    .get("msg")
                    .and_then(Value::as_str)
                    .unwrap_or("not valid");
                let place: Vec<String> = detail
                    .get("loc")
                    .and_then(Value::as_array)
                    .map(|parts| {
                        parts
                            .iter()
                            .filter(|part| part.as_str() != Some("body"))
                            .map(|part| match part {
                                Value::String(text) => text.clone(),
                                other => other.to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if place.is_empty() {
                    message.to_string()
                } else {
                    format!("{}: {message}", place.join("."))
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The first problem's text, or something to say in its place.
pub fn first_problem(body: &Value) -> String {
    problems_of(body)
        .into_iter()
        .next()
        .unwrap_or_else(|| "the server turned that down".into())
}

/// The error a reply with a status of 400 or more stands for.
pub fn problem_error(reply: &Reply, host: &str) -> Error {
    let body = reply.json().unwrap_or(Value::Null);
    let problems = problems_of(&body);
    let message = match reply.status {
        401 => format!(
            "the server at {host} turned the key down (none, or a mistyped, revoked or expired one): \
             make one at {host}/account and run `mimic auth`"
        ),
        403 => problems.first().cloned().unwrap_or_else(|| {
            format!(
                "this key is Read only: storing, deleting and the wizards need a Read & write key \
                 (make one at {host}/account, then `mimic auth`)"
            )
        }),
        404 if problems.is_empty() => "not found".to_string(),
        status => match problems.as_slice() {
            [one] => one.clone(),
            _ => format!("the server said {status}"),
        },
    };
    let problems = if reply.status == 401 {
        Vec::new()
    } else {
        problems
    };
    Error::Api {
        status: reply.status,
        message,
        problems,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn problems_in_either_shape() {
        let ours =
            json!({"problems": [{"text": "a", "label": null, "field": null}, {"text": "b"}]});
        assert_eq!(problems_of(&ours), ["a", "b"]);
        let fastapi = json!({"detail": [{"loc": ["body", "inputs", 0, "ref"], "msg": "Field required", "type": "missing"}]});
        assert_eq!(problems_of(&fastapi), ["inputs.0.ref: Field required"]);
        assert_eq!(problems_of(&json!({"detail": "Not Found"})), ["Not Found"]);
        assert!(problems_of(&json!({})).is_empty());
    }

    #[test]
    fn segments_keep_ids_as_they_are() {
        assert_eq!(segment("monster-lizard_folk.v2"), "monster-lizard_folk.v2");
        assert_eq!(segment("a b/c"), "a%20b%2Fc");
    }
}
