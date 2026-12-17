import type { UiLanguage } from "../../src/types/meeting";

export type WebCopy = {
  googleSetupRequired: string;
  storageDir: string;
  storageOpened: string;
  closeBackdrop: string;
};

export const webCopy = {
  vi: {
    googleSetupRequired:
      "Bản Web cần Google OAuth Web Client ID (VITE_GOOGLE_WEB_CLIENT_ID) được cấu hình khi build. Xem hướng dẫn triển khai LoopIn Web.",
    storageDir: "Trình duyệt (IndexedDB)",
    storageOpened:
      "Dữ liệu được lưu cục bộ trong IndexedDB của trình duyệt này. Hãy dùng Xuất biên bản hoặc Đồng bộ Google Drive để sao lưu.",
    closeBackdrop: "Đóng thanh bên",
  },
  en: {
    googleSetupRequired:
      "Google sign-in on the WebApp requires a Google OAuth Web Client ID (VITE_GOOGLE_WEB_CLIENT_ID) configured at build time.",
    storageDir: "Browser (IndexedDB)",
    storageOpened:
      "Meetings and audio are stored locally in this browser's IndexedDB. Use Export or Google Drive sync to back up or download.",
    closeBackdrop: "Close sidebar",
  },
  ja: {
    googleSetupRequired:
      "Web 版の Google ログインにはビルド時の Google OAuth Web クライアント ID（VITE_GOOGLE_WEB_CLIENT_ID）の設定が必要です。",
    storageDir: "ブラウザー（IndexedDB）",
    storageOpened:
      "会議データと音声はこのブラウザーの IndexedDB にローカル保存されています。エクスポートまたは Google Drive 同期でバックアップできます。",
    closeBackdrop: "サイドバーを閉じる",
  },
} satisfies Record<UiLanguage, WebCopy>;
