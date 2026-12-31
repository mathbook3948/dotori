//! One window's connection: checking its greeting, catching it up on the conversation, then
//! passing messages both ways until it or dotori goes.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;

use dotori_core::channel::Inbox;
use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use serde_json::Value;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use crate::attachment;
use dotori_link::quote::QuoteForm;
use dotori_link::window::Carried;
use dotori_link::window::FromWindow;
use dotori_link::window::Hello;
use dotori_link::window::JobNow;
use dotori_link::window::KeptFile;
use dotori_link::window::KnownPcs;
use dotori_link::window::ToWindow;
use dotori_link::window::Welcome;
use dotori_link::wire;
use dotori_link::wire::Outbox;

use super::Decision;
use super::Hub;
use super::NAME_LONGEST;
use super::Published;
use super::Split;
use super::TopicAction;
use super::kept;
use super::screen::Asked;
use super::screen::Watch;
use super::sought;
use crate::channel::files::keep_carried;
use crate::peer::hub::Window;

const HELLO_LONGEST: u64 = 256 * 1024;
/// The longest line a window and the daemon send each other once the window is let in.
pub const LINE_LONGEST: u64 = 16 * 1024 * 1024;
const HELLO_WAIT: Duration = Duration::from_secs(5);

pub(super) struct Gate {
    pub(super) build: String,
    pub(super) still: Duration,
}

pub(super) async fn serve(stream: TcpStream, gate: Gate, hub: Arc<Hub>, inbox: Arc<dyn Inbox>) {
    let (read, write) = stream.into_split();
    let mut write = Out::Tcp(write);
    let mut reader = BufReader::new(read);
    let mut line = Vec::new();
    let mut quitting = hub.quitting.subscribe();
    let greeted = tokio::select! {
        biased;
        () = quits(&mut quitting) => {
            say_quitting(&mut write).await;
            return;
        }
        greeted = time::timeout(HELLO_WAIT, next_line(&mut reader, &mut line, HELLO_LONGEST)) => greeted,
    };
    let hello = match greeted {
        Ok(Ok(true)) => serde_json::from_slice::<Hello>(&line).ok(),
        _ => None,
    };
    let Some(hello) = hello else {
        return;
    };
    if let Some(theirs) = hello.build {
        let Ok(welcome) = serde_json::to_string(&Welcome {
            build: gate.build.clone(),
        }) else {
            return;
        };
        if write.send(&welcome).await.is_err() {
            return;
        }
        if theirs != gate.build {
            if !hub.turned_away.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "dotori: a window from another build of dotori connected, so it is turned \
                     away; quit dotori and start it again"
                );
            }
            return;
        }
    }
    if hello.quit {
        hub.quit_asked.send_replace(true);
        quits(&mut quitting).await;
        say_quitting(&mut write).await;
        return;
    }
    let (_, kept) = watch::channel(false);
    talk(
        write,
        In::Tcp { reader, line },
        Talk {
            still: gate.still,
            cut: kept,
            on_this_pc: true,
            phone: None,
            pcs: None,
        },
        hub,
        inbox,
    )
    .await;
}

/// Serves a window on another device, such as a phone, over the Noise line it opened: the same
/// talk as a window on this PC, without the greeting the line's handshake already stood for. A
/// file it names is a path on that device, so what it says goes without files.
pub(super) async fn serve_window(
    window: Window,
    still: Duration,
    hub: Arc<Hub>,
    inbox: Arc<dyn Inbox>,
) {
    let Window { line, cut, mut pcs } = window;
    pcs.mark_changed();
    let phone = dotori_link::hex(&line.public_key);
    let (outbox, outgoing) = wire::outbox();
    let (heard, hearing) = mpsc::unbounded_channel();
    let carrying = line.carry(outgoing, heard);
    let mut carrying = std::pin::pin!(carrying);
    let talking = talk(
        Out::Line(outbox),
        In::Line(hearing),
        Talk {
            still,
            cut,
            on_this_pc: false,
            phone: Some(phone),
            pcs: Some(pcs),
        },
        hub,
        inbox,
    );
    tokio::select! {
        _ = &mut carrying => return,
        () = talking => {}
    }
    let _ = time::timeout(LAST_WAIT, carrying).await;
}

const LAST_WAIT: Duration = Duration::from_secs(5);

struct Talk {
    still: Duration,
    cut: watch::Receiver<bool>,
    on_this_pc: bool,
    phone: Option<String>,
    pcs: Option<watch::Receiver<KnownPcs>>,
}

enum Out {
    Tcp(OwnedWriteHalf),
    Line(Outbox),
}

impl Out {
    async fn send(&mut self, line: &str) -> io::Result<()> {
        match self {
            Self::Tcp(write) => send(write, line).await,
            Self::Line(outbox) if outbox.put(Arc::from(line.as_bytes())) => Ok(()),
            Self::Line(_) => Err(io::Error::other("the window fell too far behind")),
        }
    }
}

enum In {
    Tcp {
        reader: BufReader<OwnedReadHalf>,
        line: Vec<u8>,
    },
    Line(mpsc::UnboundedReceiver<Value>),
}

impl In {
    async fn next(&mut self) -> Option<Option<FromWindow>> {
        match self {
            Self::Tcp { reader, line } => match next_line(reader, line, LINE_LONGEST).await {
                Ok(true) => Some(serde_json::from_slice(line).ok().map(|said| match said {
                    FromWindow::Say {
                        text,
                        files,
                        quote,
                        id,
                        topic,
                        ..
                    } => FromWindow::Say {
                        text,
                        files,
                        carried: Vec::new(),
                        quote,
                        id,
                        topic,
                    },
                    said => said,
                })),
                Ok(false) | Err(_) => None,
            },
            Self::Line(heard) => {
                let said = serde_json::from_value(heard.recv().await?).ok();
                Some(said.map(|said| match said {
                    FromWindow::Say {
                        text,
                        carried,
                        quote,
                        id,
                        topic,
                        ..
                    } => FromWindow::Say {
                        text,
                        files: Vec::new(),
                        carried,
                        quote,
                        id,
                        topic,
                    },
                    said => said,
                }))
            }
        }
    }
}

async fn talk(mut write: Out, mut reader: In, talk: Talk, hub: Arc<Hub>, inbox: Arc<dyn Inbox>) {
    let Talk {
        still: every,
        mut cut,
        on_this_pc,
        phone,
        mut pcs,
    } = talk;
    let (reveals, mut revealed) = mpsc::unbounded_channel();
    let reveals = on_this_pc.then_some(reveals);
    let (own_out, mut own_lines) = mpsc::unbounded_channel::<String>();
    let door = if on_this_pc {
        None
    } else {
        locked(&hub.screen).clone()
    };
    let keeping = if on_this_pc {
        None
    } else {
        locked(&hub.keeping).clone()
    };
    let mut screen: Option<Watch> = None;
    let mut quitting = hub.quitting.subscribe();
    let watching = Arc::new(Watching::new(Arc::clone(&hub)));
    let watching_send = Arc::clone(&watching);
    let window = watching.window;
    let (switch_tx, mut switch_rx) = mpsc::unbounded_channel::<Option<String>>();
    hub.register_switcher(window, switch_tx.clone());
    let mut still = time::interval_at(time::Instant::now() + every, every);
    still.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    let mut browser = hub.browser.subscribe();
    let mut persona = hub.persona.subscribe();
    let mut topics_line = hub.topics_line.subscribe();
    let mut working = hub.working.subscribe();
    let mut jobs = Jobs::new(&hub);
    let mut stop_failed = hub.job_stop_failed.subscribe();
    let mut again = hub.again.subscribe();
    again.mark_unchanged();
    let joining = Arc::clone(&hub);
    let sending = async move {
        let mut active_topic: Option<String> = None;
        let mut last_busy: Option<bool> = None;
        let mut last_again = again.borrow().get(&active_topic).copied().unwrap_or(0);
        let mut live = catch_up(
            &joining,
            (&active_topic, false),
            (window, reveals.as_ref()),
            &mut write,
            [&mut browser, &mut persona, &mut topics_line],
            &mut working,
            &mut last_busy,
        )
        .await?;
        jobs.send_all(&mut write).await?;
        loop {
            tokio::select! {
                biased;
                () = quits(&mut quitting) => {
                    say_quitting(&mut write).await;
                    return Ok(());
                }
                () = cut_off(&mut cut) => return Ok(()),
                Some(new_topic) = switch_rx.recv() => {
                    active_topic = joining.set_window_topic_checked(window, new_topic);
                    watching_send.set_topic(active_topic.clone());
                    if let Ok(line) = serde_json::to_string(&ToWindow::Again) {
                        write.send(&line).await?;
                    }
                    last_again = again.borrow_and_update().get(&active_topic).copied().unwrap_or(0);
                    live = catch_up(
                        &joining,
                        (&active_topic, true),
                        (window, reveals.as_ref()),
                        &mut write,
                        [&mut browser, &mut persona, &mut topics_line],
                        &mut working,
                        &mut last_busy,
                    )
                    .await?;
                    jobs.send_all(&mut write).await?;
                }
                changed = again.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now_again = again.borrow_and_update().get(&active_topic).copied().unwrap_or(0);
                    if now_again == last_again {
                        continue;
                    }
                    last_again = now_again;
                    if let Ok(line) = serde_json::to_string(&ToWindow::Again) {
                        write.send(&line).await?;
                    }
                    live = catch_up(
                        &joining,
                        (&active_topic, false),
                        (window, reveals.as_ref()),
                        &mut write,
                        [&mut browser, &mut persona, &mut topics_line],
                        &mut working,
                        &mut last_busy,
                    )
                    .await?;
                    jobs.send_all(&mut write).await?;
                }
                Some(line) = revealed.recv() => write.send(&line).await?,
                Some(line) = own_lines.recv() => write.send(&line).await?,
                failed = stop_failed.recv() => match failed {
                    Ok(id) => {
                        if let Ok(line) = serde_json::to_string(&ToWindow::JobStopFailed { id }) {
                            write.send(&line).await?;
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return Ok(()),
                },
                published = live.recv() => match published {
                    Ok(published) => {
                        if published.topic == active_topic {
                            write.send(&published.line).await?;
                        } else if active_topic.is_none() {
                            for line in &published.in_main {
                                write.send(line).await?;
                            }
                        }
                    }
                    Err(RecvError::Lagged(_) | RecvError::Closed) => {
                        return Ok::<(), io::Error>(());
                    }
                },
                known = next_pcs(&mut pcs) => {
                    if let Ok(line) = serde_json::to_string(&ToWindow::Pcs { known }) {
                        write.send(&line).await?;
                    }
                }
                changed = browser.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now = browser.borrow_and_update().clone();
                    if let Some(line) = now {
                        write.send(&line).await?;
                    }
                }
                changed = persona.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now = persona.borrow_and_update().clone();
                    if let Some(line) = now {
                        write.send(&line).await?;
                    }
                }
                changed = topics_line.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now = topics_line.borrow_and_update().clone();
                    if let Some(line) = now {
                        write.send(&line).await?;
                    }
                }
                changed = working.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let busy = working.borrow_and_update().get(&active_topic).copied().unwrap_or(false);
                    if last_busy != Some(busy) {
                        last_busy = Some(busy);
                        if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
                            write.send(&line).await?;
                        }
                    }
                }
                changed = jobs.now.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    jobs.send_new(&mut write).await?;
                }
                _ = still.tick() => {
                    let busy = working.borrow_and_update().get(&active_topic).copied().unwrap_or(false);
                    last_busy = Some(busy);
                    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
                        write.send(&line).await?;
                    }
                }
            }
        }
    };
    let receiving = async {
        let mut parts = kept::OpenParts::new(own_out.clone());
        let mut skills = kept::OpenSites::skills(own_out.clone());
        let mut vault = kept::OpenSites::vault(own_out.clone());
        let mut connectors = kept::OpenSites::connectors(own_out.clone());
        let mut login = kept::FollowedLogin::new(own_out.clone());
        let mut finding = kept::Finding::new(own_out.clone());
        while let Some(said) = reader.next().await {
            let (text, files, carried, quote, named, topic) = match said {
                Some(FromWindow::Say {
                    text,
                    files,
                    carried,
                    quote,
                    id,
                    topic,
                }) => (text, files, carried, quote, id, topic),
                Some(FromWindow::Decide { id, ok, app_wide }) => {
                    hub.decide(Decision { id, ok, app_wide });
                    continue;
                }
                Some(FromWindow::ForgetFact { id }) => {
                    hub.forget(id);
                    continue;
                }
                Some(FromWindow::SplitFact { id }) => {
                    hub.split(Split::Fact(id));
                    continue;
                }
                Some(FromWindow::SplitAlias { id }) => {
                    hub.split(Split::Alias(id));
                    continue;
                }
                Some(FromWindow::LeaveGroup { entity, group }) => {
                    hub.split(Split::Group { entity, group });
                    continue;
                }
                Some(FromWindow::SplitGroupName { id }) => {
                    hub.split(Split::GroupName(id));
                    continue;
                }
                Some(FromWindow::Retry { topic }) => {
                    hub.retry(topic);
                    continue;
                }
                Some(FromWindow::StopJob { id }) => {
                    hub.stop_job(id);
                    continue;
                }
                Some(FromWindow::Fill { id, values }) => {
                    hub.fill((id, values));
                    continue;
                }
                Some(FromWindow::SeekFile { path, whole }) => {
                    if on_this_pc && let Some(seeking) = hub.seeking.get() {
                        sought::answer(Arc::clone(seeking), path, whole, own_out.clone());
                    }
                    continue;
                }
                Some(FromWindow::ReadFile { path, at }) => {
                    if !on_this_pc && let Some(seeking) = hub.seeking.get() {
                        sought::answer_piece(Arc::clone(seeking), path, at, own_out.clone());
                    }
                    continue;
                }
                Some(FromWindow::Watched { watched, topic }) => {
                    watching.set_watched(watched, topic);
                    continue;
                }
                Some(FromWindow::OpenTopic { topic }) => {
                    let _ = switch_tx.send(topic);
                    continue;
                }
                Some(FromWindow::AddTopic { name }) => {
                    hub.topic_action(TopicAction::Add { window, name });
                    continue;
                }
                Some(FromWindow::RemoveTopic { id }) => {
                    hub.topic_action(TopicAction::Remove { id });
                    continue;
                }
                Some(FromWindow::ArrangeTopics { ids }) => {
                    hub.topic_action(TopicAction::Arrange { ids });
                    continue;
                }
                Some(FromWindow::InstructTopic {
                    id,
                    before,
                    instructions,
                }) => {
                    hub.topic_action(TopicAction::Instruct {
                        id,
                        before,
                        instructions,
                    });
                    continue;
                }
                Some(FromWindow::Notices { stays, push }) => {
                    if let Some(phone) = &phone {
                        hub.notices(window, phone.clone(), stays, push, own_out.clone());
                    }
                    continue;
                }
                Some(FromWindow::WatchScreen) => {
                    if screen.is_none()
                        && let Some(door) = &door
                    {
                        screen = Some(Watch::start(door.clone(), own_out.clone()));
                    }
                    continue;
                }
                Some(FromWindow::NextFrame) => {
                    if let Some(screen) = &screen {
                        screen.ask(Asked::NextFrame);
                    }
                    continue;
                }
                Some(FromWindow::ToScreen { line }) => {
                    if let Some(screen) = &screen {
                        screen.ask(Asked::Line(line));
                    }
                    continue;
                }
                Some(FromWindow::Find { query, before }) => {
                    if let Some(keeping) = &keeping {
                        finding.find(keeping, query, before);
                    }
                    continue;
                }
                Some(FromWindow::Past { id, toward }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Past { id, toward }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Glance) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Glance, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Routines) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Routines, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::TurnRoutine { id, on }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Turn { id, on }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::RemoveRoutine { id }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Remove { id }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Skills) => {
                    if let Some(keeping) = &keeping {
                        skills.open(keeping).await;
                    }
                    continue;
                }
                Some(FromWindow::Skill { name }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Skill { name }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::RemoveSkill { name, base }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::RemoveSkill { name, base };
                        kept::answer(keeping, asked, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::ChangeSkill { name, base, body }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::ChangeSkill { name, base, body };
                        kept::answer(keeping, asked, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Memory { query }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Memory { query }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Fact { id }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Fact { id }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Usage { span }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::Usage { span }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Settings { part }) => {
                    if let Some(keeping) = &keeping {
                        parts.open(keeping, part).await;
                    }
                    continue;
                }
                Some(FromWindow::SetSetting {
                    part,
                    row,
                    value,
                    was,
                }) => {
                    if let Some(keeping) = &keeping {
                        parts.set(keeping, part, row, value, was).await;
                    }
                    continue;
                }
                Some(FromWindow::Vault) => {
                    if let Some(keeping) = &keeping {
                        vault.open(keeping).await;
                    }
                    continue;
                }
                Some(FromWindow::ChangeSecret {
                    name,
                    hosts,
                    id,
                    value,
                }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::ChangeSecret {
                            name,
                            hosts,
                            id,
                            value,
                        };
                        kept::answer(keeping, asked, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::ForgetSecret { name }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::ForgetSecret { name }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::ChangeSite {
                    name,
                    site,
                    id,
                    password,
                    trusted,
                }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::ChangeSite {
                            name,
                            site,
                            id,
                            password,
                            trusted,
                        };
                        kept::answer(keeping, asked, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::UnlinkSite { name }) => {
                    if let Some(keeping) = &keeping {
                        kept::answer(keeping, kept::Asked::UnlinkSite { name }, &own_out).await;
                    }
                    continue;
                }
                Some(FromWindow::Connectors) => {
                    if let Some(keeping) = &keeping {
                        login.beside(keeping, connectors.open(keeping)).await;
                    }
                    continue;
                }
                Some(FromWindow::AddConnector {
                    preset,
                    name,
                    by_program,
                    address,
                    program,
                    args,
                    token,
                    client_id,
                    client_secret,
                    ask,
                    signs_in,
                }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::AddConnector(kept::AddConnector {
                            preset,
                            name,
                            by_program,
                            address,
                            program,
                            args,
                            token,
                            client_id,
                            client_secret,
                            ask,
                            signs_in,
                        });
                        let answering = kept::answer(keeping, asked, &own_out);
                        login.beside(keeping, answering).await;
                    }
                    continue;
                }
                Some(FromWindow::ChangeConnector {
                    was,
                    name,
                    by_program,
                    address,
                    program,
                    args,
                    token,
                    client_id,
                    client_secret,
                    ask,
                    signs_in,
                }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::ChangeConnector(kept::ChangeConnector {
                            was,
                            name,
                            by_program,
                            address,
                            program,
                            args,
                            token,
                            client_id,
                            client_secret,
                            ask,
                            signs_in,
                        });
                        let answering = kept::answer(keeping, asked, &own_out);
                        login.beside(keeping, answering).await;
                    }
                    continue;
                }
                Some(FromWindow::ConnectorLogin { step }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::ConnectorLogin(step);
                        let answering = kept::answer(keeping, asked, &own_out);
                        login.beside(keeping, answering).await;
                    }
                    continue;
                }
                Some(FromWindow::RemoveConnector { name }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::RemoveConnector { name };
                        let answering = kept::answer(keeping, asked, &own_out);
                        login.beside(keeping, answering).await;
                    }
                    continue;
                }
                Some(FromWindow::SetScriptConnectorAsk { name, ask }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::SetScriptConnectorAsk { name, ask };
                        let answering = kept::answer(keeping, asked, &own_out);
                        login.beside(keeping, answering).await;
                    }
                    continue;
                }
                Some(FromWindow::RemoveScriptConnector { name }) => {
                    if let Some(keeping) = &keeping {
                        let asked = kept::Asked::RemoveScriptConnector { name };
                        let answering = kept::answer(keeping, asked, &own_out);
                        login.beside(keeping, answering).await;
                    }
                    continue;
                }
                None => continue,
            };
            let named = named.filter(|id| id.len() <= NAME_LONGEST);
            let taking = match named {
                Some(id) => match Taking::begin(&hub, id).await {
                    Ok(taking) => Some(taking),
                    Err(id) => {
                        say_taken(&own_out, id);
                        continue;
                    }
                },
                None => None,
            };
            let mut attachments = described(files).await;
            if !carried.is_empty() {
                let ids: Vec<String> = carried.iter().map(|file| file.id.clone()).collect();
                let kept = kept(carried).await;
                let files: Vec<KeptFile> = ids
                    .into_iter()
                    .zip(&kept)
                    .filter(|(id, _)| !id.is_empty())
                    .filter_map(|(id, file)| {
                        let path = file.as_ref()?.path.clone();
                        Some(KeptFile { id, path })
                    })
                    .collect();
                if !files.is_empty()
                    && let Ok(line) = serde_json::to_string(&ToWindow::Kept { files })
                {
                    let _ = own_out.send(line);
                }
                attachments.extend(kept.into_iter().flatten());
            }
            let Ok(content) = Content::with_attachments(text, attachments) else {
                continue;
            };
            let content = content.quoting(quote.map(QuoteForm::into_quote));
            let id = taking.as_ref().and_then(|taking| taking.id.clone());
            let pc = if on_this_pc { hub.here() } else { None };
            let incoming = hub.incoming(id, content, Some(SystemTime::now()), pc, topic);
            let id = incoming.id.as_str().to_owned();
            hub.publish_said(&incoming, None);
            if inbox.push(incoming).await.is_err() {
                return;
            }
            match taking {
                Some(taking) => say_taken(&own_out, taking.done()),
                None => hub.named().take(id),
            }
        }
    };
    tokio::select! {
        _ = sending => {}
        () = receiving => {}
    }
}

fn say_taken(own_out: &mpsc::UnboundedSender<String>, id: String) {
    if let Ok(line) = serde_json::to_string(&ToWindow::Taken { id }) {
        let _ = own_out.send(line);
    }
}

struct Taking {
    hub: Arc<Hub>,
    id: Option<String>,
}

impl Taking {
    async fn begin(hub: &Arc<Hub>, id: String) -> Result<Self, String> {
        loop {
            let let_go = hub.named_let_go.notified();
            {
                let mut named = hub.named();
                if named.taken.contains(&id) {
                    return Err(id);
                }
                if named.taking.insert(id.clone()) {
                    return Ok(Self {
                        hub: Arc::clone(hub),
                        id: Some(id),
                    });
                }
            }
            let_go.await;
        }
    }

    fn done(mut self) -> String {
        let id = self.id.take().unwrap_or_default();
        let mut named = self.hub.named();
        named.taking.remove(&id);
        named.take(id.clone());
        drop(named);
        self.hub.named_let_go.notify_waiters();
        id
    }
}

impl Drop for Taking {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.hub.named().taking.remove(&id);
            self.hub.named_let_go.notify_waiters();
        }
    }
}

struct Watching {
    hub: Arc<Hub>,
    window: u64,
    state: Mutex<(bool, Option<String>)>,
}

impl Watching {
    fn new(hub: Arc<Hub>) -> Self {
        let window = hub.next_window.fetch_add(1, Ordering::Relaxed);
        Self {
            hub,
            window,
            state: Mutex::new((false, None)),
        }
    }

    fn set_watched(&self, watched: bool, _topic: Option<String>) {
        let current = {
            let mut state = locked(&self.state);
            state.0 = watched;
            state.1.clone()
        };
        self.hub.watch(self.window, watched, current);
    }

    fn set_topic(&self, topic: Option<String>) {
        let watched = {
            let mut state = locked(&self.state);
            state.1 = topic.clone();
            state.0
        };
        if watched {
            self.hub.watch(self.window, true, topic);
        }
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.hub.watch(self.window, false, None);
        self.hub.leave(self.window);
    }
}

pub(super) async fn quits(quitting: &mut watch::Receiver<bool>) {
    let _ = quitting.wait_for(|quitting| *quitting).await;
}

async fn say_quitting(write: &mut Out) {
    if let Ok(line) = serde_json::to_string(&ToWindow::Quitting) {
        let _ = write.send(&line).await;
    }
}

struct Jobs {
    now: watch::Receiver<BTreeMap<String, JobNow>>,
    sent: HashMap<String, JobNow>,
}

impl Jobs {
    fn new(hub: &Hub) -> Self {
        Self {
            now: hub.jobs.subscribe(),
            sent: HashMap::new(),
        }
    }

    async fn send_all(&mut self, write: &mut Out) -> io::Result<()> {
        self.sent.clear();
        self.send_new(write).await
    }

    async fn send_new(&mut self, write: &mut Out) -> io::Result<()> {
        let now: Vec<JobNow> = self
            .now
            .borrow_and_update()
            .values()
            .filter(|job| self.sent.get(&job.id) != Some(*job))
            .cloned()
            .collect();
        for job in now {
            if let Ok(line) = serde_json::to_string(&ToWindow::JobNow { now: job.clone() }) {
                write.send(&line).await?;
            }
            self.sent.insert(job.id.clone(), job);
        }
        Ok(())
    }
}

async fn next_pcs(pcs: &mut Option<watch::Receiver<KnownPcs>>) -> KnownPcs {
    if let Some(pcs) = pcs
        && pcs.changed().await.is_ok()
    {
        return pcs.borrow_and_update().clone();
    }
    std::future::pending().await
}

async fn cut_off(cut: &mut watch::Receiver<bool>) {
    if cut.wait_for(|cut| *cut).await.is_err() {
        std::future::pending::<()>().await;
    }
}

async fn catch_up(
    hub: &Hub,
    (topic, send_topic): (&Option<String>, bool),
    (window, reveals): (u64, Option<&mpsc::UnboundedSender<String>>),
    write: &mut Out,
    standing: [&mut watch::Receiver<Option<String>>; 3],
    working: &mut watch::Receiver<BTreeMap<Option<String>, bool>>,
    last_busy: &mut Option<bool>,
) -> io::Result<broadcast::Receiver<Published>> {
    let (backlog, live, revealed) = hub.join(window, topic, reveals);
    if (send_topic || topic.is_some())
        && let Ok(line) = serde_json::to_string(&ToWindow::Topic {
            topic: topic.clone(),
        })
    {
        write.send(&line).await?;
    }
    for line in backlog {
        write.send(&line).await?;
    }
    for kept in standing {
        let now = kept.borrow_and_update().clone();
        if let Some(line) = now {
            write.send(&line).await?;
        }
    }
    let busy = working
        .borrow_and_update()
        .get(topic)
        .copied()
        .unwrap_or(false);
    *last_busy = Some(busy);
    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
        write.send(&line).await?;
    }
    if let Ok(line) = serde_json::to_string(&ToWindow::Live { at: now_ms() }) {
        write.send(&line).await?;
    }
    if let Some(line) = revealed {
        write.send(&line).await?;
    }
    Ok(live)
}

async fn described(files: Vec<String>) -> Vec<Attachment> {
    if files.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        files
            .iter()
            .filter_map(|path| attachment::describe(Path::new(path)).ok())
            .collect()
    })
    .await
    .unwrap_or_default()
}

async fn kept(carried: Vec<Carried>) -> Vec<Option<Attachment>> {
    let count = carried.len();
    tokio::task::spawn_blocking(move || keep_carried(carried))
        .await
        .unwrap_or_else(|_| vec![None; count])
}

async fn next_line(
    reader: &mut BufReader<OwnedReadHalf>,
    line: &mut Vec<u8>,
    longest: u64,
) -> io::Result<bool> {
    line.clear();
    line.shrink_to(HELLO_LONGEST as usize);
    let read = (&mut *reader)
        .take(longest + 1)
        .read_until(b'\n', line)
        .await?;
    if read == 0 {
        return Ok(false);
    }
    if line.len() as u64 > longest {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(true)
}

pub(super) async fn send(
    write: &mut tokio::net::tcp::OwnedWriteHalf,
    line: &str,
) -> io::Result<()> {
    write.write_all(line.as_bytes()).await?;
    write.write_all(b"\n").await
}
