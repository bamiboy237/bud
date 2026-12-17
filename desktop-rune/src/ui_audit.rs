//! Debug-only data switch for auditing the real Rune screens without a server.

use serde_json::json;

use crate::{State, TextEdit, state::Page};

const TITLE: &str = "Aleksandra Wiśniewska-Kowalczyk · 東京研究チーム · Quarterly launch and operational readiness review";
const EMAIL: &str =
    "bartholomew.fitzgerald+international-research@northwind-industries-holdings.example.com";

pub fn apply(s: &mut State, profile: &str) -> Result<(), &'static str> {
    match profile {
        "demo" => {}
        "worst" => {
            if let Some(settings) = s.docs.get_mut("settings") {
                settings["owner_name"] = json!("Aleksandra Wiśniewska-Kowalczyk");
            }
            if s.page == Page::Chat {
                s.draft = TextEdit::new(format!(
                    "{TITLE}\nPlease send the revision to {EMAIL}.\nDo not send anything until I review it."
                ));
            }
            for call in &mut s.snapshot.pending_approvals {
                if crate::cards::is_mail(crate::state::string(call, "tool"))
                    && call["args"]["to"].is_string()
                {
                    call["args"]["to"] = json!(EMAIL);
                    if call["args"]["subject"].is_string() {
                        call["args"]["subject"] = json!(TITLE);
                    }
                }
            }
            if let Some(tabs) = s
                .docs
                .get_mut("browser/view")
                .and_then(|doc| doc["tabs"].as_array_mut())
            {
                for tab in tabs {
                    tab["title"] = json!(TITLE);
                    tab["host"] = json!(
                        "international-research-operations.northwind-industries-holdings.example.com"
                    );
                }
            }
        }
        "empty" => {
            s.snapshot.pending_approvals.clear();
            s.snapshot.pending_setup.clear();
            s.snapshot.transcript.clear();
            s.snapshot.tasks.clear();
            s.snapshot.surfaces.clear();
            s.snapshot.background_items.clear();
            s.snapshot.queued_messages.clear();
            s.docs.insert("home", json!({"queue":[]}));
            s.docs.insert("routines", json!({"routines":[]}));
        }
        _ => return Err("Expected demo, worst or empty."),
    }
    Ok(())
}
