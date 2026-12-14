use super::*;
use serde_json::json;
use uuid::Uuid;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("meetlite-test-{}", Uuid::new_v4())))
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
                start_ms: 4,
                end_ms: 8,
                text: "会議資料 50% ｶﾞ".into(),
                language: UiLanguage::Ja,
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
