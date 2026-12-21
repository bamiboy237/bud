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

fn nullable_list<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<Value>, D::Error> {
    Ok(Option::<Vec<Value>>::deserialize(deserializer)?.unwrap_or_default())
}

const MAX_BYTES: u64 = 25 * 1024 * 1024;

#[derive(Clone, serde::Serialize)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    modified: std::time::SystemTime,
}

fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.chars().count() <= 200
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

impl Attachment {
    fn stage(path: &std::path::Path) -> Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| valid_filename(n))
            .ok_or("Choose a visible file with a name of up to 200 characters.")?;
        let metadata = path
            .symlink_metadata()
            .map_err(|_| format!("Couldn’t read {name}."))?;
        if !metadata.is_file() {
            return Err("Choose files, not folders or links.".into());
        }
        if metadata.len() > MAX_BYTES {
            return Err(format!("{name} exceeds 25 MiB."));
        }
        Ok(Self {
            id: Uuid::new_v4().simple().to_string(),
            name: name.to_owned(),
            path: path.to_owned(),
            modified: metadata
                .modified()
                .map_err(|_| format!("Couldn’t read {name}."))?,
        })
    }

    fn read(&self) -> Result<Vec<u8>> {
        use std::io::Read;
        let changed = || format!("{} changed. Remove it and attach it again.", self.name);
        let file = std::fs::File::open(&self.path).map_err(|_| changed())?;
        let metadata = file.metadata().map_err(|_| changed())?;
        if !metadata.is_file()
            || metadata.modified().ok() != Some(self.modified)
            || metadata.len() > MAX_BYTES
        {
            return Err(changed());
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| changed())?;
        if bytes.len() as u64 != metadata.len() {
            return Err(changed());
        }
        Ok(bytes)
    }
}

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
    Permissions,
    Memory,
    Computers,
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
    #[serde(default)]
    pub recent_runs: Vec<RunOutcome>,
}

#[derive(Deserialize)]
pub struct RunOutcome {
    pub status: String,
    pub kind: Option<String>,
}

#[derive(Deserialize)]
pub struct Turn {
    pub role: String,
    pub message_id: Option<String>,
    pub text: String,
    pub seq: Option<u64>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub approval_receipts: Vec<Value>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub memory_used: Vec<Value>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub browser_frames: Vec<Value>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub attachments: Vec<Value>,
}

/// A live, exact approval-to-call projection. A grant is not evidence of execution.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReviewStep {
    Pending,
    Executing,
    Returned,
    Failed,
}

pub struct ReviewExecution {
    approval: String,
    call_id: String,
    grant_seq: u64,
    pub tool: String,
    pub step: ReviewStep,
}

/// Placement only. Authorization continues to come from the projected request and the server.
#[derive(Default)]
pub(crate) struct ReviewLane {
    pub after: Option<u64>,
    ids: HashSet<String>,
}

impl ReviewLane {
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    pub(crate) fn accepts(request: &Value) -> bool {
        let tool = string(request, "tool");
        !tool.is_empty()
            && !matches!(tool, "ask_user" | "open_app")
            && !string(request, "approval_id").is_empty()
    }

    pub(crate) fn observe(&mut self, snapshot: &Snapshot) {
        let ids = snapshot
            .pending_approvals
            .iter()
            .filter(|v| Self::accepts(v))
            .map(|v| string(v, "approval_id"))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        let after = snapshot.transcript.last().and_then(|turn| turn.seq);
        if self.ids.is_empty() || (self.after != after && !ids.iter().any(|id| self.contains(id))) {
            self.ids.clear();
            self.after = after;
        }
        self.ids.extend(ids.into_iter().map(str::to_owned));
    }

    pub(crate) fn seed_preview(&mut self, after: u64) {
        self.after = Some(after);
        self.ids
            .extend(["fixture-send".into(), "fixture-calendar".into()]);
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
    pub approval_hold: crate::motion_hold::Hold,
    pub artifacts: crate::artifacts::Browser,
    pub computer: crate::computer_flow::ComputerFlow,
    pub page: Page,
    navigation_revision: u64,
    pub tab: Tab,
    pub session: String,
    pub primary_session: String,
    pub activities: Vec<Activity>,
    pub review_execution: Vec<ReviewExecution>,
    pub(crate) approval_in_flight: Option<(String, bool)>,
    pub(crate) review_lane: ReviewLane,
    pub previous_mail: HashMap<String, Vec<Value>>,
    pub disclosed: HashSet<u64>,
    pub copied_block: Option<String>,
    pub snapshot: Snapshot,
    pub stream: Vec<(String, String)>,
    pub starting: bool,
    pub needs_onboarding: bool,
    pub onboarding_open: bool,
    pub setup_step: crate::onboarding::SetupStep,
    onboarding_updated: Option<std::time::Instant>,
    pub error: Option<String>,
    pub stream_error: Option<String>,
    pub(crate) send_error: Option<String>,
    pub busy: bool,
    pub sending: bool,
    pub(crate) send_motion_token: u64,
    pub(crate) send_motion_until: Option<f64>,
    pub draft: TextEdit,
    pub attachments: Vec<Attachment>,
    pub retry_message: Option<(String, String)>,
    pub fields: HashMap<String, TextEdit>,
    pub choices: HashMap<String, Vec<String>>,
    pub flags: HashSet<String>,
    pub(crate) icon_preview: crate::icon_gallery::Preview,
    pub receipt_grants: HashMap<(String, String), String>,
    pub routine_triggers: HashMap<String, String>,
    pub form_open: bool,
    pub home_selected: Option<String>,
    pub(crate) home_receipt: Option<crate::home::Receipt>,
    pub snooze_target: Option<String>,
    pub snooze_until: HashMap<String, i64>,
    pub snoozed: HashSet<String>,
    pub show_snoozed: bool,
    pub dismissed: HashSet<String>,
    pub last_dismissed: Option<String>,
    ui_state_path: Option<PathBuf>,
    follower: Option<JoinHandle<()>>,
    pub docs: HashMap<&'static str, Value>,
    pub(crate) api: Option<Api>,
    pub(crate) handle: Option<AppHandle<State>>,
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

    pub fn patch_preferences(&mut self, patch: Value) {
        let settings = self.docs.entry("settings").or_insert_with(|| json!({}));
        if let Some(name) = patch["owner_name"].as_str() {
            settings["owner_name"] = json!(name.trim());
        }
        for key in ["theme", "mode"] {
            if let Some(value) = patch["appearance"][key].as_str() {
                settings["appearance"][key] = json!(value);
            }
        }
        self.save_ui_state();
    }

    pub fn set_approval_mode(&mut self, strict: bool) {
        if !matches!(
            self.doc("runtime")["approval_mode"].as_str(),
            Some("strict" | "auto")
        ) {
            return;
        }
        let mode = if strict { "strict" } else { "auto" };
        self.mutate(
            Method::POST,
            "mode",
            Some(json!({"mode":mode})),
            None,
            move |s, response, _| {
                if response["mode"] == mode {
                    if let Some(runtime) = s.docs.get_mut("runtime") {
                        runtime["approval_mode"] = json!(mode);
                    }
                } else {
                    s.error = Some("Bud didn’t confirm the approval mode.".into());
                    s.load("runtime");
                }
            },
        );
    }
    pub(crate) fn save_ui_state(&self) {
        self.try_save_ui_state();
    }

    pub(crate) fn try_save_ui_state(&self) -> bool {
        let Some(path) = &self.ui_state_path else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let payload = json!({
            "bookmarks": self.artifacts.saved,
            "snooze_until": self.snooze_until,
            "snoozed": self.snoozed.iter().collect::<Vec<_>>(),
            "dismissed": self.dismissed.iter().collect::<Vec<_>>(),
            "home_selected": self.home_selected,
            "settings": {"appearance":self.doc("settings")["appearance"],"owner_name":self.doc("settings")["owner_name"]},
        });
        serde_json::to_vec(&payload).is_ok_and(|bytes| std::fs::write(path, bytes).is_ok())
    }

    pub fn load_ui_state(&mut self, path: PathBuf) {
        self.docs.insert(
            "settings",
            json!({"appearance":{"theme":"studio","mode":"system"}}),
        );
        self.ui_state_path = Some(path.clone());
        let Ok(raw) = std::fs::read(&path) else {
            return;
        };
        let Ok(doc) = serde_json::from_slice::<Value>(&raw) else {
            return;
        };
        if doc["settings"].is_object() {
            let prefs = self.docs.get_mut("settings").unwrap();
            for key in ["owner_name", "appearance"] {
                if !doc["settings"][key].is_null() {
                    prefs[key] = doc["settings"][key].clone();
                }
            }
        }
        self.artifacts.saved.extend(
            items(&doc["bookmarks"])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
        for item in items(&doc["snoozed"]) {
            if let Some(id) = item.as_str() {
                self.snoozed.insert(id.to_owned());
            }
        }
        self.snooze_until = serde_json::from_value(doc["snooze_until"].clone()).unwrap_or_default();
        for item in items(&doc["dismissed"]) {
            if let Some(id) = item.as_str() {
                self.dismissed.insert(id.to_owned());
            }
        }
        if let Some(sel) = doc["home_selected"].as_str() {
            self.home_selected = Some(sel.to_owned());
        }
        self.expire_snoozes(chrono::Utc::now().timestamp());
    }

    fn expire_snoozes(&mut self, now: i64) -> bool {
        let count = self.snooze_until.len();
        self.snooze_until.retain(|key, until| {
            if *until > now {
                return true;
            }
            self.snoozed.remove(key);
            false
        });
        if self.snooze_until.len() == count {
            return false;
        }
        self.save_ui_state();
        true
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
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        if self.page != page {
            self.send_motion_until = None;
        }
        crate::motion_hold::disarm(self);
        crate::onboarding::reset_step(self);
        self.onboarding_open = false;
        self.snooze_target = None;
        if page != Page::Home {
            self.home_receipt = None;
        }
        self.docs.remove("task-detail");
        self.artifacts.close();
        self.page = page;
        crate::computer_flow::navigate(self);
        self.error = None;
        match page {
            Page::Home => {
                self.load("home");
                self.load("routines");
            }
            Page::Routines => self.load("routines"),
            Page::Settings => self.select_tab(self.tab),
            _ => {}
        }
    }

    pub fn select_tab(&mut self, tab: Tab) {
        crate::onboarding::reset_step(self);
        self.tab = tab;
        self.error = None;
        match tab {
            Tab::Permissions => {
                self.load("runtime");
                self.load("grants");
            }
            Tab::Integrations if self.doc("runtime")["mode"] != "simulate" => {
                self.load("connections")
            }
            Tab::Computers => self.load("macs"),
            _ => {}
        }
    }

    pub fn load(&self, path: &'static str) {
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        let started = std::time::Instant::now();
        tokio::spawn(async move {
            let result = if matches!(path, "home" | "routines") {
                api.optional_doc(path).await
            } else {
                api.get(path).await
            };
            handle.update(move |s, _| {
                if path == "onboarding" && s.has_newer_onboarding(started) {
                    return;
                }
                match result {
                    Ok(doc) => s.store(path, doc),
                    Err(error) => s.error = Some(error),
                }
            });
        });
    }

    fn has_newer_onboarding(&self, started: std::time::Instant) -> bool {
        self.busy
            || self
                .onboarding_updated
                .is_some_and(|updated| updated > started)
    }

    /// A server-confirmed model makes setup hand off to the composer. Neither
    /// an external sign-in click nor an API-key submission counts as complete.
    pub(crate) fn apply_onboarding(&mut self, doc: Value, tx: &mut Tx) {
        let old = string(&self.doc("onboarding")["chatgpt"], "status");
        let next = string(&doc["chatgpt"], "status");
        let stage_changed = !old.is_empty() && old != next;
        let was_first_run = self.needs_onboarding;
        self.store("onboarding", doc);
        if was_first_run && !self.needs_onboarding {
            tx.animated();
            tx.focus("draft", true);
        } else if stage_changed && (self.needs_onboarding || self.onboarding_open) {
            tx.animated();
        }
    }

    fn store(&mut self, path: &'static str, doc: Value) {
        if path == "onboarding" {
            self.onboarding_updated = Some(std::time::Instant::now());
            let needs = doc["needs_onboarding"]
                .as_bool()
                .unwrap_or(self.needs_onboarding);
            if self.needs_onboarding && !needs {
                self.page = Page::Chat;
                self.onboarding_open = false;
                crate::onboarding::reset_step(self);
            }
            self.needs_onboarding = needs;
        }
        if path == "browser/view" && self.page == Page::Browser {
            crate::computer_flow::refresh_if_changed(self, doc);
            return;
        }
        self.docs.insert(path, doc);
    }

    pub fn pick_attachments(&mut self, tx: &mut Tx) {
        let session = self.session.clone();
        tx.open_files(
            rune::FileDialogOptions::default(),
            move |s: &mut State, result, tx| {
                if s.session != session {
                    return;
                }
                match result {
                    Ok(Some(paths)) => s.drop_attachments(&paths, tx),
                    Ok(None) => {}
                    Err(_) => s.error = Some("Couldn’t open the file picker.".into()),
                }
            },
        );
    }

    pub fn drop_attachments(&mut self, paths: &[PathBuf], tx: &mut Tx) {
        if self.sending || paths.is_empty() {
            return;
        }
        if self.attachments.len() + paths.len() > 5 {
            self.error = Some("Attach up to five files per message.".into());
            return;
        }
        match paths
            .iter()
            .map(|p| Attachment::stage(p))
            .collect::<Result<Vec<_>>>()
        {
            Ok(files) => {
                self.attachments.extend(files);
                self.retry_message = None;
                self.error = None;
                tx.focus("draft", false);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn remove_attachment(&mut self, id: &str) {
        if !self.sending {
            self.attachments.retain(|f| f.id != id);
            self.retry_message = None;
        }
    }

    pub fn open_attachment(&mut self, id: &str, name: &str) {
        if !crate::schema::valid_id(&self.session, 128)
            || id.len() != 32
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !valid_filename(name)
        {
            return;
        }
        let path = format!("attachments/{}/{id}/{name}", self.session);
        self.mutate(
            Method::POST,
            "workspace/open",
            Some(json!({"path":path})),
            None,
            |_, _, _| {},
        );
    }

    pub fn can_send(&self) -> bool {
        !self.in_activity()
            && !self.sending
            && !self.busy
            && !self.session.is_empty()
            && !self.needs_onboarding
            && crate::questions::custom_answer_id(self).is_none()
            && (!self.draft.text.trim().is_empty() || !self.attachments.is_empty())
    }

    pub(crate) fn show_accepted_send(&mut self, tx: &mut Tx) {
        self.send_motion_token = self.send_motion_token.wrapping_add(1);
        self.send_motion_until = Some(tx.clock() + crate::chat::SEND_MOTION_SECONDS);
        tx.wake_after(Duration::from_secs_f64(crate::chat::SEND_MOTION_SECONDS));
    }

    pub fn send_message(&mut self) {
        let (Some(api), Some(handle)) = (self.api.clone(), self.handle.clone()) else {
            return;
        };
        let text = self.draft.text.trim().to_owned();
        if !self.can_send() {
            return;
        }
        let id = self
            .retry_message
            .as_ref()
            .filter(|(draft, _)| draft == &text)
            .map_or_else(|| Uuid::new_v4().simple().to_string(), |(_, id)| id.clone());
        self.retry_message = Some((text.clone(), id.clone()));
        self.sending = true;
        self.send_motion_until = None;
        self.send_error = None;
        let session = self.session.clone();
        let navigation_revision = self.navigation_revision;
        let attachments = self.attachments.clone();
        let original = self.draft.text.clone();
        tokio::spawn(async move {
            let result = async {
                for file in &attachments {
                    let staged=file.clone();
                    let bytes=tokio::task::spawn_blocking(move || staged.read()).await
                        .map_err(|_|"Couldn’t read the attachment.")??;
                    api.upload(&session,&file.id,&file.name,bytes).await?;
                }
                api.send::<Value>(Method::POST, &format!("sessions/{session}/messages"), Some(json!({
                    "text": text, "message_id": id, "origin": crate::actions::origin_json(), "attachments":attachments
                }))).await
            }.await;
            handle.update(move |s, tx| {
                s.sending = false;
                match result {
                    Ok(_) => {
                        if s.draft.text == original {
                            s.draft = TextEdit::default();
                        }
                        s.retry_message = None;
                        s.attachments.clear();
                        // The acknowledgement may arrive long after the user navigated.
                        // It updates delivery state without replacing the current view.
                        if s.page == Page::Chat
                            && !s.onboarding_open
                            && s.navigation_revision == navigation_revision
                        {
                            s.show_accepted_send(tx);
                        }
                    }
                    Err(error) => s.send_error = Some(error),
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
            let returns_resource = refresh == Some("onboarding");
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
                                Ok(doc) if resource == "onboarding" => s.apply_onboarding(doc, tx),
                                Ok(doc) => s.store(resource, doc),
                                Err(error) => s.error = Some(error),
                            }
                        }
                        done(s, doc, tx);
                    }
                    Err(error) => {
                        if path.contains("/approvals/") {
                            s.approval_in_flight = None;
                        }
                        s.error = Some(error);
                    }
                }
            });
        });
    }

    pub fn in_activity(&self) -> bool {
        !self.primary_session.is_empty() && self.session != self.primary_session
    }

    pub fn open_primary_chat(&mut self) {
        self.open_primary_page(Page::Chat);
    }

    pub fn open_primary_page(&mut self, page: Page) {
        let primary = if self.primary_session.is_empty() {
            self.session.clone()
        } else {
            self.primary_session.clone()
        };
        self.show_session(primary, page, None);
    }

    pub fn open_activity(&mut self, target: String) {
        self.show_session(target, Page::Chat, None);
    }

    pub fn show_home_result(&mut self, target: String, key: String) {
        self.show_session(target, Page::Home, Some(key));
    }

    fn show_session(&mut self, target: String, destination: Page, home_result: Option<String>) {
        if !crate::schema::valid_id(&target, 128) {
            return;
        }
        if target == self.session {
            self.navigate(destination);
            if let Some(key) = home_result {
                self.home_selected = Some(key);
            }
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
        let revision = self.navigation_revision;
        tokio::spawn(async move {
            let result = async {
                let session = target;
                let snapshot = api.get::<Snapshot>(&format!("sessions/{session}")).await?;
                Ok((session, snapshot))
            }
            .await;
            let follower = handle.clone();
            handle.update(move |s, tx| {
                s.busy = false;
                if s.navigation_revision != revision {
                    return;
                }
                let private_boundary = s.page == Page::Browser;
                match result {
                    Ok((session, snapshot)) => {
                        s.select_session(session, snapshot, api, follower);
                        s.navigate(destination);
                        if let Some(key) = home_result {
                            tx.scroll_into_view(format!("review-{key}"));
                            s.home_selected = Some(key);
                        } else if destination == Page::Chat {
                            if s.in_activity() {
                                tx.focus("activity-back-to-chat", true);
                            } else {
                                tx.focus("draft", false);
                            }
                        }
                        if private_boundary {
                            tx.instant();
                        } else {
                            tx.animated();
                        }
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
        crate::motion_hold::disarm(self);
        self.artifacts.close();
        if let Some(follower) = self.follower.take() {
            follower.abort();
        }
        self.session = session.clone();
        self.previous_mail.clear();
        self.activities.clear();
        self.review_execution.clear();
        self.approval_in_flight = None;
        self.disclosed.clear();
        self.copied_block = None;
        self.stream.clear();
        self.stream_error = None;
        let floor = snapshot.last_seq;
        self.review_lane = ReviewLane::default();
        self.review_lane.observe(&snapshot);
        self.snapshot = snapshot;
        self.follower = Some(tokio::spawn(follow(api, session, floor, handle)));
    }

    pub fn record_activity(&mut self, event: &Event) {
        // Only the server projection knows which calls were rejected, hidden, or superseded.
        if string(&event.data, "tool") == "present_ui" {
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

    fn note_review_grant(&mut self, proposal: &Value, seq: u64) {
        let approval = string(proposal, "approval_id");
        let call_id = string(proposal, "call_id");
        let tool = string(proposal, "tool");
        if approval.is_empty()
            || call_id.is_empty()
            || tool.is_empty()
            || tool == "ask_user"
            || self
                .review_execution
                .iter()
                .any(|step| step.approval == approval)
        {
            return;
        }
        self.review_execution.push(ReviewExecution {
            approval: approval.to_owned(),
            call_id: call_id.to_owned(),
            grant_seq: seq,
            tool: tool.to_owned(),
            step: ReviewStep::Pending,
        });
    }

    fn note_review_activity(&mut self, event: &Event) {
        let call = string(&event.data, "call_id");
        let tool = string(&event.data, "tool");
        for step in &mut self.review_execution {
            // Parked requests have a distinct late-call ID assigned by Runner._run_late_approval.
            let matches =
                call == step.call_id || call.strip_suffix("-approved") == Some(&step.call_id);
            if !matches || step.tool != tool || event.seq <= step.grant_seq {
                continue;
            }
            match (event.kind.as_str(), step.step) {
                ("tool.call", ReviewStep::Pending) => step.step = ReviewStep::Executing,
                ("tool.result", ReviewStep::Executing) => {
                    step.step = if string(&event.data, "outcome") == "success" {
                        ReviewStep::Returned
                    } else {
                        ReviewStep::Failed
                    };
                }
                _ => {}
            }
        }
    }

    pub fn preview_review_execution(&mut self, approval: &str, tool: &str, step: ReviewStep) {
        self.review_execution.push(ReviewExecution {
            approval: approval.into(),
            call_id: approval.into(),
            grant_seq: 0,
            tool: tool.into(),
            step,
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

    fn review_motion_state(&self) -> [usize; 8] {
        let mut stages = [0; 8];
        stages[0] = self
            .snapshot
            .pending_approvals
            .iter()
            .filter(|v| ReviewLane::accepts(v))
            .count();
        stages[1] = usize::from(self.snapshot.run_active && !self.review_execution.is_empty());
        for review in &self.review_execution {
            let index = match review.step {
                ReviewStep::Pending => 2,
                ReviewStep::Executing => 3,
                ReviewStep::Returned => 4,
                ReviewStep::Failed => 5,
            };
            stages[index] += 1;
        }
        for receipt in self
            .snapshot
            .transcript
            .iter()
            .flat_map(|turn| &turn.approval_receipts)
        {
            if self.review_lane.contains(string(receipt, "approval_id")) {
                stages[if receipt["status"] == "confirmed" {
                    6
                } else {
                    7
                }] += 1;
            }
        }
        stages
    }

    pub(crate) fn apply_live_event(
        &mut self,
        event: Event,
        snapshot: Option<Snapshot>,
        tx: &mut Tx,
    ) -> bool {
        let handled = crate::home::review_before_resolution(self, &event, snapshot.as_ref())
            .is_some_and(|(id, label)| crate::home::begin_resolution(self, tx, &id, label));
        self.apply_event(event, snapshot);
        handled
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
            "run.completed" | "run.failed" | "run.cancelled" => {
                self.stream.clear();
                self.review_execution.clear();
            }
            "user.message" | "run.waiting" => self.stream.clear(),
            _ => {}
        }
        if let Some(snapshot) = snapshot {
            self.review_lane.observe(&snapshot);
            let pending = &snapshot.pending_approvals;
            if self.approval_in_flight.as_ref().is_some_and(|(id, _)| {
                !pending.iter().any(|item| string(item, "approval_id") == id)
            }) {
                self.approval_in_flight = None;
            }
            let resolved = |id: &str| {
                self.snapshot
                    .pending_approvals
                    .iter()
                    .any(|item| string(item, "approval_id") == id)
                    && !pending.iter().any(|item| string(item, "approval_id") == id)
            };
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
                    Some(id) => !resolved(id),
                    None => true,
                }
            };
            self.choices.retain(|key, _| keep_for_approval(key));
            self.fields.retain(|key, _| keep_for_approval(key));
            self.flags.retain(|key| keep_for_approval(key));
            let keep_item =
                |key: &str| key.strip_prefix("approval:").is_none_or(|id| !resolved(id));
            self.snooze_until.retain(|key, _| keep_item(key));
            self.snoozed.retain(|key| keep_item(key));
            self.dismissed.retain(|key| keep_item(key));
            self.snapshot = snapshot;
        }
    }
}

async fn bootstrap(handle: AppHandle<State>) -> Result<()> {
    let (api, runtime, _server) = Api::connect().await?;
    let primary: Value = api.send(Method::POST, "sessions/primary", None).await?;
    let session = primary["session_id"]
        .as_str()
        .ok_or("Bud did not return a conversation ID.")?
        .to_owned();
    let path = format!("sessions/{session}");
    let (snapshot, home, onboarding, routines) = tokio::join!(
        api.get::<Snapshot>(&path),
        api.optional_doc("home"),
        api.get("onboarding"),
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
        s.needs_onboarding = runtime["needs_onboarding"].as_bool().unwrap_or(true);
        s.store("runtime", runtime);
        s.docs
            .entry("settings")
            .or_insert_with(|| json!({"appearance":{"theme":"studio","mode":"system"}}));
        for (resource, result) in [
            ("home", home),
            ("onboarding", onboarding),
            ("routines", routines),
        ] {
            match result {
                Ok(doc) => s.store(resource, doc),
                Err(error) => s.error = Some(error),
            }
        }
    });
    tokio::join!(
        refresh(api.clone(), handle.clone()),
        refresh_onboarding(api, handle)
    );
    Ok(())
}

async fn refresh(api: Api, handle: AppHandle<State>) {
    let mut tick = tokio::time::interval(Duration::from_secs(3));
    let mut rounds = 0;
    loop {
        tick.tick().await;
        let browser = api.get("browser/view").await;
        handle.update_if(move |s, _| {
            let mut changed = s.expire_snoozes(chrono::Utc::now().timestamp());
            let browser = browser.unwrap_or(Value::Null);
            if s.doc("browser/view") != &browser {
                s.store("browser/view", browser);
                changed = true;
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

async fn refresh_onboarding(api: Api, handle: AppHandle<State>) {
    loop {
        let started = std::time::Instant::now();
        if let Ok(doc) = api.get::<Value>("onboarding").await {
            let active = matches!(
                doc["chatgpt"]["status"].as_str(),
                Some("waiting" | "connecting")
            );
            handle.update_if(move |s, tx| {
                if s.has_newer_onboarding(started) || s.doc("onboarding") == &doc {
                    return false;
                }
                s.apply_onboarding(doc, tx);
                true
            });
            tokio::time::sleep(Duration::from_millis(if active { 700 } else { 2000 })).await;
        } else {
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    }
}

async fn follow(api: Api, session: String, floor: u64, handle: AppHandle<State>) {
    let mut cursor = 0;
    let mut proposals = HashMap::new();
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
                    let snapshot = if needs_snapshot(&event, history) {
                        Some(api.get::<Snapshot>(&path).await?)
                    } else {
                        None
                    };
                    if !event.live {
                        cursor = event.seq;
                    }
                    let mut grant = None;
                    if !event.live {
                        let id = string(&event.data, "approval_id");
                        match event.kind.as_str() {
                            "approval.requested" if !id.is_empty() => {
                                proposals.insert(id.to_owned(), event.data.clone());
                            }
                            "approval.denied" | "approval.granted" | "approval.expired" => {
                                if let Some(proposal) = proposals.remove(id) {
                                    if event.kind == "approval.granted" && !history {
                                        grant = Some(proposal);
                                    } else if event.kind == "approval.denied"
                                        && crate::cards::is_mail(string(&proposal, "tool"))
                                        && let Some(revision) = event.data["revision_message_id"]
                                            .as_str()
                                            .filter(|v| !v.is_empty())
                                    {
                                        let key = revision.to_owned();
                                        let current = session.clone();
                                        handle.update(move |s, _| {
                                            if s.session == current {
                                                s.previous_mail
                                                    .entry(key)
                                                    .or_default()
                                                    .push(proposal);
                                            }
                                        });
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if history && !activity {
                        continue;
                    }
                    let current = session.clone();
                    handle.update(move |s, tx| {
                        if s.session != current {
                            return;
                        }
                        let review_before = if !history {
                            Some(s.review_motion_state())
                        } else {
                            None
                        };
                        if activity {
                            s.record_activity(&event);
                        }
                        if !history {
                            if let Some(proposal) = grant {
                                s.note_review_grant(&proposal, event.seq);
                            }
                            if activity {
                                s.note_review_activity(&event);
                            }
                            let routine_changed = event.kind.starts_with("routine.");
                            let refresh_home =
                                is_surface_result(&event) && s.session == s.primary_session;
                            let home_handled = s.apply_live_event(event, snapshot, tx);
                            if !home_handled
                                && review_before
                                    .is_some_and(|before| before != s.review_motion_state())
                            {
                                tx.animated();
                            }
                            if routine_changed {
                                s.load("routines");
                            }
                            if refresh_home {
                                s.load("home");
                            }
                        }
                    });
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

fn is_surface_result(event: &Event) -> bool {
    event.kind == "tool.result" && string(&event.data, "tool") == "present_ui"
}

fn needs_snapshot(event: &Event, history: bool) -> bool {
    !history && (is_surface_result(event) || (!event.live && event_changes_snapshot(&event.kind)))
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
    fn only_attachment_metadata_is_sent_and_changes_are_rejected() {
        let path = std::env::temp_dir().join(format!("bud-{}.txt", Uuid::new_v4()));
        std::fs::write(&path, b"example").unwrap();
        let file = Attachment::stage(&path).unwrap();
        assert_eq!(file.read().unwrap(), b"example");
        assert_eq!(
            serde_json::to_value(&file).unwrap(),
            json!({"id":file.id,"name":file.name})
        );
        assert_eq!(file.id.len(), 32);
        let mut s = State {
            session: "test".into(),
            ..Default::default()
        };
        s.attachments.push(file.clone());
        assert!(s.can_send());
        s.remove_attachment(&file.id);
        assert!(!s.can_send());
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(Attachment::stage(&path).is_err());
        assert!(file.read().is_err());
        std::fs::remove_file(path).unwrap();
        assert!(!valid_filename("../outside"));
    }
    #[test]
    fn replay_cannot_restore_raw_ui_or_override_projected_state() {
        let mut state = State::default();
        let projected = json!({"surface_id":"brief","revision":3,"status":"failed"});
        state.snapshot.surfaces.push(projected.clone());
        for id in ["brief", "rejected"] {
            let call = Event {
                kind: "tool.call".into(),
                data: json!({"tool":"present_ui","call_id":id,"args":{"payload":{"surface_id":id,"status":"working"}}}),
                seq: 5,
                live: false,
            };
            state.record_activity(&call);
            assert_eq!(state.snapshot.surfaces, std::slice::from_ref(&projected));
            assert!(state.activities.is_empty());
            assert!(!needs_snapshot(&call, false));
        }
        for live in [true, false] {
            let result = Event {
                kind: "tool.result".into(),
                data: json!({"tool":"present_ui","call_id":"brief","outcome":"denied"}),
                seq: 6,
                live,
            };
            assert!(!needs_snapshot(&result, true));
            assert!(needs_snapshot(&result, false));
            state.apply_event(result, Some(Snapshot::default()));
            assert!(state.snapshot.surfaces.is_empty());
        }
    }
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
    fn nullable_turn_metadata_preserves_populated_values() {
        for payload in [
            json!({"role":"user","text":"Hello"}),
            json!({"role":"assistant","text":"Hi","approval_receipts":null,"memory_used":null}),
        ] {
            let turn: Turn = serde_json::from_value(payload).unwrap();
            assert!(turn.memory_used.is_empty() && turn.approval_receipts.is_empty());
        }
        let turn:Turn=serde_json::from_value(json!({"role":"assistant","text":"Hi","approval_receipts":[{"decision":"denied"}],"memory_used":[{"id":"m1","text":"Friday"}]})).unwrap();
        assert_eq!(turn.memory_used[0]["id"], "m1");
        assert_eq!(turn.approval_receipts[0]["decision"], "denied");
    }

    #[test]
    fn ui_state_persists_snoozed_dismissed_and_selection_across_reload() {
        let path = std::env::temp_dir().join(format!("bud-ui-state-{}.json", Uuid::new_v4()));
        let mut s1 = State::default();
        s1.load_ui_state(path.clone());
        s1.snoozed.insert("event:abc".into());
        let deadline = chrono::Utc::now().timestamp() + 3600;
        s1.snooze_until.insert("event:abc".into(), deadline);
        s1.dismissed.insert("routine:1".into());
        s1.home_selected = Some("approval:email-1".into());
        s1.patch_preferences(
            json!({"owner_name":"Alex","appearance":{"theme":"paper"},"approval_mode":"auto"}),
        );
        s1.patch_preferences(json!({"appearance":{"mode":"dark"}}));

        let mut s2 = State::default();
        s2.load_ui_state(path.clone());
        assert_eq!(
            s2.doc("settings"),
            &json!({"owner_name":"Alex","appearance":{"mode":"dark","theme":"paper"}})
        );
        assert!(s2.snoozed.contains("event:abc"));
        assert!(!s2.expire_snoozes(deadline - 1));
        assert!(s2.expire_snoozes(deadline));
        assert!(!s2.snoozed.contains("event:abc"));
        assert!(s2.dismissed.contains("routine:1"));
        assert_eq!(s2.home_selected.as_deref(), Some("approval:email-1"));
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod live_review {
    use super::*;

    fn tool(kind: &str, seq: u64, call_id: &str, outcome: &str) -> Event {
        Event {
            kind: kind.into(),
            seq,
            live: false,
            data: json!({"tool":"send_email","call_id":call_id,"outcome":outcome}),
        }
    }

    #[test]
    fn real_approved_call_must_follow_grant_and_never_creates_a_receipt() {
        let mut s = State::default();
        s.note_review_grant(
            &json!({"approval_id":"a","call_id":"mail","tool":"send_email"}),
            17,
        );
        s.note_review_activity(&tool("tool.call", 16, "mail", ""));
        s.note_review_activity(&tool("tool.call", 18, "unrelated", ""));
        assert!(matches!(s.review_execution[0].step, ReviewStep::Pending));
        s.note_review_activity(&tool("tool.result", 19, "mail", "success"));
        assert!(matches!(s.review_execution[0].step, ReviewStep::Pending));
        s.note_review_activity(&tool("tool.call", 20, "mail-approved", ""));
        assert!(matches!(s.review_execution[0].step, ReviewStep::Executing));
        s.note_review_activity(&tool("tool.result", 21, "mail-approved", "success"));
        assert!(matches!(s.review_execution[0].step, ReviewStep::Returned));
        assert!(s.snapshot.transcript.is_empty());
        s.apply_event(tool("run.completed", 22, "", ""), None);
        assert!(s.review_execution.is_empty());
    }
}

#[cfg(test)]
mod onboarding_lifecycle {
    use super::*;

    #[test]
    fn gateway_readiness_enters_chat_and_discards_secret_input() {
        let mut s = State {
            needs_onboarding: true,
            onboarding_open: true,
            setup_step: crate::onboarding::SetupStep::Key("OPENAI_API_KEY".into()),
            ..State::default()
        };
        s.store(
            "onboarding",
            json!({"needs_onboarding":true,"chatgpt":{"status":"connecting"}}),
        );
        assert!(s.needs_onboarding);
        s.store(
            "onboarding",
            json!({"needs_onboarding":false,"chatgpt":{"status":"connected"}}),
        );
        assert!(!s.needs_onboarding);
        assert!(!s.onboarding_open);
        assert!(s.page == Page::Chat);
        assert!(matches!(
            s.setup_step,
            crate::onboarding::SetupStep::Welcome
        ));
    }

    #[test]
    fn local_onboarding_response_supersedes_poll_snapshot() {
        let mut s = State::default();
        let earlier = std::time::Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap();
        s.store("onboarding", json!({"needs_onboarding":false}));
        assert!(s.has_newer_onboarding(earlier));
        assert!(!s.has_newer_onboarding(std::time::Instant::now()));
    }
}
