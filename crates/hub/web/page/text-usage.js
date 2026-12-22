/* ---------- 2e. text for the forecast and the usage report ---------- */
Object.assign(T.ko, {
  ss_fo: "소진 예측", ss_fo_p: "최근 사용 속도로 한도가 언제 소진될지 계산합니다.", fo_h: "소진 예상 시각 표시", fo_p: "초기화 전에 소진될 계정에 \"16:40쯤 소진\"처럼 표시합니다. 끄면 모든 사람의 화면에서 사라집니다.",
  run_at: "{0}쯤 소진", run_soon: "곧 소진", run_t: "최근 사용 속도가 이어질 때 한도에 닿는 시각입니다.",
  proj_hit: "지금 속도라면 {0}쯤 한도에 닿습니다.", proj_soon: "지금 속도라면 곧 한도에 닿습니다.",
});
Object.assign(T.en, {
  ss_fo: "Forecast", ss_fo_p: "Works out from recent use when a limit runs out.", fo_h: "Show when a limit runs out", fo_p: "Marks accounts that will run out before their reset, for example \"Out ~16:40\". Off, it disappears for everybody.",
  run_at: "Out ~{0}", run_soon: "Out soon", run_t: "When the limit is reached if the recent pace goes on.",
  proj_hit: "At this rate the limit is reached at about {0}.", proj_soon: "At this rate the limit is reached soon.",
});
Object.assign(T.ko, {
  s_report: "활용률", tm_s_report: "활용률", rp_h: "구독 활용률", rp_hg: "{0} 활용률",
  rp_p: "끝난 주마다 주간 한도를 가장 많이 쓴 때의 사용률을 모아 봅니다. 이번 주는 넣지 않습니다.",
  rp_span: "기간", rp_weeks: "{0}주", rp_csv: "CSV 내려받기", rp_from: "{0}부터 {1}까지 {2}주입니다.", rp_less: "기록이 있는 {0}주만 계산했습니다.", rp_none: "끝난 주의 기록이 아직 없습니다.",
  rp_short: "부족", rp_room: "여유", rp_fit: "적정", rp_hold: "판단 보류", rp_norec: "기록 없음", rp_nogroup: "그룹 없음",
  rp_groups: "그룹별", rp_groups_p: "여러 그룹이 보는 계정은 그룹마다 넣고, 전체에는 한 번만 넣습니다. 덜 쓴 금액은 월 요금에 쓰지 않은 비율을 곱한 참고값입니다.", rp_unused_p: "덜 쓴 금액은 월 요금에 쓰지 않은 비율을 곱한 참고값입니다.", rp_all: "전체",
  rp_accts: "계정별", rp_accts_p: "평균이 40% 미만이면 여유, 90% 이상이거나 한도에 닿은 적이 있으면 부족입니다. 기록이 2주보다 적으면 판단하지 않습니다.",
  rp_c_acct: "계정", rp_c_group: "그룹", rp_c_who: "그룹·등록한 사람", rp_c_class: "분류", rp_c_avg: "평균 최고 사용률", rp_c_high: "가장 높았던 주", rp_c_hits: "5시간 한도 도달", rp_c_n: "기록", rp_c_price: "월 요금", rp_c_unused: "덜 쓴 금액(참고값)", rp_c_cnt: "계정 수", rp_c_sum: "월 요금 합계",
  rp_week: "{0} 시작", rp_times: "{0}번", rp_add: "요금 입력", rp_edit: "바꾸기",
  rp_price: "월 요금", rp_price_ph: "비우면 요금을 지웁니다", rp_cur: "통화", rp_price_h: "{0} 월 요금", rp_price_p: "실제로 내는 금액을 적으세요. 적지 않은 요금은 추정하지 않습니다.", er_invalid_price: "0 이상의 금액을 숫자로 적으세요.",
  rp_met: "API 키 계정", rp_met_p: "쓴 만큼 내는 계정이라 활용률을 분류하지 않고 쓴 금액만 보여 줍니다.", rp_m_day: "오늘", rp_m_week: "이번 주", rp_m_month: "이번 달", rp_m_total: "전체", rp_m_period: "한도 기간",
  x_price_set: "{0} 월 요금 변경: {1} {2}", x_price_clear: "{0} 월 요금 지움",
});
Object.assign(T.en, {
  s_report: "Plan use", tm_s_report: "Plan use", rp_h: "Use of the plans", rp_hg: "{0}: use of the plans",
  rp_p: "The highest use of the weekly limit in each finished week. The current week is not counted.",
  rp_span: "Span", rp_weeks: "{0} wk", rp_csv: "Download CSV", rp_from: "{0} to {1}, {2} weeks.", rp_less: "Only the {0} weeks with records are counted.", rp_none: "There are no records of a finished week yet.",
  rp_short: "Too little", rp_room: "Room to spare", rp_fit: "About right", rp_hold: "Too early to say", rp_norec: "No records", rp_nogroup: "No group",
  rp_groups: "By group", rp_groups_p: "An account several groups see counts in each of them, and once in the total. The unused share is the monthly price times the unused percentage, for reference only.", rp_unused_p: "The unused share is the monthly price times the unused percentage, for reference only.", rp_all: "All",
  rp_accts: "By account", rp_accts_p: "Room to spare: below 40% on average. Too little: 90% or more, or a limit was reached. With fewer than 2 weeks of records nothing is said.",
  rp_c_acct: "Account", rp_c_group: "Group", rp_c_who: "Group or owner", rp_c_class: "Result", rp_c_avg: "Average weekly peak", rp_c_high: "Highest week", rp_c_hits: "5h limit reached", rp_c_n: "Records", rp_c_price: "Monthly price", rp_c_unused: "Unused share (reference)", rp_c_cnt: "Accounts", rp_c_sum: "Monthly prices",
  rp_week: "from {0}", rp_times: "{0}×", rp_add: "Add price", rp_edit: "Change",
  rp_price: "Monthly price", rp_price_ph: "leave empty to remove it", rp_cur: "Currency", rp_price_h: "Monthly price of {0}", rp_price_p: "Enter what is really paid. A price that is not entered is never guessed.", er_invalid_price: "Enter an amount of 0 or more, in digits.",
  rp_met: "Accounts paid by use", rp_met_p: "These are billed by use, so only what was spent is shown.", rp_m_day: "Today", rp_m_week: "This week", rp_m_month: "This month", rp_m_total: "Total", rp_m_period: "Budget period",
  x_price_set: "Changed the monthly price of {0}: {1} {2}", x_price_clear: "Removed the monthly price of {0}",
});
