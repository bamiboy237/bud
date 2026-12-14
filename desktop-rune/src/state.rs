use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Duration,
};

use reqwest::Method;
use rune::{AppHandle, TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::api::{Api, Event, Result, Sse};

type SessionDraft = (TextEdit, Option<(String, String)>);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    Chat,
    Routines,
    Settings,
    Browser,
    Gallery,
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
    #[serde(default)]
    pub status: String,
    pub transcript: Vec<Turn>,
    pub pending_approvals: Vec<Value>,
    #[serde(default)]
    pub pending_setup: Vec<Value>,
    #[serde(default)]
    pub surfaces: Vec<Value>,
    #[serde(default)]
    pub tasks: Vec<Value>,
    #[serde(default)]
    pub background_items: Vec<Value>,
    pub queued_messages: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Turn {
    pub role: String,
    pub text: String,
    pub seq: Option<u64>,
    #[serde(default)]
    pub approval_receipts: Vec<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModelMenu {
    Settings,
    Composer,
}

impl ModelMenu {
    pub fn key(self) -> &'static str {
        match self {
            Self::Settings => "default-model",
            Self::Composer => "composer-model",
        }
    }
}

pub struct Activity {
    pub seq: u64,
    pub id: String,
    pub title: String,
    pub args: Value,
    pub result: Option<(String, String)>,
}

#[derive(Default)]
pub struct State {
    pub page: Page,
    pub tab: Tab,
    pub session: String,
    pub primary_session: String,
    pub activities: Vec<Activity>,
    pub disclosed: HashSet<u64>,
    pub copied_block: Option<String>,
    pub palette: Option<(TextEdit, usize)>,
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
    pub flags: HashSet<String>,
    pub routine_triggers: HashMap<String, String>,
    pub form_open: bool,
    pub model_menu: Option<ModelMenu>,
    pub sidebar_collapsed: bool,
    pub home_selected: Option<String>,
    pub snoozed: HashSet<String>,
    pub show_snoozed: bool,
    pub dismissed: HashSet<String>,
    pub last_dismissed: Option<String>,
    ui_state_path: Option<PathBuf>,
    session_models: HashMap<String, String>,
    drafts: HashMap<String, SessionDraft>,
    follower: Option<JoinHandle<()>>,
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

    pub fn save_ui_state(&self) {
        let Some(path) = &self.ui_state_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let payload = json!({
            "snoozed": self.snoozed.iter().collect::<Vec<_>>(),
            "dismissed": self.dismissed.iter().collect::<Vec<_>>(),
            "home_selected": self.home_selected,
        });
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            let _ = std::fs::write(path, bytes);
        }
    }

    pub fn load_ui_state(&mut self, path: PathBuf) {
        self.ui_state_path = Some(path.clone());
        let Ok(raw) = std::fs::read(&path) else {
            return;
        };
        let Ok(doc) = serde_json::from_slice::<Value>(&raw) else {
            return;
        };
        for item in items(&doc["snoozed"]) {
            if let Some(id) = item.as_str() {
                self.snoozed.insert(id.to_owned());
            }
        }
        for item in items(&doc["dismissed"]) {
            if let Some(id) = item.as_str() {
                self.dismissed.insert(id.to_owned());
            }
        }
        if let Some(sel) = doc["home_selected"].as_str() {
            self.home_selected = Some(sel.to_owned());
        }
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
        self.model_menu = None;
        self.page = page;
        self.error = None;
        match page {
            Page::Home => {
                self.load("home");
                self.load("sessions");
                self.load("routines");
            }
            Page::Routines => self.load("routines"),
            Page::Settings => self.load(self.tab.resource()),
            _ => {}
        }
    }

    pub fn select_tab(&mut self, tab: Tab) {
        self.model_menu = None;
        self.tab = tab;
        self.error = None;
        self.load(tab.resource());
    }

    pub fn load(&self, path: &'static str) {
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        tokio::spawn(async move {
            let result = if matches!(path, "home" | "sessions" | "routines") {
                api.optional_doc(path).await
            } else {
                api.get(path).await
            };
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
        if self.sending
            || self.busy
            || self.session.is_empty()
            || text.is_empty()
            || self.needs_onboarding
        {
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

    pub fn model(&self, menu: ModelMenu) -> &str {
        if menu == ModelMenu::Composer
            && let Some(model) = self.session_models.get(&self.session)
        {
            return model;
        }
        self.doc("settings")["default_model"]
            .as_str()
            .or_else(|| match menu {
                ModelMenu::Settings => None,
                ModelMenu::Composer => self.doc("onboarding")["active_model"].as_str(),
            })
            .unwrap_or("Auto")
    }

    pub fn open_chat(&mut self, target: Option<String>) {
        if target.as_deref() == Some(&self.session) {
            self.navigate(Page::Chat);
            return;
        }
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        if self.busy || self.sending {
            return;
        }
        self.busy = true;
        self.error = None;
        tokio::spawn(async move {
            let result = async {
                let session = if let Some(id) = target {
                    id
                } else {
                    let doc: Value = api.send(Method::POST, "sessions", None).await?;
                    string(&doc, "session_id").to_owned()
                };
                if session.is_empty() {
                    return Err("Bud did not return a conversation ID.".into());
                }
                let snapshot = api.get::<Snapshot>(&format!("sessions/{session}")).await?;
                Ok((session, snapshot))
            }
            .await;
            let follower = handle.clone();
            handle.update(move |s, tx| {
                s.busy = false;
                match result {
                    Ok((session, snapshot)) => {
                        s.select_session(session, snapshot, api, follower);
                        s.navigate(Page::Chat);
                        tx.focus("draft", false);
                    }
                    Err(error) => s.error = Some(error),
                }
            });
        });
    }

    fn select_session(
        &mut self,
        session: String,
        snapshot: Snapshot,
        api: Api,
        handle: AppHandle<State>,
    ) {
        if let Some(follower) = self.follower.take() {
            follower.abort();
        }
        if !self.session.is_empty() {
            self.drafts.insert(
                self.session.clone(),
                (std::mem::take(&mut self.draft), self.retry_message.take()),
            );
        }
        (self.draft, self.retry_message) = self.drafts.remove(&session).unwrap_or_default();
        self.session = session.clone();
        self.activities.clear();
        self.disclosed.clear();
        self.copied_block = None;
        self.stream.clear();
        self.stream_error = None;
        let floor = snapshot.last_seq;
        self.snapshot = snapshot;
        self.follower = Some(tokio::spawn(follow(api, session, floor, handle)));
    }

    pub fn select_model(&mut self, menu: ModelMenu, model: String) {
        self.model_menu = None;
        if menu == ModelMenu::Settings {
            let model = (!model.is_empty()).then_some(model);
            self.mutate(
                Method::PATCH,
                "settings",
                Some(json!({"default_model": model})),
                Some("settings"),
                |_, _, _| {},
            );
        } else {
            self.mutate(
                Method::POST,
                format!("sessions/{}/model", self.session),
                Some(json!({"model": model})),
                None,
                move |s, _, _| {
                    s.session_models.insert(s.session.clone(), model);
                },
            );
        }
    }

    pub fn record_activity(&mut self, event: &Event) {
        if event.kind == "tool.call" && string(&event.data, "tool") == "present_ui" {
            let mut surface = event.data["args"]
                .get("payload")
                .unwrap_or(&event.data["args"])
                .clone();
            if let Some(obj) = surface.as_object_mut() {
                obj.insert("seq".into(), json!(event.seq));
                let sid = obj
                    .get("surface_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if !sid.is_empty() {
                    if let Some(existing) = self
                        .snapshot
                        .surfaces
                        .iter_mut()
                        .find(|s| string(s, "surface_id") == sid)
                    {
                        *existing = surface;
                    } else {
                        self.snapshot.surfaces.push(surface);
                    }
                }
            }
            return;
        }
        let id = string(&event.data, "call_id");
        if id.is_empty() {
            return;
        }
        match event.kind.as_str() {
            "tool.call" => self.activities.push(Activity {
                seq: event.seq,
                id: id.to_owned(),
                title: string(&event.data, "tool").to_owned(),
                args: event.data["args"].clone(),
                result: None,
            }),
            "tool.result" => {
                if let Some(call) = self.activities.iter_mut().rev().find(|call| call.id == id) {
                    call.result = Some((
                        string(&event.data, "outcome").to_owned(),
                        string(&event.data, "result").to_owned(),
                    ));
                }
            }
            _ => {}
        }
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
            let keep_for_approval = |key: &str| {
                let id = key
                    .strip_prefix("answer-")
                    .and_then(|rest| rest.rsplit_once('-').map(|(id, _)| id))
                    .or_else(|| {
                        key.strip_prefix("draft-")
                            .and_then(|rest| rest.rsplit_once('-').map(|(id, _)| id))
                    })
                    .or_else(|| key.strip_prefix("revise-open-"))
                    .or_else(|| key.strip_prefix("revise-"))
                    .or_else(|| key.strip_prefix("remember-"));
                match id {
                    Some(id) => pending.iter().any(|card| string(card, "approval_id") == id),
                    None => true,
                }
            };
            self.choices.retain(|key, _| keep_for_approval(key));
            self.fields.retain(|key, _| keep_for_approval(key));
            self.flags.retain(|key| keep_for_approval(key));
            let keep_item = |key: &str| {
                key.strip_prefix("approval:")
                    .is_none_or(|id| pending.iter().any(|card| string(card, "approval_id") == id))
            };
            self.snoozed.retain(|key| keep_item(key));
            self.dismissed.retain(|key| keep_item(key));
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
    let (snapshot, home, settings, sessions, routines) = tokio::join!(
        api.get::<Snapshot>(&path),
        api.optional_doc("home"),
        api.optional_doc("settings"),
        api.optional_doc("sessions"),
        api.optional_doc("routines"),
    );
    let snapshot = snapshot?;
    let client = api.clone();
    let follower = handle.clone();
    handle.update(move |s, _| {
        if let Some(path) = std::env::var_os("BUD_UI_STATE_PATH")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".cache/bud-rune/ui-state.json"))
            })
        {
            s.load_ui_state(path);
        }
        s.api = Some(client.clone());
        s.primary_session = session.clone();
        s.select_session(session, snapshot, client, follower);
        s.starting = false;
        s.needs_onboarding = needs_onboarding;
        for (resource, result) in [
            ("home", home),
            ("settings", settings),
            ("sessions", sessions),
            ("routines", routines),
        ] {
            match result {
                Ok(doc) => s.store(resource, doc),
                Err(error) => s.error = Some(error),
            }
        }
    });
    refresh(api, handle).await;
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
            && let Ok(home) = api.optional_doc("home").await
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

async fn follow(api: Api, session: String, floor: u64, handle: AppHandle<State>) {
    let mut cursor = 0;
    let path = format!("sessions/{session}");
    loop {
        let result = async {
            let mut response = api.events(&session, cursor).await?;
            let current = session.clone();
            handle.update(move |s, _| {
                if s.session == current {
                    s.stream_error = None;
                }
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
                    let history = !event.live && event.seq <= floor;
                    let activity = matches!(event.kind.as_str(), "tool.call" | "tool.result");
                    let snapshot = if event.live || history || !event_changes_snapshot(&event.kind)
                    {
                        None
                    } else {
                        Some(api.get::<Snapshot>(&path).await?)
                    };
                    if !event.live {
                        cursor = event.seq;
                    }
                    if !history || activity {
                        let current = session.clone();
                        handle.update(move |s, _| {
                            if s.session != current {
                                return;
                            }
                            if activity {
                                s.record_activity(&event);
                            } else {
                                let routine_changed = event.kind.starts_with("routine.");
                                s.apply_event(event, snapshot);
                                if routine_changed && s.page == Page::Routines {
                                    s.load("routines");
                                }
                            }
                        });
                    }
                }
            }
        }
        .await;
        let Err::<(), _>(error) = result else { break };
        let current = session.clone();
        handle.update(move |s, _| {
            if s.session == current {
                s.stream.clear();
                s.stream_error = Some(error);
            }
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
        || kind.starts_with("task.")
        || kind.starts_with("background.")
        || kind.starts_with("routine.")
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

    #[test]
    fn ui_state_persists_snoozed_dismissed_and_selection_across_reload() {
        let path = std::env::temp_dir().join(format!("bud-ui-state-{}.json", Uuid::new_v4()));
        let mut s1 = State::default();
        s1.load_ui_state(path.clone());
        s1.snoozed.insert("event:next".into());
        s1.dismissed.insert("routine:1".into());
        s1.home_selected = Some("approval:email-1".into());
        s1.save_ui_state();

        let mut s2 = State::default();
        s2.load_ui_state(path.clone());
        assert!(s2.snoozed.contains("event:next"));
        assert!(s2.dismissed.contains("routine:1"));
        assert_eq!(s2.home_selected.as_deref(), Some("approval:email-1"));
        let _ = std::fs::remove_file(path);
    }
}
