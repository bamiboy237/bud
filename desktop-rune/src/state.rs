use std::{collections::HashMap, time::Duration};

use reqwest::Method;
use rune::{AppHandle, TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::{Api, Event, Result, Sse};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    Chat,
    Routines,
    Settings,
    Browser,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Appearance,
    Integrations,
    Memory,
    Computers,
}

impl Tab {
    pub fn resource(self) -> &'static str {
        match self {
            Self::General => "models",
            Self::Appearance => "settings",
            Self::Integrations => "connections",
            Self::Memory => "memory",
            Self::Computers => "computers",
        }
    }
}

#[derive(Default, Deserialize)]
pub struct Snapshot {
    pub last_seq: u64,
    pub run_active: bool,
    pub queue_paused: bool,
    pub transcript: Vec<Turn>,
    pub pending_approvals: Vec<Value>,
    #[serde(default)]
    pub pending_setup: Vec<Value>,
    pub queued_messages: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Turn {
    pub role: String,
    pub text: String,
    pub seq: Option<u64>,
}

#[derive(Default)]
pub struct State {
    pub page: Page,
    pub tab: Tab,
    pub session: String,
    pub snapshot: Snapshot,
    pub stream: Vec<(String, String)>,
    pub starting: bool,
    pub needs_onboarding: bool,
    pub onboarding_open: bool,
    pub error: Option<String>,
    pub stream_error: Option<String>,
    pub busy: bool,
    pub sending: bool,
    pub draft: TextEdit,
    pub retry_message: Option<(String, String)>,
    pub fields: HashMap<String, TextEdit>,
    pub choices: HashMap<String, Vec<String>>,
    pub routine_triggers: HashMap<String, String>,
    pub form_open: bool,
    pub model_open: bool,
    pub docs: HashMap<&'static str, Value>,
    api: Option<Api>,
    handle: Option<AppHandle<State>>,
}

impl State {
    pub fn with_handle(handle: AppHandle<Self>) -> Self {
        Self {
            handle: Some(handle),
            ..Self::default()
        }
    }

    pub fn doc(&self, path: &'static str) -> &Value {
        self.docs.get(path).unwrap_or(&Value::Null)
    }

    pub fn clear_fields(&mut self, keys: &[&str]) {
        for key in keys {
            self.fields.remove(*key);
        }
    }

    pub fn field(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", |edit| edit.text.trim())
    }

    pub fn connect(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.starting || self.api.is_some() {
            return;
        }
        self.starting = true;
        self.error = None;
        tokio::spawn(async move {
            if let Err(error) = bootstrap(handle.clone()).await {
                handle.update(move |s, _| {
                    s.starting = false;
                    s.error = Some(error);
                });
            }
        });
    }

    pub fn navigate(&mut self, page: Page) {
        self.page = page;
        self.error = None;
        match page {
            Page::Home => self.load("home"),
            Page::Routines => self.load("routines"),
            Page::Settings => self.load(self.tab.resource()),
            _ => {}
        }
    }

    pub fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.error = None;
        self.load(tab.resource());
    }

    pub fn load(&self, path: &'static str) {
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        tokio::spawn(async move {
            let result = api.get(path).await;
            handle.update(move |s, _| match result {
                Ok(doc) => s.store(path, doc),
                Err(error) => s.error = Some(error),
            });
        });
    }

    fn store(&mut self, path: &'static str, doc: Value) {
        if path == "onboarding" {
            let needs = doc["needs_onboarding"]
                .as_bool()
                .unwrap_or(self.needs_onboarding);
            if self.needs_onboarding && !needs {
                self.onboarding_open = false;
            }
            self.needs_onboarding = needs;
        }
        if path == "browser/view" && !browser_active(&doc) && self.page == Page::Browser {
            self.page = Page::Home;
        }
        self.docs.insert(path, doc);
    }

    pub fn send_message(&mut self) {
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        let text = self.draft.text.trim().to_owned();
        if self.sending || self.session.is_empty() || text.is_empty() || self.needs_onboarding {
            return;
        }
        let id = self
            .retry_message
            .as_ref()
            .filter(|(draft, _)| draft == &text)
            .map_or_else(|| Uuid::new_v4().simple().to_string(), |(_, id)| id.clone());
        self.retry_message = Some((text.clone(), id.clone()));
        self.sending = true;
        self.error = None;
        let path = format!("sessions/{}/messages", self.session);
        let original = self.draft.text.clone();
        tokio::spawn(async move {
            let result = api.send::<Value>(Method::POST, &path, Some(json!({
                "text": text, "message_id": id, "origin": {"channel": "desktop", "client_id": "bud-rune"}
            }))).await;
            handle.update(move |s, _| {
                s.sending = false;
                match result {
                    Ok(_) => {
                        if s.draft.text == original {
                            s.draft = TextEdit::default();
                        }
                        s.retry_message = None;
                        s.page = Page::Chat;
                    }
                    Err(error) => s.error = Some(error),
                }
            });
        });
    }

    pub fn mutate(
        &mut self,
        method: Method,
        path: impl Into<String>,
        body: Option<Value>,
        refresh: Option<&'static str>,
        done: impl FnOnce(&mut Self, Value, &mut Tx) + Send + 'static,
    ) {
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let path = path.into();
        tokio::spawn(async move {
            let returns_resource = method == Method::PATCH || refresh == Some("onboarding");
            let result = api.send::<Value>(method, &path, body).await;
            let updated = if let (Ok(doc), Some(resource)) = (&result, refresh) {
                if returns_resource {
                    Some((resource, Ok(doc.clone())))
                } else {
                    Some((resource, api.get(resource).await))
                }
            } else {
                None
            };
            handle.update(move |s, tx| {
                s.busy = false;
                match result {
                    Ok(doc) => {
                        if let Some((resource, result)) = updated {
                            match result {
                                Ok(doc) => s.store(resource, doc),
                                Err(error) => s.error = Some(error),
                            }
                        }
                        done(s, doc, tx);
                    }
                    Err(error) => s.error = Some(error),
                }
            });
        });
    }

    pub fn session_action(&mut self, suffix: &str, body: Option<Value>) {
        self.mutate(
            Method::POST,
            format!("sessions/{}/{suffix}", self.session),
            body,
            None,
            |_, _, _| {},
        );
    }

    fn apply_event(&mut self, event: Event, snapshot: Option<Snapshot>) {
        let field = |key| event.data[key].as_str().unwrap_or("");
        match event.kind.as_str() {
            "text.reset" => {
                let prefix = format!("{}:", field("request"));
                self.stream.retain(|(block, _)| !block.starts_with(&prefix));
            }
            "text.delta" => {
                let block = field("block");
                if let Some((_, text)) = self.stream.iter_mut().find(|(key, _)| key == block) {
                    text.push_str(field("text"));
                } else {
                    self.stream
                        .push((block.to_owned(), field("text").to_owned()));
                }
            }
            "user.message" | "run.completed" | "run.failed" | "run.waiting" | "run.cancelled" => {
                self.stream.clear();
                if matches!(event.kind.as_str(), "run.failed" | "run.cancelled")
                    && let Some(reason) = event.data["reason"]
                        .as_str()
                        .or(event.data["error"].as_str())
                {
                    self.error = Some(reason.to_owned());
                }
            }
            _ => {}
        }
        if let Some(snapshot) = snapshot {
            let pending = &snapshot.pending_approvals;
            let keep_answer = |key: &str| match key
                .strip_prefix("answer-")
                .and_then(|key| key.rsplit_once('-'))
            {
                Some((id, _)) => pending.iter().any(|card| string(card, "approval_id") == id),
                None => true,
            };
            self.choices.retain(|key, _| keep_answer(key));
            self.fields.retain(|key, _| keep_answer(key));
            self.snapshot = snapshot;
        }
    }
}

async fn bootstrap(handle: AppHandle<State>) -> Result<()> {
    let (api, needs_onboarding, _server) = Api::connect().await?;
    let primary: Value = api.send(Method::POST, "sessions/primary", None).await?;
    let session = primary["session_id"]
        .as_str()
        .ok_or("Bud did not return a conversation ID.")?
        .to_owned();
    let path = format!("sessions/{session}");
    let (snapshot, home, settings) = tokio::join!(
        api.get::<Snapshot>(&path),
        api.get("home"),
        api.get("settings")
    );
    let snapshot = snapshot?;
    let cursor = snapshot.last_seq;
    let session_id = session.clone();
    let client = api.clone();
    handle.update(move |s, _| {
        s.api = Some(client);
        s.session = session_id;
        s.snapshot = snapshot;
        s.starting = false;
        s.needs_onboarding = needs_onboarding;
        for (resource, result) in [("home", home), ("settings", settings)] {
            match result {
                Ok(doc) => s.store(resource, doc),
                Err(error) => s.error = Some(error),
            }
        }
    });
    tokio::join!(
        follow(api.clone(), session, cursor, handle.clone()),
        refresh(api, handle),
    );
    Ok(())
}

async fn refresh(api: Api, handle: AppHandle<State>) {
    let mut tick = tokio::time::interval(Duration::from_secs(3));
    let mut rounds = 0;
    loop {
        tick.tick().await;
        let (browser, onboarding) = tokio::join!(api.get("browser/view"), api.get("onboarding"));
        handle.update_if(move |s, _| {
            let mut changed = false;
            for (path, result) in [
                ("browser/view", Ok(browser.unwrap_or(Value::Null))),
                ("onboarding", onboarding),
            ] {
                if let Ok(doc) = result
                    && !(path == "onboarding" && s.busy)
                    && s.doc(path) != &doc
                {
                    s.store(path, doc);
                    changed = true;
                }
            }
            changed
        });
        if rounds % 5 == 0
            && let Ok(home) = api.get("home").await
        {
            handle.update_if(move |s, _| {
                if s.doc("home") == &home {
                    return false;
                }
                s.store("home", home);
                true
            });
        }
        rounds += 1;
    }
}

async fn follow(api: Api, session: String, mut cursor: u64, handle: AppHandle<State>) {
    let path = format!("sessions/{session}");
    loop {
        let result = async {
            let mut response = api.events(&session, cursor).await?;
            handle.update(|s, _| {
                s.stream_error = None;
            });
            let mut parser = Sse::default();
            loop {
                let chunk = tokio::time::timeout(Duration::from_secs(45), response.chunk())
                    .await
                    .map_err(|_| "The conversation stream timed out.")?
                    .map_err(|_| "The conversation stream disconnected.")?
                    .ok_or("The conversation stream closed.")?;
                for event in parser.push(&chunk)? {
                    if !event.live && event.seq <= cursor {
                        continue;
                    }
                    let snapshot = if event.live || !event_changes_snapshot(&event.kind) {
                        None
                    } else {
                        Some(api.get::<Snapshot>(&path).await?)
                    };
                    if !event.live {
                        cursor = event.seq;
                    }
                    let routine_changed = event.kind.starts_with("routine.");
                    handle.update(move |s, _| {
                        s.apply_event(event, snapshot);
                        if routine_changed && s.page == Page::Routines {
                            s.load("routines");
                        }
                    });
                }
            }
        }
        .await;
        let Err::<(), _>(error) = result else { break };
        handle.update(move |s, _| {
            s.stream.clear();
            s.stream_error = Some(error);
        });
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn event_changes_snapshot(kind: &str) -> bool {
    kind == "user.message"
        || kind.starts_with("message.")
        || kind.starts_with("queue.")
        || kind.starts_with("approval.")
        || kind.starts_with("question.")
        || kind.starts_with("run.")
        || kind.starts_with("capability.")
}

pub fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

pub fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn browser_active(value: &Value) -> bool {
    value["private"] == true || (value["connected"] == true && !items(&value["tabs"]).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_reset_replaces_only_its_request_and_terminal_event_clears_draft() {
        let mut state = State::default();
        let event = |kind: &str, data| Event {
            kind: kind.to_owned(),
            data,
            seq: 1,
            live: true,
        };
        for block in ["old:1", "retry:1", "retry:2"] {
            state.apply_event(
                event("text.delta", json!({"block": block, "text": "first"})),
                None,
            );
        }
        state.apply_event(event("text.reset", json!({"request": "retry"})), None);
        assert_eq!(state.stream, [("old:1".into(), "first".into())]);
        state.apply_event(
            event("run.completed", Value::Null),
            Some(Snapshot::default()),
        );
        assert!(state.stream.is_empty());
    }
}
