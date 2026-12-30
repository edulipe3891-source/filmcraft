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

fn block(actions: serde_json::Value) -> String {
    format!("Vou fazer.\n```photomesa\n{actions}\n```")
}

#[test]
fn it_edits_only_when_let_reports_back_and_its_work_can_be_taken_back() {
    let (mut d, p) = Driver::with_panel();
    d.turn_on();
    let project = d.app().session.project.clone();
    let cut = block(json!([{"id": "markers.add", "params": {"time": "1s", "name": "a"}}, {"id": "markers.add", "params": {"time": "2s", "name": "b"}}]));
    d.ask("Mark it");
    p.say(Event::Done { text: cut.clone(), conversation: Some("c1".into()) });
    d.frames(3);
    assert!(std::sync::Arc::ptr_eq(&d.app().session.project, &project), "not allowed, nothing runs");
    assert_eq!((p.asked.lock().unwrap().len(), d.app().assistant.busy()), (1, false));

    d.click("assistant.edits");
    d.frames(2);
    assert!(d.app().session.assistant.edits);
    d.ask("Now do it");
    let asked = p.asked.lock().unwrap()[1].text.clone();
    assert!(asked.contains("replace all earlier ones") && asked.contains("timeline.razor"), "the new rules go with the next question");
    p.say(Event::Done { text: cut, conversation: Some("c1".into()) });
    d.frames(3);
    assert_eq!(d.app().session.active_sequence().unwrap().markers.iter().filter(|m| m.name == "a" || m.name == "b").count(), 2);
    let back = p.asked.lock().unwrap()[2].clone();
    assert!(back.text.contains("action_results") && back.conversation.as_deref() == Some("c1"));
    let messages = d.app().session.assistant.messages.clone();
    assert!(messages.iter().all(|m| !m.text.contains("photomesa")), "the block is not shown: {messages:?}");
    assert!(messages.iter().any(|m| m.who == Who::Note && m.text.contains("×2")), "{messages:?}");

    // a file is refused, and the model is told
    p.say(Event::Done { text: block(json!([{"id": "file.open", "params": {"path": "C:\\x.fcproj"}}])), conversation: None });
    d.frames(3);
    assert!(p.asked.lock().unwrap()[3].text.contains("not one of your actions"));
    p.say(Event::Done { text: "Pronto.".into(), conversation: None });
    d.frames(3);
    assert!(!d.app().assistant.busy());
    d.click("assistant.takeBack");
    d.frames(3);
    assert_eq!(d.app().session.project.items, project.items);
    assert!(d.element("assistant.takeBack").is_none());
}

#[test]
fn it_shows_panels_and_a_model_that_never_ends_is_stopped() {
    let (mut d, p) = Driver::with_panel();
    d.turn_on();
    d.click("assistant.edits");
    d.frames(2);
    d.ask("Open the effects");
    let again = block(json!([{"id": "panel.show", "params": {"panel": "Effects"}}, {"id": "tool.razor"}, {"id": "tool.selection"}]));
    for _ in 0..40 {
        if !d.app().assistant.busy() {
            break;
        }
        p.say(Event::Done { text: again.clone(), conversation: None });
        d.frames(3);
    }
    assert!(!d.app().assistant.busy(), "it stops by itself");
    assert!(p.asked.lock().unwrap()[1].text.contains("\"ok\":true"), "{}", p.asked.lock().unwrap()[1].text);
    assert_eq!(p.asked.lock().unwrap().len(), 16);
}
