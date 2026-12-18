use super::*;

pub fn insert_segment(db: &Connection, segment: &TranscriptSegment) -> Result<()> {
    id(&segment.id)?;
    if let Some(recording_id) = segment.recording_id.as_deref() {
        id(recording_id)?;
    }
    ms(segment.end_ms)?;
    if segment.start_ms > segment.end_ms {
        return Err(ErrorKey::InvalidInput.into());
    }
    text_len(&segment.text, 1, 16384)?;
    let translated_text = segment
        .translated_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    optional_text(translated_text, 16384)?;
    db.execute(
        "INSERT INTO transcript_segments (id, meeting_id, recording_id, start_ms, end_ms, text, source, language, translated_text)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            segment.id,
            segment.meeting_id,
            segment.recording_id,
            segment.start_ms as i64,
            segment.end_ms as i64,
            segment.text,
            enum_text(segment.source),
            enum_text(segment.language),
            translated_text
        ],
    )?;
    Ok(())
}

pub fn insert_action(db: &Connection, action: &ActionItem) -> Result<()> {
    id(&action.id)?;
    text_len(&action.text, 1, 4096)?;
    optional_text(action.assignee.as_deref(), 256)?;
    date(action.due_date.as_deref())?;
    db.execute(
        "INSERT INTO action_items VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            action.id,
            action.meeting_id,
            action.text,
            action.assignee,
            action.due_date,
            action.completed,
            action.sort_order
        ],
    )?;
    Ok(())
}

pub fn validate_summary(summary: &AiSummary) -> Result<()> {
    text_len(summary.executive_summary.trim(), 1, 32768)?;
    if summary.key_decisions.len() > 100 || summary.recording_summaries.len() > 100 {
        return Err(ErrorKey::InvalidInput.into());
    }
    for decision in &summary.key_decisions {
        text_len(decision.trim(), 1, 4096)?;
    }
    for item in &summary.recording_summaries {
        id(&item.recording_id)?;
        text_len(item.summary.trim(), 1, 8192)?;
    }
    Ok(())
}

#[cfg(test)]
pub fn replace_whisper(
    db: &mut Connection,
    recordings: &Path,
    original: Meeting,
    segments: Vec<TranscriptSegment>,
) -> Result<Vec<TranscriptSegment>> {
    let key = original.card.id;
    let tx = db.transaction()?;
    if snapshot(&tx, recordings, &key)?.media != original.media {
        return Err(ErrorKey::Conflict.into());
    }
    tx.execute(
        "DELETE FROM transcript_segments WHERE meeting_id=?1 AND source='whisper'",
        [&key],
    )?;
    for segment in &segments {
        insert_segment(&tx, segment)?;
    }
    touch(&tx, &key)?;
    tx.commit()?;
    Ok(segments)
}

pub fn replace_whisper_for_recordings(
    db: &mut Connection,
    recordings: &Path,
    meeting_id: String,
    targets: &[(Option<String>, Option<String>)],
    segments: Vec<TranscriptSegment>,
) -> Result<Vec<TranscriptSegment>> {
    let tx = db.transaction()?;
    let current = snapshot(&tx, recordings, &meeting_id)?;
    for (target_id, expected_path) in targets {
        match target_id {
            Some(rid) => {
                let clip = current
                    .recordings
                    .iter()
                    .find(|item| &item.id == rid)
                    .ok_or(ErrorKey::Conflict)?;
                if &clip.media.playback_path != expected_path {
                    return Err(ErrorKey::Conflict.into());
                }
            }
            None => {
                let current_path = current
                    .media
                    .as_ref()
                    .and_then(|media| media.playback_path.clone());
                if &current_path != expected_path {
                    return Err(ErrorKey::Conflict.into());
                }
            }
        }
    }
    for (target_id, _) in targets {
        match target_id {
            Some(rid) => {
                tx.execute(
                    "DELETE FROM transcript_segments WHERE meeting_id=?1 AND source='whisper' AND recording_id=?2",
                    params![&meeting_id, rid],
                )?;
            }
            None => {
                tx.execute(
                    "DELETE FROM transcript_segments WHERE meeting_id=?1 AND source='whisper' AND recording_id IS NULL",
                    [&meeting_id],
                )?;
            }
        }
    }
    for segment in &segments {
        insert_segment(&tx, segment)?;
    }
    touch(&tx, &meeting_id)?;
    let updated = snapshot(&tx, recordings, &meeting_id)?;
    tx.commit()?;
    Ok(updated.transcript_segments)
}

pub fn save_summary(
    db: &mut Connection,
    recordings: &Path,
    original: Meeting,
    summary: AiSummary,
    mut actions: Vec<ActionItem>,
) -> Result<Meeting> {
    let key = &original.card.id;
    let tx = db.transaction()?;
    if snapshot(&tx, recordings, key)?.card.updated_at != original.card.updated_at {
        return Err(ErrorKey::Conflict.into());
    }
    validate_summary(&summary)?;
    let normalize = |text: &str| {
        use unicode_normalization::UnicodeNormalization;
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
            .nfc()
            .collect::<String>()
    };
    let compare = |item: &ActionItem| {
        (
            normalize(&item.text),
            item.assignee.as_deref().map(normalize),
            item.due_date.clone(),
        )
    };
    let mut seen: HashSet<_> = original.action_items.iter().map(compare).collect();
    let mut order = original
        .action_items
        .last()
        .map_or(0, |item| item.sort_order.saturating_add(1));
    for action in &mut actions {
        if !seen.insert(compare(action)) {
            continue;
        }
        action.sort_order = order;
        insert_action(&tx, action)?;
        order = order.saturating_add(1);
    }
    tx.execute(
        "UPDATE meetings SET ai_summary_json=?2 WHERE id=?1",
        params![key, json(&summary)?],
    )?;
    touch(&tx, key)?;
    let meeting = snapshot(&tx, recordings, key)?;
    tx.commit()?;
    Ok(meeting)
}
