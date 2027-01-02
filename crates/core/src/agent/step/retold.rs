use std::collections::HashSet;

use crate::conversation::Entry;
use crate::id::ChannelId;
use crate::message::Address;
use crate::message::Content;

/// Why a retelling did not go out. The model is called once more to say only what is new.
pub(super) const RETOLD: &str = "not sent, because the owner has already read most of it in the \
                                 channel's answer here. Say only what that answer does not, or \
                                 call end_turn when there is nothing to add";

const SAME_WORDS_LETTERS: usize = 8;
const SHORT_LETTERS: usize = 30;

/// Whether `content`, which the default conversation is about to say to `to`, mostly repeats
/// what topics answered since the last words from anyone else. The owner has read those answers
/// wherever `app` shows the conversation. Only the first try after an answer counts, so words the
/// model stands by go out, and so do words too short to be a burden twice.
///
/// Words count as the same from eight letters in a row: a few Korean words, and more than common
/// English ones share by chance with a long answer. Half is what a retelling with a line of its
/// own added still reaches, and a view that only names things from the answer does not.
pub(super) fn retells(
    conversation: &[Entry],
    app: &ChannelId,
    to: &Address,
    content: &Content,
) -> bool {
    if (to.channel != *app && !to.is_answer()) || !content.attachments().is_empty() {
        return false;
    }
    let mut answers = Vec::new();
    let mut earlier = false;
    for entry in conversation.iter().rev() {
        match entry {
            Entry::Acted { .. } => earlier = true,
            Entry::DeliveryFailed { detail, .. }
                if earlier && answers.is_empty() && detail == RETOLD =>
            {
                return false;
            }
            Entry::Heard { message, .. } if message.address.is_answer() => {
                answers.push(message.content.as_str());
            }
            Entry::Heard { .. } => break,
            _ => {}
        }
    }
    mostly_in(content.as_str(), &answers)
}

/// Whether the last reply of `conversation` held a retelling back.
pub(super) fn held_back(conversation: &[Entry]) -> bool {
    conversation
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry, Entry::Acted { .. }))
        .any(|entry| matches!(entry, Entry::DeliveryFailed { detail, .. } if detail == RETOLD))
}

fn mostly_in(text: &str, answers: &[&str]) -> bool {
    let answers: Vec<Vec<char>> = answers.iter().map(|answer| letters(answer)).collect();
    let runs: HashSet<&[char]> = answers
        .iter()
        .flat_map(|answer| answer.windows(SAME_WORDS_LETTERS))
        .collect();
    let text = letters(text);
    if text.len() < SHORT_LETTERS {
        return false;
    }
    let mut covered = 0;
    let mut end = 0;
    for (start, run) in text.windows(SAME_WORDS_LETTERS).enumerate() {
        if runs.contains(run) {
            covered += start + SAME_WORDS_LETTERS - end.max(start);
            end = start + SAME_WORDS_LETTERS;
        }
    }
    covered * 2 >= text.len()
}

fn letters(text: &str) -> Vec<char> {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
