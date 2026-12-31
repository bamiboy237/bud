use std::{
    env,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use reqwest::{Client, Method, Response, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
pub struct Api {
    client: Client,
    base: Url,
    token: String,
    scope: String,
}

impl Api {
    #[cfg(test)]
    pub(crate) fn approval_fixture(loopback: std::net::SocketAddr) -> Self {
        assert!(loopback.ip().is_loopback());
        Self {
            base: Url::parse(&format!("http://{loopback}/")).unwrap(),
            client: Client::builder().no_proxy().build().unwrap(),
            token: "test-only".to_owned(),
            scope: "test-scope".to_owned(),
        }
    }

    pub async fn connect() -> Result<(Self, Value, Option<Child>)> {
        let (url, token, server) = match env::var("BUD_URL") {
            Ok(url) => (
                url,
                env::var("BUD_TOKEN")
                    .or_else(|_| env::var("OWNER_TOKEN"))
                    .map_err(|_| "Set BUD_TOKEN to connect to this Bud server.".to_owned())?,
                None,
            ),
            Err(_) => {
                let (url, token, child) = local_server().await?;
                (url, token, Some(child))
            }
        };
        let mut base = Url::parse(&url).map_err(|_| "Invalid BUD_URL.".to_owned())?;
        let loopback = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(base.scheme() == "https" || base.scheme() == "http" && loopback)
            || base.port() == Some(8420)
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err("Use an HTTPS or loopback Bud URL on an isolated port.".into());
        }
        let path = format!("{}/", base.path().trim_end_matches('/'));
        base.set_path(&path);
        let mut builder = Client::builder();
        if loopback {
            builder = builder.no_proxy();
        }
        let client = builder
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .build()
            .map_err(|_| "Could not initialize the HTTP client.".to_owned())?;
        let mut api = Self {
            client,
            base,
            token,
            scope: String::new(),
        };
        let runtime: Value = api.get("runtime").await?;
        api.scope = runtime["scope"]
            .as_str()
            .filter(|scope| !scope.is_empty())
            .ok_or("The Bud server did not return an account scope.")?
            .to_owned();
        Ok((api, runtime, server))
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("HTTP base URL")
            .pop_if_empty()
            .extend(path.split('/'));
        let request = self.client.request(method, url).bearer_auth(&self.token);
        if self.scope.is_empty() {
            request
        } else {
            request.header("x-bud-scope", &self.scope)
        }
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.send(Method::GET, path, None).await
    }

    pub async fn optional_doc(&self, path: &str) -> Result<Value> {
        let response = self
            .request(Method::GET, path)
            .timeout(Duration::from_secs(30))
            .send()
            .await;
        if matches!(&response, Ok(response) if response.status() == reqwest::StatusCode::NOT_FOUND)
        {
            return Ok(Value::Null);
        }
        decode(response).await
    }

    pub async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<T> {
        let mut request = self.request(method, path).timeout(Duration::from_secs(30));
        let removing = path == "onboarding/keys"
            && body
                .as_ref()
                .and_then(|value| value.get("keys"))
                .and_then(Value::as_object)
                .is_some_and(|keys| !keys.is_empty() && keys.values().all(Value::is_null));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await;
        if path == "tool-sources"
            && let Ok(ref response) = response
            && response.status().is_client_error()
        {
            return Err("Couldn’t verify this tool source. Check its URL and access token.".into());
        }
        let key_edit = path == "onboarding/keys";
        let app_link = path.starts_with("connections/") && path.ends_with("/connect");
        if key_edit || app_link {
            let response = match response {
                Ok(response) => response,
                Err(error) => return decode(Err(error)).await,
            };
            match response.status() {
                reqwest::StatusCode::UNPROCESSABLE_ENTITY => {
                    let detail = response.json::<Value>().await.ok();
                    let code = detail
                        .as_ref()
                        .and_then(|doc| doc["detail"]["code"].as_str());
                    return Err(composio_message(code)
                        .unwrap_or(if removing {
                            "Bud couldn’t remove this key. Try again."
                        } else if key_edit {
                            "Bud couldn’t verify this key. Check it and try again."
                        } else {
                            "Bud couldn’t start this connection. Check the Composio key."
                        })
                        .into());
                }
                reqwest::StatusCode::SERVICE_UNAVAILABLE if key_edit => {
                    return Err(if removing {
                        "Bud couldn’t remove this key right now. Try again shortly."
                    } else {
                        "Bud couldn’t check this key right now. Try again shortly."
                    }
                    .into());
                }
                _ => return decode(Ok(response)).await,
            }
        }
        decode(response).await
    }

    pub async fn upload(&self, session: &str, id: &str, name: &str, bytes: Vec<u8>) -> Result<()> {
        let response = self
            .request(Method::PUT, &format!("sessions/{session}/attachments/{id}"))
            .query(&[("name", name)])
            .timeout(Duration::from_secs(60))
            .body(bytes)
            .send()
            .await;
        checked(response).await?;
        Ok(())
    }

    pub async fn events(&self, session: &str, cursor: u64) -> Result<Response> {
        let request = self
            .request(Method::GET, &format!("sessions/{session}/events"))
            .header("Accept", "text/event-stream")
            .header("Last-Event-ID", cursor);
        let response = tokio::time::timeout(Duration::from_secs(15), request.send())
            .await
            .map_err(|_| "The conversation stream did not open in time.")?;
        checked(response).await
    }
}

// Only show fixed local strings, never upstream response bodies or arbitrary server text.
fn composio_message(code: Option<&str>) -> Option<&'static str> {
    Some(match code? {
        "composio_key_missing" => "Add a Composio project API key under Integration keys first.",
        "composio_project_key" => "Use a project API key from Composio’s Project Settings.",
        "composio_accounts_read" => {
            "Allow Connected Accounts read access for this Composio key. Check its IP allowlist too."
        }
        "composio_permissions" => {
            "Check this Composio project key’s permissions and IP allowlist. Sign-in needs Session Management write access."
        }
        _ => return None,
    })
}

async fn decode<T: DeserializeOwned>(response: reqwest::Result<Response>) -> Result<T> {
    checked(response)
        .await?
        .json()
        .await
        .map_err(|_| "Bud couldn’t read the response.".to_owned())
}

async fn checked(response: reqwest::Result<Response>) -> Result<Response> {
    let response = response.map_err(|error| {
        if error.is_timeout() {
            "Bud did not respond in time.".to_owned()
        } else {
            "Could not reach the Bud server.".to_owned()
        }
    })?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    Err(match status.as_u16() {
        401 => "Bud could not confirm your sign-in.",
        403 => "You don’t have access to this action.",
        404 => "This item is no longer available.",
        409 => "This item changed. Refresh before trying again.",
        422 => "Bud couldn’t use these details. Check them and try again.",
        429 => "Bud is busy. Try again shortly.",
        _ => "Bud couldn’t complete the request.",
    }
    .to_owned())
}

fn bundled_runtime() -> Option<(PathBuf, PathBuf)> {
    let executable = env::current_exe().ok()?;
    let contents = executable.parent()?.parent()?;
    let runtime = contents.join("Resources").join("runtime");
    if !runtime.join("src/bud/core/server.py").is_file() {
        return None;
    }
    let python = [
        "python/bin/python3.14",
        "python/bin/python3",
        "python/bin/python",
    ]
    .into_iter()
    .map(|relative| runtime.join(relative))
    .find(|candidate| candidate.is_file())?;
    Some((runtime, python))
}

async fn local_server() -> Result<(String, String, Child)> {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("desktop-rune lives inside Bud");
    let bundled = bundled_runtime();
    let root = env::var_os("BUD_SOURCE_ROOT")
        .map(PathBuf::from)
        .filter(|path| path.join("src/bud/core/server.py").is_file())
        .or_else(|| bundled.as_ref().map(|(root, _)| root.clone()))
        .unwrap_or_else(|| checkout.to_path_buf());
    let project_python = root.join(".venv/bin/python");
    let python = env::var_os("BUD_PYTHON")
        .or_else(|| {
            bundled.as_ref().and_then(|(bundled_root, python)| {
                (bundled_root == &root).then(|| python.as_os_str().to_os_string())
            })
        })
        .or_else(|| {
            project_python
                .is_file()
                .then(|| project_python.into_os_string())
        })
        .unwrap_or_else(|| "python3".into());
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let mut command = Command::new(python);
    command
        .arg("-c")
        .arg(include_str!("local_server.py"))
        .current_dir(env::temp_dir())
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .env(
            "BUD_RUNE_DEV",
            env::var_os("BUD_RUNE_DEV").unwrap_or_default(),
        )
        .env("PYTHONPATH", root.join("src"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("OWNER_TOKEN", &token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(false);
    if let Some(home) = env::var_os("HOME").filter(|home| !home.is_empty()) {
        command.env("HOME", home);
    }
    let mut child = command.spawn().map_err(|_| {
        "Could not start local Bud. Set BUD_PYTHON to Bud’s Python environment.".to_owned()
    })?;
    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let port = tokio::time::timeout(Duration::from_secs(45), async {
        while let Some(line) = lines.next_line().await.ok().flatten() {
            if let Some(port) = line.strip_prefix("BUD_PORT=")
                && let Ok(port) = port.parse::<u16>()
            {
                return Ok(port);
            }
            if line == "BUD_ERROR=already_running" {
                return Err("Local Bud is already running.".to_owned());
            }
        }
        Err("Local Bud did not start. Check your Bud installation and try again.".to_owned())
    })
    .await
    .unwrap_or_else(|_| {
        Err("Local Bud did not start. Check your Bud installation and try again.".to_owned())
    })?;
    Ok((format!("http://127.0.0.1:{port}"), token, child))
}

#[derive(Deserialize)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    pub data: Value,
    pub seq: u64,
    pub live: bool,
}

#[derive(Default)]
pub struct Sse {
    bytes: Vec<u8>,
    data: Vec<u8>,
}

impl Sse {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Event>> {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() + self.data.len() > 8 * 1024 * 1024 {
            return Err("Bud sent an oversized event.".into());
        }
        let mut events = Vec::new();
        let mut consumed = 0;
        for line in self.bytes.split_inclusive(|b| *b == b'\n') {
            let Some(line_content) = line.strip_suffix(b"\n") else {
                break;
            };
            consumed += line.len();
            let line = line_content.strip_suffix(b"\r").unwrap_or(line_content);
            if let Some(data) = line.strip_prefix(b"data:") {
                self.data
                    .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
                self.data.push(b'\n');
            } else if line.is_empty() && !self.data.is_empty() {
                events.push(serde_json::from_slice(&self.data).map_err(|_| "Invalid Bud event.")?);
                self.data.clear();
            }
        }
        self.bytes.drain(..consumed);
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_preserves_fragmented_utf8_and_distinguishes_live_events() {
        let mut parser = Sse::default();
        let wire = ": keep-alive\r\n\r\ndata: {\"seq\":4,\"type\":\"text.delta\",\r\ndata: \"data\":{\"text\":\"café\"},\"live\":true}\r\n\r\nid: 5\ndata: {\"seq\":5,\"type\":\"run.completed\",\"data\":{},\"live\":false}\n\n";
        let events: Vec<_> = wire
            .bytes()
            .flat_map(|b| parser.push(&[b]).unwrap())
            .collect();
        assert_eq!(events.len(), 2);
        assert!(events[0].live);
        assert_eq!(events[0].data["text"], "café");
        assert!(!events[1].live);
        assert_eq!(events[1].seq, 5);
    }
}
