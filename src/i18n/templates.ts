import type { UiLanguage } from "./types";

export const templateIds = ["dailyStandup", "clientMeeting", "oneOnOne", "projectReview"] as const;
export type TemplateId = (typeof templateIds)[number];

export const templates = {
  vi: {
    dailyStandup: `# Họp nhanh hằng ngày

## Đã làm hôm qua
-

## Kế hoạch hôm nay
- [ ]

## Vướng mắc cần hỗ trợ
-

## Việc cần theo dõi
- [ ] Việc cần làm — người phụ trách — hạn hoàn thành`,
    clientMeeting: `# Họp với khách hàng

## Người tham dự
-

## Mục tiêu và chương trình họp
-

## Nhu cầu của khách hàng
-

## Nội dung trao đổi và quyết định
-

## Các bước tiếp theo
- [ ] Việc cần làm — người phụ trách — hạn hoàn thành`,
    oneOnOne: `# Trao đổi 1:1

## Tình hình gần đây
-

## Chủ đề muốn trao đổi
-

## Phản hồi và hỗ trợ cần thiết
-

## Việc đã thống nhất
- [ ] Việc cần làm — người phụ trách — hạn hoàn thành

## Lần trao đổi tiếp theo
-`,
    projectReview: `# Đánh giá dự án

## Mục tiêu và tiêu chí thành công
-

## Tiến độ và kết quả
-

## Rủi ro và vướng mắc
-

## Quyết định và bài học
-

## Việc tiếp theo
- [ ] Việc cần làm — người phụ trách — hạn hoàn thành`,
  },
  en: {
    dailyStandup: `# Daily standup

## Completed yesterday
-

## Planned for today
- [ ]

## Blockers and support needed
-

## Follow-up
- [ ] Task — owner — due date`,
    clientMeeting: `# Client meeting

## Attendees
-

## Objectives and agenda
-

## Client needs
-

## Discussion and decisions
-

## Next steps
- [ ] Task — owner — due date`,
    oneOnOne: `# 1-on-1

## Check-in
-

## Topics to discuss
-

## Feedback and support
-

## Agreed follow-up
- [ ] Task — owner — due date

## Next check-in
-`,
    projectReview: `# Project review

## Goals and success criteria
-

## Progress and results
-

## Risks and blockers
-

## Decisions and lessons learned
-

## Next steps
- [ ] Task — owner — due date`,
  },
  ja: {
    dailyStandup: `# デイリースタンドアップ

## 昨日やったこと
-

## 今日やること
- [ ]

## 困っていること・必要なサポート
-

## フォローアップ
- [ ] 対応内容／担当者／期限`,
    clientMeeting: `# 顧客との打ち合わせ

## 参加者
-

## 目的と議題
-

## 顧客の要望
-

## 議論した内容と決定事項
-

## 今後の対応
- [ ] 対応内容／担当者／期限`,
    oneOnOne: `# 1 オン 1

## 最近の状況
-

## 相談したいこと
-

## フィードバックと必要なサポート
-

## 合意した対応
- [ ] 対応内容／担当者／期限

## 次回の面談
-`,
    projectReview: `# プロジェクトレビュー

## 目標と達成基準
-

## 進捗と成果
-

## リスクと課題
-

## 決定事項と振り返り
-

## 今後の対応
- [ ] 対応内容／担当者／期限`,
  },
} satisfies Record<UiLanguage, Record<TemplateId, string>>;
