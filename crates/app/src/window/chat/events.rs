//! Wiring the chat to its link and applying each update the daemon sends.

use std::collections::HashMap;
use std::collections::HashSet;
use std::mem;

use dotori_link::form::Form;
use dotori_link::window::ToWindow;
use gpui::Context;
use gpui::prelude::*;
use jiff::tz::TimeZone;

use crate::identity;
use crate::link::Link;
use crate::link::Update;
use crate::screen_link::ScreenLink;
use crate::window::Title;
use crate::window::attach;
use crate::window::feed::Feed;
use crate::window::fold::Folding;
use crate::window::head::Head;
use crate::window::input::PastedPicture;
use crate::window::input::TextInput;
use crate::window::parts::Copied;
use crate::window::screen::ScreenView;
use crate::window::select::Selection;
use crate::window::tokens::PICTURE;
use crate::window::wheel::Wheel;
use crate::window::wheel::Wheels;
use crate::worded::drawer::Held;
use crate::words::words;

use super::ChatView;
use super::Follow;
use super::LinkState;
use super::Rows;
use super::Showing;
use super::WorkingView;
use super::dictation::Dictating;
use super::form_card::FormCard;
use super::page_card::CardKey;
use crate::window::motion::now;

impl ChatView {
    pub(super) fn talking(link: Link, screen: ScreenLink, cx: &mut Context<Self>) -> Self {
        let Link { mut updates, say } = link;
        let screen = cx.new(|cx| ScreenView::new(screen, cx));
        let scroll = Feed::new();
        let wheel = Wheel::over(scroll.list());
        cx.observe(&screen, |view, _, cx| view.screen_changed(cx))
            .detach();
        let input = cx.new(|cx| TextInput::multiline(words().chat.welcome, cx).taking_pictures());
        let pasted = cx.subscribe(&input, |view, _, pasted: &PastedPicture, cx| {
            view.keep_pasted(pasted.0.clone(), cx)
        });
        let typed = cx.observe(&input, |view, _, cx| view.composer_changed(cx));
        let closed = cx.entity().downgrade();
        cx.on_window_closed(move |cx, _| {
            let closed = closed.clone();
            cx.spawn(async move |cx| {
                let _ = closed.update(cx, |view, cx| view.screen_changed(cx));
            })
            .detach();
        })
        .detach();
        let chat = cx.entity();
        let rows = cx.new(|cx| {
            cx.observe(&chat, |_, _, cx| cx.notify()).detach();
            Rows {
                chat: chat.downgrade(),
            }
        });
        let working = cx.new(|_| WorkingView);
        let head = cx.new(|cx| Head::new(PICTURE, |theme| theme.canvas, now(cx)));
        let loading = cx.new(|cx| Head::new(PICTURE, |theme| theme.canvas, now(cx)));
        cx.on_app_quit(|chat, cx| {
            chat.keep_settings(cx);
            async {}
        })
        .detach();
        cx.on_release(|chat, cx| chat.keep_settings(cx)).detach();
        let pump = cx.spawn(async move |view, cx| {
            while let Some(update) = updates.recv().await {
                if update == Update::Gone {
                    cx.update(|cx| cx.quit());
                    return;
                }
                let applied = view.update(cx, |view, cx| {
                    view.apply(update, cx);
                    cx.notify();
                });
                if applied.is_err() {
                    return;
                }
            }
        });
        Self {
            keeper: None,
            held: Held::default(),
            glancing: None,
            drawer: None,
            drawer_focus: cx.focus_handle(),
            lines: Vec::new(),
            screen,
            link: LinkState::Opening,
            browser_at: None,
            rooms: HashMap::new(),
            input,
            say,
            scroll,
            wheel,
            wheels: Wheels::default(),
            marks: Vec::new(),
            marked: None,
            zone: TimeZone::system(),
            copied: None,
            form_copied: Copied::default(),
            hovered: None,
            leaving: HashMap::new(),
            turned: None,
            decided: HashMap::new(),
            ran: HashMap::new(),
            forms: HashMap::new(),
            forms_before: HashMap::new(),
            came: HashSet::new(),
            selection: Selection::default(),
            clicked: HashSet::new(),
            whole: HashSet::new(),
            unfolded: HashMap::new(),
            jobs: HashMap::new(),
            jobs_open: Folding::default(),
            long_open: Folding::default(),
            jobs_stopping: HashSet::new(),
            ticking: None,
            failed_elsewhere: HashMap::new(),
            failure_open: None,
            live: false,
            entered: HashMap::new(),
            follow: Follow::Kept,
            busy: false,
            working_shown: false,
            waited_from: 0,
            rows,
            working,
            head,
            loading,
            browser: Default::default(),
            card: CardKey::default(),
            card_picture: None,
            preview_at: None,
            preview_pending: false,
            preview: None,
            focus_card: false,
            focus_composer: false,
            focus_drawer: false,
            drawer_behind: false,
            keys: cx.focus_handle(),
            _uncopy: None,
            title: Title::new(identity::name),
            _pump: pump,
            _pasted: pasted,
            drafts: Vec::new(),
            sent_files: HashMap::new(),
            looked_at: 0,
            sent_sizes: HashSet::new(),
            thumbs: attach::Thumbs::default(),
            spots: HashMap::new(),
            spots_looked: 0,
            home: None,
            settings: None,
            kept: None,
            showing: Showing::Chat,
            menu: None,
            menu_focus: cx.focus_handle(),
            replying: None,
            jump: None,
            latest_fade: None,
            watched_sent: None,
            topic: None,
            topics: Vec::new(),
            default_unread: false,
            default_instructions: String::new(),
            instructs: false,
            topic_adding: false,
            topic_add_focus: cx.focus_handle(),
            topic_input: cx.new(|cx| TextInput::new(words().chat.new_topic_name, cx)),
            hovered_topic: None,
            topic_menu: None,
            topic_instructing: None,
            topic_instructions: cx
                .new(|cx| TextInput::multiline(words().settings.instruction_example, cx)),
            topic_instructions_focus: cx.focus_handle(),
            topic_drag: None,
            topic_remove: None,
            pending_reveal: None,
            pending_found: None,
            find: None,
            looking: None,
            finding: None,
            earlier: None,
            ears: None,
            dictating: Dictating::Off,
            _typed: typed,
        }
    }

    pub(in crate::window) fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        let event = match update {
            Update::Connected => {
                let reconnecting = !matches!(self.link, LinkState::Connected);
                self.lines.clear();
                self.earlier = None;
                self.selection.forget();
                self.scroll.forget();
                self.marked = None;
                self.looked_at = 0;
                self.sent_files.clear();
                self.forms_before = mem::take(&mut self.forms);
                self.came.clear();
                self.copied = None;
                self.hovered = None;
                self.leave_topic_rows();
                self.topic_drag = None;
                self.leaving.clear();
                self.turned = None;
                self.decided.clear();
                self.clicked.clear();
                self.whole.clear();
                self.unfolded.clear();
                self.jobs.clear();
                self.jobs_open.clear();
                self.long_open.clear();
                self.jobs_stopping.clear();
                self.failed_elsewhere.clear();
                self.failure_open = None;
                self.browser_at = None;
                self.rooms.clear();
                self.live = false;
                self.entered.clear();
                self.follow = Follow::Kept;
                self.menu = None;
                self.jump = None;
                self.busy = false;
                self.working_shown = false;
                self.waited_from = 0;
                self.watched_sent = None;
                if reconnecting {
                    self.topic = None;
                    self.topics.clear();
                    self.default_unread = false;
                    self.replying = None;
                    if self.reset_topic_adding(cx) || self.topic_remove.take().is_some() {
                        self.focus_composer = true;
                    }
                    self.pending_reveal = None;
                    self.pending_found = None;
                }
                self.link = LinkState::Connected;
                return;
            }
            Update::Down(reason) => {
                self.link = LinkState::after_down(reason);
                self.busy = false;
                self.working_shown = false;
                self.leave_topic_rows();
                self.topic_drag = None;
                if self.reset_topic_adding(cx) || self.topic_remove.take().is_some() {
                    self.focus_composer = true;
                }
                self.pending_reveal = None;
                self.pending_found = None;
                return;
            }
            Update::Gone => return,
            Update::Event(event) => event,
        };
        match event {
            ToWindow::Decided { id, ok } => {
                self.hold_under(id);
                self.decided.insert(id, Some(ok));
            }
            ToWindow::Lapsed { id } => {
                self.hold_under(id);
                self.decided.insert(id, None);
            }
            ToWindow::Ran { id, text, .. } => {
                self.ran.insert(id, text);
            }
            ToWindow::FormClosed { id, closed, .. } => {
                if let Some(card) = self.forms.get_mut(&id) {
                    card.close(closed);
                }
            }
            ToWindow::Form { id, ref form, .. } => {
                self.keep_form(id, form, cx);
                self.show(event, now(cx));
            }
            ToWindow::From { topic, name, line } => self.show_from(topic, name, line, cx),
            ToWindow::BrowserAt { pc, here } => self.browser_at = Some((pc, here)),
            ToWindow::Named {
                channel,
                place,
                room,
            } => {
                self.rooms.insert((channel, place), room);
            }
            ToWindow::Live { .. } => {
                self.live = true;
                self.forms_before.clear();
                if self
                    .pending_reveal
                    .as_ref()
                    .is_some_and(|(target, _)| *target == self.topic)
                    && let Some((_, at)) = self.pending_reveal.take()
                {
                    self.reveal_loaded(at, cx);
                }
                if self
                    .pending_found
                    .as_ref()
                    .is_some_and(|(target, _, _)| *target == self.topic)
                    && let Some((_, picked, query)) = self.pending_found.take()
                {
                    self.open_found_in_current_topic(picked, query, cx);
                }
            }
            ToWindow::SoughtFile {
                path,
                at,
                elsewhere,
            } => self.sought(path, at, elsewhere, cx),
            ToWindow::Reveal { at, topic } => self.reveal(at, topic, cx),
            ToWindow::Working { busy } => self.busy = busy,
            ToWindow::Topics {
                list,
                default_unread,
                default_instructions,
                instructs,
                ..
            } => {
                self.topics = list;
                self.default_unread = default_unread;
                self.default_instructions = default_instructions;
                self.instructs = instructs;
                self.follow_instructions(cx);
                if let Some(find) = &self.find {
                    let names = self.find_topic_names();
                    find.update(cx, |find, cx| {
                        find.set_topics(names);
                        cx.notify();
                    });
                }
                if let Some(active) = self.topic.as_deref()
                    && !self.topics.iter().any(|topic| topic.id == active)
                {
                    self.topic = None;
                    self.replying = None;
                    self.watched_sent = None;
                }
            }
            ToWindow::Topic { topic } => {
                if self.topic != topic {
                    self.topic = topic;
                    self.replying = None;
                    self.watched_sent = None;
                }
                if self
                    .pending_reveal
                    .as_ref()
                    .is_some_and(|(target, _)| *target != self.topic)
                {
                    self.pending_reveal = None;
                }
                if self
                    .pending_found
                    .as_ref()
                    .is_some_and(|(target, _, _)| *target != self.topic)
                {
                    self.pending_found = None;
                }
            }
            ToWindow::JobNow { now } => {
                let restarted = self
                    .jobs
                    .get(&now.id)
                    .is_some_and(|prior| now.started > prior.started);
                if now.ended.is_some() || restarted {
                    self.jobs_stopping.remove(&now.id);
                }
                self.jobs.insert(now.id.clone(), now);
            }
            ToWindow::JobStopFailed { id } => {
                self.jobs_stopping.remove(&id);
            }
            event => self.show(event, now(cx)),
        }
    }

    fn keep_form(&mut self, id: u64, form: &Form, cx: &mut Context<Self>) {
        let card = self
            .forms_before
            .remove(&id)
            .filter(|before| before.waits() && before.form == *form)
            .unwrap_or_else(|| FormCard::new(form.clone(), cx));
        self.forms.insert(id, card);
    }

    fn show_from(
        &mut self,
        topic: String,
        name: String,
        line: Box<ToWindow>,
        cx: &mut Context<Self>,
    ) {
        match line.as_ref() {
            ToWindow::Decided { .. }
            | ToWindow::Lapsed { .. }
            | ToWindow::Ran { .. }
            | ToWindow::FormClosed { .. } => return self.apply(Update::Event(*line), cx),
            ToWindow::Retried => {
                self.failed_elsewhere.remove(&topic);
                return;
            }
            ToWindow::ModelFailed { .. } => {
                self.failed_elsewhere
                    .insert(topic.clone(), self.lines.len());
            }
            ToWindow::Form { id, form, .. } => self.keep_form(*id, form, cx),
            _ => {}
        }
        self.show(ToWindow::From { topic, name, line }, now(cx));
    }
}
