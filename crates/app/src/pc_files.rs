//! Files on whichever of the owner's PCs they are, for the tools that send them, put them into a
//! page or hand them to a job. A file is always named with its PC, looked at on that PC under that
//! PC's own reach, and copied to the PC that needs it before the tool runs there, so no tool looks
//! for a path of one PC on another. The same goes for what the model is shown of the conversation:
//! each file in it says which PC it is on, and a picture on another PC is brought to be seen.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::attachment;
use dotori_connectors::attachment::Named;
use dotori_connectors::llm::files::MOST_PICTURE_BYTES;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::record::left;
use dotori_core::BoxFuture;
use dotori_core::carried::MOST_PICTURES;
use dotori_core::carried::Room;
use dotori_core::carried::carried;
use dotori_core::carried::every_file_mut;
use dotori_core::carried::files_of;
use dotori_core::conversation::Entry;
use dotori_core::llm::CopyHere;
use dotori_core::llm::FilesHere;
use dotori_core::llm::ModelRequest;
use dotori_core::lock::locked;
use dotori_core::message::Attachment;
use dotori_core::record::Marked;
use dotori_core::record::Record;
use dotori_core::record::RecordError;
use dotori_core::record::RecordStore;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use tokio::task::JoinSet;
use tokio::time;

use crate::file_relay::NotGiven;
use crate::file_relay::UNASKED_MOST;
use crate::file_relay::name_in;
use crate::main_session::Linked;
use crate::pc_tools::PcTools;
use crate::places;
use crate::places::Place;
use crate::tool_place::FILES;
use crate::tool_place::PC;

const SEEN_WAIT: Duration = Duration::from_secs(30);
const PICTURE_MOST: u64 = MOST_PICTURE_BYTES as u64;
const REMOVED: &str = "a PC the owner removed";
const NAMESAKES: usize = 3;
const ASK_AGAIN: Duration = Duration::from_secs(60);

/// What was looked for on another PC in vain, and when, so it is not asked for with each request.
pub(super) type Missing = HashMap<(String, String), Instant>;

impl PcTools {
    fn several(&self) -> Option<&Linked> {
        self.linked()
            .filter(|linked| !linked.hub.approved().is_empty())
    }

    fn place_of(&self, file: &Named) -> Result<Place, ToolError> {
        match (&file.pc, self.several()) {
            (None, Some(linked)) => Err(places::unsaid(linked).into()),
            _ => self.place_at(file.pc.as_deref()).map_err(ToolError::new),
        }
    }

    /// Why the files `call` names in `files` cannot be taken, before anything is asked of the
    /// owner: one says no PC, or its PC is not reached now.
    pub(crate) fn refuses_files(&self, call: &ToolCall) -> Option<ToolError> {
        let (_, files) = files_in(&call.input)?;
        files.iter().find_map(|file| {
            let error = self.place_of(file).err()?;
            Some(self.or_received(&file.path, error))
        })
    }

    /// `file` as it is now on the PC it is on, without moving it. One on another PC names that PC.
    pub(crate) async fn look_at(&self, file: Named) -> Result<Attachment, ToolError> {
        let looked = async {
            let place = self.place_of(&file)?;
            self.seen(&place, &file.path).await
        };
        looked
            .await
            .map_err(|error| self.or_received(&file.path, error))
    }

    fn or_received(&self, path: &str, error: ToolError) -> ToolError {
        let found = self
            .relay()
            .map(|relay| relay.of_that_name(path))
            .unwrap_or_default();
        if found.is_empty() {
            return error;
        }
        let places: Vec<String> = found
            .iter()
            .take(NAMESAKES)
            .map(|kept| kept.to_string_lossy().into_owned())
            .collect();
        let on = self
            .several()
            .map_or_else(|| String::from("here"), |_| format!("on {}", self.name()));
        let kept = format!(
            "A file named {} from a job or another PC is already {on}. If it is the one you mean, \
             name it by its path there: {}",
            name_in(path),
            places.join(", ")
        );
        ToolError {
            next: Some(match error.next {
                Some(next) => format!("{next}\n{kept}"),
                None => kept,
            }),
            ..error
        }
    }

    async fn seen(&self, place: &Place, path: &str) -> Result<Attachment, ToolError> {
        match place {
            Place::Here => self.own_file(path).await.map_err(|why| self.not_had(&why)),
            Place::There(key) => {
                let found = self.ask_to_lend(key, path).await?;
                Ok(Attachment {
                    pc: self.linked().map(|linked| linked.hub.name_of(key)),
                    ..found
                })
            }
        }
    }

    fn not_had(&self, why: &str) -> ToolError {
        match self.several() {
            None => ToolError::new(why.to_owned()),
            Some(linked) => ToolError {
                detail: format!("{why} on {}", linked.hub.name_of(&linked.own)),
                next: Some(format!(
                    "The file may be on another PC. The PCs are {}.",
                    places::listed(linked)
                )),
            },
        }
    }

    async fn own_file(&self, path: &str) -> Result<Attachment, String> {
        self.fill_in(path).await;
        described(path).await
    }

    /// Brings the file at `path` when that is where this PC keeps a file of a sub-session that
    /// only another PC has.
    pub(super) async fn fill_in(&self, path: &str) {
        if let Some(relay) = self.relay() {
            relay.fill_in(path).await;
        }
    }

    /// The file at `path` on this PC, which the linked PCs may fetch from now on.
    pub(super) async fn lend(&self, path: &str) -> Result<Attachment, String> {
        let found = self.own_file(path).await?;
        self.give(path);
        Ok(found)
    }

    /// Lets the linked PCs fetch the file at `path` on this PC from now on. Nothing is checked
    /// here, so `path` is never one a model named: a tool made the file, or the caller checked it.
    pub(super) fn give(&self, path: &str) {
        if let Some(relay) = self.relay() {
            relay.lend(path);
        }
    }

    /// Copies the file at `path` of the PC `from` to this one, for a call that names it here.
    pub(super) async fn keep(&self, from: &str, path: &str) -> Result<Attachment, String> {
        let relay = self.relay().ok_or("no other PC is linked now")?;
        let kept = relay.fetch(from, path, None).await.map_err(|why| {
            format!(
                "cannot bring {path}: {}",
                match why {
                    NotGiven::Gone => "its PC does not give it",
                    NotGiven::Silent => "its PC stopped answering",
                    NotGiven::Changed => "it changed while it was copied",
                    NotGiven::Unkept => "it could not be saved",
                }
            )
        })?;
        tokio::task::spawn_blocking(move || attachment::describe(&kept))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())
    }

    /// `file` on the PC with the key `to`, or on this one, copied there first when it is on
    /// another. The path is the one it has there.
    pub(crate) async fn bring(
        &self,
        file: Named,
        to: Option<&str>,
    ) -> Result<Attachment, ToolError> {
        let found = self.look_at(file.clone()).await?;
        let from = self.place_of(&file)?;
        let own = self.linked().map(|linked| linked.own.as_str());
        let to = to.filter(|to| Some(*to) != own);
        let there = match &from {
            Place::Here => None,
            Place::There(key) => Some(key.as_str()),
        };
        if there == to {
            return Ok(found);
        }
        match (there, to) {
            (Some(from), None) => self.keep(from, &file.path).await.map_err(ToolError::new),
            (_, Some(to)) => {
                if there.is_none() {
                    self.lend(&file.path).await.map_err(ToolError::new)?;
                }
                let from = there.or(own).unwrap_or_default();
                self.ask_to_keep(to, from, &file.path).await
            }
            (None, None) => Ok(found),
        }
    }

    /// `call` with the files it names in `files` copied to the PC with the key `to`, or to this
    /// one, and named by their paths there.
    pub(crate) async fn with_files_on(
        &self,
        to: Option<&str>,
        call: ToolCall,
    ) -> Result<ToolCall, ToolError> {
        let Some((mut input, files)) = files_in(&call.input) else {
            return Ok(call);
        };
        let mut paths = Vec::new();
        for file in files {
            paths.push(Value::from(self.bring(file, to).await?.path));
        }
        input[FILES] = Value::Array(paths);
        Ok(ToolCall {
            input: input.to_string(),
            ..call
        })
    }

    /// What a file this PC keeps says of the PC it is on, while the owner has more than one.
    pub(crate) fn result_pc(&self) -> Option<&str> {
        self.several().map(|_| self.name())
    }

    /// Names in `entry`, which the PC `device` wrote down, the PC of each file that names none.
    pub(crate) fn name_places(&self, entry: &mut Entry, device: &str) {
        let Some(linked) = self.several() else {
            return;
        };
        if self.relay().is_some_and(|relay| relay.device() == device) {
            left::on_pc(entry, self.name());
        } else {
            left::on_pc(entry, &made_on(&linked.hub, device));
        }
    }

    /// Says of every file in `request` which PC it is on, and brings the pictures it shows that
    /// are on other PCs, and the files of sub-session results, which were on the PC that ran the
    /// main session then.
    pub(crate) async fn place_files(self: &Arc<Self>, request: &mut ModelRequest, room: Room) {
        let own = self.name();
        let several = self.several().is_some();
        for entry in &mut request.conversation {
            for file in every_file_mut(entry) {
                if file
                    .pc
                    .as_deref()
                    .is_some_and(|pc| places::same_name(pc, own))
                {
                    file.pc = None;
                }
            }
            if several {
                left::on_pc(entry, own);
            }
        }
        if !several {
            return;
        }
        let shown = &request.conversation[carried(&request.conversation, room).start..];
        let (copies, ()) = tokio::join!(self.pictures(shown), self.results(shown));
        request.files = FilesHere {
            pc: Some(own.to_owned()),
            copies,
        };
    }

    async fn pictures(self: &Arc<Self>, shown: &[Entry]) -> Vec<CopyHere> {
        let elsewhere = shown
            .iter()
            .rev()
            .flat_map(|entry| files_of(entry).iter().rev())
            .filter(|file| file.image.is_some() && file.size <= PICTURE_MOST)
            .take(MOST_PICTURES)
            .filter_map(|file| {
                let pc = file.pc.as_ref()?;
                (!places::same_name(pc, self.name())).then_some((pc, file))
            });
        let mut coming = JoinSet::new();
        for (pc, file) in elsewhere {
            let (tools, pc, file) = (Arc::clone(self), pc.clone(), file.clone());
            coming.spawn(async move {
                let here = tools.picture(&pc, &file).await?;
                Some(CopyHere {
                    pc,
                    path: file.path,
                    here: here.to_string_lossy().into_owned(),
                })
            });
        }
        coming.join_all().await.into_iter().flatten().collect()
    }

    /// The copy here of the picture `file`, brought from the PC named `pc` when there is none.
    pub(super) async fn picture(&self, pc: &str, file: &Attachment) -> Option<PathBuf> {
        let (linked, relay) = (self.linked()?, self.relay()?);
        let key = places::known(linked, pc)?.public_key;
        if let Some(kept) = relay.has_copy(&key, file) {
            return Some(kept);
        }
        if !places::is_reached(linked, &key) {
            return None;
        }
        let bring = async {
            let most = Some(PICTURE_MOST);
            match relay.fetch(&key, &file.path, most).await {
                Err(NotGiven::Gone) => {
                    self.ask_to_lend(&key, &file.path).await.ok()?;
                    relay.fetch(&key, &file.path, most).await.ok()
                }
                fetched => fetched.ok(),
            }
        };
        self.once_a_while(&key, &file.path, bring).await
    }

    async fn results(&self, shown: &[Entry]) {
        let Some(relay) = self.relay() else {
            return;
        };
        for entry in shown {
            let Entry::SubSessionReturned { spec, files, .. } = entry else {
                continue;
            };
            for file in &files.kept {
                if !relay.has_result(&spec.id, &file.name) {
                    let bring = relay.seek_result(&spec.id, &file.name, Some(UNASKED_MOST));
                    self.once_a_while(&spec.id, &file.name, bring).await;
                }
            }
        }
    }

    async fn once_a_while<T>(
        &self,
        of: &str,
        name: &str,
        bring: impl Future<Output = Option<T>>,
    ) -> Option<T> {
        let key = (of.to_owned(), name.to_owned());
        {
            let mut missing = locked(self.missing());
            missing.retain(|_, at| at.elapsed() < ASK_AGAIN);
            if missing.contains_key(&key) {
                return None;
            }
        }
        let brought = time::timeout(SEEN_WAIT, bring).await.ok().flatten();
        if brought.is_none() {
            locked(self.missing()).insert(key, Instant::now());
        }
        brought
    }
}

fn made_on(hub: &Hub, device: &str) -> String {
    hub.name_of_device(device)
        .unwrap_or_else(|| String::from(REMOVED))
}

async fn described(path: &str) -> Result<Attachment, String> {
    let asked = PathBuf::from(path);
    tokio::task::spawn_blocking(move || attachment::named(&asked, dotori_reach::installed()))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("cannot take {path}: {error}"))
}

fn files_in(written: &str) -> Option<(Value, Vec<Named>)> {
    let input: Value = serde_json::from_str(written).ok()?;
    let files = Vec::<Named>::deserialize(input.get(FILES)?).ok()?;
    Some((input, files))
}

/// `schema` with the input that names the PC to run the tool on.
pub(crate) fn with_pc(schema: &str) -> String {
    let Ok(mut schema) = serde_json::from_str::<Value>(schema) else {
        return schema.to_owned();
    };
    schema["properties"][PC] = json!({
        "type": "string",
        "description": "The name of the PC to run it on, such as for an address only that PC opens or a file or server on it. Leave it out for a public address."
    });
    schema.to_string()
}

/// `call` without the PC it names, for the tool itself.
pub(crate) fn without_pc(call: ToolCall) -> ToolCall {
    let Ok(Value::Object(mut input)) = serde_json::from_str(&call.input) else {
        return call;
    };
    if input.remove(PC).is_none() {
        return call;
    }
    ToolCall {
        input: Value::Object(input).to_string(),
        ..call
    }
}

/// The raw record, where a file that a record of another PC names with no PC is said to be on that
/// PC, since each PC writes down its own files that way.
pub(crate) struct WhereMade {
    pub(crate) store: Arc<dyn RecordStore>,
    pub(crate) hub: Arc<Hub>,
}

impl RecordStore for WhereMade {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        Box::pin(async move {
            let marked = self.load_marked().await?;
            Ok(marked.into_iter().map(|marked| marked.record).collect())
        })
    }

    fn load_marked(&self) -> BoxFuture<'_, Result<Vec<Marked>, RecordError>> {
        Box::pin(async move {
            let mut marked = self.store.load_marked().await?;
            let mut names: HashMap<String, String> = HashMap::new();
            for Marked {
                record,
                here,
                device,
            } in &mut marked
            {
                let Some(device) = device.as_ref().filter(|_| !*here) else {
                    continue;
                };
                let name = names
                    .entry(device.clone())
                    .or_insert_with(|| made_on(&self.hub, device));
                left::on_pc(&mut record.entry, name);
            }
            Ok(marked)
        })
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        self.store.append(records)
    }
}

/// Names `files`, which are on the PC that runs the job, at the end of its brief.
pub(crate) fn in_brief(brief: &mut String, files: &[Attachment]) {
    if files.is_empty() {
        return;
    }
    brief.push_str("\n\nFiles for this job, on the PC you work on:");
    for file in files {
        brief.push_str(&format!("\n- {}", file.path));
    }
}

#[cfg(test)]
#[path = "pc_files.test.rs"]
mod tests;
