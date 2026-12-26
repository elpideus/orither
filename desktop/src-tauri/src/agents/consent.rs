//! What the person allows AI tools to do, and the record of what they did. Orither decides
//! from the tool and the person's choices; nothing an AI tool sends can change the answer.
//!
//! - **Let AI tools use Orither** is off until the person turns it on, and with it off
//!   every tool is refused.
//! - Each tool is Ask, Allow or Never. Tools that read start as Allow, tools that act as Ask.
//! - Ask shows the person a question in Orither's window: Allow once, Always allow, Deny.
//!   Nobody answering in two minutes is a no, and so is the AI tool giving up.
//! - Every use is logged, with what was asked and how it ended.

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Manager;
use tokio::sync::oneshot;

use super::catalogue::{Kind, TOOLS, Tool};
use crate::{features::Phone, preferences};

const ENABLED: &str = "ai-control";
const CHOICES: &str = "ai-tools";
/// How long the person has to answer.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How many uses the log keeps.
const LOG_KEEPS: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Ask,
    Allow,
    Never,
}

impl Choice {
    pub fn default_for(tool: &Tool) -> Self {
        match tool.kind {
            Kind::Read => Choice::Allow,
            Kind::Act => Choice::Ask,
        }
    }
}

/// Why a use did not go ahead, said once to the AI tool and once, in the log, to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Off,
    Never(&'static str),
    Denied,
    Unanswered,
}

impl Refusal {
    pub fn to_ai(&self) -> String {
        match self {
            Refusal::Off => OFF.into(),
            Refusal::Never(title) => format!("The person set “{title}” to Never in Orither's Settings, so AI tools cannot do this."),
            Refusal::Denied => "The person said no in Orither.".into(),
            Refusal::Unanswered => format!("Nobody answered in Orither within {} minutes, so this was not done.", ANSWER_WITHIN.as_secs() / 60),
        }
    }

    pub fn to_person(&self) -> &'static str {
        match self {
            Refusal::Off => "AI tools were off",
            Refusal::Never(_) => "Set to Never",
            Refusal::Denied => "You said no",
            Refusal::Unanswered => "Nobody answered",
        }
    }
}

/// What the person said to a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Once,
    Always,
    Deny,
}

/// How a use came to be allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowed {
    /// The tool is set to Allow.
    Already,
    /// The person said yes to this use.
    Asked,
}

/// One use of a tool, as the log keeps it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    /// Milliseconds.
    pub time: u64,
    pub client: String,
    pub tool: String,
    /// "An AI tool wanted to …"
    pub phrase: String,
    pub kind: Kind,
    /// done, failed, denied, refused (AI tools were off) or withdrawn (the AI tool gave up).
    pub outcome: String,
    /// How it was allowed, or why not.
    pub detail: Option<String>,
    pub phone: Option<String>,
}

struct Question {
    shown: Value,
    answer: oneshot::Sender<Answer>,
}

struct State {
    enabled: bool,
    choices: HashMap<String, Choice>,
    questions: HashMap<u64, Question>,
    next: u64,
    log: VecDeque<Entry>,
}

/// The person's say over AI tools.
pub struct Gate {
    phone: Phone,
    state: Mutex<State>,
    log_file: Option<PathBuf>,
}

/// Takes the question back when the use it is for goes, answered or not.
struct Asking<'a> {
    gate: &'a Gate,
    id: u64,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        let taken = self.gate.state.lock().unwrap().questions.remove(&self.id).is_some();
        if taken {
            self.gate.phone.tell_ui("ai", "settled", json!({ "id": self.id }));
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_millis() as u64).unwrap_or(0)
}

/// What the person is told when AI tools are off.
const OFF: &str = "AI tools cannot use Orither now: the person has not turned on “Let AI tools use Orither” in Orither's Settings.";

impl Gate {
    pub fn new(phone: Phone) -> Self {
        let enabled = preferences::read::<bool>(&phone.app, ENABLED).unwrap_or(false);
        let mut choices = preferences::read::<HashMap<String, Choice>>(&phone.app, CHOICES).unwrap_or_default();
        choices.retain(|name, _| TOOLS.iter().any(|tool| tool.name == name));
        let log_file = phone.app.path().app_data_dir().ok().map(|folder| folder.join("ai-log.json"));
        let log = log_file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<VecDeque<Entry>>(&bytes).ok())
            .unwrap_or_default();
        let state = State { enabled, choices, questions: HashMap::new(), next: 1, log };
        Self { phone, state: Mutex::new(state), log_file }
    }

    pub fn enabled(&self) -> bool {
        self.state.lock().unwrap().enabled
    }

    pub fn choice(&self, tool: &Tool) -> Choice {
        self.state.lock().unwrap().choices.get(tool.name).copied().unwrap_or_else(|| Choice::default_for(tool))
    }

    /// Whether this use may go ahead, asking the person when the tool says so. `phrase`
    /// finishes "An AI tool wants to …"; it is written by Orither from the arguments.
    pub async fn admit(&self, tool: &'static Tool, phrase: &str, client: &str, phone: Option<&str>) -> Result<Allowed, Refusal> {
        if !self.enabled() {
            return Err(Refusal::Off);
        }
        match self.choice(tool) {
            Choice::Allow => return Ok(Allowed::Already),
            Choice::Never => return Err(Refusal::Never(tool.title)),
            Choice::Ask => {}
        }
        let (send, answer) = oneshot::channel();
        let id = {
            let mut state = self.state.lock().unwrap();
            let id = state.next;
            state.next += 1;
            let shown = json!({
                "id": id,
                "tool": tool.name,
                "title": tool.title,
                "kind": tool.kind,
                "phrase": phrase,
                "client": client,
                "phone": phone,
                "since": now(),
            });
            self.phone.tell_ui("ai", "asking", shown.clone());
            state.questions.insert(id, Question { shown, answer: send });
            id
        };
        let _asking = Asking { gate: self, id };
        crate::show_window(&self.phone.app);
        match tokio::time::timeout(ANSWER_WITHIN, answer).await {
            Ok(Ok(Answer::Once)) => Ok(Allowed::Asked),
            Ok(Ok(Answer::Always)) => {
                self.choose(tool.name, Choice::Allow);
                Ok(Allowed::Asked)
            }
            Ok(Ok(Answer::Deny)) => Err(Refusal::Denied),
            // The question went because AI tools were turned off meanwhile.
            Ok(Err(_)) => Err(Refusal::Off),
            Err(_) => Err(Refusal::Unanswered),
        }
    }

    /// The person's answer to question `id`.
    pub fn answer(&self, id: u64, answer: Answer) -> bool {
        let question = self.state.lock().unwrap().questions.remove(&id);
        let Some(question) = question else { return false };
        let _ = question.answer.send(answer);
        self.phone.tell_ui("ai", "settled", json!({ "id": id }));
        true
    }

    pub fn set_enabled(&self, on: bool) {
        let dropped: Vec<u64> = {
            let mut state = self.state.lock().unwrap();
            state.enabled = on;
            // Turned off, nothing that waits for the person goes ahead.
            if on { Vec::new() } else { state.questions.drain().map(|(id, _)| id).collect() }
        };
        for id in dropped {
            self.phone.tell_ui("ai", "settled", json!({ "id": id }));
        }
        preferences::write(&self.phone.app, ENABLED, &on);
    }

    pub fn choose(&self, tool: &str, choice: Choice) -> bool {
        let Some(tool) = TOOLS.iter().find(|known| known.name == tool) else { return false };
        let choices = {
            let mut state = self.state.lock().unwrap();
            if choice == Choice::default_for(tool) {
                state.choices.remove(tool.name);
            } else {
                state.choices.insert(tool.name.into(), choice);
            }
            state.choices.clone()
        };
        preferences::write(&self.phone.app, CHOICES, &choices);
        true
    }

    /// Everything Settings shows, and the questions still open.
    pub fn state(&self) -> Value {
        let state = self.state.lock().unwrap();
        let tools: Vec<Value> = TOOLS
            .iter()
            .map(|tool| {
                let choice = state.choices.get(tool.name).copied().unwrap_or_else(|| Choice::default_for(tool));
                json!({ "name": tool.name, "area": tool.area, "title": tool.title, "kind": tool.kind, "choice": choice })
            })
            .collect();
        let mut asking: Vec<&Value> = state.questions.values().map(|question| &question.shown).collect();
        asking.sort_by_key(|shown| shown["id"].as_u64());
        json!({ "enabled": state.enabled, "tools": tools, "asking": asking, "command": command() })
    }

    pub fn log(&self) -> Vec<Entry> {
        self.state.lock().unwrap().log.iter().rev().cloned().collect()
    }

    pub fn record(&self, entry: Entry) {
        let kept = {
            let mut state = self.state.lock().unwrap();
            state.log.push_back(entry.clone());
            while state.log.len() > LOG_KEEPS {
                state.log.pop_front();
            }
            serde_json::to_vec(&state.log).ok()
        };
        self.save(kept);
        self.phone.tell_ui("ai", "logged", json!(entry));
    }

    pub fn forget(&self) {
        self.state.lock().unwrap().log.clear();
        self.save(Some(b"[]".to_vec()));
    }

    fn save(&self, bytes: Option<Vec<u8>>) {
        let (Some(file), Some(bytes)) = (self.log_file.clone(), bytes) else { return };
        // Written beside and moved over, so a crash never leaves half a log.
        tauri::async_runtime::spawn_blocking(move || {
            let partial = file.with_extension("json.part");
            let saved = file.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&partial, bytes)).and_then(|()| std::fs::rename(&partial, &file));
            if let Err(err) = saved {
                tracing::warn!("keeping the AI tools' log: {err}");
            }
        });
    }
}

/// The command that starts Orither's MCP server, for the person to give an AI tool. An
/// AppImage runs from a new folder each time, so the image itself is named.
pub fn command() -> String {
    let program = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok());
    let program = program.map(|path| path.to_string_lossy().into_owned()).unwrap_or_else(|| "orither".into());
    // Always in quotes: a path with a space, or with a bracket or an ampersand, is one word only so.
    format!("\"{program}\" --mcp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mcp_command_keeps_its_path_in_quotes() {
        let command = command();
        assert!(command.starts_with('"') && command.ends_with("\" --mcp"), "{command}");
    }
}
