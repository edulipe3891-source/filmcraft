//! PhotoMesa's AI assistant, without any interface: who answers ([`Provider`]), how an answer
//! arrives ([`Event`]) and how its Markdown reads ([`markdown`]).
//!
//! A provider only turns text into text. It gets no command to run and no file to open: what the
//! model may know is what the caller puts in the [`Question`], and an answer that tries to use a
//! tool ends as [`Failure::ToolAttempt`].
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo, clippy::unimplemented))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub mod antigravity;
pub mod markdown;

/// One message to a provider.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    /// Everything the model reads: the instructions, what it may know of the project and the user's words.
    pub text: String,
    /// The provider's own id of the conversation this continues.
    pub conversation: Option<String>,
    pub depth: Depth,
}

/// How much of the quota an answer may take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Depth {
    #[default]
    Quick,
    Thorough,
}

/// What reaches the caller while an answer is written. `Done` and `Failed` are the last ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Text(String),
    /// The whole answer, and the conversation to continue.
    Done {
        text: String,
        conversation: Option<String>,
    },
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotInstalled,
    SignedOut,
    /// The plan's quota is used up; `resets` is when it returns, as the provider wrote it.
    Exhausted {
        resets: Option<String>,
    },
    /// The model reached for a tool. The answer was stopped.
    ToolAttempt(String),
    Cancelled,
    Other(String),
}

/// Whether a provider can answer now.
#[derive(Clone, Debug, PartialEq)]
pub enum Availability {
    NotInstalled,
    SignedOut,
    /// `remaining` is the smallest share of the quota left, from 0 to 1.
    Ready {
        remaining: Option<f64>,
        resets: Option<String>,
    },
}

/// An AI that answers questions. Calls that wait belong on a worker thread.
pub trait Provider: Send + Sync {
    fn name(&self) -> &'static str;
    /// Asks the provider itself; may take seconds.
    fn availability(&self) -> Availability;
    /// Opens the provider's own sign-in and waits for it.
    fn sign_in(&self) -> Result<(), Failure>;
    /// Starts an answer in the background. `wake` runs after each event.
    fn ask(&self, question: Question, wake: Box<dyn Fn() + Send>) -> Reply;
}

/// An answer on its way. Dropping it cancels it.
pub struct Reply {
    pub events: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
}

impl Reply {
    pub fn new(events: mpsc::Receiver<Event>, stop: Arc<AtomicBool>) -> Self {
        Self { events, stop }
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.cancel();
    }
}
