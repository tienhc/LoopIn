use super::*;
use serde_json::json;
use uuid::Uuid;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("loopin-test-{}", Uuid::new_v4())))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn create(db: &mut Connection, root: &Path, title: &str) -> CreateMeetingInput {
    let input = CreateMeetingInput {
        id: Uuid::new_v4().to_string(),
        title: title.into(),
        spoken_language: SpokenLanguage::ViVn,
    };
    Database::create_meeting(db, root, input.clone()).unwrap();
    input
}

#[test]
fn migrations_are_idempotent_on_reopen() {
    let fixture = tempfile::tempdir().unwrap();
    let database = Database::open(fixture.path().to_path_buf()).unwrap();
    let input = database
        .run_blocking(|db, root| Ok(create(db, root, "Biên bản 会議")))
        .unwrap();
    let applied = |database: &Database| {
        database
            .run_blocking(|db, _| {
                let mut stmt = db.prepare(
                    "SELECT version, applied_at FROM schema_migrations ORDER BY version",
                )?;
                let rows =
                    stmt.query_map([], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, i64>(1)?)))?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .unwrap()
    };
    let first = applied(&database);
    assert!(first
        .iter()
        .map(|row| row.0)
        .eq(1..=MIGRATIONS.len() as u32));
    drop(database);
    let reopened = Database::open(fixture.path().to_path_buf()).unwrap();
    assert_eq!(applied(&reopened), first);
    let saved = reopened
        .run_blocking(|db, root| {
            Database::get_meeting(
                db,
                root,
                MeetingRef {
                    meeting_id: input.id,
                },
            )
        })
        .unwrap();
    assert_eq!(saved.card.title, input.title);
}

#[test]
fn search_treats_percent_underscore_and_backslash_as_literals() {
    let directory = tempfile::tempdir().unwrap();
    let database = Database::open(directory.path().to_path_buf()).unwrap();
    database
        .run_blocking(|db, root| {
            create(db, root, "Ordinary meeting");
            let literal = create(db, root, r"Progress 50% / folder_name / A\B");
            for query in ["%", "_", r"\"] {
                let page = Database::search_meetings(
                    db,
                    root,
                    SearchInput {
                        query: query.into(),
                        limit: 10,
                        cursor: None,
                    },
                )?;
                assert_eq!(page.items.len(), 1);
                assert_eq!(page.items[0].meeting.id, literal.id);
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn editing_during_sync_preserves_the_delete_guard_and_restart_clears_the_status() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let database = Database::open(path.to_path_buf()).unwrap();
    let created = database
        .run_blocking(|db, root| {
            let created = create(db, root, "Sync with edits");
            db.execute(
                "UPDATE meetings SET sync_status='syncing' WHERE id=?1",
                [&created.id],
            )?;
            let updated = Database::update_meeting(
                db,
                root,
                UpdateMeetingInput {
                    meeting_id: created.id.clone(),
                    change: MeetingChange::NotesMarkdown {
                        value: "Committed during upload".into(),
                    },
                },
            )?;
            assert!(matches!(updated.card.sync_status, SyncStatus::Syncing));
            let guard = Database::delete_meeting(
                db,
                root,
                MeetingRef {
                    meeting_id: created.id.clone(),
                },
            );
            assert_eq!(json!(guard.unwrap_err())["messageKey"], "busy");
            Ok(created)
        })
        .unwrap();
    drop(database);
    let reopened = Database::open(path.to_path_buf()).unwrap();
    let meeting = reopened
        .run_blocking(|db, root| {
            Database::get_meeting(
                db,
                root,
                MeetingRef {
                    meeting_id: created.id,
                },
            )
        })
        .unwrap();
    assert!(matches!(meeting.card.sync_status, SyncStatus::SyncError));
    assert_eq!(meeting.notes_markdown, "Committed during upload");
}

#[test]
fn unicode_search_finds_vietnamese_and_japanese_in_mixed_meetings() {
    let fixture = tempfile::tempdir().unwrap();
    let database = Database::open(fixture.path().to_path_buf()).unwrap();
    let root = &database.recordings;
    let db = &mut *database.connection.lock().unwrap();
    create(db, root, "Unrelated / 定例会議");
    let meeting_id = create(db, root, "Kickoff: HỌP KHÁCH HÀNG / 定例ミーティングの準備").id;
    Database::update_meeting(
        db,
        root,
        UpdateMeetingInput {
            meeting_id: meeting_id.clone(),
            change: MeetingChange::NotesMarkdown {
                value: "Review biên bản và今日の議事録を確認".into(),
            },
        },
    )
    .unwrap();
    Database::save_transcript_segments(
        db,
        root,
        SaveSegmentsInput {
            meeting_id: meeting_id.clone(),
            segments: vec![LiveSegmentInput {
                id: Uuid::new_v4().to_string(),
                recording_id: None,
                start_ms: 20,
                end_ms: 50,
                text: "Follow-up: họp nhóm / 次の打ち合わせを決める".into(),
                language: UiLanguage::Ja,
                translated_text: None,
            }],
        },
    )
    .unwrap();
    for (query, field) in [
        ("họp khách hàng", SearchField::Title),
        ("ミーティング", SearchField::Title),
        (
            "KICKOFF: hop khach hang / 定例ミーティング",
            SearchField::Title,
        ),
        ("biên bản", SearchField::Notes),
        ("bie\u{302}n ba\u{309}n", SearchField::Notes),
        ("議事録", SearchField::Notes),
        ("打ち合わせ", SearchField::Transcript),
        ("わせ", SearchField::Transcript),
        ("họp nhóm", SearchField::Transcript),
    ] {
        let page = Database::search_meetings(
            db,
            root,
            SearchInput {
                query: query.into(),
                limit: 10,
                cursor: None,
            },
        )
        .unwrap();
        assert_eq!(page.items.len(), 1, "{query}");
        assert_eq!(page.items[0].meeting.id, meeting_id);
        assert_eq!(page.items[0].field, field);
    }
}

#[test]
fn child_crud_and_meeting_delete_preserve_other_meetings() {
    let fixture = tempfile::tempdir().unwrap();
    let database = Database::open(fixture.path().to_path_buf()).unwrap();
    let root = &database.recordings;
    let db = &mut *database.connection.lock().unwrap();
    let meeting_id = create(db, root, "Biên bản").id;
    let other_id = create(db, root, "別の会議").id;
    let reference = MeetingRef {
        meeting_id: meeting_id.clone(),
    };
    let make_segment = |text: &str| LiveSegmentInput {
        id: Uuid::new_v4().to_string(),
        recording_id: None,
        start_ms: 20,
        end_ms: 50,
        text: text.into(),
        language: UiLanguage::Vi,
        translated_text: None,
    };
    let live = Database::save_transcript_segments(
        db,
        root,
        SaveSegmentsInput {
            meeting_id: meeting_id.clone(),
            segments: vec![make_segment("Bắt đầu cuộc họp")],
        },
    )
    .unwrap()
    .remove(0);
    let other = Database::save_transcript_segments(
        db,
        root,
        SaveSegmentsInput {
            meeting_id: other_id.clone(),
            segments: vec![make_segment("Other meeting")],
        },
    )
    .unwrap();
    let mut bookmark = BookmarkInput {
        id: Uuid::new_v4().to_string(),
        meeting_id: meeting_id.clone(),
        recording_id: None,
        timestamp_ms: 20,
        label: Some("議事録".into()),
    };
    let mut action = ActionItem {
        id: Uuid::new_v4().to_string(),
        meeting_id: meeting_id.clone(),
        text: "Gửi biên bản".into(),
        assignee: Some("佐藤".into()),
        due_date: Some("2026-12-20".into()),
        completed: false,
        sort_order: 0,
    };
    let first = Database::upsert_bookmark(db, root, bookmark.clone()).unwrap();
    Database::upsert_action_item(db, root, action.clone()).unwrap();
    let snapshot = Database::get_meeting(db, root, reference.clone()).unwrap();
    assert_eq!(snapshot.transcript_segments, [live.clone()]);
    assert_eq!(snapshot.bookmarks, [first.clone()]);
    assert_eq!(snapshot.action_items, [action.clone()]);

    // Live segments are immutable. Whisper replaces its own segments while preserving live ones.
    let mut whisper = TranscriptSegment {
        id: Uuid::new_v4().to_string(),
        source: SegmentSource::Whisper,
        text: "議事録の下書き".into(),
        ..live.clone()
    };
    phase5::replace_whisper(db, root, snapshot, vec![whisper.clone()]).unwrap();
    let snapshot = Database::get_meeting(db, root, reference.clone()).unwrap();
    assert!(snapshot.transcript_segments.contains(&whisper));
    whisper.id = Uuid::new_v4().to_string();
    whisper.text = "議事録の確認".into();
    whisper.start_ms += 1;
    phase5::replace_whisper(db, root, snapshot, vec![whisper.clone()]).unwrap();
    bookmark.label = None;
    bookmark.timestamp_ms = 40;
    action.completed = true;
    action.assignee = None;
    let edited = Database::upsert_bookmark(db, root, bookmark.clone()).unwrap();
    Database::upsert_action_item(db, root, action.clone()).unwrap();
    let snapshot = Database::get_meeting(db, root, reference.clone()).unwrap();
    assert_eq!(snapshot.transcript_segments, [live, whisper]);
    assert_eq!(edited.created_at, first.created_at);
    assert_eq!(edited.timestamp_ms, 40);
    assert_eq!(edited.label, None);
    assert_eq!(snapshot.bookmarks, [edited]);
    assert_eq!(snapshot.action_items, [action.clone()]);

    let child = |id: String| ChildRef {
        meeting_id: meeting_id.clone(),
        id,
    };
    Database::delete_bookmark(db, root, child(bookmark.id.clone())).unwrap();
    Database::delete_action_item(db, root, child(action.id.clone())).unwrap();
    let snapshot = Database::get_meeting(db, root, reference.clone()).unwrap();
    assert!(snapshot.bookmarks.is_empty() && snapshot.action_items.is_empty());
    Database::upsert_bookmark(db, root, bookmark).unwrap();
    Database::upsert_action_item(db, root, action).unwrap();
    Database::delete_meeting(db, root, reference.clone()).unwrap();
    assert!(Database::get_meeting(db, root, reference)
        .unwrap_err()
        .is_not_found());
    for table in ["transcript_segments", "bookmarks", "action_items"] {
        let count: i64 = db
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE meeting_id=?1"),
                [&meeting_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    let unaffected = Database::get_meeting(
        db,
        root,
        MeetingRef {
            meeting_id: other_id,
        },
    )
    .unwrap();
    assert_eq!(unaffected.transcript_segments, other);
}

#[test]
fn unicode_search_ranks_fields_and_pages_without_duplicates() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.0.clone()).unwrap();
    let root = &database.recordings;
    let db = &mut *database.connection.lock().unwrap();
    let title = create(db, root, "Định kỳ　会議");
    let tags = create(db, root, "Customer review");
    let notes = create(db, root, "Client discussion");
    let transcript = create(db, root, "Sprint planning");

    Database::update_meeting(
        db,
        root,
        UpdateMeetingInput {
            meeting_id: tags.id.clone(),
            change: MeetingChange::Tags {
                value: vec![" 会議 ".into()],
            },
        },
    )
    .unwrap();
    Database::update_meeting(
        db,
        root,
        UpdateMeetingInput {
            meeting_id: notes.id.clone(),
            change: MeetingChange::NotesMarkdown {
                value: "定例会議資料の確認".into(),
            },
        },
    )
    .unwrap();
    Database::save_transcript_segments(
        db,
        root,
        SaveSegmentsInput {
            meeting_id: transcript.id.clone(),
            segments: vec![LiveSegmentInput {
                id: Uuid::new_v4().to_string(),
                recording_id: None,
                start_ms: 4,
                end_ms: 8,
                text: "会議資料 50% ｶﾞ".into(),
                language: UiLanguage::Ja,
                translated_text: None,
            }],
        },
    )
    .unwrap();

    let query = |db: &mut Connection, query: &str, cursor| {
        Database::search_meetings(
            db,
            root,
            SearchInput {
                query: query.into(),
                limit: 1,
                cursor,
            },
        )
        .unwrap()
    };
    assert_eq!(query(db, " DINH  KY ", None).items[0].meeting.id, title.id);
    assert_eq!(query(db, "CUSTOMER", None).items[0].meeting.id, tags.id);
    assert_eq!(query(db, "%", None).items[0].meeting.id, transcript.id);
    assert_eq!(query(db, "ガ", None).items[0].meeting.id, transcript.id);
    assert!(query(db, "カ", None).items.is_empty());
    let mut cursor = None;
    for (input, field) in [
        (title, SearchField::Title),
        (tags, SearchField::Tags),
        (notes, SearchField::Notes),
        (transcript, SearchField::Transcript),
    ] {
        let page = query(db, "議", cursor);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].meeting.id, input.id);
        assert_eq!(page.items[0].field, field);
        cursor = page.next_cursor;
    }
    assert!(cursor.is_none());
}

#[test]
fn edits_replay_safely_and_delete_cascades_and_removes_owned_media() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.0.clone()).unwrap();
    let root = &database.recordings;
    let db = &mut *database.connection.lock().unwrap();

    let create_request = create(db, root, "Planning");
    let meeting_id = create_request.id.clone();
    let other = create(db, root, "Other");
    let edited = Database::update_meeting(
        db,
        root,
        UpdateMeetingInput {
            meeting_id: meeting_id.clone(),
            change: MeetingChange::Title {
                value: "Follow-up".into(),
            },
        },
    )
    .unwrap();
    assert_eq!(
        Database::create_meeting(db, root, create_request).unwrap(),
        edited
    );

    let bookmark = BookmarkInput {
        id: Uuid::new_v4().to_string(),
        meeting_id: meeting_id.clone(),
        recording_id: None,
        timestamp_ms: 12,
        label: Some("Decision".into()),
    };
    let first = Database::upsert_bookmark(db, root, bookmark.clone()).unwrap();
    assert_eq!(
        first,
        Database::upsert_bookmark(db, root, bookmark.clone()).unwrap()
    );
    assert_eq!(
        Database::delete_bookmark(
            db,
            root,
            ChildRef {
                meeting_id: other.id,
                id: bookmark.id.clone()
            }
        )
        .unwrap_err()
        .to_string(),
        "Conflict"
    );

    let media = format!("{}.wav", Uuid::new_v4());
    let media_path = root.join(&media);
    fs::write(&media_path, b"recording").unwrap();
    db.execute("UPDATE meetings SET media_path=?1, media_mime='audio/wav', recording_mode='wasapi' WHERE id=?2",
        params![media, meeting_id]).unwrap();
    assert!(snapshot(db, root, &meeting_id)
        .unwrap()
        .media
        .unwrap()
        .playback_path
        .is_some());

    let outside = fixture.0.join("outside.wav");
    fs::write(&outside, b"keep").unwrap();
    db.execute("INSERT INTO media_cleanup VALUES ('../outside.wav')", [])
        .unwrap();

    let reference = MeetingRef { meeting_id };
    Database::delete_meeting(db, root, reference.clone()).unwrap();
    Database::delete_meeting(db, root, reference).unwrap();
    assert!(!media_path.exists());
    assert!(outside.exists());
    let count: i64 = db
        .query_row("SELECT count(*) FROM bookmarks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn settings_persist_and_nullable_inputs_are_required() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.0.clone()).unwrap();
    {
        let db = &mut *database.connection.lock().unwrap();
        let root = &database.recordings;
        Database::set_setting(
            db,
            root,
            SettingInput::UiLanguage {
                value: UiLanguage::Ja,
            },
        )
        .unwrap();
        Database::set_setting(db, root, SettingInput::Theme { value: Theme::Dark }).unwrap();
        Database::set_setting(
            db,
            root,
            SettingInput::WhisperProvider {
                value: WhisperProvider::Groq,
            },
        )
        .unwrap();
    }
    drop(database);
    let reopened = Database::open(fixture.0.clone()).unwrap();
    let settings = Database::get_settings(&reopened.connection.lock().unwrap()).unwrap();
    assert_eq!(settings.ui_language, UiLanguage::Ja);
    assert_eq!(settings.theme, Theme::Dark);
    assert_eq!(settings.whisper_provider, WhisperProvider::Groq);
    assert_eq!(settings.spoken_language, SpokenLanguage::ViVn);

    assert!(serde_json::from_value::<ListInput>(json!({"limit": 10})).is_err());
    assert!(serde_json::from_value::<ListInput>(json!({"limit": 10, "cursor": null})).is_ok());
    assert!(serde_json::from_value::<SettingInput>(json!({"key": "summary_endpoint"})).is_err());
    assert!(serde_json::from_value::<SettingInput>(
        json!({"key": "summary_endpoint", "value": null})
    )
    .is_ok());
}

#[test]
fn multi_recording_whisper_replace_preserves_other_recordings_and_orders_by_clip() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.0.clone()).unwrap();
    let root = &database.recordings;
    let db = &mut *database.connection.lock().unwrap();
    let meeting_id = create(db, root, "Multi clip").id;
    let rec1 = Uuid::new_v4().to_string();
    let rec2 = Uuid::new_v4().to_string();
    let file1 = format!("{rec1}.wav");
    let file2 = format!("{rec2}.wav");
    fs::write(root.join(&file1), b"wav1").unwrap();
    fs::write(root.join(&file2), b"wav2").unwrap();
    for (idx, rec, file, dur) in [(0, &rec1, &file1, 5000i64), (1, &rec2, &file2, 4000i64)] {
        db.execute(
            "INSERT INTO meeting_recordings (id, meeting_id, sort_order, recording_mode, media_path, media_mime, duration_ms, created_at)
             VALUES (?1, ?2, ?3, 'wasapi', ?4, 'audio/wav', ?5, 1)",
            params![rec, meeting_id, idx, file, dur],
        )
        .unwrap();
    }
    sync_meeting_media_summary(db, &meeting_id).unwrap();

    let seg1 = TranscriptSegment {
        id: Uuid::new_v4().to_string(),
        meeting_id: meeting_id.clone(),
        recording_id: Some(rec1.clone()),
        start_ms: 2000,
        end_ms: 3000,
        text: "Clip 1 segment".into(),
        translated_text: Some("Đoạn clip 1".into()),
        source: SegmentSource::Whisper,
        language: SegmentLanguage::En,
    };
    let live2 = Database::save_transcript_segments(
        db,
        root,
        SaveSegmentsInput {
            meeting_id: meeting_id.clone(),
            segments: vec![LiveSegmentInput {
                id: Uuid::new_v4().to_string(),
                recording_id: Some(rec2.clone()),
                start_ms: 100,
                end_ms: 200,
                text: "Clip 2 live".into(),
                language: UiLanguage::Vi,
                translated_text: Some("Bản trực tiếp 2".into()),
            }],
        },
    )
    .unwrap()
    .remove(0);

    let snap = Database::get_meeting(
        db,
        root,
        MeetingRef {
            meeting_id: meeting_id.clone(),
        },
    )
    .unwrap();
    let path1 = snap.recordings[0].media.playback_path.clone();
    let path2 = snap.recordings[1].media.playback_path.clone();

    phase5::replace_whisper_for_recordings(
        db,
        root,
        meeting_id.clone(),
        &[(Some(rec1.clone()), path1)],
        vec![seg1.clone()],
    )
    .unwrap();

    let seg2 = TranscriptSegment {
        id: Uuid::new_v4().to_string(),
        meeting_id: meeting_id.clone(),
        recording_id: Some(rec2.clone()),
        start_ms: 500,
        end_ms: 900,
        text: "Clip 2 whisper".into(),
        translated_text: Some("Bản chép 2".into()),
        source: SegmentSource::Whisper,
        language: SegmentLanguage::Ja,
    };
    let all = phase5::replace_whisper_for_recordings(
        db,
        root,
        meeting_id.clone(),
        &[(Some(rec2.clone()), path2)],
        vec![seg2.clone()],
    )
    .unwrap();
    // Clip 1 (at 2000ms) still precedes Clip 2 (at 100ms, 500ms) because clips are ordered by sort_order.
    assert_eq!(all, vec![seg1, live2, seg2]);
}

#[test]
fn gemini_whisper_provider_and_default_ai_provider_persist() {
    let fixture = Fixture::new();
    let database = Database::open(fixture.0.clone()).unwrap();
    {
        let db = &mut *database.connection.lock().unwrap();
        let root = &database.recordings;
        let initial = Database::get_settings(db).unwrap();
        assert_eq!(initial.ai_provider, AiProvider::Gemini);
        Database::set_setting(
            db,
            root,
            SettingInput::WhisperProvider {
                value: WhisperProvider::Gemini,
            },
        )
        .unwrap();
    }
    drop(database);
    let reopened = Database::open(fixture.0.clone()).unwrap();
    let settings = Database::get_settings(&reopened.connection.lock().unwrap()).unwrap();
    assert_eq!(settings.whisper_provider, WhisperProvider::Gemini);
    assert_eq!(settings.ai_provider, AiProvider::Gemini);
}

#[test]
fn migration_007_repairs_legacy_v6_provider_settings_and_drops_orphans() {
    let fixture = Fixture::new();
    fs::create_dir_all(&fixture.0).unwrap();
    {
        let conn = Connection::open(fixture.0.join("loopin.db")).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for (index, sql) in MIGRATIONS.iter().take(5).enumerate() {
            conn.execute_batch(sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations VALUES (?1, ?2)",
                params![index as u32 + 1, 1_i64],
            )
            .unwrap();
        }
        conn.execute_batch(
            "CREATE TABLE ai_daily_usage (id INTEGER PRIMARY KEY);
             CREATE TABLE ai_daily_limits (id INTEGER PRIMARY KEY);",
        )
        .unwrap();
        conn.execute("INSERT INTO schema_migrations VALUES (6, 1)", [])
            .unwrap();
    }

    let database = Database::open(fixture.0.clone()).unwrap();
    let db = &mut *database.connection.lock().unwrap();
    let root = &database.recordings;

    let orphan_count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name IN ('ai_daily_usage', 'ai_daily_limits')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(orphan_count, 0);

    let updated = Database::set_setting(
        db,
        root,
        SettingInput::WhisperProvider {
            value: WhisperProvider::Gemini,
        },
    )
    .unwrap();
    assert_eq!(updated.whisper_provider, WhisperProvider::Gemini);
}

#[test]
fn migration_009_allows_video_imports_and_preserves_foreign_keys() {
    let fixture = Fixture::new();
    fs::create_dir_all(&fixture.0).unwrap();
    let meeting_empty = Uuid::new_v4().to_string();
    let meeting_populated = Uuid::new_v4().to_string();
    let clip_id = Uuid::new_v4().to_string();
    let seg_id = Uuid::new_v4().to_string();
    let bm_id = Uuid::new_v4().to_string();
    let action_id = Uuid::new_v4().to_string();
    let staging_id = Uuid::new_v4().to_string();
    {
        let conn = Connection::open(fixture.0.join("loopin.db")).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for (index, sql) in MIGRATIONS.iter().take(8).enumerate() {
            conn.execute_batch(sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations VALUES (?1, ?2)",
                params![index as u32 + 1, 1_i64],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO meetings (
                id, title, created_at, updated_at, duration_ms, recording_mode,
                media_path, media_mime, spoken_language, notes_markdown
             ) VALUES (?1, 'Empty', 100, 100, 0, 'none', NULL, NULL, 'vi-VN', '')",
            [&meeting_empty],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO meetings (
                id, title, created_at, updated_at, duration_ms, recording_mode,
                media_path, media_mime, spoken_language, notes_markdown
             ) VALUES (?1, 'Imported WAV', 100, 200, 1500, 'import', 'clip.wav', 'audio/wav', 'ja-JP', 'notes')",
            [&meeting_populated],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO meeting_recordings (
                id, meeting_id, sort_order, recording_mode, media_path, media_mime, duration_ms, created_at
             ) VALUES (?1, ?2, 0, 'import', 'clip.wav', 'audio/wav', 1500, 200)",
            params![clip_id, meeting_populated],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO transcript_segments (
                id, meeting_id, start_ms, end_ms, text, source, language, recording_id, translated_text
             ) VALUES (?1, ?2, 0, 1000, 'こんにちは', 'whisper', 'ja', ?3, 'Xin chào')",
            params![seg_id, meeting_populated, clip_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bookmarks (id, meeting_id, timestamp_ms, label, created_at, recording_id)
             VALUES (?1, ?2, 500, 'mark', 200, ?3)",
            params![bm_id, meeting_populated, clip_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO action_items (id, meeting_id, text, completed, sort_order)
             VALUES (?1, ?2, 'Follow up', 0, 0)",
            params![action_id, meeting_populated],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO meeting_create_requests (meeting_id, title, spoken_language)
             VALUES (?1, 'Imported WAV', 'ja-JP')",
            [&meeting_populated],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media_staging (session_id, meeting_id, kind, phase, mime, bytes_committed, duration_ms)
             VALUES (?1, ?2, 'import', 'publishing', 'audio/wav', 1024, 1500)",
            params![staging_id, meeting_populated],
        )
        .unwrap();
        let sha = vec![0xAB_u8; 32];
        conn.execute(
            "INSERT INTO screen_chunks (session_id, sequence, end_offset, active_ms, sha256)
             VALUES (?1, 0, 1024, 1500, ?2)",
            params![staging_id, sha],
        )
        .unwrap();
    }

    let database = Database::open(fixture.0.clone()).unwrap();
    let db = &mut *database.connection.lock().unwrap();

    let versions: Vec<u32> = db
        .prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(versions.into_iter().eq(1..=MIGRATIONS.len() as u32));

    let fk_violations: i64 = {
        let mut stmt = db.prepare("PRAGMA foreign_key_check").unwrap();
        stmt.query_map([], |_| Ok(1_i64)).unwrap().count() as i64
    };
    assert_eq!(fk_violations, 0);
    assert!(db
        .pragma_query_value(None, "foreign_keys", |row| row.get::<_, bool>(0))
        .unwrap());
    assert!(!db
        .pragma_query_value(None, "legacy_alter_table", |row| row.get::<_, bool>(0))
        .unwrap());

    let stale_refs: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE sql IS NOT NULL AND instr(sql, '_old') > 0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stale_refs, 0);

    let index_count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'index' AND name IN ('meetings_recent_idx', 'meeting_recordings_order_idx')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(index_count, 2);

    let (seg_text, seg_tr): (String, Option<String>) = db
        .query_row(
            "SELECT text, translated_text FROM transcript_segments WHERE id = ?1",
            [&seg_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(seg_text, "こんにちは");
    assert_eq!(seg_tr.as_deref(), Some("Xin chào"));

    for (mime, ext) in [
        ("video/mp4", "mp4"),
        ("video/quicktime", "mov"),
        ("video/webm", "webm"),
    ] {
        let m_id = Uuid::new_v4().to_string();
        let r_id = Uuid::new_v4().to_string();
        let s_id = Uuid::new_v4().to_string();
        let path = format!("{r_id}.{ext}");
        db.execute(
            "INSERT INTO meetings (
                id, title, created_at, updated_at, duration_ms, recording_mode,
                media_path, media_mime, spoken_language, notes_markdown
             ) VALUES (?1, 'Video import', 100, 100, 1000, 'import', ?2, ?3, 'en-US', '')",
            params![m_id, path, mime],
        )
        .unwrap();
        db.execute(
            "INSERT INTO meeting_recordings (
                id, meeting_id, sort_order, recording_mode, media_path, media_mime, duration_ms, created_at
             ) VALUES (?1, ?2, 0, 'import', ?3, ?4, 1000, 100)",
            params![r_id, m_id, path, mime],
        )
        .unwrap();
        db.execute(
            "INSERT INTO media_staging (session_id, meeting_id, kind, phase, mime, bytes_committed, duration_ms)
             VALUES (?1, ?2, 'import', 'writing', ?3, 0, 0)",
            params![s_id, m_id, mime],
        )
        .unwrap();
    }

    let bad_id = Uuid::new_v4().to_string();
    for bad_mode in ["screen", "wasapi"] {
        assert!(db
            .execute(
                "INSERT INTO meetings (
                    id, title, created_at, updated_at, duration_ms, recording_mode,
                    media_path, media_mime, spoken_language, notes_markdown
                 ) VALUES (?1, 'Bad', 100, 100, 1000, ?2, 'bad.mp4', 'video/mp4', 'en-US', '')",
                params![bad_id, bad_mode],
            )
            .is_err());
    }
    assert!(db
        .execute(
            "INSERT INTO meetings (
                id, title, created_at, updated_at, duration_ms, recording_mode,
                media_path, media_mime, spoken_language, notes_markdown
             ) VALUES (?1, 'Bad AVI', 100, 100, 1000, 'import', 'bad.avi', 'video/x-msvideo', 'en-US', '')",
            [&bad_id],
        )
        .is_err());

    // ON DELETE CASCADE from meetings -> all child tables still works after migration.
    db.execute("DELETE FROM meetings WHERE id = ?1", [&meeting_populated])
        .unwrap();
    for table in [
        "meeting_recordings",
        "transcript_segments",
        "bookmarks",
        "action_items",
        "meeting_create_requests",
        "media_staging",
    ] {
        let count: i64 = db
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE meeting_id = ?1"),
                [&meeting_populated],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0, "expected {table} rows to cascade delete");
    }
    let chunk_count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM screen_chunks WHERE session_id = ?1",
            [&staging_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(chunk_count, 0);
}
