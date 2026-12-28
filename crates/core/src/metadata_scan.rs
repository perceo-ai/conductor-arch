//! Finds the `<archductor_metadata>` blocks in what an agent wrote since the
//! last look, reading only what is new.
//!
//! This runs every few seconds while a chat streams, so it must not read the
//! whole chat. A message is stored as one record that its text streams into
//! and a second one once it is finished. The second always comes after
//! everything stored so far, so a message that was still being written at the
//! last look turns up again when it is complete.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde_json::Value;

use crate::provider_events::{
    ProviderEventKind, ProviderEventPhase, ProviderEventRecord, ProviderEventStore,
};
use crate::provider_projection::provider_projection_canonical_id;
use crate::workspace::ARCHDUCTOR_METADATA_OPEN;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct MetadataScan {
    /// The messages that hold a block, oldest first.
    pub tagged: Vec<String>,
    /// Everything up to here has been looked at for good.
    pub cursor: i64,
}

/// Look through the messages stored after `cursor`.
///
/// Stops at the first message that is still being written: a block can arrive
/// in pieces, and a message is only ever looked at once.
pub(crate) fn scan_new_messages(
    events: &ProviderEventStore,
    thread_id: i64,
    cursor: i64,
) -> Result<MetadataScan> {
    let fresh = events.messages_and_turns_after(thread_id, cursor)?;
    let last_turn_end = fresh
        .iter()
        .rposition(|record| record.kind == ProviderEventKind::Turn && has_ended(record.phase));

    let mut records_of = HashMap::<String, Vec<usize>>::new();
    let mut finished = HashSet::<String>::new();
    for (index, record) in fresh.iter().enumerate() {
        if record.kind == ProviderEventKind::AssistantOutput {
            let message = provider_projection_canonical_id(record);
            if message_is_finished(record) {
                finished.insert(message.clone());
            }
            records_of.entry(message).or_default().push(index);
        }
    }

    let mut scan = MetadataScan {
        cursor,
        ..Default::default()
    };
    for (index, record) in fresh.iter().enumerate() {
        if record.kind != ProviderEventKind::AssistantOutput {
            continue;
        }
        let message = provider_projection_canonical_id(record);
        let records = &records_of[&message];
        // A message is looked at where its last record is.
        if records.last() != Some(&index) {
            continue;
        }
        // One the end of its turn cut off gets no finished record.
        let cut_off = last_turn_end.is_some_and(|end| end > index);
        if !finished.contains(&message) && !cut_off {
            break;
        }
        let mut texts = records
            .iter()
            .rev()
            .map(|index| body(&fresh[*index]).to_owned())
            .collect::<Vec<_>>();
        // Its text may be in a record from before the cursor.
        if records.len() == 1 && has_ended(record.phase) {
            if let Some(streamed) = events.streamed_record_of(record)? {
                texts.push(body(&streamed).to_owned());
            }
        }
        scan.tagged.extend(
            texts
                .into_iter()
                .find(|text| text.contains(ARCHDUCTOR_METADATA_OPEN)),
        );
        scan.cursor = scan.cursor.max(record.timeline_seq.unwrap_or(0));
    }
    Ok(scan)
}

fn body(record: &ProviderEventRecord) -> &str {
    let payload = &record.normalized_payload;
    payload
        .get("body")
        .or_else(|| payload.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn message_is_finished(record: &ProviderEventRecord) -> bool {
    // Claude closes each block of a message before the message itself, and
    // another block can follow.
    let only_a_block = record
        .raw_json
        .pointer("/event/type")
        .and_then(Value::as_str)
        == Some("content_block_stop");
    has_ended(record.phase) && !only_a_block
}

fn has_ended(phase: ProviderEventPhase) -> bool {
    !matches!(
        phase,
        ProviderEventPhase::Started | ProviderEventPhase::Delta | ProviderEventPhase::Progress
    )
}
