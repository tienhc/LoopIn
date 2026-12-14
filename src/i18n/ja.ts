import type { TranslationSchema } from "./types";

export const ja = {
  "common": {
    "appName": "MeetLite",
    "cancel": "キャンセル",
    "retry": "再試行",
    "loading": "読み込み中…",
    "dismiss": "閉じる",
    "save": "保存",
    "delete": "削除"
  },
  "sidebar": {
    "library": "会議ライブラリ",
    "meetings": "会議一覧",
    "newMeeting": "新しい会議",
    "untitled": "無題の会議",
    "search": "会議を検索…",
    "searchLabel": "会議を検索",
    "clearSearch": "検索語をクリア",
    "empty": "会議はまだありません。",
    "noResults": "一致する会議がありません。",
    "more": "さらに表示",
    "deleteTitle": "会議を削除しますか？",
    "deleteBody": "この端末から会議と録音・録画ファイルを削除します。",
    "deleteLabel": "会議を削除",
    "offline": "端末内に保存"
  },
  "workspace": {
    "emptyTitle": "会議を始める",
    "emptyBody": "新しい会議を作成するか、ライブラリから会議を選んでください。",
    "selectedTitle": "会議ワークスペース",
    "selectedBody": "会議はこの端末に保存されています。",
    "overview": "概要",
    "created": "作成日",
    "duration": "時間",
    "status": "保存状況"
  },
  "searchFields": {
    "title": "タイトル",
    "tags": "タグ",
    "notes": "ノート",
    "transcript": "文字起こし"
  },
  "recorder": {
    "screen": "画面を録画",
    "audio": "音声のみ録音",
    "importAudio": "音声を読み込む",
    "start": "収録開始",
    "pause": "一時停止",
    "resume": "収録を再開",
    "stop": "収録停止",
    "preview": "プレビュー",
    "mic": "マイク",
    "systemAudio": "システム音声",
    "mute": "ミュート",
    "unmute": "ミュート解除",
    "volume": "音量",
    "switchWindow": "ウィンドウを切り替え",
    "activeSource": "収録中のソース"
  },
  "audioWarnings": {
    "noSystemAudio": "選択したウィンドウはシステム音声を共有していません。映像と、利用可能なマイク音声の収録は続きます。",
    "micDenied": "Windows のプライバシー設定で MeetLite のマイク使用を許可してください。",
    "micUnavailable": "使用できるマイクが見つかりません。",
    "sourceEnded": "ウィンドウの共有が終了しました。",
    "reselectWindow": "ウィンドウを選び直す"
  },
  "noteEditor": {
    "title": "ノート",
    "placeholder": "会議の内容を記録…",
    "edit": "編集",
    "preview": "プレビュー",
    "heading": "見出し",
    "bold": "太字",
    "italic": "斜体",
    "checklist": "チェックリスト",
    "insertTimestamp": "タイムスタンプを挿入",
    "timestampShortcut": "タイムスタンプを挿入（Ctrl+T）",
    "saved": "保存済み"
  },
  "transcript": {
    "title": "文字起こし",
    "live": "リアルタイム文字起こし",
    "postMeeting": "収録ファイルを文字起こし",
    "processing": "文字起こし中…",
    "empty": "文字起こしはまだありません。",
    "unavailable": "リアルタイム文字起こしを利用できません。会議後に収録ファイルから文字起こしできます。"
  },
  "bookmarks": {
    "title": "ブックマーク",
    "add": "ブックマークを追加",
    "shortcut": "ブックマークを追加（Ctrl+B）",
    "label": "ブックマークのラベル",
    "empty": "ブックマークはまだありません。"
  },
  "mediaPlayer": {
    "title": "収録ファイル",
    "play": "再生",
    "pause": "一時停止",
    "back": "10 秒戻る",
    "forward": "10 秒進む",
    "speed": "再生速度",
    "seek": "再生位置",
    "waveform": "音声波形",
    "unavailable": "この端末で収録ファイルを利用できません。"
  },
  "templates": {
    "title": "ノートのテンプレート",
    "apply": "テンプレートを適用",
    "dailyStandup": "デイリースタンドアップ",
    "clientMeeting": "顧客との打ち合わせ",
    "oneOnOne": "1 オン 1",
    "projectReview": "プロジェクトレビュー"
  },
  "googleAuth": {
    "signIn": "Google でログイン",
    "signOut": "ログアウト",
    "signing_in": "ログイン中…",
    "signed_in": "ログイン済み",
    "signed_out": "ログアウト済み",
    "reauth_required": "続行するにはもう一度ログインしてください。"
  },
  "driveSync": {
    "local_only": "ローカルのみ",
    "syncing": "同期中",
    "synced": "Drive に同期済み",
    "sync_error": "同期エラー",
    "syncNow": "今すぐ同期",
    "restore": "Drive から復元",
    "uploadMedia": "収録ファイルをアップロード中…",
    "uploadMetadata": "会議データをアップロード中…"
  },
  "aiSummary": {
    "title": "AI 要約",
    "generate": "要約を作成",
    "generating": "要約を作成中…",
    "executiveSummary": "概要",
    "keyDecisions": "主な決定事項",
    "actionItems": "対応事項",
    "assignee": "担当者",
    "dueDate": "期限",
    "completed": "完了"
  },
  "settings": {
    "title": "設定",
    "uiLanguage": "表示言語",
    "spokenLanguage": "会議で話す言語",
    "whisperLanguage": "文字起こし言語",
    "summaryLanguage": "要約の言語",
    "auto": "自動検出",
    "matchUi": "表示言語に合わせる",
    "theme": "テーマ",
    "light": "ライト",
    "dark": "ダーク",
    "enableLight": "ライトテーマに切り替え",
    "enableDark": "ダークテーマに切り替え",
    "aiProvider": "AI プロバイダー",
    "whisperProvider": "Whisper プロバイダー",
    "apiKey": "API キー",
    "baseUrl": "ベース URL",
    "model": "モデル",
    "custom": "カスタム"
  },
  "languageButtons": {
    "vi": "VI",
    "en": "EN",
    "ja": "日本語"
  },
  "languageNames": {
    "vi": "ベトナム語",
    "en": "英語",
    "ja": "日本語"
  },
  "export": {
    "title": "会議をエクスポート",
    "md": "Markdown（.md）",
    "txt": "プレーンテキスト（.txt）",
    "pdf": "PDF（.pdf）",
    "print": "印刷"
  },
  "errors": {
    "invalid_input": "入力内容に誤りがあります。",
    "not_found": "指定された項目が見つかりません。",
    "conflict": "データが変更されました。読み込み直して再試行してください。",
    "busy": "別の処理を実行中です。しばらくしてから再試行してください。",
    "cancelled": "操作をキャンセルしました。",
    "permission_denied": "この操作を行う権限がありません。",
    "unsupported_media": "このメディア形式には対応していません。",
    "capture_unavailable": "収録を開始できませんでした。",
    "capture_degraded": "使用できない収録ソースがあります。",
    "capture_interrupted": "収録が中断されました。",
    "empty_recording": "収録データがありません。",
    "out_of_order": "収録データのチャンク {expectedSequence} が必要です。",
    "limit_exceeded": "上限（{max}）を超えました。",
    "disk_io": "端末上のファイルを読み書きできませんでした。",
    "database": "会議データベースにアクセスできませんでした。",
    "credentials_unavailable": "保存された認証情報にアクセスできませんでした。",
    "auth_required": "続行するにはログインしてください。",
    "reauth_required": "続行するにはもう一度ログインしてください。",
    "oauth_failed": "Google でログインできませんでした。",
    "timeout": "操作がタイムアウトしました。再試行してください。",
    "key_missing": "設定で API キーを追加してください。",
    "provider_rejected": "プロバイダーがリクエストを拒否しました。",
    "invalid_response": "プロバイダーから無効な応答が返されました。",
    "rate_limited": "リクエストが多すぎます。しばらくしてから再試行してください。",
    "network": "接続できませんでした。ネットワークを確認して再試行してください。",
    "invalid_restore": "バックアップデータが無効です。",
    "print_failed": "印刷用の出力を作成できませんでした。",
    "internal": "問題が発生しました。再試行してください。"
  }
} satisfies TranslationSchema;
