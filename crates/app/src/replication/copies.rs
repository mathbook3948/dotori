use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_connectors::peer::hub::Heard;
use serde_json::Value;
use serde_json::json;

use super::Answered;
use super::BEHIND;
use super::CHANGES;
use super::COPY;
use super::COPY_NEXT;
use super::GIVING;
use super::Giving;
use super::PART;
use super::Replication;
use super::TAKING;
use super::Taking;

fn read_part(file: &Path, offset: u64) -> Result<Vec<u8>, String> {
    let fail = |error: std::io::Error| format!("{}: {error}", file.display());
    let mut opened = std::fs::File::open(file).map_err(fail)?;
    opened.seek(SeekFrom::Start(offset)).map_err(fail)?;
    let mut part = Vec::with_capacity(PART);
    opened
        .take(PART as u64)
        .read_to_end(&mut part)
        .map_err(fail)?;
    Ok(part)
}

fn write_part(file: &Path, offset: u64, part: &[u8]) -> Result<(), String> {
    let fail = |error: std::io::Error| format!("{}: {error}", file.display());
    let mut opened = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(offset == 0)
        .open(file)
        .map_err(fail)?;
    opened.seek(SeekFrom::Start(offset)).map_err(fail)?;
    opened.write_all(part).map_err(fail)?;
    opened.sync_all().map_err(fail)
}

impl Replication {
    pub(super) async fn give(&self, peer: &str) {
        let id = format!("{:016x}", getrandom::u64().unwrap_or_default());
        let file = self.copy_file(&format!("{GIVING}{}-{id}", peer.get(..16).unwrap_or(peer)));
        let memory = Arc::clone(&self.memory);
        let (key, into) = (peer.to_owned(), file.clone());
        let made = tokio::task::spawn_blocking(move || memory.copy_into(&key, &into)).await;
        let length = match made {
            Ok(Ok(length)) => length,
            Ok(Err(error)) => {
                eprintln!("dotori: no copy of the memory graph for another PC: {error}");
                let _ = std::fs::remove_file(&file);
                return;
            }
            Err(_) => {
                let _ = std::fs::remove_file(&file);
                return;
            }
        };
        let replaced = self.lock().giving.insert(
            peer.to_owned(),
            Giving {
                id: id.clone(),
                length,
                file,
            },
        );
        if let Some(replaced) = replaced {
            let _ = std::fs::remove_file(replaced.file);
        }
        self.send_part(peer, &id, 0).await;
    }

    pub(super) async fn give_part(self: Arc<Self>, heard: Heard) {
        let id = heard.message.get("copy").and_then(Value::as_str);
        let offset = heard.message.get("offset").and_then(Value::as_u64);
        let (Some(id), Some(offset)) = (id, offset) else {
            return;
        };
        self.send_part(&heard.public_key, id, offset).await;
    }

    async fn send_part(&self, peer: &str, id: &str, offset: u64) {
        let (length, file) = match self.lock().giving.get(peer) {
            Some(giving) if giving.id == id => (giving.length, giving.file.clone()),
            _ => return,
        };
        let reading = file.clone();
        let read = tokio::task::spawn_blocking(move || read_part(&reading, offset)).await;
        let part = match read {
            Ok(Ok(part)) => part,
            Ok(Err(error)) => {
                eprintln!("dotori: the copy of the memory graph does not read: {error}");
                return;
            }
            Err(_) => return,
        };
        let last = offset + part.len() as u64 >= length;
        self.linked.hub.send(
            peer,
            json!({
                "kind": COPY,
                "copy": id,
                "length": length,
                "offset": offset,
                "part": STANDARD.encode(&part),
            }),
        );
        if last {
            let mut place = self.lock();
            if place.giving.get(peer).is_some_and(|giving| giving.id == id) {
                place.giving.remove(peer);
            }
            drop(place);
            let _ = std::fs::remove_file(&file);
        }
    }

    pub(super) async fn take(self: Arc<Self>, heard: Heard) {
        let answered = match heard.message.get("kind").and_then(Value::as_str) {
            Some(CHANGES) => self.take_changes(&heard).await,
            Some(BEHIND) => Answered::Behind,
            Some(COPY) => match self.take_part(&heard).await {
                Some(answered) => answered,
                None => return,
            },
            _ => return,
        };
        let (waiting, ask_now) = {
            let mut place = self.lock();
            place.waiting = answered == Answered::Copied && place.taking.is_some();
            place.last = Some(answered);
            let ask_now = !place.waiting
                && (place.again
                    || answered == Answered::Copied
                    || matches!(answered, Answered::Changes { more: true, .. }));
            (place.waiting, ask_now)
        };
        self.answers.send_modify(|count| *count += 1);
        if !waiting {
            self.pass_redo(&heard.public_key).await;
        }
        if ask_now {
            self.ask(true).await;
        }
    }

    async fn take_part(&self, heard: &Heard) -> Option<Answered> {
        let message = &heard.message;
        let id = message.get("copy").and_then(Value::as_str)?.to_owned();
        let length = message.get("length").and_then(Value::as_u64)?;
        let offset = message.get("offset").and_then(Value::as_u64)?;
        let part = message
            .get("part")
            .and_then(Value::as_str)
            .and_then(|text| STANDARD.decode(text).ok())?;
        let _turn = self.taking_file.lock().await;
        {
            let mut place = self.lock();
            match place.taking.as_ref() {
                _ if offset == 0 => {
                    place.taking = Some(Taking {
                        id: id.clone(),
                        length,
                        written: 0,
                    });
                }
                Some(taking)
                    if taking.id == id && taking.written == offset && taking.length == length => {}
                _ => return None,
            }
        }
        let file = self.copy_file(TAKING);
        let into = file.clone();
        let size = part.len() as u64;
        let wrote = tokio::task::spawn_blocking(move || write_part(&into, offset, &part)).await;
        if !matches!(wrote, Ok(Ok(()))) {
            self.lock().taking = None;
            return Some(Answered::Failed);
        }
        let written = offset + size;
        if written < length {
            if let Some(taking) = self.lock().taking.as_mut() {
                taking.written = written;
            }
            self.linked.hub.send(
                &heard.public_key,
                json!({ "kind": COPY_NEXT, "copy": id, "offset": written }),
            );
            self.lock().asked_at = Some(Instant::now());
            return Some(Answered::Copied);
        }
        {
            let mut place = self.lock();
            if place.taking.as_ref().is_none_or(|taking| taking.id != id) {
                return None;
            }
            place.taking = None;
        }
        let memory = Arc::clone(&self.memory);
        let installing = file.clone();
        let installed = tokio::task::spawn_blocking(move || memory.install(&installing)).await;
        let _ = std::fs::remove_file(&file);
        match installed {
            Ok(Ok(())) => Some(Answered::Copied),
            Ok(Err(error)) => {
                eprintln!("dotori: the copy of the memory graph did not go in: {error}");
                Some(Answered::Failed)
            }
            Err(_) => Some(Answered::Failed),
        }
    }
}
