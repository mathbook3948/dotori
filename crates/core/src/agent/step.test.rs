use crate::tool::ToolOutput;
use std::collections::HashMap;
use std::mem;
use std::num::NonZeroUsize;
use std::time::Duration;
use std::time::SystemTime;

use super::*;
use crate::BoxFuture;
use crate::agent::CUT_OFF_CALL;
use crate::agent::Ended;
use crate::agent::Left;
use crate::agent::MOVED;
use crate::agent::heard_once;
use crate::agent::state::MessageKey;
use crate::agent::unsent::shown_though_unsent;
use crate::carried::Room;
use crate::channel::ChannelError;
use crate::id::ExternalMessageId;
use crate::id::ExternalUserId;
use crate::llm::Failure;
use crate::message::Attachment;
use crate::message::Audience;
use crate::message::Content;
use crate::message::Place;
use crate::runtime::Wiring;
use crate::sub_session::CUT_OFF;
use crate::sub_session::SubSessionReply;
use crate::sub_session::SubSessionSpec;
use crate::tool::Running;
use crate::tool::ToolCall;
use crate::tool::ToolSpec;
use crate::tool::Toolbox;

struct Harness {
    state: AgentState,
    topic: Option<String>,
    effects: Vec<Effect>,
    sent: u32,
}

impl Harness {
    fn new() -> Self {
        let capacity = NonZeroUsize::new(16).expect("non-zero");
        Self {
            state: AgentState::new(
                Wiring {
                    app: app(),
                    private: HashMap::from([
                        (app(), Place::new("main")),
                        (slack(), Place::new("D-owner")),
                    ]),
                },
                capacity,
            ),
            topic: None,
            effects: Vec::new(),
            sent: 0,
        }
    }

    fn resumed(marked: Vec<(Entry, bool)>) -> Self {
        let fresh = Self::new();
        let capacity = NonZeroUsize::new(16).expect("non-zero");
        let marked = marked.into_iter().map(|(e, m)| (None, e, m)).collect();
        let (marked, settled) = heard_once(marked, 0, capacity);
        Self {
            topic: None,
            state: AgentState::resume(
                fresh.state.wiring.clone(),
                capacity,
                marked,
                &settled,
                Vec::new(),
                None,
                &Cards,
            ),
            effects: Vec::new(),
            sent: 0,
        }
    }

    fn restarted(&self) -> Self {
        let conversation = &self.state.topic(&None).expect("default").conversation;
        let mut next = Self::resumed(conversation.iter().cloned().map(|e| (e, true)).collect());
        next.goes_on();
        next
    }

    fn goes_on(&mut self) {
        let owed = self.state.owed(&Cards);
        self.feed(Event::Resumed { owed });
    }

    fn owner_says(&mut self, text: &str) {
        self.owner_types(text);
        self.gather_fires();
    }

    fn owner_says_on_slack(&mut self, place: &str, text: &str) {
        self.owner_types_on_slack(place, text);
        self.gather_fires();
    }

    fn owner_types(&mut self, text: &str) {
        let incoming = self.incoming("main", "owner", text);
        self.feed(Event::Received {
            channel: app(),
            incoming,
            at: SystemTime::UNIX_EPOCH,
            host: None,
        });
    }

    fn owner_types_on_slack(&mut self, place: &str, text: &str) {
        let mut incoming = self.incoming(place, "me", text);
        incoming.audience = Audience::People {
            some: vec![String::from("Mina")],
            total: 2,
        };
        self.feed(Event::Received {
            channel: slack(),
            incoming,
            at: SystemTime::UNIX_EPOCH,
            host: None,
        });
    }

    fn owner_says_on_slack_alone(&mut self, place: &str, text: &str) {
        let incoming = self.incoming(place, "me", text);
        self.feed(Event::Received {
            channel: slack(),
            incoming,
            at: SystemTime::UNIX_EPOCH,
            host: None,
        });
        self.gather_fires();
    }

    fn gather_fires(&mut self) {
        let Some(gather) = self.gather() else {
            return;
        };
        let before = mem::take(&mut self.effects);
        self.feed(Event::Gathered(gather));
        self.effects.splice(0..0, before);
    }

    fn pending_gather(&self) -> GatherId {
        self.gather().expect("a wait for more owner messages")
    }

    fn gather(&self) -> Option<GatherId> {
        match &self
            .state
            .topic(&self.topic)
            .expect("the conversation")
            .phase
        {
            Phase::Thinking { gather, .. } => *gather,
            Phase::Replied { gather, .. } => Some(*gather),
            _ => None,
        }
    }

    fn delegated(&mut self) -> SubSessionId {
        self.owner_says("book a table");
        self.model_answers(vec![Action::Delegate(SubSessionSpec {
            title: String::from("booking"),
            brief: String::from("book a table for two"),
            ..SubSessionSpec::default()
        })]);
        self.effects
            .iter()
            .find_map(|effect| match effect {
                Effect::SpawnSubSession { sub_session, .. } => Some(*sub_session),
                _ => None,
            })
            .expect("sub-session spawned")
    }

    fn sub_session_finishes(&mut self, sub_session: SubSessionId) {
        self.feed(Event::SubSessionDone {
            sub_session,
            reply: SubSessionOutcome::Finished(String::from("booked")).into(),
        });
    }

    fn model_answers(&mut self, actions: Vec<Action>) {
        let call = self.call_in_flight();
        self.answer(
            call,
            Ok(ModelReply {
                actions,
                trace: None,
                unsent: None,
                more: false,
            }),
        );
    }

    fn model_says_there_is_more(&mut self, actions: Vec<Action>) {
        let call = self.call_in_flight();
        self.answer(
            call,
            Ok(ModelReply {
                actions,
                trace: None,
                unsent: None,
                more: true,
            }),
        );
    }

    fn model_writes_text_only(&mut self) {
        self.model_writes_only("mostly the same");
    }

    fn model_writes_only(&mut self, text: &str) {
        self.model_writes(text, false);
    }

    fn model_ends_beside(&mut self, text: &str) {
        self.model_writes(text, true);
    }

    fn model_writes(&mut self, text: &str, ended: bool) {
        let call = self.call_in_flight();
        self.answer(
            call,
            Ok(ModelReply {
                actions: Vec::new(),
                trace: None,
                unsent: Some(Unsent {
                    text: text.to_owned(),
                    ended,
                }),
                more: false,
            }),
        );
    }

    fn tool_returns(&mut self, result: Result<String, ToolError>) {
        let run = self.running_tool();
        self.feed(Event::ToolDone {
            run,
            result: result.map(ToolOutput::from),
            asked_owner: false,
        });
    }

    fn tool_asks_the_owner(&mut self) {
        let run = self.running_tool();
        self.feed(Event::ToolDone {
            run,
            result: Ok(ToolOutput::from("the owner was asked")),
            asked_owner: true,
        });
    }

    fn shut_down(&mut self) {
        self.feed(Event::Shutdown { handing_off: false });
    }

    fn model_answers_holding_words(&mut self, actions: Vec<Action>) {
        self.model_answers_beside(
            actions,
            Beside {
                holds_from: Some(0),
                card_at: None,
                ..Beside::default()
            },
        );
    }

    fn model_answers_beside(&mut self, actions: Vec<Action>, beside: Beside) {
        let call = self.call_in_flight();
        self.feed(Event::ModelDone {
            call,
            result: Ok(ModelReply {
                actions,
                trace: None,
                unsent: None,
                more: false,
            }),
            beside,
        });
    }

    fn answer(&mut self, call: CallId, result: Result<ModelReply, ModelError>) {
        self.feed(Event::ModelDone {
            call,
            result,
            beside: Beside::default(),
        });
    }

    fn feed(&mut self, event: Event) {
        self.effects = step(&mut self.state, event);
    }

    fn incoming(&mut self, place: &str, sender: &str, text: &str) -> Incoming {
        self.sent += 1;
        Incoming {
            id: ExternalMessageId::new(format!("m{}", self.sent)),
            place: Place::new(place),
            sender_id: ExternalUserId::new(sender),
            sender_name: sender.to_owned(),
            content: Content::parse(text).expect("non-empty"),
            audience: Audience::Owner,
            at: None,
            pc: None,
            topic: None,
        }
    }

    fn call_in_flight(&self) -> CallId {
        match self
            .state
            .topic(&self.topic)
            .expect("the conversation")
            .phase
        {
            Phase::Thinking { call, .. } => call,
            _ => panic!("no model call in flight"),
        }
    }

    fn running_tool(&self) -> ToolRunId {
        match &self
            .state
            .topic(&self.topic)
            .expect("the conversation")
            .phase
        {
            Phase::UsingTools { waiting, .. } | Phase::Stopping { waiting } => {
                *waiting.keys().next().expect("a running tool")
            }
            _ => panic!("no tool running"),
        }
    }

    fn thread_of(&self, text: &str) -> ThreadRef {
        self.state
            .topic(&self.topic)
            .expect("the conversation")
            .conversation
            .iter()
            .find_map(|entry| match entry {
                Entry::Heard { thread, message } if message.content.as_str() == text => {
                    Some(*thread)
                }
                _ => None,
            })
            .expect("message was heard")
    }

    fn model_calls(&self) -> Vec<&Vec<Entry>> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::CallModel { conversation, .. } => Some(conversation),
                _ => None,
            })
            .collect()
    }

    fn the_model_call(&self) -> &Vec<Entry> {
        let calls = self.model_calls();
        assert_eq!(calls.len(), 1, "exactly one model call");
        calls[0]
    }

    fn cancelled(&self) -> Vec<CallId> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::CancelModel(call) => Some(*call),
                _ => None,
            })
            .collect()
    }

    fn deliveries(&self) -> Vec<(&Address, &str)> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Deliver { to, content, .. } => Some((to, content.as_str())),
                _ => None,
            })
            .collect()
    }

    fn shown(&self) -> Vec<&Traffic> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Show(traffic) => Some(traffic),
                _ => None,
            })
            .collect()
    }

    fn long_talk(&mut self, count: usize) {
        for n in 0..count {
            self.owner_says(&long_text(n));
            self.model_answers(Vec::new());
        }
    }

    fn summaries(&self) -> Vec<(SummaryId, &SummaryRequest)> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Summarize { summary, request } => Some((*summary, request)),
                _ => None,
            })
            .collect()
    }

    fn the_summary(&self) -> (SummaryId, &SummaryRequest) {
        let summaries = self.summaries();
        assert_eq!(summaries.len(), 1, "exactly one summary");
        summaries[0]
    }

    fn summary_done(&mut self, summary: SummaryId, text: &str) {
        self.feed(Event::SummaryDone {
            summary,
            result: Ok(text.to_owned()),
        });
    }

    fn summarized(&self) -> Vec<(&str, &str)> {
        self.state
            .topic(&None)
            .expect("default")
            .conversation
            .iter()
            .filter_map(|entry| match entry {
                Entry::Summarized { kept, text } => Some((kept.id.as_str(), text.as_str())),
                _ => None,
            })
            .collect()
    }

    fn stopped(&self) -> bool {
        self.effects
            .iter()
            .any(|effect| matches!(effect, Effect::Stop))
    }
}

fn quiet_text() -> String {
    "가".repeat(80_000)
}

fn long_text(n: usize) -> String {
    format!("{n}{}", "가".repeat(Room::DEFAULT.kept() / 5))
}

fn app() -> ChannelId {
    ChannelId::parse("app").expect("valid id")
}

fn slack() -> ChannelId {
    ChannelId::parse("slack").expect("valid id")
}

fn heard(conversation: &[Entry]) -> Vec<&str> {
    conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::Heard { message, .. } => Some(message.content.as_str()),
            _ => None,
        })
        .collect()
}

fn say(thread: ThreadRef, text: &str) -> Action {
    Action::Say {
        thread,
        content: Content::parse(text.to_owned()).expect("words"),
        privately: false,
    }
}

fn acted(entry: &Entry) -> bool {
    matches!(entry, Entry::Acted { .. })
}

fn texts<'a>(deliveries: &[(&Address, &'a str)]) -> Vec<&'a str> {
    deliveries.iter().map(|(_, text)| *text).collect()
}

struct Cards;

impl Toolbox for Cards {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(std::future::pending())
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        ["ask_owner", "keep_on_card"].contains(&call.name.as_str())
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        ["keep_fact", "keep_on_card"].contains(&call.name.as_str())
    }
}

fn use_named(id: &str, name: &str) -> Action {
    Action::UseTool(ToolCall {
        id: ToolCallId::new(id),
        name: name.to_owned(),
        input: String::from("{}"),
    })
}

fn errors(conversation: &[Entry]) -> Vec<(&str, &str)> {
    conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolReturned {
                call,
                result: Err(error),
            } => Some((call.as_str(), error.detail.as_str())),
            _ => None,
        })
        .collect()
}

fn use_tool(id: &str) -> Action {
    Action::UseTool(ToolCall {
        id: ToolCallId::new(id),
        name: String::from("read_file"),
        input: String::from("{}"),
    })
}

fn tool_results(conversation: &[Entry]) -> Vec<&str> {
    conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolReturned { call, .. } => Some(call.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_owner_message_calls_the_model_at_once() {
    let mut h = Harness::new();

    h.owner_types("find my flight");

    assert_eq!(heard(h.the_model_call()), vec!["find my flight"]);
}

#[test]
fn a_reply_that_comes_before_the_wait_ends_runs_when_the_wait_ends() {
    let mut h = Harness::new();
    h.owner_types("find my flight");
    let thread = h.thread_of("find my flight");

    h.model_answers(vec![say(thread, "it leaves at nine")]);

    assert!(h.effects.is_empty());
    assert!(
        h.state
            .topic(&None)
            .expect("default")
            .conversation
            .iter()
            .all(|entry| !acted(entry))
    );

    h.gather_fires();

    assert_eq!(texts(&h.deliveries()), vec!["it leaves at nine"]);
    assert!(
        h.state
            .topic(&None)
            .expect("default")
            .conversation
            .iter()
            .any(acted)
    );
}

#[test]
fn a_model_that_fails_before_the_wait_ends_fails_when_the_wait_ends() {
    let mut h = Harness::new();
    h.owner_types("find my flight");
    let call = h.call_in_flight();

    h.answer(call, Err(ModelError::other("no route")));

    assert!(h.effects.is_empty());

    h.gather_fires();

    assert!(
        h.effects
            .iter()
            .any(|effect| matches!(effect, Effect::Failed { .. }))
    );
}

#[test]
fn messages_in_quick_succession_get_one_reply_from_a_call_that_heard_both() {
    let mut h = Harness::new();
    h.owner_types("find my flight");
    let first = h.call_in_flight();
    let first_wait = h.pending_gather();

    h.owner_types("the one on friday");

    assert_eq!(h.cancelled(), vec![first]);
    assert_eq!(
        heard(h.the_model_call()),
        vec!["find my flight", "the one on friday"]
    );

    let thread = h.thread_of("the one on friday");
    h.model_answers(vec![say(thread, "it leaves at nine")]);
    h.feed(Event::Gathered(first_wait));

    assert!(h.effects.is_empty());

    h.gather_fires();

    assert_eq!(texts(&h.deliveries()), vec!["it leaves at nine"]);
}

#[test]
fn an_owner_message_drops_the_reply_kept_for_the_wait_and_calls_again() {
    let mut h = Harness::new();
    h.owner_types("find my flight");
    let thread = h.thread_of("find my flight");
    h.model_answers(vec![say(thread, "which one?")]);

    h.owner_types("the one on friday");

    assert!(h.cancelled().is_empty());
    assert!(h.deliveries().is_empty());
    assert_eq!(
        heard(h.the_model_call()),
        vec!["find my flight", "the one on friday"]
    );

    h.gather_fires();
    h.model_answers(vec![say(thread, "it leaves at nine")]);

    assert_eq!(texts(&h.deliveries()), vec!["it leaves at nine"]);
    assert_eq!(
        h.state
            .topic(&None)
            .expect("default")
            .conversation
            .iter()
            .filter(|entry| acted(entry))
            .count(),
        1
    );
}

#[test]
fn owner_message_cancels_the_call_in_flight_and_calls_again() {
    let mut h = Harness::new();
    h.owner_says("find my flight");
    let first = h.call_in_flight();

    h.owner_types("the one on friday");

    assert_eq!(h.cancelled(), vec![first]);
    assert_eq!(
        heard(h.the_model_call()),
        vec!["find my flight", "the one on friday"]
    );
    assert_ne!(h.call_in_flight(), first);
}

fn returned(conversation: &[Entry]) -> bool {
    conversation
        .iter()
        .any(|entry| matches!(entry, Entry::SubSessionReturned { .. }))
}

#[test]
fn a_result_that_comes_during_the_wait_is_heard_by_the_one_reply() {
    let mut h = Harness::new();
    let sub_session = h.delegated();
    h.owner_types("any news?");
    let first = h.call_in_flight();
    let wait = h.pending_gather();

    h.sub_session_finishes(sub_session);

    assert_eq!(h.cancelled(), vec![first]);
    assert_eq!(heard(h.the_model_call()), vec!["book a table", "any news?"]);
    assert!(returned(h.the_model_call()));
    assert_eq!(h.gather(), Some(wait));

    let thread = h.thread_of("any news?");
    h.model_answers(vec![say(thread, "it is booked")]);
    h.gather_fires();

    assert_eq!(texts(&h.deliveries()), vec!["it is booked"]);
    assert!(h.model_calls().is_empty());
}

#[test]
fn a_result_that_comes_while_a_reply_is_kept_drops_the_reply_and_calls_again() {
    let mut h = Harness::new();
    let sub_session = h.delegated();
    h.owner_types("any news?");
    let thread = h.thread_of("any news?");
    let wait = h.pending_gather();
    h.model_answers(vec![say(thread, "not yet")]);

    h.sub_session_finishes(sub_session);

    assert!(h.cancelled().is_empty());
    assert!(returned(h.the_model_call()));
    assert_eq!(h.gather(), Some(wait));

    h.model_answers(vec![say(thread, "it is booked")]);
    h.gather_fires();

    assert_eq!(texts(&h.deliveries()), vec!["it is booked"]);
}

#[test]
fn a_message_forgotten_during_the_wait_is_not_in_what_the_reply_heard() {
    let mut h = Harness::new();
    h.owner_types("my card number is 1234");
    h.owner_types("what is my name?");
    let first = h.call_in_flight();
    let wait = h.pending_gather();
    let erased = heard_at(&h, "my card number is 1234", Some(SystemTime::UNIX_EPOCH));

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    assert_eq!(h.cancelled(), vec![first]);
    assert_eq!(heard(h.the_model_call()), vec!["what is my name?"]);
    assert_eq!(h.gather(), Some(wait));
}

#[test]
fn a_reply_kept_for_the_wait_is_dropped_when_a_message_it_heard_is_forgotten() {
    let mut h = Harness::new();
    h.owner_types("my card number is 1234");
    let thread = h.thread_of("my card number is 1234");
    h.owner_types("what is my name?");
    h.model_answers(vec![say(thread, "the one with card 1234")]);
    let erased = heard_at(&h, "my card number is 1234", Some(SystemTime::UNIX_EPOCH));

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    assert!(h.cancelled().is_empty());
    assert_eq!(heard(h.the_model_call()), vec!["what is my name?"]);

    h.gather_fires();

    assert!(h.deliveries().is_empty());
}

#[test]
fn shutdown_while_a_reply_is_kept_stops_without_running_it() {
    let mut h = Harness::new();
    h.owner_types("hello");
    let thread = h.thread_of("hello");
    let wait = h.pending_gather();
    h.model_answers(vec![say(thread, "hi")]);

    h.shut_down();

    assert!(h.stopped());
    assert!(h.deliveries().is_empty());

    h.feed(Event::Gathered(wait));

    assert!(h.effects.is_empty());
}

#[test]
fn the_agent_is_working_while_a_reply_is_kept() {
    let mut h = Harness::new();
    assert!(!h.state.topic(&None).expect("default").working());

    h.owner_types("hello");
    h.model_answers(Vec::new());

    assert!(h.state.topic(&None).expect("default").working());
}

#[test]
fn the_owner_on_slack_interrupts_like_in_the_app() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let first = h.call_in_flight();

    h.owner_says_on_slack("general", "actually, never mind");

    assert_eq!(h.cancelled(), vec![first]);
    let conversation = h.the_model_call();
    assert_eq!(heard(conversation), vec!["hello", "actually, never mind"]);
    assert!(conversation.iter().all(|entry| match entry {
        Entry::Heard { message, .. } => message.sender.role == Role::Owner,
        _ => true,
    }));
}

#[test]
fn owner_message_waits_for_running_tools() {
    let mut h = Harness::new();
    h.owner_says("read the notes");
    h.model_answers(vec![use_tool("t1")]);

    h.owner_says("also the todo list");

    assert!(h.cancelled().is_empty());
    assert!(h.model_calls().is_empty());

    h.tool_returns(Ok(String::from("notes")));

    let conversation = h.the_model_call();
    assert_eq!(tool_results(conversation), vec!["t1"]);
    assert_eq!(
        heard(conversation),
        vec!["read the notes", "also the todo list"]
    );
}

#[test]
fn a_call_that_only_asked_the_owner_waits_for_the_answer_without_calling_the_model() {
    let mut h = Harness::new();
    h.owner_says("what time is it");
    h.model_answers(vec![use_tool("t1")]);

    h.tool_asks_the_owner();

    assert!(h.model_calls().is_empty(), "the card says it all");
    assert!(matches!(
        h.state.topic(&None).expect("default").phase,
        Phase::Idle
    ));

    h.owner_says("allowed");

    let conversation = h.the_model_call();
    assert_eq!(tool_results(conversation), vec!["t1"]);
    assert_eq!(heard(conversation), vec!["what time is it", "allowed"]);
}

#[test]
fn a_message_that_came_while_the_owner_was_asked_is_answered() {
    let mut h = Harness::new();
    h.owner_says("what time is it");
    h.model_answers(vec![use_tool("t1")]);

    h.owner_says("and the date");
    h.tool_asks_the_owner();

    assert_eq!(
        heard(h.the_model_call()),
        vec!["what time is it", "and the date"]
    );
}

#[test]
fn a_reply_with_a_result_to_act_on_calls_the_model_even_if_another_call_asked() {
    let mut h = Harness::new();
    h.owner_says("read the notes and run date");
    h.model_answers(vec![use_tool("t1"), use_tool("t2")]);

    h.tool_asks_the_owner();
    h.tool_returns(Ok(String::from("notes")));

    let conversation = h.the_model_call();
    let mut returned = tool_results(conversation);
    returned.sort_unstable();
    assert_eq!(returned, vec!["t1", "t2"]);
}

#[test]
fn a_result_that_came_while_the_model_thought_is_answered_even_if_the_reply_only_asked() {
    let mut h = Harness::new();
    let sub_session = h.delegated();
    h.owner_says("what time is it");
    h.sub_session_finishes(sub_session);

    h.model_answers(vec![use_tool("t1")]);
    h.tool_asks_the_owner();

    let conversation = h.the_model_call();
    assert!(conversation.iter().any(|entry| matches!(
        entry,
        Entry::SubSessionReturned { outcome: SubSessionOutcome::Finished(text), .. } if text == "booked"
    )));
}

#[test]
fn a_stale_tool_result_does_not_make_an_asking_reply_call_the_model() {
    let mut h = Harness::new();
    h.owner_says("what time is it");
    h.model_answers(vec![use_tool("t1")]);
    let stale = h.state.ids.next_tool_run();

    h.feed(Event::ToolDone {
        run: stale,
        result: Ok(ToolOutput::from("from an earlier turn")),
        asked_owner: false,
    });
    h.tool_asks_the_owner();

    assert!(h.model_calls().is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").phase,
        Phase::Idle
    ));
}

#[test]
fn a_long_turn_that_ends_by_asking_the_owner_starts_a_summary() {
    let mut h = Harness::new();
    h.long_talk(2);
    h.owner_says(&long_text(2));
    h.model_answers(vec![use_tool("t1")]);

    h.tool_asks_the_owner();

    h.the_summary();
}

#[test]
fn result_of_a_cancelled_call_is_ignored() {
    let mut h = Harness::new();
    h.owner_says("first");
    let cancelled = h.call_in_flight();
    h.owner_says("second");
    let thread = h.thread_of("first");

    h.answer(
        cancelled,
        Ok(ModelReply {
            actions: vec![say(thread, "stale")],
            trace: None,
            unsent: None,
            more: false,
        }),
    );

    assert!(h.effects.is_empty());
    assert!(
        !h.state
            .topic(&None)
            .expect("default")
            .conversation
            .iter()
            .any(|entry| matches!(entry, Entry::Acted { .. }))
    );
}

#[test]
fn redelivered_message_is_heard_once() {
    let mut h = Harness::new();
    let incoming = h.incoming("general", "me", "ping");
    h.feed(Event::Received {
        channel: slack(),
        incoming: incoming.clone(),
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });
    h.feed(Event::Received {
        channel: slack(),
        incoming,
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });

    assert!(h.effects.is_empty());
    assert_eq!(
        heard(&h.state.topic(&None).expect("default").conversation),
        vec!["ping"]
    );
}

#[test]
fn a_message_keeps_the_pc_it_was_typed_on_and_the_pc_that_heard_it() {
    let mut h = Harness::new();
    let mut incoming = h.incoming("main", "owner", "this is my work PC");
    incoming.pc = Some(String::from("Office"));
    h.feed(Event::Received {
        channel: app(),
        incoming,
        at: SystemTime::UNIX_EPOCH,
        host: Some(String::from("Home")),
    });

    let Some(Entry::Heard { message, .. }) =
        h.state.topic(&None).expect("default").conversation.last()
    else {
        panic!("heard");
    };
    assert_eq!(message.pc.as_deref(), Some("Office"));
    assert_eq!(message.host.as_deref(), Some("Home"));
}

#[test]
fn model_failure_is_recorded_and_ends_the_turn() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let call = h.call_in_flight();

    h.answer(call, Err(ModelError::other("overloaded")));

    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::ModelFailed { detail, .. }) if detail == "overloaded"
    ));
    assert!(h.model_calls().is_empty());

    h.owner_says("try again");

    assert!(h.cancelled().is_empty());
    assert_eq!(h.model_calls().len(), 1);
}

impl Harness {
    fn model_fails(&mut self, failure: Failure) {
        let call = self.call_in_flight();
        self.answer(
            call,
            Err(ModelError {
                failure,
                detail: String::from("overloaded"),
            }),
        );
    }

    fn failures(&self) -> Vec<(Failure, &str, &Option<Origin>)> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Failed {
                    failure,
                    detail,
                    origin,
                    ..
                } => Some((*failure, detail.as_str(), origin)),
                _ => None,
            })
            .collect()
    }

    fn retries(&mut self) {
        self.feed(Event::Retry { topic: None });
    }

    fn retried(&self) -> bool {
        self.effects
            .iter()
            .any(|effect| matches!(effect, Effect::Retried { .. }))
    }
}

#[test]
fn a_failed_model_call_tells_the_owner_where_they_last_spoke() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.owner_says_on_slack("C1/10.5", "send it");

    h.model_fails(Failure::Busy);

    let failures = h.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, Failure::Busy);
    assert_eq!(failures[0].1, "overloaded");
    let origin = failures[0].2.as_ref().expect("the room is known");
    assert_eq!(origin.address.channel, slack());
    assert_eq!(origin.address.place, Place::new("C1/10.5"));
    assert_eq!(origin.owner, "me");
}

#[test]
fn a_failed_model_call_after_a_sub_session_returned_is_told_where_the_job_was_asked() {
    let mut h = Harness::new();
    h.owner_says_on_slack("C1/10.5", "book a table");
    let sub_session = hand_out(&mut h, "table");
    h.sub_session_finishes(sub_session);

    h.model_fails(Failure::Other);

    let failures = h.failures();
    assert_eq!(failures.len(), 1);
    let origin = failures[0].2.as_ref().expect("the room is known");
    assert_eq!(origin.address.place, Place::new("C1/10.5"));
}

#[test]
fn a_failed_call_that_is_called_again_at_once_tells_nobody() {
    let mut h = Harness::new();
    let sub_session = h.delegated();
    h.owner_says("hello");
    h.sub_session_finishes(sub_session);

    h.model_fails(Failure::Other);

    assert!(h.failures().is_empty());
    assert_eq!(h.model_calls().len(), 1);
}

#[test]
fn retry_after_a_failure_calls_the_model_with_the_same_conversation() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_fails(Failure::Busy);
    let before = h.state.topic(&None).expect("default").conversation.clone();

    h.retries();

    assert!(h.retried());
    assert_eq!(h.the_model_call(), &before);
    assert_eq!(h.state.topic(&None).expect("default").conversation, before);
    assert!(h.state.topic(&None).expect("default").working());
}

#[test]
fn retry_while_the_model_is_working_does_nothing() {
    let mut h = Harness::new();
    h.owner_says("hello");

    h.retries();

    assert!(h.effects.is_empty());
}

#[test]
fn a_second_retry_does_nothing() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_fails(Failure::Busy);
    h.retries();

    h.retries();

    assert!(h.effects.is_empty());
}

#[test]
fn retry_after_the_model_answered_later_does_nothing() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_fails(Failure::Busy);
    h.retries();
    h.model_answers(Vec::new());

    h.retries();

    assert!(h.effects.is_empty());
}

#[test]
fn retry_after_the_owner_spoke_again_does_nothing() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_fails(Failure::Busy);
    h.owner_types("are you there");

    h.retries();

    assert!(h.effects.is_empty());
    assert!(!retryable(
        &h.state.topic(&None).expect("default").conversation
    ));
}

#[test]
fn retry_with_nothing_failed_does_nothing() {
    let mut h = Harness::new();

    h.retries();

    assert!(h.effects.is_empty());
}

#[test]
fn retry_after_a_failure_that_follows_a_tool_continues_from_the_tool() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_answers(vec![use_tool("t1")]);
    h.tool_returns(Ok(String::from("done")));
    h.model_fails(Failure::Unreachable);

    h.retries();

    assert!(h.retried());
    assert!(matches!(
        h.the_model_call().last(),
        Some(Entry::ModelFailed { .. })
    ));
}

#[test]
fn only_a_failure_after_the_last_heard_message_or_reply_can_be_retried() {
    let failed = Entry::ModelFailed {
        failure: Failure::Other,
        detail: String::new(),
    };
    let acted = Entry::Acted {
        actions: Vec::new(),
        answered: 0,
        trace: None,
        more: false,
    };

    assert!(!retryable(&[]));
    assert!(retryable(std::slice::from_ref(&failed)));
    assert!(!retryable(&[failed.clone(), acted]));
}

#[test]
fn input_that_joined_a_failed_call_is_answered() {
    let mut h = Harness::new();
    let sub_session = h.delegated();
    h.owner_says("hello");
    let call = h.call_in_flight();
    h.sub_session_finishes(sub_session);

    h.answer(call, Err(ModelError::other("overloaded")));

    let conversation = h.the_model_call();
    assert_eq!(heard(conversation), vec!["book a table", "hello"]);
    assert!(
        conversation
            .iter()
            .any(|entry| matches!(entry, Entry::SubSessionReturned { .. }))
    );
}

#[test]
fn delivery_failure_is_recorded_without_calling_the_model() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let thread = h.thread_of("hello");
    h.model_answers(vec![say(thread, "hi")]);

    h.feed(Event::DeliveryDone {
        topic: None,
        thread,
        place: Place::new("main"),
        text: String::from("hi"),
        files: Vec::new(),
        before_card: false,
        result: Err(ChannelError {
            detail: String::from("window closed"),
        }),
    });

    assert!(h.effects.is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::DeliveryFailed { text, .. }) if text == "hi"
    ));
}

fn not_delivered(conversation: &[Entry]) -> Vec<&str> {
    conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::DeliveryFailed { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn why_not_delivered(conversation: &[Entry]) -> Vec<&str> {
    conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::DeliveryFailed { detail, .. } => Some(detail.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn words_beside_a_call_that_does_not_hold_them_go_at_once() {
    let mut h = Harness::new();
    h.owner_says("read the notes");
    let thread = h.thread_of("read the notes");

    h.model_answers(vec![say(thread, "I'll look"), use_tool("t1")]);

    assert_eq!(
        h.deliveries()
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>(),
        vec!["I'll look"]
    );
}

#[test]
fn words_a_call_that_only_asks_the_owner_does_not_hold_go_at_once_with_the_card() {
    let mut h = Harness::new();
    h.owner_says("check my mail");
    let thread = h.thread_of("check my mail");

    h.model_answers(vec![
        say(thread, "Two came. Sign in for the rest"),
        use_tool("t1"),
    ]);
    assert_eq!(
        texts(&h.deliveries()),
        vec!["Two came. Sign in for the rest"]
    );
    h.tool_asks_the_owner();

    assert!(
        h.model_calls().is_empty(),
        "the owner answers the card first"
    );
    assert!(not_delivered(&h.state.topic(&None).expect("default").conversation).is_empty());
}

#[test]
fn held_words_go_once_every_call_beside_them_went_through() {
    let mut h = Harness::new();
    h.owner_says("remember my birthday");
    let thread = h.thread_of("remember my birthday");
    h.model_answers_holding_words(vec![say(thread, "Kept it"), use_tool("t1"), use_tool("t2")]);

    assert!(h.deliveries().is_empty());
    h.tool_returns(Ok(String::from("kept")));
    assert!(h.deliveries().is_empty(), "one call still runs");
    h.tool_returns(Ok(String::from("kept")));

    assert_eq!(
        h.deliveries()
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>(),
        vec!["Kept it"]
    );
    assert!(not_delivered(&h.state.topic(&None).expect("default").conversation).is_empty());
}

#[test]
fn held_words_beside_a_failed_call_are_not_sent_and_the_model_hears_why() {
    let mut h = Harness::new();
    h.owner_says("remember my birthday");
    let thread = h.thread_of("remember my birthday");
    h.model_answers_holding_words(vec![say(thread, "Kept it"), use_tool("t1")]);

    h.tool_returns(Err(ToolError::new(String::from("not kept"))));

    assert!(h.deliveries().is_empty());
    assert_eq!(not_delivered(h.the_model_call()), vec!["Kept it"]);
    assert_eq!(
        why_not_delivered(&h.state.topic(&None).expect("default").conversation),
        vec![FAILED]
    );
}

#[test]
fn held_words_beside_a_call_that_only_asked_the_owner_are_not_sent() {
    let mut h = Harness::new();
    h.owner_says("remember my birthday");
    let thread = h.thread_of("remember my birthday");
    h.model_answers_holding_words(vec![say(thread, "Kept it"), use_tool("t1")]);

    h.tool_asks_the_owner();

    assert!(h.deliveries().is_empty());
    assert!(h.model_calls().is_empty(), "the card says it all");
    assert_eq!(
        not_delivered(&h.state.topic(&None).expect("default").conversation),
        vec!["Kept it"]
    );
    assert_eq!(
        why_not_delivered(&h.state.topic(&None).expect("default").conversation),
        vec![ASKED]
    );
}

#[test]
fn words_before_a_card_go_out_ahead_of_it_and_those_after_it_are_held() {
    let mut h = Harness::new();
    h.owner_says("tidy the old notes");
    let thread = h.thread_of("tidy the old notes");
    h.model_answers_beside(
        vec![
            say(
                thread,
                "Three notes are out of date, so I ask before erasing them",
            ),
            use_tool("t1"),
            say(thread, "Erased them"),
        ],
        Beside {
            holds_from: Some(1),
            card_at: Some(1),
            ..Beside::default()
        },
    );

    let order: Vec<&str> = h
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Deliver {
                before_card: true, ..
            } => Some("words"),
            Effect::RunTool { .. } => Some("call"),
            _ => None,
        })
        .collect();
    assert_eq!(order, vec!["words", "call"]);
    assert_eq!(h.deliveries().len(), 1);
    h.tool_asks_the_owner();

    assert!(h.deliveries().is_empty());
    assert!(
        h.model_calls().is_empty(),
        "the owner answers the card first"
    );
    assert_eq!(
        not_delivered(&h.state.topic(&None).expect("default").conversation),
        vec!["Erased them"]
    );
}

#[test]
fn held_words_are_not_sent_when_dotori_stops_before_the_calls_end() {
    let mut h = Harness::new();
    h.owner_says("remember my birthday");
    let thread = h.thread_of("remember my birthday");
    h.model_answers_holding_words(vec![say(thread, "Kept it"), use_tool("t1")]);

    h.shut_down();
    assert!(h.stopped());
    h.tool_returns(Ok(String::from("kept")));

    assert!(h.deliveries().is_empty());
    assert_eq!(
        not_delivered(&h.state.topic(&None).expect("default").conversation),
        vec!["Kept it"]
    );
}

#[test]
fn the_agent_stops_at_once_and_still_records_what_its_running_tools_return() {
    let mut h = Harness::new();
    h.owner_says("read the notes");
    h.model_answers(vec![use_tool("t1")]);

    h.shut_down();
    assert!(h.stopped());

    h.owner_says("are you there");
    assert!(h.effects.is_empty());

    h.tool_returns(Ok(String::from("notes")));

    assert!(h.effects.is_empty());
    assert_eq!(
        tool_results(&h.state.topic(&None).expect("default").conversation),
        vec!["t1"]
    );
}

#[test]
fn what_the_owner_says_while_dotori_stops_is_kept_for_the_next_start() {
    let mut h = Harness::new();
    h.owner_says("read the notes");
    h.model_answers(vec![use_tool("t1")]);
    h.shut_down();
    assert!(h.stopped());

    h.owner_says("are you there");
    h.owner_says_on_slack_alone("C1", "and here");

    assert!(h.model_calls().is_empty());
    assert_eq!(
        heard(&h.state.topic(&None).expect("default").conversation),
        vec!["read the notes", "are you there", "and here"]
    );
}

#[test]
fn what_was_heard_and_never_answered_is_answered_at_the_next_start() {
    let mut h = Harness::new();
    h.owner_says("read the notes");
    h.model_answers(vec![use_tool("t1")]);
    h.shut_down();
    h.owner_says("are you there");
    h.tool_returns(Ok(String::from("notes")));
    let marked = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .cloned()
        .map(|entry| (entry, true))
        .collect();

    let mut next = Harness::resumed(marked);
    next.goes_on();

    let calls = next.model_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(heard(calls[0]), vec!["read the notes", "are you there"]);
}

#[test]
fn a_start_after_the_last_word_was_answered_calls_no_model() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_answers(Vec::new());
    let marked = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .cloned()
        .map(|entry| (entry, true))
        .collect();

    let mut next = Harness::resumed(marked);
    next.goes_on();

    assert!(next.model_calls().is_empty());
}

#[test]
fn a_turn_cut_off_while_a_tool_ran_goes_on_and_is_told_the_outcome_is_unknown() {
    let mut h = Harness::new();
    h.owner_says("send the mail");
    h.model_answers(vec![use_tool("t1"), use_tool("t2")]);
    let run = h.running_tool();
    h.feed(Event::ToolDone {
        run,
        result: Ok(ToolOutput::from("sent")),
        asked_owner: false,
    });

    let next = h.restarted();

    let told = next.the_model_call();
    assert_eq!(tool_results(told).len(), 2);
    assert_eq!(errors(told).len(), 1);
    assert_eq!(errors(told)[0].1, CUT_OFF_CALL);
    assert!(
        next.effects
            .iter()
            .all(|effect| !matches!(effect, Effect::RunTool { .. })),
        "a call is never made again without the model"
    );
}

#[test]
fn a_turn_cut_off_after_its_tools_returned_goes_on_with_what_they_said() {
    let mut h = Harness::new();
    h.owner_says("send the mail");
    h.model_answers(vec![use_tool("t1")]);
    h.shut_down();
    h.tool_returns(Ok(String::from("sent")));

    let next = h.restarted();

    assert_eq!(tool_results(next.the_model_call()), vec!["t1"]);
    assert!(errors(next.the_model_call()).is_empty());
}

#[test]
fn a_turn_cut_off_on_another_pc_goes_on_here() {
    let mut h = Harness::new();
    h.owner_says("send the mail");
    h.model_answers(vec![use_tool("t1")]);
    let conversation = &h.state.topic(&None).expect("default").conversation;

    let mut next = Harness::resumed(conversation.iter().cloned().map(|e| (e, false)).collect());
    next.goes_on();

    assert_eq!(errors(next.the_model_call()), vec![("t1", CUT_OFF_CALL)]);
}

#[test]
fn what_the_pc_that_ran_a_cut_off_call_says_later_reaches_the_model_once() {
    let mut h = Harness::new();
    h.owner_says("send the mail");
    h.model_answers(vec![use_tool("t1")]);
    let mut next = h.restarted();
    next.model_answers(Vec::new());
    let late = || Event::ReturnedLate {
        topic: None,
        call: ToolCallId::new("t1"),
        result: Ok(ToolOutput::from("sent")),
        record: false,
        ack: Some(1),
    };

    next.feed(late());

    let told = next.the_model_call();
    assert_eq!(tool_results(told), vec!["t1", "t1"]);
    assert_eq!(errors(told).len(), 1);
    let ts = next.state.topic(&None).expect("default");
    assert_eq!(
        ts.flushed,
        ts.conversation.len(),
        "the other PC recorded it"
    );

    next.feed(late());

    assert!(next.model_calls().is_empty());
    assert!(matches!(
        next.effects.as_slice(),
        [Effect::Acknowledge(1, false)]
    ));
}

fn left_running(id: &str) -> ToolOutput {
    ToolOutput {
        running: Some(Running {
            id: id.to_owned(),
            pc: Some(String::from("work-pc")),
        }),
        ..ToolOutput::from("still running")
    }
}

fn awaited(h: &Harness) -> Vec<(&str, &str)> {
    h.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AwaitEnd { call, running, .. } => Some((call.as_str(), running.id.as_str())),
            _ => None,
        })
        .collect()
}

fn ends(call: &str) -> Event {
    Event::ReturnedLate {
        topic: None,
        call: ToolCallId::new(call),
        result: Ok(ToolOutput::from("built")),
        record: true,
        ack: None,
    }
}

impl Harness {
    fn leaves_running(&mut self, id: &str) {
        let run = self.running_tool();
        self.feed(Event::ToolDone {
            run,
            result: Ok(left_running(id)),
            asked_owner: false,
        });
    }
}

#[test]
fn what_a_call_left_running_ends_the_turn_and_calls_the_model_once_it_is_over() {
    let mut h = Harness::new();
    h.owner_says("build it");
    h.model_answers(vec![use_tool("t1")]);

    h.leaves_running("c1");

    assert_eq!(awaited(&h), [("t1", "c1")]);
    assert_eq!(tool_results(h.the_model_call()), vec!["t1"]);
    h.model_answers(Vec::new());
    assert!(!h.state.topic(&None).expect("default").working());

    h.feed(ends("t1"));

    assert_eq!(tool_results(h.the_model_call()), vec!["t1", "t1"]);
    let ts = h.state.topic(&None).expect("default");
    assert!(ts.flushed < ts.conversation.len(), "no one recorded it yet");
    h.model_answers(Vec::new());

    h.feed(ends("t1"));

    assert!(h.effects.is_empty(), "it ended once");
}

#[test]
fn hearing_twice_that_a_call_left_something_running_calls_the_model_once() {
    let mut h = Harness::new();
    h.owner_says("build it");
    h.model_answers(vec![use_tool("t1")]);
    h.leaves_running("c1");
    h.model_answers(Vec::new());

    h.feed(Event::ReturnedLate {
        topic: None,
        call: ToolCallId::new("t1"),
        result: Ok(left_running("c1")),
        record: false,
        ack: Some(7),
    });

    assert!(h.model_calls().is_empty());
    assert!(awaited(&h).is_empty());
    h.feed(ends("t1"));
    assert_eq!(tool_results(h.the_model_call()), vec!["t1", "t1"]);
}

#[test]
fn what_a_call_left_running_is_still_told_after_the_conversation_was_summarized() {
    let mut h = Harness::new();
    h.owner_says("build it");
    h.model_answers(vec![use_tool("t1")]);
    h.leaves_running("c1");
    h.model_answers(Vec::new());
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    h.summary_done(summary, "built something");
    assert_eq!(h.summarized().len(), 1);

    let mut next = h.restarted();

    assert_eq!(awaited(&next), [("t1", "c1")]);
    for main in [&mut h, &mut next] {
        main.feed(ends("t1"));
        assert_eq!(main.model_calls().len(), 1);
    }
}

#[test]
fn whoever_runs_the_main_session_next_waits_for_what_a_call_left_running() {
    let mut h = Harness::new();
    h.owner_says("build it");
    h.model_answers(vec![use_tool("t1")]);
    h.leaves_running("c1");
    h.model_answers(Vec::new());

    let mut next = h.restarted();

    assert_eq!(awaited(&next), [("t1", "c1")]);
    assert!(next.model_calls().is_empty());
    next.feed(ends("t1"));
    assert_eq!(tool_results(next.the_model_call()), vec!["t1", "t1"]);

    let after = next.restarted();

    assert!(awaited(&after).is_empty());
    assert_eq!(tool_results(after.the_model_call()), vec!["t1", "t1"]);
}

#[test]
fn a_call_cut_off_by_a_move_that_then_left_something_running_is_waited_for() {
    let mut h = Harness::new();
    h.owner_says("build it");
    h.model_answers(vec![use_tool("t1")]);
    let mut next = h.restarted();
    next.model_answers(Vec::new());

    next.feed(Event::ReturnedLate {
        topic: None,
        call: ToolCallId::new("t1"),
        result: Ok(left_running("c1")),
        record: false,
        ack: Some(1),
    });

    assert_eq!(awaited(&next), [("t1", "c1")]);
    next.model_answers(Vec::new());
    next.feed(ends("t1"));
    assert_eq!(tool_results(next.the_model_call()), vec!["t1", "t1", "t1"]);
}

#[test]
fn an_end_that_comes_while_the_model_thinks_is_answered_after_a_restart() {
    let mut h = Harness::new();
    h.owner_says("build it");
    h.model_answers(vec![use_tool("t1")]);
    h.leaves_running("c1");
    h.feed(ends("t1"));
    h.model_answers(Vec::new());
    assert_eq!(h.model_calls().len(), 1, "called again for the end");

    assert_eq!(h.restarted().model_calls().len(), 1);
}

#[test]
fn what_follows_the_end_of_a_command_is_asked_where_the_command_was() {
    let mut h = Harness::new();
    h.owner_says_on_slack("C-team", "build it");
    h.model_answers(vec![use_tool("t1")]);
    h.leaves_running("c1");
    h.model_answers(Vec::new());
    h.owner_says("hello");
    h.model_answers(Vec::new());

    h.feed(ends("t1"));
    h.model_answers(vec![use_tool("t2")]);

    let origin = h.effects.iter().find_map(|effect| match effect {
        Effect::RunTool { origin, .. } => origin.clone(),
        _ => None,
    });
    assert_eq!(origin.expect("an origin").address.channel, slack());
}

fn restarted_with_a_late_result(call: Action, result: ToolOutput) -> Harness {
    let mut h = Harness::new();
    h.owner_says("send the mail");
    h.model_answers(vec![call]);
    let mut there = h.restarted();
    there.model_answers(Vec::new());
    let ts = there.state.topic(&None).expect("default");
    let mut conversation = ts.conversation.clone();
    conversation.push(Entry::ToolReturned {
        call: ToolCallId::new("t1"),
        result: Ok(result),
    });
    let mut back = Harness::resumed(conversation.into_iter().map(|e| (e, true)).collect());
    back.goes_on();
    back
}

#[test]
fn what_a_cut_off_call_came_to_reaches_the_model_when_dotori_starts_again_before_it_could() {
    let mut back = restarted_with_a_late_result(use_tool("t1"), ToolOutput::from("sent"));

    assert_eq!(tool_results(back.the_model_call()), vec!["t1", "t1"]);

    back.model_answers(Vec::new());

    assert!(back.restarted().model_calls().is_empty());
}

#[test]
fn a_cut_off_call_that_only_asked_the_owner_does_not_call_the_model_when_it_comes_late() {
    let asked = ToolOutput {
        waits_for_owner: true,
        ..ToolOutput::from("asked")
    };

    let back = restarted_with_a_late_result(use_tool("t1"), asked);

    assert!(back.model_calls().is_empty());
}

#[test]
fn a_turn_that_only_asked_the_owner_does_not_go_on_by_itself() {
    let mut h = Harness::new();
    h.owner_says("buy it");
    h.model_answers(vec![use_named("t1", "ask_owner")]);
    h.tool_asks_the_owner();

    let next = h.restarted();

    assert!(next.model_calls().is_empty());
}

#[test]
fn a_turn_that_asked_the_owner_and_read_something_goes_on() {
    let mut h = Harness::new();
    h.owner_says("buy it");
    h.model_answers(vec![use_named("t1", "ask_owner"), use_tool("t2")]);
    h.shut_down();
    h.tool_returns(Ok(String::from("one")));
    h.tool_returns(Ok(String::from("two")));

    assert_eq!(h.restarted().model_calls().len(), 1);
}

#[test]
fn a_job_cut_off_with_dotori_is_told_to_the_model() {
    let mut h = Harness::new();
    h.delegated();
    h.shut_down();

    let next = h.restarted();

    assert!(next.the_model_call().iter().any(|entry| matches!(
        entry,
        Entry::SubSessionReturned { outcome: SubSessionOutcome::Failed(why), .. } if why == CUT_OFF
    )));
}

#[test]
fn a_job_that_came_back_during_the_last_model_call_is_still_answered_after_a_restart() {
    let mut h = Harness::new();
    let job = h.delegated();
    h.owner_says("any news?");
    h.sub_session_finishes(job);
    h.model_answers(vec![use_named("t1", "ask_owner")]);
    h.shut_down();
    h.tool_asks_the_owner();

    assert_eq!(h.restarted().model_calls().len(), 1);
}

#[test]
fn a_reminder_cut_off_by_a_restart_goes_out_again() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_writes_text_only();

    assert_eq!(h.restarted().model_calls().len(), 1);
}

#[test]
fn a_turn_the_model_failed_waits_for_the_owner_after_a_restart() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.model_answers(vec![use_tool("t1")]);
    h.tool_returns(Ok(String::from("notes")));
    let call = h.call_in_flight();
    h.answer(call, Err(ModelError::other("no route")));

    assert!(h.restarted().model_calls().is_empty());
}

#[test]
fn a_turn_an_older_dotori_closed_does_not_come_back() {
    let mut h = Harness::new();
    h.owner_says("send the mail");
    h.model_answers(vec![use_tool("t1")]);
    h.tool_returns(Err(ToolError::new(String::from("stopped by a restart"))));

    assert!(h.restarted().model_calls().is_empty());
}

#[test]
fn words_held_beside_a_cut_off_call_are_told_as_not_sent() {
    let mut h = Harness::new();
    h.owner_says("remember my birthday");
    let thread = h.thread_of("remember my birthday");
    h.model_answers_holding_words(vec![say(thread, "Kept it"), use_named("t1", "keep_fact")]);

    let next = h.restarted();

    assert_eq!(not_delivered(next.the_model_call()), vec!["Kept it"]);
    h.shut_down();
    assert_eq!(
        not_delivered(h.restarted().the_model_call()),
        vec!["Kept it"],
        "told once also when dotori said so as it stopped"
    );
}

#[test]
fn words_that_went_out_before_a_cut_off_card_are_not_told_as_unsent() {
    let mut h = Harness::new();
    h.owner_says("remember my birthday");
    let thread = h.thread_of("remember my birthday");
    let actions = vec![
        say(thread, "May I keep it?"),
        use_named("t1", "keep_on_card"),
        say(thread, "Kept it"),
    ];
    let beside = Beside::of(&actions, &Cards);
    h.model_answers_beside(actions, beside);

    assert_eq!(
        not_delivered(h.restarted().the_model_call()),
        vec!["Kept it"]
    );
}

#[test]
fn words_that_went_out_beside_a_cut_off_call_are_not_told_as_unsent() {
    let mut h = Harness::new();
    h.owner_says("find my flight");
    let thread = h.thread_of("find my flight");
    h.model_answers(vec![say(thread, "Looking"), use_tool("t1")]);

    assert!(not_delivered(h.restarted().the_model_call()).is_empty());
}

#[test]
fn a_turn_whose_calls_keep_stopping_dotori_is_left_to_the_owner() {
    let mut h = Harness::new();
    h.owner_says("open the big file");
    h.model_answers(vec![use_tool("t1")]);
    for n in 2..=3 {
        h = h.restarted();
        assert_eq!(h.model_calls().len(), 1);
        h.model_answers(vec![use_tool(&format!("t{n}"))]);
    }

    h = h.restarted();

    assert!(h.model_calls().is_empty());
    assert!(
        h.effects
            .iter()
            .any(|effect| matches!(effect, Effect::Failed { .. }))
    );
    assert!(h.restarted().model_calls().is_empty());
    h.feed(Event::Retry { topic: None });
    assert_eq!(h.model_calls().len(), 1, "the owner can still ask again");
}

#[test]
fn a_message_two_pcs_heard_apart_is_not_answered_again_at_the_next_start() {
    let mut h = Harness::new();
    h.owner_says("the seven o'clock briefing");
    h.model_answers(Vec::new());
    let mut marked: Vec<(Entry, bool)> = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .cloned()
        .map(|entry| (entry, true))
        .collect();
    let elsewhere = (marked[0].0.clone(), false);
    marked.push(elsewhere);

    let mut next = Harness::resumed(marked);
    next.goes_on();

    assert!(next.model_calls().is_empty());
    assert_eq!(
        heard(&next.state.topic(&None).expect("default").conversation),
        ["the seven o'clock briefing"]
    );
}

#[test]
fn a_reply_keeps_its_place_when_a_message_heard_twice_is_left_out() {
    let mut h = Harness::new();
    h.owner_says("first");
    h.model_answers(Vec::new());
    h.owner_says("second");
    h.model_answers(Vec::new());
    let mut marked: Vec<(Entry, bool)> = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .cloned()
        .map(|entry| (entry, true))
        .collect();
    let kept: Vec<Entry> = marked.iter().map(|(entry, _)| entry.clone()).collect();
    marked.insert(1, (marked[0].0.clone(), false));
    for (entry, _) in &mut marked[2..] {
        if let Entry::Acted { answered, .. } = entry {
            *answered += 1;
        }
    }

    let next = Harness::resumed(marked);

    assert_eq!(next.state.topic(&None).expect("default").conversation, kept);
}

#[test]
fn shutdown_cancels_the_call_in_flight() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let call = h.call_in_flight();

    h.shut_down();

    assert_eq!(h.cancelled(), vec![call]);
    assert!(h.stopped());
}

#[test]
fn app_window_shows_traffic_of_other_channels() {
    let mut h = Harness::new();
    h.owner_says("hello");
    assert!(h.shown().is_empty());

    h.model_answers(Vec::new());
    h.owner_says_on_slack("general", "lunch at noon?");

    let shown = h.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].address.channel, slack());
    assert_eq!(shown[0].address.place, Place::new("general"));
    assert_eq!(shown[0].who, "me");
    assert_eq!(shown[0].text, "lunch at noon?");

    let general = h.thread_of("lunch at noon?");
    h.model_answers(vec![say(general, "sure")]);
    h.feed(Event::DeliveryDone {
        topic: None,
        thread: general,
        place: Place::new("general"),
        text: String::from("sure"),
        files: Vec::new(),
        before_card: false,
        result: Ok(()),
    });

    let shown = h.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].address.channel, slack());
    assert_eq!(shown[0].text, "sure");

    let owner = h.thread_of("hello");
    h.feed(Event::DeliveryDone {
        topic: None,
        thread: owner,
        place: Place::new("main"),
        text: String::from("hi"),
        files: Vec::new(),
        before_card: false,
        result: Ok(()),
    });
    assert!(h.shown().is_empty());
}

#[test]
fn an_answer_a_room_never_got_shows_on_the_app_and_one_that_moved_does_not() {
    for (detail, shown) in [("offline", vec!["sure"]), (MOVED, vec![])] {
        let mut h = Harness::new();
        h.owner_says_on_slack("general", "lunch at noon?");
        let general = h.thread_of("lunch at noon?");
        h.model_answers(vec![say(general, "sure")]);

        h.feed(Event::DeliveryDone {
            topic: None,
            thread: general,
            place: Place::new("general"),
            text: String::from("sure"),
            files: Vec::new(),
            before_card: false,
            result: Err(ChannelError {
                detail: String::from(detail),
            }),
        });

        let texts: Vec<String> = h
            .shown()
            .into_iter()
            .map(|line| line.text.clone())
            .collect();
        assert_eq!(texts, shown, "{detail}");
        assert_eq!(
            not_delivered(&h.state.topic(&None).expect("default").conversation),
            ["sure"]
        );
    }
}

#[test]
fn reply_to_an_unknown_thread_is_refused() {
    let mut h = Harness::new();
    h.owner_says("hello");

    h.model_answers(vec![say(ThreadRef::new(99), "hi")]);

    assert!(h.deliveries().is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::Refused(Action::Say { content, .. })) if content.as_str() == "hi"
    ));
}

#[test]
fn a_job_that_did_not_start_calls_the_model_that_waited_for_it() {
    let mut h = Harness::new();
    h.owner_says("book a table");
    let main = h.thread_of("book a table");
    h.model_answers(vec![
        say(main, "on it"),
        Action::Delegate(SubSessionSpec {
            title: String::from("booking"),
            brief: String::from("book a table for two"),
            ..SubSessionSpec::default()
        }),
    ]);
    let sub_session = h
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SpawnSubSession { sub_session, .. } => Some(*sub_session),
            _ => None,
        })
        .expect("sub-session spawned");
    assert!(h.model_calls().is_empty(), "it waits for the job");

    h.feed(Event::SubSessionDone {
        sub_session,
        reply: SubSessionOutcome::Failed(String::from("no PC could take it")).into(),
    });

    assert_eq!(h.model_calls().len(), 1);
}

#[test]
fn sub_session_outcome_joins_the_next_call() {
    let mut h = Harness::new();
    h.owner_says("book a table");
    h.model_answers(vec![Action::Delegate(SubSessionSpec {
        title: String::from("booking"),
        brief: String::from("book a table for two"),
        ..SubSessionSpec::default()
    })]);
    let sub_session = h
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SpawnSubSession { sub_session, .. } => Some(*sub_session),
            _ => None,
        })
        .expect("sub-session spawned");
    assert!(h.model_calls().is_empty());

    h.owner_says("and remind me at six");
    h.feed(Event::SubSessionDone {
        sub_session,
        reply: SubSessionOutcome::Finished(String::from("booked")).into(),
    });

    assert!(h.cancelled().is_empty());
    assert!(h.model_calls().is_empty());

    h.model_answers(Vec::new());

    let conversation = h.the_model_call();
    assert!(conversation.iter().any(|entry| matches!(
        entry,
        Entry::SubSessionReturned { outcome: SubSessionOutcome::Finished(text), .. } if text == "booked"
    )));
}

#[test]
fn a_job_whose_pc_is_gone_for_a_while_is_told_once_where_it_was_asked() {
    let mut h = Harness::new();
    h.owner_says_on_slack("C1/10.5", "book a table");
    let sub_session = hand_out(&mut h, "table");
    h.owner_says_on_slack_alone("D1", "hello");
    h.model_answers(Vec::new());
    let spec = h.state.topic(&None).expect("default").sub_sessions[&sub_session].clone();
    let away = |h: &mut Harness| {
        h.feed(Event::SubSessionAway {
            spec: spec.clone(),
            pc: String::from("work"),
        });
    };

    away(&mut h);
    assert!(matches!(
        h.the_model_call().last(),
        Some(Entry::SubSessionAway { pc, .. }) if pc == "work"
    ));
    h.model_answers(vec![use_tool("t1")]);
    assert_eq!(rooms_of_calls(&h), [Some(("C1/10.5", false))]);
    h.tool_returns(Ok(String::from("ok")));
    h.model_answers(Vec::new());

    away(&mut h);
    assert!(h.model_calls().is_empty(), "the owner heard it already");

    h.sub_session_finishes(sub_session);
    assert_eq!(h.model_calls().len(), 1, "its result still comes");
    h.model_answers(Vec::new());
    away(&mut h);
    assert!(h.model_calls().is_empty(), "it has its result");
}

#[test]
fn reply_records_how_much_of_the_conversation_it_answered() {
    let mut h = Harness::new();
    let sub_session = h.delegated();
    h.owner_says("hello");
    h.sub_session_finishes(sub_session);

    h.model_answers(Vec::new());

    let answered: Vec<usize> = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::Acted { answered, .. } => Some(*answered),
            _ => None,
        })
        .collect();
    assert_eq!(answered, vec![1, 3]);
}

#[test]
fn a_heard_message_keeps_who_could_read_its_room() {
    let mut h = Harness::new();
    h.owner_says_on_slack("general", "what is on my calendar");

    let audience = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .find_map(|entry| match entry {
            Entry::Heard { message, .. } => message.audience.clone(),
            _ => None,
        });
    assert_eq!(
        audience,
        Some(Audience::People {
            some: vec![String::from("Mina")],
            total: 2,
        })
    );
}

#[test]
fn a_private_reply_goes_to_the_owners_own_room_on_that_channel() {
    let mut h = Harness::new();
    h.owner_says_on_slack("general", "what is on my calendar");
    let general = h.thread_of("what is on my calendar");

    h.model_answers(vec![
        say(general, "I sent it to you directly"),
        Action::Say {
            thread: general,
            content: Content::parse(String::from("dentist at 3")).expect("words"),
            privately: true,
        },
    ]);

    let deliveries = h.deliveries();
    assert_eq!(deliveries.len(), 2);
    assert_eq!(deliveries[0].0.place, Place::new("general"));
    assert_eq!(deliveries[1].0.channel, slack());
    assert_eq!(deliveries[1].0.place, Place::new("D-owner"));
    assert_eq!(deliveries[1].1, "dentist at 3");
}

#[test]
fn a_private_reply_shows_on_the_app_where_it_went() {
    let mut h = Harness::new();
    h.owner_says_on_slack("general", "what is on my calendar");
    let general = h.thread_of("what is on my calendar");
    h.model_answers(vec![Action::Say {
        thread: general,
        content: Content::parse(String::from("dentist at 3")).expect("words"),
        privately: true,
    }]);

    h.feed(Event::DeliveryDone {
        topic: None,
        thread: general,
        place: Place::new("D-owner"),
        text: String::from("dentist at 3"),
        files: Vec::new(),
        before_card: false,
        result: Ok(()),
    });

    let shown = h.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].address.channel, slack());
    assert_eq!(shown[0].address.place, Place::new("D-owner"));
}

#[test]
fn a_tool_call_carries_the_room_the_owner_last_spoke_in() {
    let mut h = Harness::new();
    h.owner_says("hello");
    h.owner_says_on_slack("C1/10.5", "send it");
    h.model_answers(vec![use_tool("t1")]);

    let origins: Vec<&Option<Origin>> = h
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::RunTool { origin, .. } => Some(origin),
            _ => None,
        })
        .collect();

    assert_eq!(
        origins,
        [&Some(Origin {
            address: Address {
                channel: slack(),
                place: Place::new("C1/10.5"),
            },
            owner: String::from("me"),
            audience: Some(Audience::People {
                some: vec![String::from("Mina")],
                total: 2,
            }),
        })]
    );
}

fn hand_out(h: &mut Harness, id: &str) -> SubSessionId {
    h.model_answers(vec![Action::Delegate(SubSessionSpec {
        id: String::from(id),
        title: String::from("booking"),
        brief: String::from("book a table for two"),
        ..SubSessionSpec::default()
    })]);
    h.effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SpawnSubSession { sub_session, .. } => Some(*sub_session),
            _ => None,
        })
        .expect("sub-session spawned")
}

fn rooms_of_calls(h: &Harness) -> Vec<Option<(&str, bool)>> {
    h.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::RunTool { origin, .. } => Some(origin.as_ref().map(|origin| {
                (
                    origin.address.place.as_str(),
                    origin.audience == Some(Audience::Owner),
                )
            })),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tool_call_after_a_sub_session_returned_carries_the_room_the_job_was_asked_in() {
    let mut h = Harness::new();
    h.owner_says_on_slack_alone("D1", "book a table");
    let sub_session = hand_out(&mut h, "table");
    h.owner_says_on_slack("C1/10.5", "hello");
    h.model_answers(Vec::new());
    h.sub_session_finishes(sub_session);
    h.model_answers(vec![use_tool("t1")]);

    assert_eq!(rooms_of_calls(&h), [Some(("D1", true))]);
}

#[test]
fn a_job_asked_for_in_a_shared_room_stays_of_that_room_after_it_returned() {
    let mut h = Harness::new();
    h.owner_says_on_slack("C1/10.5", "book a table");
    let sub_session = hand_out(&mut h, "table");
    h.owner_says_on_slack_alone("D1", "hello");
    h.model_answers(Vec::new());
    h.sub_session_finishes(sub_session);
    h.model_answers(vec![use_tool("t1")]);

    assert_eq!(rooms_of_calls(&h), [Some(("C1/10.5", false))]);
}

#[test]
fn a_turn_with_a_job_of_a_shared_room_stays_of_that_room_when_another_job_or_word_joins() {
    for shared_first in [true, false] {
        let mut h = Harness::new();
        h.owner_says_on_slack("C1/10.5", "book a table");
        let shared = hand_out(&mut h, "table");
        h.effects.clear();
        h.owner_says_on_slack_alone("D1", "book a trip");
        let alone = hand_out(&mut h, "trip");
        let (first, second) = if shared_first {
            (shared, alone)
        } else {
            (alone, shared)
        };
        h.sub_session_finishes(first);
        h.model_answers(vec![use_tool("t1")]);
        h.sub_session_finishes(second);
        h.tool_returns(Ok(String::from("read")));
        h.effects.clear();
        h.model_answers(vec![use_tool("t2")]);

        assert_eq!(rooms_of_calls(&h), [Some(("C1/10.5", false))]);
    }

    let mut h = Harness::new();
    h.owner_says_on_slack("C1/10.5", "book a table");
    let shared = hand_out(&mut h, "table");
    h.owner_types("pass it on");
    h.sub_session_finishes(shared);
    h.gather_fires();
    h.model_answers(vec![use_tool("t1")]);

    assert_eq!(rooms_of_calls(&h), [Some(("C1/10.5", false))]);
}

#[test]
fn a_turn_with_jobs_of_two_shared_rooms_is_of_the_one_that_returned_last() {
    let mut h = Harness::new();
    h.owner_says_on_slack("C1", "book a table");
    let first = hand_out(&mut h, "table");
    h.effects.clear();
    h.owner_says_on_slack("C2", "book a trip");
    let second = hand_out(&mut h, "trip");
    h.sub_session_finishes(second);
    h.model_answers(vec![use_tool("t1")]);
    h.sub_session_finishes(first);
    h.tool_returns(Ok(String::from("read")));
    h.effects.clear();
    h.model_answers(vec![use_tool("t2")]);

    assert_eq!(rooms_of_calls(&h), [Some(("C1", false))]);
}

#[test]
fn a_tool_call_for_a_message_heard_just_before_another_job_returned_carries_its_room() {
    let mut h = Harness::new();
    h.owner_says("book a table");
    let sub_session = hand_out(&mut h, "table");
    h.owner_types_on_slack("C1/10.5", "pass it on");
    h.sub_session_finishes(sub_session);
    h.gather_fires();
    h.model_answers(vec![use_tool("t1")]);

    assert_eq!(rooms_of_calls(&h), [Some(("C1/10.5", false))]);
}

#[test]
fn a_heard_message_keeps_the_time_it_came_in() {
    let mut h = Harness::new();

    h.owner_says("hi");

    let at = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .find_map(|entry| match entry {
            Entry::Heard { message, .. } => message.at,
            _ => None,
        });
    assert_eq!(at, Some(SystemTime::UNIX_EPOCH));
}

fn heard_at(h: &Harness, text: &str, at: Option<SystemTime>) -> Entry {
    let mut entry = h
        .state
        .topic(&None).expect("default").conversation
        .iter()
        .find(|entry| matches!(entry, Entry::Heard { message, .. } if message.content.as_str() == text))
        .expect("message was heard")
        .clone();
    if let Entry::Heard { message, .. } = &mut entry {
        message.at = at;
    }
    entry
}

#[test]
fn a_forgotten_message_is_not_in_what_the_next_model_call_sees() {
    let mut h = Harness::new();
    h.owner_says("my card number is 1234");
    h.model_answers(Vec::new());
    let erased = heard_at(&h, "my card number is 1234", Some(SystemTime::UNIX_EPOCH));

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });
    assert!(h.effects.is_empty(), "forgetting does nothing else");
    h.owner_says("what is my name?");

    assert_eq!(heard(h.the_model_call()), vec!["what is my name?"]);
}

#[test]
fn a_heard_message_is_forgotten_by_its_channel_and_id_whatever_time_it_carries() {
    let mut h = Harness::new();
    h.owner_says("hi");
    let later = SystemTime::UNIX_EPOCH + Duration::from_secs(60);
    let erased = heard_at(&h, "hi", Some(later));

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    assert!(
        h.state
            .topic(&None)
            .expect("default")
            .conversation
            .is_empty()
    );
}

#[test]
fn a_reply_still_follows_the_message_it_answered_after_an_earlier_one_is_forgotten() {
    let mut h = Harness::new();
    h.owner_says("my card number is 1234");
    h.model_answers(Vec::new());
    h.owner_says("book a table");
    let thread = h.thread_of("book a table");
    h.model_answers(vec![say(thread, "booked")]);
    let erased = heard_at(&h, "my card number is 1234", None);

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    let answered: Vec<usize> = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::Acted { answered, .. } => Some(*answered),
            _ => None,
        })
        .collect();
    assert_eq!(answered, vec![0, 2]);
}

#[test]
fn a_reply_is_forgotten_as_the_record_keeps_it_after_an_earlier_forget_moved_it() {
    let mut h = Harness::new();
    h.owner_says("my card number is 1234");
    h.model_answers(Vec::new());
    h.owner_says("book a table");
    let thread = h.thread_of("book a table");
    h.model_answers(vec![say(thread, "booked")]);
    let recorded = h
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .rfind(|entry| matches!(entry, Entry::Acted { .. }))
        .expect("the reply was recorded")
        .clone();
    let erased = heard_at(&h, "my card number is 1234", None);
    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    h.feed(Event::Forgotten {
        entries: vec![recorded],
    });

    assert!(
        !h.state
            .topic(&None)
            .expect("default")
            .conversation
            .iter()
            .any(|entry| matches!(entry, Entry::Acted { actions, .. } if !actions.is_empty()))
    );
}

#[test]
fn a_model_call_in_flight_still_answers_the_right_entries_after_a_forget() {
    let mut h = Harness::new();
    h.owner_says("my card number is 1234");
    h.model_answers(Vec::new());
    h.owner_says("book a table");
    let thread = h.thread_of("book a table");
    let erased = heard_at(&h, "my card number is 1234", None);

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });
    h.model_answers(vec![say(thread, "booked")]);

    assert_eq!(h.deliveries().len(), 1);
    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::Acted { answered: 2, .. })
    ));
}

#[test]
fn forgetting_an_entry_that_is_not_in_the_conversation_changes_nothing() {
    let mut h = Harness::new();
    h.owner_says("hi");
    let before = h.state.topic(&None).expect("default").conversation.clone();
    let stranger = Entry::ModelFailed {
        failure: Failure::Other,
        detail: String::from("never happened"),
    };

    h.feed(Event::Forgotten {
        entries: vec![stranger],
    });

    assert_eq!(h.state.topic(&None).expect("default").conversation, before);
}

#[test]
fn a_long_conversation_starts_a_summary_when_a_reply_finishes() {
    let mut h = Harness::new();
    h.long_talk(2);
    assert!(h.summaries().is_empty());
    h.owner_says(&long_text(2));
    assert!(h.summaries().is_empty());

    h.model_answers(Vec::new());

    let (_, request) = h.the_summary();
    assert_eq!(request.previous, None);
    assert_eq!(request.conversation.len(), 4);
    assert_eq!(request.time_zone, None);
    match &h.state.topic(&None).expect("default").summarizing {
        Summarizing::Running { kept, .. } => assert_eq!(kept.id.as_str(), "m3"),
        _ => panic!("a summary is running"),
    }
    assert!(!h.state.topic(&None).expect("default").working());
}

#[test]
fn a_failed_reply_that_ends_the_turn_starts_a_summary_too() {
    let mut h = Harness::new();
    h.long_talk(2);
    h.owner_says(&long_text(2));
    let call = h.call_in_flight();

    h.answer(call, Err(ModelError::other("overloaded")));

    h.the_summary();
}

#[test]
fn no_summary_starts_while_the_model_is_thinking() {
    let mut h = Harness::new();
    h.long_talk(2);

    h.owner_says(&long_text(2));

    assert!(h.summaries().is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Idle
    ));
}

#[test]
fn no_summary_starts_while_tools_run_but_one_starts_when_the_turn_ends() {
    let mut h = Harness::new();
    h.long_talk(2);
    h.owner_says(&long_text(2));

    h.model_answers(vec![use_tool("t1")]);
    assert!(h.summaries().is_empty());
    h.tool_returns(Ok(String::from("done")));
    assert!(h.summaries().is_empty());
    h.model_answers(Vec::new());

    h.the_summary();
}

#[test]
fn the_result_is_recorded_and_the_next_call_carries_it() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();

    h.summary_done(summary, "earlier things");

    assert!(h.effects.is_empty());
    assert_eq!(h.summarized(), vec![("m3", "earlier things")]);
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Idle
    ));
    h.owner_says("hello");
    let call = h.the_model_call();
    assert!(
        call.iter()
            .any(|entry| matches!(entry, Entry::Summarized { .. }))
    );
}

#[test]
fn a_summary_done_twice_or_with_an_unknown_id_changes_nothing() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    let unknown = h.state.ids.next_summary();

    h.summary_done(unknown, "from nowhere");
    assert!(h.summarized().is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Running { .. }
    ));
    h.summary_done(summary, "earlier things");
    h.summary_done(summary, "again");

    assert_eq!(h.summarized(), vec![("m3", "earlier things")]);
}

#[test]
fn an_owner_message_during_a_summary_is_answered_as_usual() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();

    h.owner_says("what time is it?");

    assert!(h.cancelled().is_empty());
    h.the_model_call();
    let thread = h.thread_of("what time is it?");
    h.summary_done(summary, "earlier things");
    h.model_answers(vec![say(thread, "noon")]);
    assert_eq!(h.deliveries().len(), 1);
    assert_eq!(h.summarized(), vec![("m3", "earlier things")]);
    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::Acted { .. })
    ));
}

#[test]
fn a_smaller_room_starts_a_summary_sooner() {
    let mut h = Harness::new();
    h.state.room = Room::for_window(70_000, 10_000);
    h.owner_says(&"가".repeat(20_000));
    h.model_answers(Vec::new());
    assert!(h.summaries().is_empty());

    h.owner_says(&"나".repeat(20_000));
    h.model_answers(Vec::new());

    let (_, request) = h.the_summary();
    assert_eq!(heard(&request.conversation), vec!["가".repeat(20_000)]);
}

#[test]
fn a_failed_summary_records_nothing_and_waits_for_a_step_more_before_trying_again() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();

    h.feed(Event::SummaryDone {
        summary,
        result: Err(ModelError::other("overloaded")),
    });
    assert!(h.summarized().is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Failed { .. }
    ));
    h.owner_says(&"나".repeat(Room::DEFAULT.step() / 3));
    h.model_answers(Vec::new());
    assert!(h.summaries().is_empty());
    h.owner_says(&"다".repeat(Room::DEFAULT.step() / 3));
    h.model_answers(Vec::new());

    h.the_summary();
}

#[test]
fn erasing_during_a_summary_drops_its_result() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    let erased = heard_at(&h, &long_text(0), None);

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Idle
    ));
    h.summary_done(summary, "earlier things");

    assert!(h.summarized().is_empty());
}

#[test]
fn erasing_removes_the_summaries_after_the_erased_record() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    h.summary_done(summary, "earlier things");
    h.owner_says("hello");
    h.model_answers(Vec::new());
    let erased = heard_at(&h, &long_text(2), None);

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    assert!(h.summarized().is_empty());
}

#[test]
fn erasing_after_a_summary_keeps_it() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    h.summary_done(summary, "earlier things");
    h.owner_says("hello");
    h.model_answers(Vec::new());
    let erased = heard_at(&h, "hello", None);

    h.feed(Event::Forgotten {
        entries: vec![erased],
    });

    assert_eq!(h.summarized(), vec![("m3", "earlier things")]);
}

#[test]
fn no_summary_starts_while_stopping() {
    let mut h = Harness::new();
    h.long_talk(2);
    h.owner_says(&long_text(2));
    let call = h.call_in_flight();

    h.shut_down();
    assert!(h.summaries().is_empty());
    h.answer(
        call,
        Ok(ModelReply {
            actions: Vec::new(),
            trace: None,
            unsent: None,
            more: false,
        }),
    );

    assert!(h.summaries().is_empty());
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Idle
    ));
}

#[test]
fn a_reply_of_text_alone_calls_the_model_once_more() {
    let mut h = Harness::new();
    h.owner_says("will the exam change");

    h.model_writes_text_only();

    assert_eq!(
        h.model_calls().len(),
        1,
        "the model hears its text went nowhere"
    );
    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::Unsent { text }) if text == "mostly the same"
    ));
    let thread = h.thread_of("will the exam change");
    h.model_answers(vec![say(thread, "mostly the same")]);
    assert!(matches!(
        h.state.topic(&None).expect("default").phase,
        Phase::Idle
    ));
}

#[test]
fn a_second_reply_of_text_alone_ends_the_turn() {
    let mut h = Harness::new();
    h.owner_says("will the exam change");
    h.model_writes_text_only();

    h.model_writes_text_only();

    assert!(h.model_calls().is_empty(), "one reminder is enough");
    assert!(matches!(
        h.state.topic(&None).expect("default").phase,
        Phase::Idle
    ));
    assert_eq!(
        unsent(&h),
        1,
        "only the text the model was asked about again is kept as unsent, so no stale note \
         waits for the next message"
    );
}

fn unsent(h: &Harness) -> usize {
    h.state
        .topic(&None)
        .expect("default")
        .conversation
        .iter()
        .filter(|entry| matches!(entry, Entry::Unsent { .. }))
        .count()
}

#[test]
fn the_next_message_gets_its_own_reminder() {
    let mut h = Harness::new();
    h.owner_says("will the exam change");
    h.model_writes_text_only();
    h.model_writes_text_only();
    h.owner_says("hello?");

    h.model_writes_text_only();

    assert_eq!(h.model_calls().len(), 1);
}

#[test]
fn filler_after_the_answer_went_out_ends_the_turn_unasked() {
    let mut h = Harness::new();
    h.owner_says("call me Sora");
    let thread = h.thread_of("call me Sora");
    h.model_answers(vec![say(thread, "Got it, Sora."), use_tool("t1")]);
    h.tool_returns(Ok(String::from("kept")));

    h.model_writes_only(".");

    assert!(h.model_calls().is_empty(), "\".\" holds nothing to send");
    assert!(matches!(
        h.state.topic(&None).expect("default").phase,
        Phase::Idle
    ));
    assert_eq!(unsent(&h), 0);
}

#[test]
fn a_remark_beside_an_end_after_a_topics_answer_ends_the_turn_unasked() {
    let mut h = Harness::new();
    topic_answers(&mut h, "The lake is open until nine.");

    h.model_ends_beside("Nothing to add to that.");

    assert!(h.model_calls().is_empty());
    assert_eq!(unsent(&h), 0);
}

#[test]
fn an_end_after_the_answer_went_out_ends_the_turn_unasked() {
    let mut h = Harness::new();
    h.owner_says("call me Sora");
    let thread = h.thread_of("call me Sora");
    h.model_says_there_is_more(vec![say(thread, "Got it, Sora.")]);

    h.model_ends_beside("That was all.");

    assert!(h.model_calls().is_empty());
    assert_eq!(unsent(&h), 0);
}

#[test]
fn a_remark_beside_an_end_after_a_held_back_retelling_ends_the_turn_unasked() {
    let (mut h, main, _) = asked_and_answered();
    h.model_answers(vec![say(main, RETELLING)]);

    h.model_ends_beside("Nothing to add to that.");

    assert!(h.model_calls().is_empty());
    assert_eq!(unsent(&h), 0);
}

#[test]
fn a_remark_beside_an_end_is_asked_about_when_the_words_before_it_did_not_arrive() {
    let mut h = Harness::new();
    h.owner_says("call me Sora");
    let thread = h.thread_of("call me Sora");
    h.model_says_there_is_more(vec![say(thread, "Got it, Sora.")]);
    h.feed(Event::DeliveryDone {
        topic: None,
        thread,
        place: Place::new("main"),
        text: String::from("Got it, Sora."),
        files: Vec::new(),
        before_card: false,
        result: Err(ChannelError {
            detail: String::from("window closed"),
        }),
    });

    h.model_ends_beside("That did not reach you.");

    assert_eq!(h.model_calls().len(), 1);
}

#[test]
fn a_remark_beside_an_end_after_a_channel_told_its_progress_ends_the_turn_unasked() {
    let trips = Some(String::from("trips"));
    for works_between in [false, true] {
        let mut h = Harness::new();
        h.topic = trips.clone();
        let incoming = Incoming {
            topic: trips.clone(),
            ..h.incoming("req:default:1", "topic", "compare three rooms")
        };
        h.feed(Event::Received {
            channel: ChannelId::parse(TOPIC).expect("valid"),
            incoming,
            at: SystemTime::UNIX_EPOCH,
            host: None,
        });
        h.gather_fires();
        let thread = h.thread_of("compare three rooms");
        h.model_says_there_is_more(vec![say(thread, "I read two pages so far.")]);
        if works_between {
            h.model_answers(vec![use_tool("t1"), say(thread, "Checking the third.")]);
            h.tool_returns(Ok(String::from("done")));
            h.model_says_there_is_more(vec![say(thread, "Three pages are read.")]);
        }
        h.effects.clear();

        h.model_ends_beside("(progress shared, nothing to add)");

        assert!(h.model_calls().is_empty());
        assert!(!h.state.topic(&trips).expect("the channel").working());
    }
}

#[test]
fn a_promise_about_a_job_that_runs_does_not_call_the_model_again() {
    let mut h = Harness::new();
    h.owner_says("book a table");
    let thread = h.thread_of("book a table");
    h.model_answers(vec![Action::Delegate(SubSessionSpec {
        title: String::from("booking"),
        brief: String::from("book a table"),
        ..SubSessionSpec::default()
    })]);
    h.owner_says("is it booked");

    h.model_answers(vec![say(thread, "Not yet. You will hear when it is.")]);

    assert!(h.model_calls().is_empty());
    assert!(!h.state.topic(&None).expect("default").working());
}

#[test]
fn an_answer_written_beside_an_end_is_asked_about_when_the_owner_heard_nothing() {
    let mut h = Harness::new();
    h.owner_says("when does the lake close");
    h.model_ends_beside("At nine.");
    assert_eq!(h.model_calls().len(), 1, "the owner waits for it");

    let mut h = Harness::new();
    h.owner_says("when does the lake close");
    let thread = h.thread_of("when does the lake close");
    h.model_answers(vec![say(thread, "Let me look."), use_tool("t1")]);
    h.tool_returns(Ok(String::from("21:00")));
    h.model_ends_beside("At nine.");
    assert_eq!(h.model_calls().len(), 1, "only the line before it went out");
}

#[test]
fn text_a_say_of_this_turn_already_holds_ends_the_turn_unasked() {
    let mut h = Harness::new();
    h.owner_says("call me Sora");
    let thread = h.thread_of("call me Sora");
    h.model_answers(vec![
        say(thread, "Got it, Sora. I will call you that."),
        use_tool("t1"),
    ]);
    h.tool_returns(Ok(String::from("kept")));

    h.model_writes_only("I will call you that.");

    assert!(h.model_calls().is_empty());
    assert_eq!(unsent(&h), 0);
}

#[test]
fn a_say_before_the_heard_message_does_not_count() {
    let mut h = Harness::new();
    h.owner_says("call me Sora");
    let thread = h.thread_of("call me Sora");
    h.model_answers(vec![say(thread, "Got it, Sora.")]);
    h.owner_says("say it again");

    h.model_writes_only("Got it, Sora.");

    assert_eq!(h.model_calls().len(), 1);
}

#[test]
fn a_summary_is_asked_as_the_next_turn_of_the_conversation_it_covers() {
    let mut h = Harness::new();
    h.long_talk(3);

    let (_, request) = h.the_summary();

    let branch = request.branch.as_ref().expect("asked as the next turn");
    assert_eq!(
        branch.request.conversation,
        h.state.topic(&None).expect("default").conversation
    );
    assert_eq!(branch.kept.id.as_str(), "m3");
    assert!(branch.request.tools.is_empty());
}

#[test]
fn a_quiet_conversation_worth_summarizing_is_summarized_as_its_next_turn() {
    let mut h = Harness::new();
    h.owner_says(&quiet_text());
    h.model_answers(Vec::new());
    h.owner_says("short");
    h.model_answers(Vec::new());
    assert!(h.summaries().is_empty());

    h.feed(Event::Quiet { topic: None });

    let (_, request) = h.the_summary();
    assert_eq!(heard(&request.conversation), vec![quiet_text()]);
    assert_eq!(
        request
            .branch
            .as_ref()
            .expect("a branch")
            .request
            .conversation,
        h.state.topic(&None).expect("default").conversation
    );
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Running {
            reason: Reason::Quiet,
            ..
        }
    ));
}

#[test]
fn a_quiet_conversation_too_short_to_pay_for_a_summary_is_left_alone() {
    let mut h = Harness::new();
    h.owner_says("hi");
    h.model_answers(Vec::new());
    h.owner_says("short");
    h.model_answers(Vec::new());

    h.feed(Event::Quiet { topic: None });

    assert!(h.summaries().is_empty());
}

#[test]
fn quiet_while_the_model_thinks_starts_no_summary() {
    let mut h = Harness::new();
    h.owner_says(&quiet_text());
    h.model_answers(Vec::new());
    h.owner_says("short");

    h.feed(Event::Quiet { topic: None });

    assert!(h.summaries().is_empty());
}

#[test]
fn a_quiet_summary_is_dropped_when_a_reply_is_asked_before_it_returns() {
    let mut h = Harness::new();
    h.owner_says(&quiet_text());
    h.model_answers(Vec::new());
    h.owner_says("short");
    h.model_answers(Vec::new());
    h.feed(Event::Quiet { topic: None });
    let (summary, _) = h.the_summary();

    h.owner_says("back again");
    assert!(matches!(
        h.state.topic(&None).expect("default").summarizing,
        Summarizing::Idle
    ));
    h.summary_done(summary, "earlier things");

    assert!(h.summarized().is_empty());
}

#[test]
fn a_summary_for_a_full_conversation_is_kept_when_a_reply_is_asked_before_it_returns() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();

    h.owner_says("back again");
    h.summary_done(summary, "earlier things");

    assert_eq!(h.summarized(), vec![("m3", "earlier things")]);
}

#[test]
fn a_dropped_quiet_summary_is_stopped_too() {
    let mut h = Harness::new();
    h.owner_says(&quiet_text());
    h.model_answers(Vec::new());
    h.owner_says("short");
    h.model_answers(Vec::new());
    h.feed(Event::Quiet { topic: None });
    let (summary, _) = h.the_summary();

    h.owner_types("back again");
    h.gather_fires();

    assert!(
        h.effects
            .iter()
            .any(|effect| matches!(effect, Effect::CancelSummary(stopped) if *stopped == summary))
    );
}

#[test]
fn the_window_gets_the_words_and_files_together() {
    let mut h = Harness::new();
    h.owner_says("send me the report");
    let main = h.thread_of("send me the report");
    let report = Attachment {
        path: String::from("/home/me/report.pdf"),
        size: 10,
        modified_ms: 1,
        image: None,
        pc: None,
    };

    h.model_answers(vec![Action::Say {
        thread: main,
        content: Content::with_attachments("here it is", vec![report.clone()]).expect("said"),
        privately: false,
    }]);

    let deliveries: Vec<(String, Vec<Attachment>)> = h
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Deliver { content, .. } => {
                Some((content.as_str().to_owned(), content.attachments().to_vec()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(deliveries, vec![(String::from("here it is"), vec![report])]);
}

#[test]
fn files_go_after_the_text_as_a_delivery_of_their_own() {
    let mut h = Harness::new();
    h.owner_says_on_slack_alone("me", "send me the report");
    let me = h.thread_of("send me the report");
    let report = Attachment {
        path: String::from("/home/me/report.pdf"),
        size: 10,
        modified_ms: 1,
        image: None,
        pc: None,
    };

    h.model_answers(vec![Action::Say {
        thread: me,
        content: Content::with_attachments("here it is", vec![report.clone()]).expect("said"),
        privately: false,
    }]);

    let deliveries: Vec<(String, Vec<Attachment>)> = h
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Deliver { content, .. } => {
                Some((content.as_str().to_owned(), content.attachments().to_vec()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        deliveries,
        vec![
            (String::from("here it is"), Vec::new()),
            (String::new(), vec![report]),
        ]
    );

    h.feed(Event::DeliveryDone {
        topic: None,
        thread: me,
        place: Place::new("me"),
        text: String::new(),
        files: Vec::new(),
        before_card: false,
        result: Ok(()),
    });
    assert!(h.shown().is_empty(), "files alone show no line of text");

    h.feed(Event::DeliveryDone {
        topic: None,
        thread: me,
        place: Place::new("me"),
        text: String::new(),
        files: Vec::new(),
        before_card: false,
        result: Err(ChannelError {
            detail: String::from("not sent: report.pdf (too large); any other file was sent"),
        }),
    });
    assert!(matches!(
        h.state.topic(&None).expect("default").conversation.last(),
        Some(Entry::DeliveryFailed { text, detail, .. })
            if text.is_empty() && detail.starts_with("not sent: report.pdf")
    ));
}

#[test]
fn a_topics_answer_goes_whole_and_shows_its_files() {
    let mut h = Harness::new();
    let incoming = h.incoming("req:default:t1:1", "me", "send me the report");
    let topic = ChannelId::parse(TOPIC).expect("valid");
    h.feed(Event::Received {
        channel: topic,
        incoming,
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });
    h.gather_fires();
    let asked = h.thread_of("send me the report");
    let report = Attachment {
        path: String::from("/home/me/report.pdf"),
        size: 10,
        modified_ms: 1,
        image: None,
        pc: None,
    };

    h.model_answers(vec![Action::Say {
        thread: asked,
        content: Content::with_attachments("here it is", vec![report]).expect("said"),
        privately: false,
    }]);

    let delivered: Vec<usize> = h
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Deliver { content, .. } => Some(content.attachments().len()),
            _ => None,
        })
        .collect();
    assert_eq!(delivered, [1]);

    h.feed(Event::DeliveryDone {
        topic: None,
        thread: asked,
        place: Place::new("req:default:t1:1"),
        text: String::new(),
        files: vec![String::from("/home/me/report.pdf")],
        before_card: false,
        result: Ok(()),
    });
    let shown = h.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].files, ["/home/me/report.pdf"]);
}

#[test]
fn files_go_privately_from_a_room_other_people_read() {
    let mut h = Harness::new();
    h.owner_says_on_slack("general", "send me my tax return");
    let general = h.thread_of("send me my tax return");
    let tax = Attachment {
        path: String::from("/home/me/tax.pdf"),
        size: 10,
        modified_ms: 1,
        image: None,
        pc: None,
    };

    h.model_answers(vec![Action::Say {
        thread: general,
        content: Content::with_attachments("", vec![tax.clone()]).expect("said"),
        privately: true,
    }]);

    let files: Vec<Vec<Attachment>> = h
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Deliver { content, .. } => Some(content.attachments().to_vec()),
            _ => None,
        })
        .collect();
    assert_eq!(files, vec![vec![tax]]);
}

#[test]
fn two_topics_think_concurrently_without_cancelling_or_mixing_conversations() {
    let mut h = Harness::new();
    let mut dev = h.incoming("dev", "owner", "fix login");
    dev.topic = Some(String::from("dev"));
    h.feed(Event::Received {
        channel: app(),
        incoming: dev,
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });
    let dev_call = match h
        .state
        .topic(&Some(String::from("dev")))
        .expect("dev")
        .phase
    {
        Phase::Thinking { call, .. } => call,
        _ => panic!("dev topic should be thinking"),
    };
    let dev_gather = match h
        .state
        .topic(&Some(String::from("dev")))
        .expect("dev")
        .phase
    {
        Phase::Thinking {
            gather: Some(g), ..
        } => g,
        _ => panic!("dev gather"),
    };
    h.feed(Event::Gathered(dev_gather));

    h.owner_says("dinner tonight?");
    assert!(
        h.cancelled().is_empty(),
        "default chat must not cancel dev topic's model call"
    );
    let default_call = h.call_in_flight();
    assert_ne!(default_call, dev_call);
    assert_eq!(
        heard(&h.state.topic(&None).expect("default").conversation),
        vec!["dinner tonight?"]
    );
    assert_eq!(
        heard(
            &h.state
                .topic(&Some(String::from("dev")))
                .expect("dev")
                .conversation
        ),
        vec!["fix login"]
    );

    h.answer(
        dev_call,
        Ok(ModelReply {
            actions: vec![Action::Delegate(SubSessionSpec {
                id: String::from("j1"),
                title: String::from("Fix login"),
                brief: String::from("Fix it"),
                ..SubSessionSpec::default()
            })],
            trace: None,
            unsent: None,
            more: false,
        }),
    );
    let spawned = h
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SpawnSubSession {
                topic,
                sub_session,
                spec,
                ..
            } => Some((topic.clone(), *sub_session, spec.clone())),
            _ => None,
        })
        .expect("spawned in dev");
    assert_eq!(spawned.0.as_deref(), Some("dev"));
    assert_eq!(spawned.2.topic.as_deref(), Some("dev"));

    h.feed(Event::SubSessionDone {
        sub_session: spawned.1,
        reply: SubSessionReply {
            outcome: SubSessionOutcome::Finished(String::from("fixed")),
            session: Some(String::from("s1")),
            files: ResultFiles::default(),
            ran: None,
        },
    });
    assert!(
        h.effects.iter().any(|effect| matches!(
            effect,
            Effect::CallModel { topic, .. } if topic.as_deref() == Some("dev")
        )),
        "sub-session return wakes the dev topic"
    );
    assert!(
        matches!(
            h.state.topic(&None).expect("default").phase,
            Phase::Thinking { call, .. } if call == default_call
        ),
        "default topic stays untouched while dev topic handles its sub-session"
    );
}

fn left_by(mut h: Harness) -> Left {
    h.feed(Event::Shutdown { handing_off: true });
    let mut left = h.state.left(&Cards);
    assert_eq!(left.len(), 1, "one turn left: {left:?}");
    left.remove(0)
}

fn on_another_pc() -> Harness {
    let mut h = Harness::new();
    h.sent = 100;
    h
}

#[test]
fn a_message_nobody_answered_is_answered_by_the_agent_that_takes_over_and_only_once() {
    let mut here = Harness::new();
    here.owner_says_on_slack("general", "earlier");
    let thread = here.thread_of("earlier");
    here.model_answers(vec![say(thread, "done")]);
    here.owner_says("hello");
    let left = left_by(here);
    let mut there = on_another_pc();
    there.owner_says("hi there");
    there.model_answers(Vec::new());

    there.feed(Event::TakenOver {
        left: left.clone(),
        ack: 1,
    });
    there.gather_fires();

    assert_eq!(heard(there.the_model_call()), ["hi there", "hello"]);
    let thread = there.thread_of("hello");
    there.model_answers(vec![say(thread, "hi")]);
    assert_eq!(texts(&there.deliveries()), ["hi"]);
    assert_eq!(there.deliveries()[0].0.channel, app());
    there.feed(Event::TakenOver { left, ack: 2 });
    assert!(there.model_calls().is_empty(), "it was answered already");
}

#[test]
fn a_turn_that_made_a_call_goes_on_from_its_result_on_a_pc_that_heard_none_of_it() {
    let mut here = Harness::new();
    here.owner_says_on_slack("general", "read the notes");
    let thread = here.thread_of("read the notes");
    here.model_answers(vec![say(thread, "reading"), use_tool("t1")]);
    here.tool_returns(Ok(String::from("the notes")));
    let left = left_by(here);
    let mut there = on_another_pc();
    there.owner_says("hi there");
    there.model_answers(Vec::new());

    there.feed(Event::TakenOver { left, ack: 1 });

    let conversation = there.the_model_call();
    assert_eq!(heard(conversation), ["hi there", "read the notes"]);
    assert_eq!(tool_results(conversation), ["t1"]);
    let there_thread = there.thread_of("read the notes");
    let replied = conversation
        .iter()
        .find_map(|entry| match entry {
            Entry::Acted {
                actions, answered, ..
            } if !actions.is_empty() => Some((actions[0].clone(), *answered)),
            _ => None,
        })
        .expect("the reply came along");
    assert_eq!(replied, (say(there_thread, "reading"), 3));
}

#[test]
fn a_turn_loaded_from_the_record_takes_only_the_message_it_lacks() {
    let mut here = Harness::new();
    here.owner_says("read the notes");
    here.model_answers(vec![use_tool("t1")]);
    let loaded = here
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .clone();
    here.owner_types("and the list");
    here.tool_returns(Ok(String::from("the notes")));
    let left = left_by(here);
    let mut there = Harness::resumed(loaded.into_iter().map(|entry| (entry, false)).collect());

    there.feed(Event::TakenOver { left, ack: 1 });
    there.gather_fires();

    let conversation = there.the_model_call();
    assert_eq!(heard(conversation), ["read the notes", "and the list"]);
    assert_eq!(
        tool_results(conversation),
        ["t1", "t1"],
        "what came of the call follows the result that says it is not known"
    );
}

#[test]
fn words_that_did_not_go_out_because_the_main_session_moved_are_for_the_next_agent_to_say() {
    let mut here = Harness::new();
    here.owner_says("hello");
    let thread = here.thread_of("hello");
    here.model_answers(vec![say(thread, "hi")]);
    let loaded = here
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .clone();
    here.feed(Event::Shutdown { handing_off: true });
    here.feed(Event::DeliveryDone {
        topic: None,
        thread,
        place: Place::new("main"),
        text: String::from("hi"),
        files: Vec::new(),
        before_card: false,
        result: Err(ChannelError {
            detail: String::from(MOVED),
        }),
    });
    let left = left_by(here);

    for known in [Vec::new(), loaded] {
        let mut there = Harness::resumed(known.into_iter().map(|entry| (entry, false)).collect());
        there.feed(Event::TakenOver {
            left: left.clone(),
            ack: 1,
        });
        there.gather_fires();

        assert!(
            there
                .the_model_call()
                .iter()
                .any(|entry| matches!(entry, Entry::DeliveryFailed { text, .. } if text == "hi"))
        );
    }
}

#[test]
fn a_turn_whose_call_still_runs_goes_on_elsewhere_and_hears_later_what_came_of_the_call() {
    let mut here = Harness::new();
    here.owner_says("read the notes");
    here.model_answers(vec![use_tool("t1")]);
    let loaded = here
        .state
        .topic(&None)
        .expect("default")
        .conversation
        .clone();
    here.feed(Event::Shutdown { handing_off: true });
    let mut left = here.state.left(&Cards);
    let left = left.pop().expect("the turn is left");
    here.tool_returns(Ok(String::from("the notes")));
    let late = here
        .state
        .left_since(&None, Ended::Call, &Cards)
        .expect("what came of the call");

    for known in [Vec::new(), loaded] {
        let whole = known.is_empty();
        let mut there = Harness::resumed(known.into_iter().map(|entry| (entry, false)).collect());
        there.feed(Event::TakenOver {
            left: left.clone(),
            ack: 1,
        });
        if whole {
            assert_eq!(tool_results(there.the_model_call()), ["t1"]);
            there.model_answers(Vec::new());
            there.gather_fires();
            let ts = there.state.topic(&None).expect("default");
            assert!(
                matches!(
                    &ts.conversation[ts.flushed..],
                    [Entry::ToolReturned { .. }, Entry::Acted { .. }]
                ),
                "only what the other PC did not record is for this one to record: {:?}",
                &ts.conversation[ts.flushed..]
            );
        } else {
            assert!(there.model_calls().is_empty(), "the record had all of it");
        }

        there.feed(Event::TakenOver {
            left: late.clone(),
            ack: 2,
        });
        assert_eq!(tool_results(there.the_model_call()), ["t1", "t1"]);
        there.model_answers(Vec::new());

        there.feed(Event::TakenOver {
            left: late.clone(),
            ack: 3,
        });
        assert!(there.model_calls().is_empty(), "it is heard once");
    }
}

#[test]
fn a_turn_that_ended_is_not_left() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let thread = h.thread_of("hello");
    h.model_answers(vec![say(thread, "hi")]);

    h.feed(Event::Shutdown { handing_off: true });

    assert_eq!(h.state.left(&Cards), []);
}

#[test]
fn a_reply_taken_over_answers_the_same_messages_when_one_before_it_was_heard_here_already() {
    let mut here = Harness::new();
    here.owner_types("first");
    here.owner_says("second");
    let mut left = left_by(here);
    let thread = ThreadRef::new(0);
    left.entries.push(Entry::Acted {
        actions: vec![say(thread, "hi"), use_tool("t1")],
        answered: 2,
        trace: None,
        more: false,
    });
    let mut late = left.entries[1].clone();
    if let Entry::Heard { message, .. } = &mut late {
        message.id = ExternalMessageId::new("late");
        message.content = Content::parse("third").expect("non-empty");
    }
    left.entries.insert(2, late);
    let mut there = on_another_pc();
    if let Entry::Heard { message, .. } = &left.entries[0] {
        assert!(there.state.seen.first_time(MessageKey {
            channel: message.address.channel.clone(),
            message: message.id.clone(),
        }));
    }

    there.feed(Event::TakenOver { left, ack: 1 });

    let conversation = &there.state.topic(&None).expect("default").conversation;
    assert_eq!(heard(conversation), ["second", "third"]);
    assert!(
        matches!(conversation[2], Entry::Acted { answered: 1, .. }),
        "the reply answers the second message, not the third: {conversation:?}"
    );
}

const ANSWER: &str = "I compared three rooms in Jeju. Sea House is 82,000 won a night, forty \
                      minutes by bus from the airport, with breakfast. Hill Stay is 115,000 won, \
                      with free parking and the widest room. Stone Wall is 64,000 won, the \
                      cheapest, and its bathroom is shared.";
const RETELLING: &str = "Sea House is 82,000 won a night, forty minutes by bus from the airport. \
                         Hill Stay is 115,000 won, with free parking. Stone Wall is 64,000 won, \
                         the cheapest. I like Sea House best.";
const ADDED: &str = "I would take Sea House, since you are not renting a car. Shall I book it?";

fn topic_answers(h: &mut Harness, text: &str) -> ThreadRef {
    let incoming = h.incoming("reply:trips", "topic", text);
    h.feed(Event::Received {
        channel: ChannelId::parse(TOPIC).expect("valid"),
        incoming,
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });
    h.gather_fires();
    h.thread_of(text)
}

fn asked_and_answered() -> (Harness, ThreadRef, ThreadRef) {
    let mut h = Harness::new();
    h.owner_says("find a room in Jeju");
    let main = h.thread_of("find a room in Jeju");
    h.model_answers(vec![say(main, "I passed it to the trips channel.")]);
    let answer = topic_answers(&mut h, ANSWER);
    h.effects.clear();
    (h, main, answer)
}

fn retold(h: &Harness) -> usize {
    why_not_delivered(&h.state.topic(&None).expect("default").conversation)
        .iter()
        .filter(|why| **why == RETOLD)
        .count()
}

#[test]
fn a_retelling_of_a_topics_answer_is_held_back_and_only_what_is_new_goes_out() {
    for to_the_answer in [false, true] {
        let (mut h, main, answer) = asked_and_answered();
        let thread = if to_the_answer { answer } else { main };

        h.model_answers(vec![say(thread, RETELLING)]);

        assert!(h.deliveries().is_empty());
        assert_eq!(retold(&h), 1);
        assert!(h.state.topic(&None).expect("default").working());

        h.model_answers(vec![say(main, ADDED)]);

        assert_eq!(texts(&h.deliveries()), [ADDED]);
        assert!(!h.state.topic(&None).expect("default").working());
    }
}

#[test]
fn a_turn_with_nothing_to_add_to_an_answer_ends_quietly() {
    let (mut h, main, _) = asked_and_answered();

    h.model_answers(vec![say(main, RETELLING)]);
    h.model_answers(Vec::new());

    assert!(h.deliveries().is_empty());
    assert!(!h.state.topic(&None).expect("default").working());
}

#[test]
fn a_retelling_the_model_stands_by_goes_out() {
    let (mut h, main, _) = asked_and_answered();

    h.model_answers(vec![say(main, RETELLING)]);
    h.model_answers(vec![say(main, RETELLING)]);

    assert_eq!(texts(&h.deliveries()), [RETELLING]);
    assert_eq!(retold(&h), 1);
}

#[test]
fn an_answer_that_comes_after_a_held_back_retelling_is_not_told_again_either() {
    let (mut h, main, _) = asked_and_answered();
    h.model_answers(vec![say(main, RETELLING)]);
    h.model_answers(vec![say(main, ADDED)]);
    h.effects.clear();
    let more = "Sea House has two rooms left for the third week of May, and it takes no pets.";
    topic_answers(&mut h, more);

    h.model_answers(vec![say(main, more)]);

    assert!(h.deliveries().is_empty());
    assert_eq!(retold(&h), 2);
}

#[test]
fn a_retelling_beside_a_call_is_held_back_and_the_call_still_runs() {
    let (mut h, main, _) = asked_and_answered();

    h.model_answers(vec![say(main, RETELLING), use_tool("t1")]);
    assert!(h.deliveries().is_empty());
    assert_eq!(retold(&h), 1);
    h.tool_returns(Ok(String::from("done")));

    h.model_answers(vec![say(main, ADDED)]);
    assert_eq!(texts(&h.deliveries()), [ADDED]);
}

#[test]
fn an_answer_goes_whole_to_the_messenger_the_owner_asked_from() {
    let mut h = Harness::new();
    h.owner_says_on_slack_alone("D-owner", "find a room in Jeju");
    let slack = h.thread_of("find a room in Jeju");
    h.model_answers(vec![say(slack, "I passed it to the trips channel.")]);
    topic_answers(&mut h, ANSWER);
    h.effects.clear();

    h.model_answers(vec![say(slack, ANSWER)]);

    assert_eq!(texts(&h.deliveries()), [ANSWER]);
    assert_eq!(retold(&h), 0);
}

#[test]
fn an_answer_the_owner_asks_about_again_is_told_again() {
    let (mut h, main, _) = asked_and_answered();
    h.model_answers(Vec::new());
    h.owner_says("tell me the three rooms again");

    h.model_answers(vec![say(main, RETELLING)]);

    assert_eq!(texts(&h.deliveries()), [RETELLING]);
}

#[test]
fn a_retelling_that_comes_with_a_file_goes_out() {
    let (mut h, main, _) = asked_and_answered();
    let map = Attachment {
        path: String::from("/home/me/map.png"),
        size: 10,
        modified_ms: 1,
        image: None,
        pc: None,
    };

    h.model_answers(vec![Action::Say {
        thread: main,
        content: Content::with_attachments(RETELLING, vec![map]).expect("said"),
        privately: false,
    }]);

    assert_eq!(texts(&h.deliveries()), [RETELLING]);
}

#[test]
fn a_short_korean_retelling_is_held_back_and_a_view_on_it_is_not() {
    let answer = "제주 숙소 세 곳을 비교했어요.\n\
                  - 바다민박: 1박 82,000원, 공항에서 버스로 40분이에요. 조식이 나와요.\n\
                  - 오름스테이: 1박 115,000원, 주차가 무료고 방이 가장 넓어요.\n\
                  - 돌담집: 1박 64,000원으로 가장 싸지만 욕실을 같이 써요.";
    for (text, held) in [
        (
            "바다민박은 1박 82,000원이고 공항에서 버스로 40분이에요. 오름스테이는 1박 115,000원에 \
             주차가 무료고 방이 가장 넓어요. 돌담집은 64,000원으로 가장 싸지만 욕실을 같이 써요.",
            true,
        ),
        (
            "저는 바다민박이 좋아 보여요. 차를 안 빌리신다고 했으니까요. 정해 주시면 예약할게요.",
            false,
        ),
    ] {
        let mut h = Harness::new();
        h.owner_says("제주 숙소 찾아 줘");
        let main = h.thread_of("제주 숙소 찾아 줘");
        h.model_answers(Vec::new());
        topic_answers(&mut h, answer);
        h.effects.clear();

        h.model_answers(vec![say(main, text)]);

        assert_eq!(h.deliveries().is_empty(), held, "{text}");
    }
}

#[test]
fn a_short_line_that_repeats_an_answer_goes_out() {
    let mut h = Harness::new();
    h.owner_says("book Sea House");
    let main = h.thread_of("book Sea House");
    h.model_answers(Vec::new());
    topic_answers(&mut h, "Sea House is booked. The number is AB12345678.");
    h.effects.clear();

    h.model_answers(vec![say(main, "Booked. The number is AB12345678.")]);

    assert_eq!(
        texts(&h.deliveries()),
        ["Booked. The number is AB12345678."]
    );
}

#[test]
fn a_model_that_has_more_to_say_is_called_until_it_is_done() {
    let mut h = Harness::new();
    h.owner_says("three ideas please");
    let thread = h.thread_of("three ideas please");

    h.model_says_there_is_more(vec![say(thread, "the first")]);
    assert_eq!(texts(&h.deliveries()), ["the first"]);
    assert_eq!(h.model_calls().len(), 1);

    h.model_says_there_is_more(vec![say(thread, "the second")]);
    assert_eq!(texts(&h.deliveries()), ["the second"]);
    assert_eq!(h.model_calls().len(), 1);

    h.model_answers(vec![say(thread, "the third")]);
    assert_eq!(texts(&h.deliveries()), ["the third"]);
    assert!(h.model_calls().is_empty());
}

#[test]
fn a_model_that_finds_nothing_more_to_say_ends_its_turn() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let thread = h.thread_of("hello");
    h.model_says_there_is_more(vec![say(thread, "hi")]);

    h.model_answers(Vec::new());

    assert!(h.model_calls().is_empty());
    assert!(h.deliveries().is_empty());
}

#[test]
fn an_answer_dotori_stopped_in_the_middle_of_goes_on_after_a_restart() {
    let mut h = Harness::new();
    h.owner_says("two ideas please");
    let thread = h.thread_of("two ideas please");
    h.model_says_there_is_more(vec![say(thread, "the first")]);

    let mut next = h.restarted();

    assert_eq!(next.model_calls().len(), 1);
    next.model_answers(vec![say(thread, "the second")]);
    assert_eq!(texts(&next.deliveries()), ["the second"]);
    assert!(next.restarted().model_calls().is_empty(), "it is done");
}

#[test]
fn an_answer_goes_on_with_the_agent_that_takes_over_in_the_middle_of_it() {
    let mut here = Harness::new();
    here.owner_says("two ideas please");
    let thread = here.thread_of("two ideas please");
    here.model_says_there_is_more(vec![say(thread, "the first")]);
    let left = left_by(here);
    assert_eq!(heard(&left.entries), ["two ideas please"]);
    let mut there = on_another_pc();

    there.feed(Event::TakenOver { left, ack: 1 });
    there.gather_fires();

    let thread = there.thread_of("two ideas please");
    there.model_answers(vec![say(thread, "the second")]);
    assert_eq!(texts(&there.deliveries()), ["the second"]);
}

#[test]
fn a_model_that_asked_the_owner_waits_for_the_answer_even_with_more_to_say() {
    let mut h = Harness::new();
    h.owner_says("run it");
    let thread = h.thread_of("run it");
    h.model_says_there_is_more(vec![say(thread, "may I?"), use_tool("t1")]);

    h.tool_asks_the_owner();

    assert!(h.model_calls().is_empty());
}

#[test]
fn a_model_that_never_says_it_is_done_is_stopped_until_it_hears_something() {
    let mut h = Harness::new();
    for text in ["hello", "still there?"] {
        h.owner_says(text);
        let thread = h.thread_of(text);
        let mut replies = 0;
        while !h.model_calls().is_empty() {
            h.model_says_there_is_more(vec![say(thread, &format!("and {replies}"))]);
            replies += 1;
            assert!(replies < 50, "it goes on for ever");
        }
        assert_eq!(replies, MOST_TIMES_GOING_ON + 1);
    }
    assert!(h.restarted().model_calls().is_empty(), "nothing is owed");
}

#[test]
fn a_model_that_goes_on_only_to_repeat_itself_is_done_and_the_repeat_stays_unsent() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let thread = h.thread_of("hello");
    h.model_says_there_is_more(vec![say(thread, "hi")]);
    assert_eq!(texts(&h.deliveries()), ["hi"]);

    h.model_says_there_is_more(vec![say(thread, "hi")]);

    assert!(h.deliveries().is_empty());
    assert!(h.model_calls().is_empty());
    let conversation = &h.state.topic(&None).expect("default").conversation;
    assert_eq!(why_not_delivered(conversation), [REPEATED]);
    assert!(h.restarted().model_calls().is_empty(), "nothing is owed");
}

#[test]
fn a_model_whose_calls_are_always_turned_down_is_stopped() {
    let mut h = Harness::new();
    h.owner_says("hello");
    let mut replies = 0;
    while !h.model_calls().is_empty() {
        h.model_says_there_is_more(Vec::new());
        replies += 1;
        assert!(replies < 50, "it goes on for ever");
    }
    assert_eq!(replies, MOST_TIMES_GOING_ON + 1);
}

impl Harness {
    fn looks(&mut self) {
        let incoming = self.incoming("owner", "check_in", LOOK);
        self.feed(Event::CheckIn {
            channel: channel_id(CHECK_IN),
            incoming,
            at: SystemTime::UNIX_EPOCH,
            host: None,
            ack: 7,
        });
    }

    fn look_answers(&mut self, actions: Vec<Action>) {
        let beside = Beside::of(&actions, &Cards);
        self.model_answers_beside(actions, beside);
    }

    fn told_looked(&self) -> Option<bool> {
        self.effects.iter().find_map(|effect| match effect {
            Effect::Acknowledge(7, looked) => Some(*looked),
            _ => None,
        })
    }

    fn main(&self) -> &TopicState {
        self.state.topic(&None).expect("default")
    }

    fn says_hello_and_is_answered(&mut self) {
        self.owner_says("hello");
        let thread = self.thread_of("hello");
        self.model_answers(vec![say(thread, "hi")]);
    }
}

const LOOK: &str = "look for something to bring up";

fn channel_id(raw: &str) -> ChannelId {
    ChannelId::parse(raw).expect("valid")
}

#[test]
fn a_look_that_ends_without_a_word_leaves_nothing_behind() {
    let mut h = Harness::new();
    h.says_hello_and_is_answered();
    let (before, threads) = (
        h.main().conversation.clone(),
        h.main().threads.addresses().len(),
    );

    h.looks();
    assert!(!h.main().working(), "the owner is not told it thinks");
    assert!(h.shown().is_empty());
    h.look_answers(vec![use_named("t1", "search_memory")]);
    assert_eq!(h.told_looked(), None);
    h.tool_returns(Ok(String::from("nothing")));
    assert_eq!(h.main().lasting(), before.len());
    h.model_ends_beside("Nothing to bring up.");

    assert_eq!(h.told_looked(), Some(true));
    assert_eq!(h.main().conversation, before);
    assert_eq!(h.main().threads.addresses().len(), threads);
    assert!(h.model_calls().is_empty());
}

#[test]
fn a_look_that_speaks_is_kept_like_any_turn() {
    let mut h = Harness::new();
    h.says_hello_and_is_answered();
    h.looks();
    let thread = h.thread_of(LOOK);
    h.look_answers(vec![say(
        thread,
        "The trip and the exam are on the same day.",
    )]);

    assert_eq!(h.told_looked(), Some(true));
    assert_eq!(h.deliveries().len(), 1);
    assert_eq!(h.main().lasting(), h.main().conversation.len());
    assert!(h.main().check_in.is_none());
}

#[test]
fn a_look_waits_while_anything_is_under_way() {
    let mut h = Harness::new();
    h.owner_types("hello");
    let call = h.call_in_flight();
    h.looks();
    assert_eq!(h.told_looked(), Some(false));
    assert_eq!(h.call_in_flight(), call);
    assert_eq!(h.main().conversation.len(), 1);

    let mut h = Harness::new();
    let mut incoming = h.incoming("topic", "owner", "in a channel");
    incoming.topic = Some(String::from("dev"));
    h.feed(Event::Received {
        channel: app(),
        incoming,
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });
    h.looks();
    assert_eq!(h.told_looked(), Some(false));
}

#[test]
fn the_owner_speaking_gives_up_a_look_that_did_nothing_yet() {
    for reading in [false, true] {
        let mut h = Harness::new();
        h.looks();
        let look = h.call_in_flight();
        if reading {
            h.look_answers(vec![use_named("t1", "search_memory")]);
        }
        let run = reading.then(|| h.running_tool());
        h.owner_types("what time is it");

        assert_eq!(h.told_looked(), Some(false));
        assert_eq!(h.cancelled().contains(&look), !reading);
        let asked = h.the_model_call();
        assert_eq!(asked.len(), 1, "only the owner's words are answered");
        assert!(matches!(&asked[0], Entry::Heard { message, .. }
            if message.content.as_str() == "what time is it"));
        if let Some(run) = run {
            h.feed(Event::ToolDone {
                run,
                result: Ok(ToolOutput::from("late")),
                asked_owner: false,
            });
            assert!(h.effects.is_empty());
            assert_eq!(h.main().conversation.len(), 1);
        }
    }
}

#[test]
fn the_owner_speaking_in_a_channel_gives_up_a_look_too() {
    let mut h = Harness::new();
    h.looks();
    let mut incoming = h.incoming("topic", "owner", "in a channel");
    incoming.topic = Some(String::from("dev"));
    h.feed(Event::Received {
        channel: app(),
        incoming,
        at: SystemTime::UNIX_EPOCH,
        host: None,
    });
    assert_eq!(h.told_looked(), Some(false));
    assert!(h.main().conversation.is_empty());
    assert!(matches!(h.main().phase, Phase::Idle));
}

#[test]
fn the_owner_is_answered_while_a_call_of_a_look_still_runs_and_its_result_is_not_lost() {
    let mut h = Harness::new();
    h.looks();
    h.look_answers(vec![use_named("t1", "run_shell")]);
    assert_eq!(h.told_looked(), Some(true));
    let run = h.running_tool();

    h.owner_types("what time is it");
    let asked = h.the_model_call();
    assert_eq!(
        errors(asked),
        [(
            "t1",
            "the owner wrote while this call ran, and it still runs."
        )]
    );
    assert!(matches!(asked.last(), Some(Entry::Heard { message, .. })
        if message.content.as_str() == "what time is it"));
    h.gather_fires();
    let thread = h.thread_of("what time is it");
    h.model_answers(vec![say(thread, "Three.")]);

    h.feed(Event::ToolDone {
        run,
        result: Ok(ToolOutput::from("done")),
        asked_owner: false,
    });
    assert!(
        matches!(h.the_model_call().last(), Some(Entry::ToolReturned { call, result: Ok(output) })
        if call.as_str() == "t1" && output.text == "done")
    );
}

#[test]
fn a_call_that_ran_beside_the_owners_answer_is_recorded_when_dotori_stops() {
    let mut h = Harness::new();
    h.looks();
    h.look_answers(vec![use_named("t1", "run_shell")]);
    let run = h.running_tool();
    h.owner_types("what time is it");
    let restarted = h.restarted();
    assert_eq!(
        errors(&restarted.main().conversation).last(),
        Some(&("t1", CUT_OFF_CALL))
    );

    h.shut_down();
    h.feed(Event::ToolDone {
        run,
        result: Ok(ToolOutput::from("done")),
        asked_owner: false,
    });
    assert!(
        matches!(h.main().conversation.last(), Some(Entry::ToolReturned { result: Ok(output), .. })
        if output.text == "done")
    );
}

#[test]
fn a_job_a_look_handed_off_is_told_of_when_it_ends_after_the_owner_spoke() {
    let mut h = Harness::new();
    h.looks();
    h.look_answers(vec![Action::Delegate(SubSessionSpec {
        brief: String::from("compare the two trains"),
        ..SubSessionSpec::default()
    })]);
    let job = h
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SpawnSubSession { sub_session, .. } => Some(*sub_session),
            _ => None,
        })
        .expect("handed off");
    h.says_hello_and_is_answered();
    h.sub_session_finishes(job);
    assert!(matches!(
        h.the_model_call().last(),
        Some(Entry::SubSessionReturned { .. })
    ));
}

#[test]
fn a_look_gives_way_to_a_job_whose_pc_is_gone_and_only_while_that_is_news() {
    let mut h = Harness::new();
    h.owner_says("book a table");
    let job = hand_out(&mut h, "table");
    let spec = h.main().sub_sessions[&job].clone();
    let away = |h: &mut Harness| {
        h.feed(Event::SubSessionAway {
            spec: spec.clone(),
            pc: String::from("work"),
        });
    };

    h.looks();
    away(&mut h);
    assert_eq!(h.told_looked(), Some(false));
    assert!(matches!(
        h.the_model_call().last(),
        Some(Entry::SubSessionAway { .. })
    ));
    h.model_answers(Vec::new());

    h.looks();
    away(&mut h);
    assert!(h.main().check_in.is_some(), "the look goes on");
    assert!(h.cancelled().is_empty());
}

#[test]
fn a_look_whose_model_fails_says_nothing_of_it() {
    let mut h = Harness::new();
    h.looks();
    let call = h.call_in_flight();
    h.answer(call, Err(ModelError::other("no network")));
    assert_eq!(h.told_looked(), Some(false));
    assert!(h.main().conversation.is_empty());
    assert_eq!(h.effects.len(), 1);
}

#[test]
fn stopping_gives_up_a_look_that_did_nothing_yet() {
    let mut h = Harness::new();
    h.looks();
    h.shut_down();
    assert_eq!(h.told_looked(), Some(false));
    assert!(h.main().conversation.is_empty());
}

#[test]
fn a_look_reads_what_was_said_lately_and_only_the_start_of_what_tools_gave() {
    let mut h = Harness::new();
    h.owner_says("read the report");
    h.model_answers(vec![use_tool("big")]);
    h.tool_returns(Ok("word ".repeat(50_000)));
    let thread = h.thread_of("read the report");
    h.model_answers(vec![say(thread, "It is about trains.")]);
    h.looks();

    let asked = h.the_model_call();
    assert!(
        asked
            .iter()
            .any(|entry| matches!(entry, Entry::Heard { message, .. }
        if message.content.as_str() == "read the report"))
    );
    assert!(asked.iter().any(
        |entry| matches!(entry, Entry::ToolReturned { result: Ok(output), .. }
            if output.text.chars().count() == 301)
    ));
    assert_eq!(h.main().conversation.len() - 1, h.main().lasting());

    let mut h = Harness::new();
    h.long_talk(2);
    h.looks();
    assert!(h.the_model_call().len() < h.main().conversation.len());
}

#[test]
fn words_a_look_held_back_when_the_owner_spoke_are_not_shown_as_an_answer() {
    let mut h = Harness::new();
    h.looks();
    let thread = h.thread_of(LOOK);
    h.look_answers(vec![
        use_named("t1", "keep_fact"),
        say(thread, "It is done."),
    ]);

    h.owner_types("what time is it");

    let why = why_not_delivered(&h.main().conversation);
    let [why] = why.as_slice() else {
        panic!("{why:?}");
    };
    let address = Address {
        channel: channel_id(CHECK_IN),
        place: Place::new(CHECK_IN),
    };
    assert!(!shown_though_unsent(&address, why));
}

#[test]
fn erasing_what_a_message_got_drops_the_summaries_after_it_and_keeps_the_message() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    h.summary_done(summary, "earlier things");
    h.owner_says("hello");
    h.model_answers(Vec::new());
    let heard = |h: &Harness, text: &str| match heard_at(h, text, None) {
        Entry::Heard { message, .. } => MessageRef::of(&message),
        other => panic!("a heard message, not {other:?}"),
    };
    let (before, after) = (heard(&h, &long_text(2)), heard(&h, "hello"));
    let entries = h.state.topic(&None).expect("default").conversation.len();

    h.feed(Event::AttachmentErased {
        messages: vec![after],
    });
    assert_eq!(h.summarized(), vec![("m3", "earlier things")]);

    h.feed(Event::AttachmentErased {
        messages: vec![before],
    });
    assert!(h.summarized().is_empty());
    assert_eq!(
        h.state.topic(&None).expect("default").conversation.len(),
        entries - 1
    );
}

#[test]
fn erasing_what_a_message_got_during_a_summary_drops_its_result() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    let Entry::Heard { message, .. } = heard_at(&h, &long_text(0), None) else {
        panic!("a heard message");
    };

    h.feed(Event::AttachmentErased {
        messages: vec![MessageRef::of(&message)],
    });
    h.summary_done(summary, "earlier things");

    assert!(h.summarized().is_empty());
}

#[test]
fn a_look_leaves_nothing_behind_when_a_summary_before_it_is_dropped_meanwhile() {
    let mut h = Harness::new();
    h.long_talk(3);
    let (summary, _) = h.the_summary();
    h.summary_done(summary, "earlier things");
    let Entry::Heard { message, .. } = heard_at(&h, &long_text(0), None) else {
        panic!("a heard message");
    };
    let entries = h.main().conversation.len();
    h.looks();

    h.feed(Event::AttachmentErased {
        messages: vec![MessageRef::of(&message)],
    });
    assert_eq!(h.main().lasting(), entries - 1);
    h.model_ends_beside("Nothing to bring up.");

    assert_eq!(h.told_looked(), Some(true));
    assert_eq!(h.main().conversation.len(), entries - 1);
    assert!(h.shown().is_empty());
}
