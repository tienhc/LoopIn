import type { TranslationSchema } from "./types";

export const vi = {
  "common": {
    "appName": "MeetLite",
    "cancel": "Hủy",
    "retry": "Thử lại",
    "loading": "Đang tải…",
    "dismiss": "Đóng",
    "save": "Lưu",
    "delete": "Xóa"
  },
  "sidebar": {
    "library": "Thư viện cuộc họp",
    "meetings": "Cuộc họp",
    "newMeeting": "Cuộc họp mới",
    "untitled": "Cuộc họp chưa đặt tên",
    "search": "Tìm cuộc họp…",
    "searchLabel": "Tìm kiếm cuộc họp",
    "clearSearch": "Xóa từ khóa tìm kiếm",
    "empty": "Chưa có cuộc họp nào.",
    "noResults": "Không tìm thấy cuộc họp phù hợp.",
    "more": "Tải thêm",
    "deleteTitle": "Xóa cuộc họp?",
    "deleteBody": "Cuộc họp và bản ghi trên thiết bị này sẽ bị xóa.",
    "deleteLabel": "Xóa cuộc họp",
    "offline": "Lưu trên thiết bị"
  },
  "workspace": {
    "emptyTitle": "Bắt đầu cuộc họp",
    "emptyBody": "Tạo cuộc họp mới hoặc chọn một cuộc họp từ thư viện.",
    "selectedTitle": "Không gian cuộc họp",
    "selectedBody": "Thông tin cuộc họp đã được lưu trên thiết bị này.",
    "overview": "Tổng quan",
    "created": "Ngày tạo",
    "duration": "Thời lượng",
    "status": "Trạng thái lưu trữ"
  },
  "searchFields": {
    "title": "Tiêu đề",
    "tags": "Thẻ",
    "notes": "Ghi chú",
    "transcript": "Bản chép lời"
  },
  "recorder": {
    "screen": "Ghi màn hình",
    "audio": "Chỉ ghi âm",
    "importAudio": "Nhập tệp âm thanh",
    "start": "Bắt đầu ghi",
    "pause": "Tạm dừng",
    "resume": "Tiếp tục ghi",
    "stop": "Dừng ghi",
    "preview": "Xem trước",
    "mic": "Micrô",
    "systemAudio": "Âm thanh hệ thống",
    "mute": "Tắt tiếng",
    "unmute": "Bật tiếng",
    "volume": "Âm lượng",
    "switchWindow": "Đổi cửa sổ",
    "activeSource": "Nguồn đang ghi"
  },
  "audioWarnings": {
    "noSystemAudio": "Cửa sổ đã chọn không chia sẻ âm thanh hệ thống. MeetLite vẫn ghi hình và thu tiếng micrô nếu có.",
    "micDenied": "Hãy cho phép MeetLite sử dụng micrô trong cài đặt quyền riêng tư của Windows.",
    "micUnavailable": "Không tìm thấy micrô khả dụng.",
    "sourceEnded": "Cửa sổ đã ngừng chia sẻ.",
    "reselectWindow": "Chọn lại cửa sổ"
  },
  "noteEditor": {
    "title": "Ghi chú",
    "placeholder": "Ghi lại nội dung cuộc họp…",
    "edit": "Chỉnh sửa",
    "preview": "Xem trước",
    "heading": "Tiêu đề",
    "bold": "In đậm",
    "italic": "In nghiêng",
    "checklist": "Danh sách việc cần làm",
    "insertTimestamp": "Chèn mốc thời gian",
    "timestampShortcut": "Chèn mốc thời gian (Ctrl+T)",
    "saved": "Đã lưu"
  },
  "transcript": {
    "title": "Bản chép lời",
    "live": "Chép lời trực tiếp",
    "postMeeting": "Chép lời sau cuộc họp",
    "processing": "Đang chép lời…",
    "empty": "Chưa có bản chép lời.",
    "unavailable": "Tính năng chép lời trực tiếp không khả dụng. Bạn có thể chép lời từ bản ghi sau cuộc họp."
  },
  "bookmarks": {
    "title": "Dấu trang",
    "add": "Thêm dấu trang",
    "shortcut": "Thêm dấu trang (Ctrl+B)",
    "label": "Nhãn dấu trang",
    "empty": "Chưa có dấu trang."
  },
  "mediaPlayer": {
    "title": "Bản ghi",
    "play": "Phát",
    "pause": "Tạm dừng phát",
    "back": "Lùi 10 giây",
    "forward": "Tiến 10 giây",
    "speed": "Tốc độ phát",
    "seek": "Vị trí phát",
    "waveform": "Dạng sóng âm thanh",
    "unavailable": "Không tìm thấy tệp bản ghi trên thiết bị."
  },
  "templates": {
    "title": "Mẫu ghi chú",
    "apply": "Áp dụng mẫu",
    "dailyStandup": "Họp nhanh hằng ngày",
    "clientMeeting": "Họp với khách hàng",
    "oneOnOne": "Trao đổi 1:1",
    "projectReview": "Đánh giá dự án"
  },
  "googleAuth": {
    "signIn": "Đăng nhập bằng Google",
    "signOut": "Đăng xuất",
    "signing_in": "Đang đăng nhập…",
    "signed_in": "Đã đăng nhập",
    "signed_out": "Chưa đăng nhập",
    "reauth_required": "Đăng nhập lại để tiếp tục."
  },
  "driveSync": {
    "local_only": "Chỉ lưu cục bộ",
    "syncing": "Đang đồng bộ",
    "synced": "Đã đồng bộ",
    "sync_error": "Lỗi đồng bộ",
    "syncNow": "Đồng bộ ngay",
    "restore": "Khôi phục từ Drive",
    "uploadMedia": "Đang tải bản ghi lên…",
    "uploadMetadata": "Đang tải dữ liệu cuộc họp lên…"
  },
  "aiSummary": {
    "title": "Tóm tắt bằng AI",
    "generate": "Tạo bản tóm tắt",
    "generating": "Đang tạo bản tóm tắt…",
    "executiveSummary": "Tóm tắt nội dung",
    "keyDecisions": "Quyết định chính",
    "actionItems": "Việc cần làm",
    "assignee": "Người phụ trách",
    "dueDate": "Hạn hoàn thành",
    "completed": "Đã hoàn thành"
  },
  "settings": {
    "title": "Cài đặt",
    "uiLanguage": "Ngôn ngữ giao diện",
    "spokenLanguage": "Ngôn ngữ nói",
    "whisperLanguage": "Ngôn ngữ chép lời",
    "summaryLanguage": "Ngôn ngữ tóm tắt",
    "auto": "Tự động nhận diện",
    "matchUi": "Theo ngôn ngữ giao diện",
    "theme": "Giao diện",
    "light": "Sáng",
    "dark": "Tối",
    "enableLight": "Chuyển sang giao diện sáng",
    "enableDark": "Chuyển sang giao diện tối",
    "aiProvider": "Nhà cung cấp AI",
    "whisperProvider": "Nhà cung cấp Whisper",
    "apiKey": "Khóa API",
    "baseUrl": "URL cơ sở",
    "model": "Mô hình",
    "custom": "Tùy chỉnh"
  },
  "languageButtons": {
    "vi": "VI",
    "en": "EN",
    "ja": "日本語"
  },
  "languageNames": {
    "vi": "Tiếng Việt",
    "en": "Tiếng Anh",
    "ja": "Tiếng Nhật"
  },
  "export": {
    "title": "Xuất cuộc họp",
    "md": "Markdown (.md)",
    "txt": "Văn bản thuần (.txt)",
    "pdf": "PDF (.pdf)",
    "print": "In"
  },
  "errors": {
    "invalid_input": "Thông tin đã nhập không hợp lệ.",
    "not_found": "Không tìm thấy nội dung yêu cầu.",
    "conflict": "Dữ liệu đã thay đổi. Hãy tải lại và thử lại.",
    "busy": "MeetLite đang xử lý một thao tác khác. Vui lòng thử lại.",
    "cancelled": "Đã hủy thao tác.",
    "permission_denied": "MeetLite không có quyền thực hiện thao tác này.",
    "unsupported_media": "Định dạng tệp không được hỗ trợ.",
    "capture_unavailable": "Không thể bắt đầu ghi.",
    "capture_degraded": "Một nguồn ghi không khả dụng.",
    "capture_interrupted": "Quá trình ghi bị gián đoạn.",
    "empty_recording": "Bản ghi không có dữ liệu.",
    "out_of_order": "Cần nhận phần {expectedSequence} trước.",
    "limit_exceeded": "Đã vượt quá giới hạn {max}.",
    "disk_io": "Không thể đọc hoặc ghi tệp trên thiết bị.",
    "database": "Không thể truy cập dữ liệu cuộc họp.",
    "credentials_unavailable": "Không thể truy cập thông tin xác thực đã lưu.",
    "auth_required": "Hãy đăng nhập để tiếp tục.",
    "reauth_required": "Hãy đăng nhập lại để tiếp tục.",
    "oauth_failed": "Không thể đăng nhập bằng Google.",
    "timeout": "Thao tác mất quá nhiều thời gian. Hãy thử lại.",
    "key_missing": "Hãy thêm khóa API trong Cài đặt.",
    "provider_rejected": "Nhà cung cấp đã từ chối yêu cầu.",
    "invalid_response": "Nhà cung cấp trả về dữ liệu không hợp lệ.",
    "rate_limited": "Đã gửi quá nhiều yêu cầu. Hãy chờ rồi thử lại.",
    "network": "Không thể kết nối. Hãy kiểm tra mạng và thử lại.",
    "invalid_restore": "Dữ liệu sao lưu không hợp lệ.",
    "print_failed": "Không thể tạo bản in.",
    "internal": "Đã xảy ra lỗi. Vui lòng thử lại."
  }
} satisfies TranslationSchema;
