use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::conversation::Action;
use dotori_core::conversation::AskedCard;
use dotori_core::conversation::CardStep;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Failure;
use dotori_core::llm::ModelTrace;
use dotori_core::message::Address;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::OwnerSaid;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::record::Record;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::Origin;
use dotori_core::tool::Running;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_link::quote::QuoteForm;
use dotori_link::window::JobLimit;
use dotori_link::window::JobRan;
use serde::Deserialize;
use serde::Serialize;

use crate::attachment::AttachmentForm;
use crate::attachment::MissedForm;
use crate::attachment::ResultFilesForm;

/// One record as a line of the file. Field names are the file format, so they never change.
#[derive(Serialize, Deserialize)]
pub(crate) struct Line {
    at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
    entry: EntryForm,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum EntryForm {
    Heard {
        thread: u32,
        message: MessageForm,
    },
    Acted {
        actions: Vec<ActionForm>,
        answered: usize,
        trace: Option<TraceForm>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        more: bool,
    },
    ToolReturned {
        call: String,
        result: OutcomeForm,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentForm>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        waits_for_owner: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        running: Option<RunningForm>,
    },
    #[serde(rename = "sub_task_returned")]
    SubSessionReturned {
        spec: SpecForm,
        result: OutcomeForm,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stopped: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_model: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<JobLimit>,
        #[serde(default, skip_serializing_if = "ResultFilesForm::is_empty")]
        files: ResultFilesForm,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ran: Option<JobRan>,
    },
    SubSessionAway {
        spec: SpecForm,
        pc: String,
    },
    Refused {
        action: ActionForm,
    },
    DeliveryFailed {
        thread: u32,
        text: String,
        detail: String,
    },
    ModelFailed {
        #[serde(flatten, with = "dotori_link::failure::told")]
        failure: Failure,
        detail: String,
    },
    ChannelEnded {
        channel: String,
        detail: Option<String>,
    },
    Unsent {
        text: String,
    },
    Summarized {
        channel: String,
        message: String,
        text: String,
    },
    Card(CardForm),
    Recalled {
        channel: String,
        message: String,
        facts: Vec<String>,
    },
}

#[derive(Serialize, Deserialize)]
struct RunningForm {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pc: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
enum CardForm {
    Asked {
        card: u64,
        call: String,
        tool: String,
        input: String,
        by: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<OriginForm>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pc: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        runs_on: Option<String>,
    },
    Posted {
        card: u64,
        channel: String,
        room: String,
        message: String,
        tag: String,
        answers: bool,
    },
    Answered {
        card: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        app_wide: bool,
    },
    Done {
        card: u64,
        text: String,
    },
    Passed {
        card: u64,
        to: String,
    },
}

#[derive(Serialize, Deserialize)]
struct OriginForm {
    channel: String,
    place: String,
    owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    audience: Option<AudienceForm>,
}

#[derive(Serialize, Deserialize)]
struct MessageForm {
    id: String,
    channel: String,
    place: String,
    sender_id: String,
    sender_name: String,
    owner: bool,
    content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<AttachmentForm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    missed: Vec<MissedForm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    audience: Option<AudienceForm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quote: Option<QuoteForm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    owner_said: Vec<OwnerSaidForm>,
}

#[derive(Serialize, Deserialize)]
struct OwnerSaidForm {
    channel: String,
    message: String,
    text: String,
    #[serde(default)]
    at: i64,
}

impl OwnerSaidForm {
    fn of(said: &OwnerSaid) -> Self {
        Self {
            channel: said.channel.as_str().to_owned(),
            message: said.message.as_str().to_owned(),
            text: said.text.clone(),
            at: said
                .at
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .and_then(|since| i64::try_from(since.as_millis()).ok())
                .unwrap_or(0),
        }
    }

    fn into_said(self) -> Result<OwnerSaid, String> {
        Ok(OwnerSaid {
            channel: channel(&self.channel)?,
            message: ExternalMessageId::new(self.message),
            text: self.text,
            at: u64::try_from(self.at)
                .ok()
                .filter(|ms| *ms > 0)
                .map(|ms| UNIX_EPOCH + Duration::from_millis(ms)),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum AudienceForm {
    Owner,
    People { some: Vec<String>, total: usize },
    Anyone { scope: String },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ActionForm {
    Say {
        thread: u32,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<AttachmentForm>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        privately: bool,
    },
    UseTool {
        id: String,
        name: String,
        input: String,
    },
    Delegate(SpecForm),
}

#[derive(Serialize, Deserialize)]
struct SpecForm {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id: String,
    title: String,
    brief: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct TraceForm {
    provider: String,
    data: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OutcomeForm {
    Ok(String),
    Failed(String),
}

impl Line {
    pub(crate) fn of(record: &Record) -> Self {
        let at_ms = record
            .at
            .duration_since(UNIX_EPOCH)
            .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        Self {
            at_ms,
            topic: record.topic.clone(),
            entry: entry_form(&record.entry),
        }
    }

    pub(crate) fn at_ms(&self) -> u64 {
        self.at_ms
    }

    /// The record this line keeps. A message takes the record's time as the time it was heard,
    /// since a message is recorded as it arrives.
    pub(crate) fn into_record(self) -> Result<Record, String> {
        let at = UNIX_EPOCH + Duration::from_millis(self.at_ms);
        let mut entry = entry(self.entry)?;
        if let Entry::Heard { message, .. } = &mut entry {
            message.at = Some(at);
        }
        Ok(Record {
            at,
            topic: self.topic,
            entry,
        })
    }
}

fn entry_form(entry: &Entry) -> EntryForm {
    match entry {
        Entry::Heard { thread, message } => EntryForm::Heard {
            thread: thread.get(),
            message: MessageForm {
                id: message.id.as_str().to_owned(),
                channel: message.address.channel.as_str().to_owned(),
                place: message.address.place.as_str().to_owned(),
                sender_id: message.sender.id.as_str().to_owned(),
                sender_name: message.sender.name.clone(),
                owner: !matches!(message.sender.role, Role::CheckIn | Role::Other),
                content: message.content.as_str().to_owned(),
                attachments: message
                    .content
                    .attachments()
                    .iter()
                    .map(AttachmentForm::of)
                    .collect(),
                missed: message
                    .content
                    .missed()
                    .iter()
                    .map(MissedForm::of)
                    .collect(),
                audience: message.audience.as_ref().map(audience_form),
                pc: message.pc.clone(),
                host: message.host.clone(),
                quote: message.content.quote().map(QuoteForm::of),
                owner_said: message
                    .content
                    .owner_said()
                    .iter()
                    .map(OwnerSaidForm::of)
                    .collect(),
            },
        },
        Entry::Acted {
            actions,
            answered,
            trace,
            more,
        } => EntryForm::Acted {
            actions: actions.iter().map(action_form).collect(),
            answered: *answered,
            trace: trace.as_ref().map(|trace| TraceForm {
                provider: trace.provider.clone(),
                data: trace.data.clone(),
            }),
            more: *more,
        },
        Entry::ToolReturned { call, result } => EntryForm::ToolReturned {
            call: call.as_str().to_owned(),
            result: match result {
                Ok(output) => OutcomeForm::Ok(output.text.clone()),
                Err(error) => OutcomeForm::Failed(error.detail.clone()),
            },
            attachments: match result {
                Ok(output) => output.attachments.iter().map(AttachmentForm::of).collect(),
                Err(_) => Vec::new(),
            },
            waits_for_owner: result.as_ref().is_ok_and(|output| output.waits_for_owner),
            next: match result {
                Ok(output) => output.next.clone(),
                Err(error) => error.next.clone(),
            },
            running: match result {
                Ok(ToolOutput {
                    running: Some(Running { id, pc }),
                    ..
                }) => Some(RunningForm {
                    id: id.clone(),
                    pc: pc.clone(),
                }),
                _ => None,
            },
        },
        Entry::SubSessionReturned {
            spec,
            outcome,
            session,
            files,
            ran,
        } => EntryForm::SubSessionReturned {
            spec: spec_form(spec),
            result: match outcome {
                SubSessionOutcome::Finished(text) => OutcomeForm::Ok(text.clone()),
                SubSessionOutcome::Failed(text)
                | SubSessionOutcome::Stopped(text)
                | SubSessionOutcome::NoModel(text)
                | SubSessionOutcome::Limited { why: text, .. } => OutcomeForm::Failed(text.clone()),
            },
            session: session.clone(),
            stopped: matches!(outcome, SubSessionOutcome::Stopped(_)),
            no_model: matches!(outcome, SubSessionOutcome::NoModel(_)),
            limit: JobLimit::of(outcome),
            files: ResultFilesForm::of(files),
            ran: ran.as_ref().map(JobRan::of),
        },
        Entry::SubSessionAway { spec, pc } => EntryForm::SubSessionAway {
            spec: spec_form(spec),
            pc: pc.clone(),
        },
        Entry::Refused(action) => EntryForm::Refused {
            action: action_form(action),
        },
        Entry::DeliveryFailed {
            thread,
            text,
            detail,
        } => EntryForm::DeliveryFailed {
            thread: thread.get(),
            text: text.clone(),
            detail: detail.clone(),
        },
        Entry::ModelFailed { failure, detail } => EntryForm::ModelFailed {
            failure: *failure,
            detail: detail.clone(),
        },
        Entry::ChannelEnded { channel, detail } => EntryForm::ChannelEnded {
            channel: channel.as_str().to_owned(),
            detail: detail.clone(),
        },
        Entry::Unsent { text } => EntryForm::Unsent { text: text.clone() },
        Entry::Summarized { kept, text } => EntryForm::Summarized {
            channel: kept.channel.as_str().to_owned(),
            message: kept.id.as_str().to_owned(),
            text: text.clone(),
        },
        Entry::Card(step) => EntryForm::Card(card_form(step)),
        Entry::Recalled { message, facts } => EntryForm::Recalled {
            channel: message.channel.as_str().to_owned(),
            message: message.id.as_str().to_owned(),
            facts: facts.clone(),
        },
    }
}

fn audience_form(audience: &Audience) -> AudienceForm {
    match audience {
        Audience::Owner => AudienceForm::Owner,
        Audience::People { some, total } => AudienceForm::People {
            some: some.clone(),
            total: *total,
        },
        Audience::Anyone(scope) => AudienceForm::Anyone {
            scope: scope.clone(),
        },
    }
}

fn audience(form: AudienceForm) -> Audience {
    match form {
        AudienceForm::Owner => Audience::Owner,
        AudienceForm::People { some, total } => Audience::People { some, total },
        AudienceForm::Anyone { scope } => Audience::Anyone(scope),
    }
}

fn card_form(step: &CardStep) -> CardForm {
    match step {
        CardStep::Asked(asked) => CardForm::Asked {
            card: asked.card,
            call: asked.call.id.as_str().to_owned(),
            tool: asked.call.name.clone(),
            input: asked.call.input.clone(),
            by: asked.by.clone(),
            with: asked.with.clone(),
            to: asked.to.clone(),
            origin: asked.origin.as_ref().map(|origin| OriginForm {
                channel: origin.address.channel.as_str().to_owned(),
                place: origin.address.place.as_str().to_owned(),
                owner: origin.owner.clone(),
                audience: origin.audience.as_ref().map(audience_form),
            }),
            pc: asked.pc.clone(),
            runs_on: asked.runs_on.clone(),
        },
        CardStep::Posted {
            card,
            channel,
            room,
            message,
            tag,
            answers,
        } => CardForm::Posted {
            card: *card,
            channel: channel.as_str().to_owned(),
            room: room.clone(),
            message: message.clone(),
            tag: tag.clone(),
            answers: *answers,
        },
        CardStep::Answered { card, ok, app_wide } => CardForm::Answered {
            card: *card,
            ok: *ok,
            app_wide: *app_wide,
        },
        CardStep::Done { card, text } => CardForm::Done {
            card: *card,
            text: text.clone(),
        },
        CardStep::Passed { card, to } => CardForm::Passed {
            card: *card,
            to: to.clone(),
        },
    }
}

fn card_step(form: CardForm) -> Result<CardStep, String> {
    Ok(match form {
        CardForm::Asked {
            card,
            call,
            tool,
            input,
            by,
            with,
            to,
            origin,
            pc,
            runs_on,
        } => CardStep::Asked(AskedCard {
            card,
            call: ToolCall {
                id: ToolCallId::new(call),
                name: tool,
                input,
            },
            by,
            with,
            to,
            origin: origin
                .map(|origin| {
                    Ok::<_, String>(Origin {
                        address: Address {
                            channel: channel(&origin.channel)?,
                            place: Place::new(origin.place),
                        },
                        owner: origin.owner,
                        audience: origin.audience.map(audience),
                    })
                })
                .transpose()?,
            pc,
            runs_on,
        }),
        CardForm::Posted {
            card,
            channel: id,
            room,
            message,
            tag,
            answers,
        } => CardStep::Posted {
            card,
            channel: channel(&id)?,
            room,
            message,
            tag,
            answers,
        },
        CardForm::Answered { card, ok, app_wide } => CardStep::Answered { card, ok, app_wide },
        CardForm::Done { card, text } => CardStep::Done { card, text },
        CardForm::Passed { card, to } => CardStep::Passed { card, to },
    })
}

fn action_form(action: &Action) -> ActionForm {
    match action {
        Action::Say {
            thread,
            content,
            privately,
        } => ActionForm::Say {
            thread: thread.get(),
            text: content.as_str().to_owned(),
            files: content
                .attachments()
                .iter()
                .map(AttachmentForm::of)
                .collect(),
            privately: *privately,
        },
        Action::UseTool(call) => ActionForm::UseTool {
            id: call.id.as_str().to_owned(),
            name: call.name.clone(),
            input: call.input.clone(),
        },
        Action::Delegate(spec) => ActionForm::Delegate(spec_form(spec)),
    }
}

fn spec_form(spec: &SubSessionSpec) -> SpecForm {
    SpecForm {
        id: spec.id.clone(),
        title: spec.title.clone(),
        brief: spec.brief.clone(),
        folder: spec.folder.clone(),
        provider: spec.provider.clone(),
        pc: spec.pc.clone(),
        job: spec.job.clone(),
        session: spec.session.clone(),
        topic: spec.topic.clone(),
    }
}

fn entry(form: EntryForm) -> Result<Entry, String> {
    Ok(match form {
        EntryForm::Heard { thread, message } => Entry::Heard {
            thread: ThreadRef::new(thread),
            message: Message {
                id: ExternalMessageId::new(message.id),
                address: Address {
                    channel: channel(&message.channel)?,
                    place: Place::new(message.place),
                },
                sender: Sender {
                    id: ExternalUserId::new(message.sender_id),
                    name: message.sender_name,
                    role: match Role::on(&channel(&message.channel)?) {
                        Role::CheckIn => Role::CheckIn,
                        role if message.owner => role,
                        _ => Role::Other,
                    },
                },
                content: Content::received(
                    message.content,
                    message
                        .attachments
                        .into_iter()
                        .map(AttachmentForm::into_attachment)
                        .collect(),
                    message
                        .missed
                        .into_iter()
                        .map(MissedForm::into_missed)
                        .collect(),
                )
                .map_err(|error| error.to_string())?
                .quoting(message.quote.map(QuoteForm::into_quote))
                .passing_on(
                    message
                        .owner_said
                        .into_iter()
                        .map(OwnerSaidForm::into_said)
                        .collect::<Result<_, _>>()?,
                ),
                audience: message.audience.map(audience),
                at: None,
                pc: message.pc,
                host: message.host,
            },
        },
        EntryForm::Acted {
            actions,
            answered,
            trace,
            more,
        } => Entry::Acted {
            actions: actions.into_iter().map(action).collect::<Result<_, _>>()?,
            answered,
            trace: trace.map(|trace| ModelTrace {
                provider: trace.provider,
                data: trace.data,
            }),
            more,
        },
        EntryForm::ToolReturned {
            call,
            result,
            attachments,
            waits_for_owner,
            next,
            running,
        } => Entry::ToolReturned {
            call: ToolCallId::new(call),
            result: match result {
                OutcomeForm::Ok(text) => Ok(ToolOutput {
                    text,
                    attachments: attachments
                        .into_iter()
                        .map(AttachmentForm::into_attachment)
                        .collect(),
                    waits_for_owner,
                    next,
                    running: running.map(|RunningForm { id, pc }| Running { id, pc }),
                }),
                OutcomeForm::Failed(detail) => Err(ToolError { detail, next }),
            },
        },
        EntryForm::SubSessionReturned {
            spec,
            result,
            session,
            stopped,
            no_model,
            limit,
            files,
            ran,
        } => Entry::SubSessionReturned {
            spec: spec_of(spec),
            outcome: match result {
                OutcomeForm::Ok(text) => SubSessionOutcome::Finished(text),
                OutcomeForm::Failed(text) if stopped => SubSessionOutcome::Stopped(text),
                OutcomeForm::Failed(text) if no_model => SubSessionOutcome::NoModel(text),
                OutcomeForm::Failed(text) => JobLimit::ended(limit, text),
            },
            session,
            files: files.into_files(),
            ran: ran.map(JobRan::into_ran),
        },
        EntryForm::SubSessionAway { spec, pc } => Entry::SubSessionAway {
            spec: spec_of(spec),
            pc,
        },
        EntryForm::Refused { action: form } => Entry::Refused(action(form)?),
        EntryForm::DeliveryFailed {
            thread,
            text,
            detail,
        } => Entry::DeliveryFailed {
            thread: ThreadRef::new(thread),
            text,
            detail,
        },
        EntryForm::ModelFailed { failure, detail } => Entry::ModelFailed { failure, detail },
        EntryForm::ChannelEnded {
            channel: id,
            detail,
        } => Entry::ChannelEnded {
            channel: channel(&id)?,
            detail,
        },
        EntryForm::Unsent { text } => Entry::Unsent { text },
        EntryForm::Summarized {
            channel: id,
            message,
            text,
        } => Entry::Summarized {
            kept: MessageRef {
                channel: channel(&id)?,
                id: ExternalMessageId::new(message),
            },
            text,
        },
        EntryForm::Card(form) => Entry::Card(card_step(form)?),
        EntryForm::Recalled {
            channel: id,
            message,
            facts,
        } => Entry::Recalled {
            message: MessageRef {
                channel: channel(&id)?,
                id: ExternalMessageId::new(message),
            },
            facts,
        },
    })
}

fn action(form: ActionForm) -> Result<Action, String> {
    Ok(match form {
        ActionForm::Say {
            thread,
            text,
            files,
            privately,
        } => Action::Say {
            thread: ThreadRef::new(thread),
            content: Content::with_attachments(
                text,
                files
                    .into_iter()
                    .map(AttachmentForm::into_attachment)
                    .collect(),
            )
            .map_err(|error| error.to_string())?,
            privately,
        },
        ActionForm::UseTool { id, name, input } => Action::UseTool(ToolCall {
            id: ToolCallId::new(id),
            name,
            input,
        }),
        ActionForm::Delegate(spec) => Action::Delegate(spec_of(spec)),
    })
}

fn spec_of(form: SpecForm) -> SubSessionSpec {
    SubSessionSpec {
        id: form.id,
        title: form.title,
        brief: form.brief,
        folder: form.folder,
        provider: form.provider,
        pc: form.pc,
        job: form.job,
        session: form.session,
        topic: form.topic,
        files: Vec::new(),
    }
}

fn channel(raw: &str) -> Result<ChannelId, String> {
    ChannelId::parse(raw).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "form.test.rs"]
mod tests;
