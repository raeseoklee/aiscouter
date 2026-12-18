/* ---------- 2e. text for the usage page and monitor (redesign) ---------- */
Object.assign(T.ko, {
  us_left: "{0} 남음", us_own: "개인 계정", us_end: "끝내기", us_ext: "연장", us_go: "사용 시작", us_h: "사용 중",
  lg_me: "나", lg_other: "다른 사람",
  wt_go: "열리면 알림", wt_on: "알림 예약됨 · 취소", wt_go_t: "이 계정이 다시 열리면 한 번 알려 드립니다", wt_on_t: "다시 열리면 알려 드립니다. 누르면 취소합니다",
  er_not_waiting: "이 계정은 지금 쓸 수 있어 알림을 예약할 수 없습니다.", er_too_many: "열리면 알림은 한 사람이 20개까지 예약할 수 있습니다.", n_watch_open: "{0} 다시 열림",
  h_title: "계정 사용량", h_sub: "팀 계정 {0}개, 개인 계정 {1}개, 모두 {2}개 계정의 한도를 실시간으로 봅니다.", h_sub1: "계정 {0}개의 한도를 실시간으로 봅니다.", h_utc: "UTC{0}",
  s_open: "지금 사용 가능", s_open_s: "{0}개 중 바로 쓸 수 있는 계정", s_mine: "내가 사용 중", s_mine_0: "사용 중인 계정 없음", s_oth: "다른 사람 사용 중", s_oth_0: "다른 사람이 쓰는 계정 없음",
  s_next: "다음 초기화", s_next_s: "{0} · {1} 다시 열림", s_next_0: "예정된 초기화 없음", s_fault: "확인 필요", s_fault_0: "로그인 만료나 수집 오류 없음", s_fault_s: "{0} 확인", n_ppl: "{0}명", n_ppl_in: "{0} {1}명",
  g_open_h: "주간 여유가 많은 순", c_5h: "5시간 한도", c_wk: "주간 한도", c_extra: "추가 정보", c_use: "사용 현황", c_open_in: "다시 열릴 때까지", c_watch: "알림", c_acct: "계정",
  n_more: "{0}개 더 보기", n_all_show: "전체 보기", n_less: "접기", sp_week: "주간 한도 소진", sp_five: "5시간 한도 소진", sp_both: "두 한도 모두 소진", opens_at: "{0} 다시 열림", opens_unknown: "초기화 시간 모름",
  side_heat: "이번 주 시간대별 사용량", side_heat_w: "{0} 시간대별 사용량", side_less: "적음", side_more: "많음", side_busy: "가장 붐비는 시간", side_calm: "한산한 시간", side_soon: "곧 열리는 계정", side_soon_0: "기다리는 계정이 없습니다.",
  heat_aria: "요일과 시간대별 사용량. {0}이 {1}로 가장 많습니다.", heat_aria0: "요일과 시간대별 사용량. 아직 기록이 없습니다.", wk_daily: "하루 사용량", wk_by: "계정별", m5: "5시간 창", mw: "주간 창", hit_badge: "한도 {0}회", hits_n: "{0}회", wd_hr: "{0} {1}시",
  sort_btn: "정렬: {0}", s_default: "쓸 수 있는 계정부터", v_mon: "모니터", nav_usage: "사용량", nav_admin: "관리", sort_menu: "정렬 기준 더하기", weekdays: "평일", tag_owner: "{0}의 계정", wt_set: "알림 예약됨", sp_week_s: "주간 소진", sp_five_s: "5시간 소진", search_ph: "계정, 이메일, 플랜으로 검색", wk_note: "100은 계정 하나의 한도를 한 번 다 쓴 양입니다."
});
Object.assign(T.en, {
  us_left: "{0} left", us_own: "Personal account", us_end: "Stop", us_ext: "Extend", us_go: "Start using", us_h: "In use",
  lg_me: "Me", lg_other: "Others",
  wt_go: "Notify when open", wt_on: "Notice set · Cancel", wt_go_t: "Get one notice when this account opens again", wt_on_t: "You get a notice when it opens again. Press to cancel",
  er_not_waiting: "This account can be used now, so there is nothing to wait for.", er_too_many: "One person can wait for up to 20 accounts.", n_watch_open: "{0} is open again",
  h_title: "Account usage", h_sub: "{0} team and {1} personal accounts, {2} in all, live.", h_sub1: "The limits of {0} accounts, live.", h_utc: "UTC{0}",
  s_open: "Usable now", s_open_s: "of {0} accounts, ready to use", s_mine: "In use by me", s_mine_0: "You are not using any", s_oth: "In use by others", s_oth_0: "Nobody else is on one",
  s_next: "Next reset", s_next_s: "{0} · opens {1}", s_next_0: "No reset ahead", s_fault: "Needs a look", s_fault_0: "No expired logins or errors", s_fault_s: "Check {0}", n_ppl: "{0}", n_ppl_in: "{0} ({1})",
  g_open_h: "most weekly room first", c_5h: "5h limit", c_wk: "Weekly limit", c_extra: "More", c_use: "In use", c_open_in: "Opens in", c_watch: "Notice", c_acct: "Account",
  n_more: "Show {0} more", n_all_show: "Show all", n_less: "Show fewer", sp_week: "Weekly limit used up", sp_five: "5h limit used up", sp_both: "Both limits used up", opens_at: "opens {0}", opens_unknown: "reset time unknown",
  side_heat: "Use by hour this week", side_heat_w: "Use by hour, {0}", side_less: "less", side_more: "more", side_busy: "Busiest", side_calm: "Quietest", side_soon: "Opening soon", side_soon_0: "No account is waiting.",
  heat_aria: "Use by day and hour. The most was {1} at {0}.", heat_aria0: "Use by day and hour. Nothing recorded yet.", wk_daily: "Use per day", wk_by: "By account", m5: "5h windows", mw: "Weekly windows", hit_badge: "{0}× limit", hits_n: "{0}×", wd_hr: "{0} {1}:00",
  sort_btn: "Sort: {0}", s_default: "usable first", v_mon: "Monitor", nav_usage: "Usage", nav_admin: "Admin", sort_menu: "Add a sort key", weekdays: "Weekdays", tag_owner: "{0}'s", wt_set: "Notice set", sp_week_s: "Weekly full", sp_five_s: "5h full", search_ph: "Search by account, email or plan", wk_note: "100 is one account's whole limit used once."
});
/* monitor mode (redesign, Main-Monitor) */
Object.assign(T.ko, {
  bd_title: "모니터 · 계정 {0}개 한눈에 보기", bd_lg_near: "주간 90% 이상", bd_now: "지금 사용 가능", bd_cnt: "{0}개", bd_use_me: "나 {0} · 다른 사람 {1}명", bd_use_ot: "다른 사람 {0}명",
  bd_s_open: "지금 사용 가능 {0}", bd_s_open_s: "· 주간 여유가 많은 순", bd_s_wait: "초기화 대기 {0}", bd_s_wait_s: "· 먼저 열리는 순", bd_s_more: "그 밖의 계정 {0}", bd_s_more_s: "· 확인 필요 {0}",
  bd_reset: "초기화", bd_empty: "비어 있음", bd_opens_at: "{0} 열림", bd_na: "해당 없음", bd_idle: "미사용", bd_own: "{0}의 계정", bd_date: "{0} ({1})", bd_det: "사용 표시"
});
Object.assign(T.en, {
  bd_title: "Monitor · all {0} accounts at a glance", bd_lg_near: "Weekly 90% or more", bd_now: "Usable now", bd_cnt: "{0}", bd_use_me: "Me {0} · {1} others", bd_use_ot: "{0} others",
  bd_s_open: "Usable now {0}", bd_s_open_s: "· most weekly room first", bd_s_wait: "Waiting for reset {0}", bd_s_wait_s: "· opening soonest first", bd_s_more: "Other accounts {0}", bd_s_more_s: "· {0} to fix",
  bd_reset: "Resets", bd_empty: "Free", bd_opens_at: "opens {0}", bd_na: "n/a", bd_idle: "unused", bd_own: "{0}'s account", bd_date: "{1} {0}", bd_det: "mark in use"
});
/* small screens */
Object.assign(T.ko, {
  fs_btn: "필터·정렬", fs_n: "적용된 조건 {0}개", fs_acct: "계정", fs_prov: "제품", fs_sort: "정렬", fs_s_def: "쓸 수 있는 계정부터", fs_s_name: "이름순", fs_s_reset: "초기화 빠른 순",
  k2_oth: "다른 사람 {0}", mb_reset: "{0} 초기화", mb_days: "{0}일 남음", c_rs: "초기화", wk_more: "자세히 보기"
});
Object.assign(T.en, {
  fs_btn: "Filter & sort", fs_n: "{0} active", fs_acct: "Accounts", fs_prov: "Product", fs_sort: "Sort", fs_s_def: "Usable first", fs_s_name: "By name", fs_s_reset: "Soonest reset",
  k2_oth: "others {0}", mb_reset: "Resets {0}", mb_days: "{0}d left", c_rs: "Reset", wk_more: "Show details"
});
/* monitor on a touch screen: the question a tap asks */
Object.assign(T.ko, {
  bd_ask_go: "{0} 사용을 시작할까요?", bd_ask_oth: "{0} 님이 쓰고 있습니다.", bd_ask_mine: "{0} 사용 중", bd_ask_wait: "{0} 계정은 {1}에 다시 열립니다.", bd_ask_wait0: "{0} 계정이 언제 다시 열릴지 아직 모릅니다.", wt_cancel: "알림 취소"
});
Object.assign(T.en, {
  bd_ask_go: "Start using {0}?", bd_ask_oth: "{0} is using it.", bd_ask_mine: "You are using {0}", bd_ask_wait: "{0} opens again {1}.", bd_ask_wait0: "It is not known yet when {0} opens again.", wt_cancel: "Cancel notice"
});
/* help */
Object.assign(T.ko, {
  hp_h: "도움말", hp_search: "도움말에서 찾기", hp_toc: "목차", hp_books: "매뉴얼 고르기", hp_b_admin: "관리자 매뉴얼", hp_b_user: "사용자 매뉴얼", hp_b_user_mgr: "사용자 매뉴얼",
  hp_t_admin: "관리자 매뉴얼", hp_t_user: "사용자 매뉴얼", hp_t_user_mgr: "사용자 매뉴얼", hp_none: "찾는 내용이 없습니다.", hp_link: "{0}: 이 부분의 링크"
});
Object.assign(T.en, {
  hp_h: "Help", hp_search: "Search the help", hp_toc: "Contents", hp_books: "Pick a manual", hp_b_admin: "Admin manual", hp_b_user: "User manual", hp_b_user_mgr: "User manual",
  hp_t_admin: "Admin manual", hp_t_user: "User manual", hp_t_user_mgr: "User manual", hp_none: "Nothing found.", hp_link: "{0}: link to this part"
});
