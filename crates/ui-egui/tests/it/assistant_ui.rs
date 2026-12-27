//! Headless UI tests of the AI Assistant panel, with a scripted provider in place of Gemini: off
//! until turned on, answers in pieces, Stop, and a project that no answer can change.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use crate::support::{Drive, Launch, builder, demo_session, driver, with_snapshots};
use filmcraft_assistant::{Availability, Event, Failure, Provider, Question, Reply};
use filmcraft_engine::assistant::Who;
use serde_json::json;

driver!(Driver);

/// Sends what the test puts in `script`, and keeps the questions it got.
#[derive(Default)]
struct Scripted {
    asked: Mutex<Vec<Question>>,
    checks: AtomicBool,
    script: Mutex<Option<mpsc::Sender<Event>>>,
    stops: Mutex<Option<Arc<AtomicBool>>>,
}

impl Provider for Scripted {
    fn name(&self) -> &'static str {
        "Scripted"
    }
    fn availability(&self) -> Availability {
        self.checks.store(true, Ordering::SeqCst);
        Availability::Ready { remaining: Some(0.5), resets: None }
    }
    fn sign_in(&self) -> Result<(), Failure> {
        Ok(())
    }
    fn ask(&self, question: Question, _: Box<dyn Fn() + Send>) -> Reply {
        self.asked.lock().unwrap().push(question);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        *self.script.lock().unwrap() = Some(tx);
        *self.stops.lock().unwrap() = Some(stop.clone());
        Reply::new(rx, stop)
    }
}

impl Scripted {
    fn say(&self, e: Event) {
        self.script.lock().unwrap().as_ref().unwrap().send(e).unwrap();
    }
}

impl Driver {
    fn with_panel() -> (Self, Arc<Scripted>) {
        let mut d = Self::open(demo_session(), with_snapshots(builder()));
        let p = Arc::new(Scripted::default());
        d.app().assistant.use_provider(p.clone());
        d.ok("ui.panel.show", json!({"panel": "AI Assistant"}));
        d.frames(3);
        (d, p)
    }
    fn turn_on(&mut self) {
        self.click("assistant.enabled");
        for _ in 0..200 {
            self.frames(1);
            if self.element("assistant.status").is_some() && self.app().assistant.ready() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the assistant never connected");
    }
    fn ask(&mut self, question: &str) {
        self.app().assistant.set_draft(question);
        self.frames(2);
        self.click("assistant.send");
        self.frames(2);
    }
}

#[test]
fn it_is_off_until_turned_on_and_then_answers_without_touching_the_project() {
    let (mut d, p) = Driver::with_panel();
    d.frames(5);
    assert!(!p.checks.load(Ordering::SeqCst), "off, the provider is never called");
    assert!(d.element("assistant.send").is_none());
    d.turn_on();
    let (project, steps) = (d.app().session.project.clone(), d.app().session.history.undo.len());
    d.ask("How do I cut?");
    let asked = p.asked.lock().unwrap()[0].clone();
    assert!(asked.text.contains("How do I cut?") && asked.text.contains("project_summary") && asked.conversation.is_none());
    p.say(Event::Text("Use the ".into()));
    d.frames(2);
    assert!(d.element("assistant.cancel").is_some() && d.element("assistant.send").is_none());
    p.say(Event::Done { text: "Use the **Razor**.".into(), conversation: Some("c1".into()) });
    d.frames(3);
    assert_eq!(d.app().session.assistant.messages.last().unwrap().text, "Use the **Razor**.");
    d.ask("And undo?");
    assert_eq!(p.asked.lock().unwrap()[1].conversation.as_deref(), Some("c1"));
    assert_eq!((d.app().session.project.clone(), d.app().session.history.undo.len()), (project, steps));
}

#[test]
fn stop_and_switching_off_end_the_answer() {
    let (mut d, p) = Driver::with_panel();
    d.turn_on();
    d.ask("one");
    d.click("assistant.cancel");
    assert!(p.stops.lock().unwrap().as_ref().unwrap().load(Ordering::SeqCst));
    p.say(Event::Failed(Failure::Cancelled));
    d.frames(3);
    assert_eq!(d.app().session.assistant.messages.last().unwrap().who, Who::Note);
    d.ask("two");
    d.click("assistant.enabled");
    d.frames(2);
    assert!(p.stops.lock().unwrap().as_ref().unwrap().load(Ordering::SeqCst), "off ends the one on its way");
    assert!(!d.app().session.assistant.enabled && d.element("assistant.send").is_none());
}
