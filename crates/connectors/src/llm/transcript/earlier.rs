use std::collections::HashSet;

use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::message::Attachment;

use super::markup::element;
use super::markup::file;
use super::markup::result_tag;

const MOST: usize = 20;

/// The newest files that `conversation`, which the model is not shown, holds, oldest first. A
/// summary is free text, so it may leave out where a file is or on which PC.
pub(super) fn earlier_files(conversation: &[Entry], pc: Option<&str>) -> Option<String> {
    let mut named = HashSet::new();
    let mut tags = Vec::new();
    'entries: for entry in conversation.iter().rev() {
        for (place, tag) in tags_of(entry, pc).into_iter().rev() {
            if named.insert(place) {
                tags.push(tag);
            }
            if tags.len() == MOST {
                break 'entries;
            }
        }
    }
    tags.reverse();
    (!tags.is_empty()).then(|| element("earlier_files", &[], &tags.join("\n")))
}

type Place = (Option<String>, String);

fn tags_of(entry: &Entry, pc: Option<&str>) -> Vec<(Place, String)> {
    let attached = |files: &[Attachment]| -> Vec<(Place, String)> {
        files
            .iter()
            .map(|held| ((held.pc.clone(), held.path.clone()), file(held)))
            .collect()
    };
    match entry {
        Entry::Heard { message, .. } => attached(message.content.attachments()),
        Entry::ToolReturned {
            result: Ok(output), ..
        } => attached(&output.attachments),
        Entry::Acted { actions, .. } => actions
            .iter()
            .flat_map(|action| match action {
                Action::Say { content, .. } => attached(content.attachments()),
                Action::UseTool(_) | Action::Delegate(_) => Vec::new(),
            })
            .collect(),
        Entry::SubSessionReturned { spec, files, .. } => files
            .kept
            .iter()
            .filter_map(|kept| {
                let (path, tag) = result_tag(&spec.id, kept, pc, Some(&spec.title))?;
                Some(((pc.map(str::to_owned), path), tag))
            })
            .collect(),
        _ => Vec::new(),
    }
}
