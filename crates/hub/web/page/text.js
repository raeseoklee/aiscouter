/* ---------- 2. text ---------- */
const T = {
  ko: {
    lg_err_gone: "이 로그인은 끝났습니다. 다시 시작하세요.", lg_pw_bad: "비밀번호가 맞지 않습니다. 다시 입력하세요.", unit_d: "일", unit_h: "시간", unit_m: "분", unit_s: "초", ago: "{0} 전", just_now: "방금", lg_err_locked: "잠금 시간이 지났습니다. 비밀번호를 다시 입력하세요.", lg_err_cap: "동시에 {0}개까지만 로그인할 수 있습니다. 하나를 끝낸 뒤 다시 시도하세요.", lg_err_gw: "로그인 서버가 꺼져 있습니다. 관리자에게 알리세요.", lg_err_throttle: "시도가 너무 많습니다. 잠시 후 다시 시도하세요.", proj_hit: "지금 속도라면 {0}에 한도에 닿습니다.", proj_none: "지금 속도라면 초기화 전에 한도에 닿지 않습니다.", proj_full: "이미 한도를 다 썼습니다.", dir_asc: "오름차순", dir_desc: "내림차순", reset_in: "초기화까지", cd_days: "{0}일 ",
    refresh: "새로고침", updated: "{0} 업데이트", never: "받은 데이터 없음", theme_light: "밝게", theme_dark: "어둡게", lang: "English", loading: "불러오는 중…",
    api_down: "허브에 연결할 수 없습니다. 마지막 데이터: {0}. 네트워크 연결을 확인하세요. 연결되면 자동으로 갱신됩니다.",
    api_down_first: "허브에 연결할 수 없습니다. 네트워크 연결과 허브 실행 상태를 확인하세요.",
    stale: "새 버전이 나왔습니다. 새로고침하면 적용됩니다.", stale_btn: "새로고침",
    
    l_next: "다음 초기화", l_today: "오늘 {0}", 
    search: "계정 검색", search_ph: "이름, 이메일, 플랜", all: "전체", v_list: "목록", n_of: "{1}개 중 {0}개", n_all: "{0}개",
    sort: "정렬", s_default: "쓸 수 있는 계정부터", sb_add: "기준 추가", sb_clear: "기본 순서로", sb_prio: "우선순위 {0}",
    sk_prov: "제공사", sk_acct: "계정 이름", sk_u5: "5시간 사용률", sk_r5: "5시간 초기화 시각", sk_uw: "주간 사용률", sk_rw: "주간 초기화 시각", sk_ex: "모델별 주간 사용률", sk_st: "상태",
    sk_tip: "{0} 기준으로 정렬. Shift를 누른 채 클릭하면 기준이 추가됩니다.", sb_flip: "클릭하면 방향이 바뀝니다", sb_rm: "{0} 기준 빼기",
    c_acct: "계정", c_wk: "주간", c_5h: "5시간", 
    g_api: "API 사용액", g_api_h: "한도에 가까운 순", c_sp: "사용액", c_per: "기간별 사용액", sp_day: "오늘", sp_wk: "이번 주", sp_mo: "이번 달", sp_all: "전체", sp_bud: "한도 기간 사용액", sp_per: "이번 기간", sp_pct: "한도 사용률", sp_nolim: "한도 없음", sp_never: "초기화 없음", d_resetb: "한도 초기화", d_src: "금액 기준", d_src_l: "LiteLLM이 계산한 값이며 실제 청구액과 다를 수 있습니다.",
    lk_enter: "키 입력", lk_again: "키 다시 입력", lk_now: "지금 키 입력", lk_title: "{0} API 키 입력", lk_sub: "키 하나가 계정 하나입니다.", lk_s: "API 키를 붙여넣으세요", lk_key: "API 키", lk_ph: "API 키 붙여넣기", lk_save: "저장", lk_sent: "키를 보냈습니다.", lk_done: "키를 저장했습니다. 사용액을 확인하고 있습니다.",
    lk_note_o: "키는 이 서버의 계정 폴더에만 저장하고 OpenRouter에만 보냅니다. 저장한 키는 다시 볼 수 없습니다.", lk_note_l: "키는 이 서버의 계정 폴더에만 저장하고 관리자가 정한 LiteLLM 주소에만 보냅니다. 마스터 키 말고 가상 키를 넣으세요. 저장한 키는 다시 볼 수 없습니다.", lk_http: "LiteLLM 주소가 http라서 키가 암호화되지 않은 채 전송됩니다.",
    lk_one: "이름마다 API 키를 하나씩 넣습니다. 키는 추가한 다음에 입력합니다.", lk_nourl: "LiteLLM 키는 관리자 콘솔의 설정에서 LiteLLM 주소를 넣으면 추가할 수 있습니다.", lk_made_p: "사용액을 보려면 계정마다 API 키를 한 번 입력해야 합니다.", lk_hint_gw: "로그인 서버가 꺼져 있어 키를 입력할 수 없습니다. worker 컨테이너가 실행 중인지 확인하세요.", lk_hint_off: "화면 로그인이 꺼져 있어 키를 입력할 수 없습니다.",
    g_open: "지금 사용 가능", g_open_h: "여유가 많은 순", g_wait: "초기화 대기", g_wait_h: "먼저 열리는 순", g_fault: "확인 필요", g_fault_h: "",
    w5: "5시간", wk: "주간", idle: "미사용", reset_done: "초기화됨", used: "사용", 
    sh_auth: "로그인 만료", sh_stale: "수집 멈춤", sh_error: "오류", sh_sync: "사용량 확인 중", last_ok: "마지막 정상 수집 {0}",
    empty_h: "아직 등록된 계정이 없습니다", empty: "Claude나 Codex 계정을 추가하고 로그인하면 사용량이 여기에 나타납니다.", empty_f_h: "맞는 계정이 없습니다", empty_f: "검색어를 지우거나 다른 제공사를 선택하세요.", empty_btn: "검색 지우기",
    d_mail: "이메일", d_id: "계정 ID", d_plan: "플랜", d_resetw: "주간 초기화", d_reset5: "5시간 초기화", d_pace: "주간 속도", d_collected: "마지막 수집", d_agent: "수집기 버전", d_hist: "최근 7일", d_fail: "기록을 불러오지 못했습니다. 잠시 후 다시 펼쳐보세요.", d_peak: "최대 {0}%",
    pace_ahead: "평소보다 {0}%p 빠름", pace_behind: "평소보다 {0}%p 여유", proj_idle: "지금은 쓰고 있지 않습니다.",
    sec_stats: "한 주 사용 기록", prev_w: "이전 주", this_w: "이번 주", next_w: "다음 주",
    st_sum: "5시간 한도에 {0}번 닿았습니다. 가장 많이 쓴 날은 {1}, 가장 바쁜 시간대는 {2}입니다.", bars: "하루 사용량", m5: "5시간 창", mw: "주간 창", bars_note: "100은 계정 하나의 한도를 한 번 다 쓴 양입니다.", hit_n: "한도 {0}회",
    heat: "시간대별 사용량", less: "적음", more: "많음", rank: "계정별", r_peak: "주간 최고", r_total: "5시간 합계", r_hits: "한도 도달", r_spark: "일별", r_all: "{0}개 모두 보기", stats_fail: "통계를 불러오지 못했습니다. 새로고침하세요.", hour_h: "{0}시",
    na: "해당 없음", spent: "소진", c_left: "초기화까지", c_status: "상태", cnt: "{0}개", v_cards: "카드", sh_rate: "조회 제한", old_t: "마지막으로 확인한 값입니다",
    do_auth: "다시 로그인하세요", do_stale: "수집기를 다시 시작하세요", do_error: "수집기 로그를 확인하세요", do_rate: "잠시 뒤 자동으로 풀립니다",
    lg_login: "로그인", lg_relogin: "다시 로그인", lg_dtitle: "{0} 로그인", lg_dsub: "공식 프로그램이 로그인을 처리합니다.", lg_running: "로그인 진행 중", lg_open_running: "로그인 이어서 하기", lg_syncing: "로그인 완료, 사용량 확인 중",
    lg_pw_title: "로그인 비밀번호", lg_pw_instr: "계정을 관리하거나 로그인하려면 이 비밀번호가 필요합니다. 화면을 볼 때 쓰는 비밀번호와 다릅니다. 한 번 입력하면 {0}분 동안 다시 묻지 않습니다.", lg_pw_label: "로그인 비밀번호", lg_pw_ok: "계속", lg_no_pw: "닫기", 
    lg_s1: "로그인 페이지를 열고 승인하세요", lg_s1_hint: "여러 계정을 함께 로그인할 때는 계정마다 시크릿 창을 따로 여세요. 같은 창에서는 먼저 로그인한 계정이 쓰입니다.", lg_open_big: "로그인 페이지 열기 ({0})", lg_wait_link: "링크를 준비하고 있습니다…",
    lg_s2: "화면에 나온 코드를 붙여넣으세요", lg_s2_dev: "열린 페이지에 이 코드를 입력하세요", lg_wait_code: "코드를 준비하고 있습니다…", lg_input_l: "인증 코드", lg_input_ph: "코드 붙여넣기", lg_send: "보내기", lg_sent: "코드를 보냈습니다.", lg_copy: "코드 복사", lg_copied: "복사했습니다",
    lg_out: "공식 프로그램 출력", lg_wait_out: "출력을 기다리는 중…", lg_warn_host: "이 링크는 {0}(으)로 연결됩니다. 공식 로그인 주소가 아니므로 열기 버튼을 숨겼습니다. 관리자에게 확인하세요.",
    lg_st_starting: "시작하는 중", lg_st_queued: "대기 중", lg_st_running: "진행 중", lg_st_succeeded: "로그인 완료", lg_st_failed: "실패", lg_st_cancelled: "취소됨", lg_st_expired: "만료됨",
    lg_done: "로그인했습니다. 사용량을 확인하고 있습니다.", lg_cancel: "로그인 취소", lg_close: "숨기기", lg_close_t: "숨겨도 로그인은 계속됩니다.", lg_confirm: "이 계정의 로그인을 취소할까요?", lg_yes: "로그인 취소", lg_no: "계속하기", lg_strip: "진행 중인 로그인",
    demo: "데모 데이터", sh_none: "사용량 없음", do_none: "수집기가 아직 사용량을 보내지 않았습니다", utc: "UTC{0} 기준", stats_empty: "이 주에는 수집된 데이터가 없습니다.",
    lg_hint_pw: "화면에서 로그인하려면 허브에 AISCOUTER_LOGIN_PASSWORD와 AISCOUTER_GATEWAY_TOKEN을 설정하세요. 터미널에서는 이렇게 실행합니다.", lg_hint_off: "화면에서 로그인하는 기능이 꺼져 있습니다(AISCOUTER_WEB_LOGIN=off). 터미널에서는 이렇게 실행합니다.", lg_hint_gw: "로그인 서버가 꺼져 있습니다. worker 컨테이너가 실행 중인지 확인하세요. 터미널에서는 이렇게 실행합니다.",
    lg_st_queued_d: "로그인 서버의 응답을 기다리고 있습니다.", lg_raw: "프로그램에 직접 입력하기", lg_raw_ph: "프로그램이 물어볼 때만 입력하세요",
    bd_btn: "모니터 모드", bd_exit: "나가기", sk_size: "크기", bd_sz_small: "작게", bd_sz_auto: "자동", bd_sz_large: "크게", bd_install: "앱으로 설치", bd_install_h: "홈 화면에 추가하기", bd_install_and: "크롬 오른쪽 위 메뉴(⋮)에서 \"앱 설치\" 또는 \"홈 화면에 추가\"를 고르세요.", bd_install_and_http: "크롬 오른쪽 위 메뉴(⋮)에서 \"홈 화면에 추가\"를 고르세요. 주소창 없는 앱으로 설치하려면 인증서를 등록한 뒤 https 주소로 모니터 모드를 열고 이 버튼을 다시 누르세요.", bd_install_ios: "사파리 주소창 옆의 공유 버튼을 누르고 \"홈 화면에 추가\"를 고르세요. 홈 화면의 aiscouter 아이콘으로 열면 주소창 없이 모니터 모드가 열립니다.", bd_open: "사용 가능", bd_wait: "초기화 대기", bd_fix: "확인 필요", bd_next: "다음 초기화", bd_near: "곧 소진", bd_used: "사용", bd_opens: "{0} 뒤 열림", bd_unknown: "열리는 시각 미확인", bd_page: "{0} / {1} 화면", bd_d: "일", bd_h: "시간", bd_m: "분", bd_s: "초", bd_hidden: "{0} 확인 필요 {1}", bd_noprov: "{0} 계정이 없습니다. 전체를 보려면 '전체'를 누르거나 주소에서 provider 값을 지우세요.", bd_wd: "일,월,화,수,목,금,토", bd_r0: "{0} ({1}) {2} 초기화", bd_r1: "{0} ({1}) {2}", bd_r2: "{0} {2}",
    bd_down: "허브 연결이 끊겼습니다. 마지막 데이터: {0}", bd_down_first: "허브에 연결할 수 없습니다. 연결되면 자동으로 표시됩니다.",
    cr_name: "초기화 쿠폰", cr_until: "{0}까지", cr_tip: "초기화 쿠폰 {0}개, 가장 빠른 만료 {1}", cr_tip0: "초기화 쿠폰 {0}개", cr_cnt: "{0}개", cr_one: "{0}개, {1}까지", cr_hint: "쿠폰을 쓰면 바로 초기화할 수 있습니다. 사용은 Codex에서 직접 하세요.", mdl_tip: "{0} 주간 사용 {1}",
    lg_lock: "잠그기 ({0}분 남음)", lg_lock_t: "지금 잠급니다. 다음에 계정을 관리하거나 로그인할 때 비밀번호를 다시 묻습니다.", lg_err: "요청이 실패했습니다({0}). 다시 시도하세요.",
    sh_new: "로그인 필요", do_new: "로그인하면 사용량을 모으기 시작합니다", sh_paused: "일시 중지", g_paused: "일시 중지", g_paused_h: "", removed: "삭제됨", lg_queue: "남은 {0}개는 나중에", lg_queue_t: "차례를 기다리는 로그인을 시작하지 않습니다",
    lg_err_moved: "로그인을 다른 컴퓨터로 내보낸 상태입니다. 먼저 이 컴퓨터에서 수집을 다시 시작하세요.",
    mv_note: "{0}에 로그인을 내보내서 이 컴퓨터에서는 수집을 멈췄습니다. 로그인 하나는 한 곳에서만 써야 합니다.", mv_btn: "여기서 다시 수집", mv_h: "이 컴퓨터에서 다시 수집할까요?", mv_p: "내보낸 파일을 다른 컴퓨터에서 이미 쓰고 있다면 다시 수집하지 마세요. 같은 로그인을 두 곳에서 쓰면 양쪽 모두 로그인이 풀립니다.", mv_yes: "다시 수집",
    ac_btn: "계정 관리", ac_count: "계정 {0}개", ac_off: "계정을 관리하려면 허브의 .env에 AISCOUTER_LOGIN_PASSWORD를 설정하고 허브를 다시 시작하세요.", ac_col_off: "수집기가 응답하지 않습니다. worker 컨테이너가 실행 중인지 확인하세요.", ac_other: "이 계정들의 사용량을 다른 수집기도 보내고 있습니다: {0}. 예전 에이전트 컨테이너가 남아 있으면 같은 로그인을 둘이 쓰게 되어 로그인이 풀립니다. 허브가 있는 컴퓨터에서 지금 정리하세요.", ac_two: "worker가 두 개 실행되고 있습니다. 같은 로그인을 둘이 쓰면 로그인이 풀리므로 하나만 남기세요.", ac_deleting_open: "에이전트를 따로 쓰는 구성입니다. 이 계정의 에이전트와 볼륨은 직접 지우세요. 로그인이 거기에 남아 있습니다", ac_add: "계정 추가", ac_search: "이름으로 찾기", ac_none: "맞는 계정이 없습니다.", ac_zero: "아직 계정이 없습니다. '계정 추가'를 눌러 시작하세요.",
    ac_ok: "수집 중", ac_wait: "시작하는 중", ac_deleting: "삭제하는 중", ac_deleting_off: "수집기가 돌아오면 삭제를 마칩니다", ac_retry: "수집기가 멈춰서 다시 시작하는 중", ac_werr: "수집기 문제: {0}",
    ac_rename: "이름 변경", ac_save: "저장", ac_cancel: "취소", ac_pause: "일시 중지", ac_resume: "다시 수집", ac_del: "삭제", ac_of: "{0}: {1}", ac_name: "이름",
    ac_prov: "서비스", ac_names: "이름", ac_names_h: "한 줄에 하나씩 적으세요", ac_ph: "연구실 1\n연구실 2", ac_pre: "추가할 계정 {0}개", ac_pre0: "이름을 적으면 추가할 계정이 여기에 보입니다.", ac_dup: "이미 있는 이름입니다", ac_dup2: "같은 이름을 두 번 적었습니다", ac_long: "64자를 넘습니다", ac_many: "한 번에 200개까지 추가할 수 있습니다.", ac_go: "{0}개 추가", ac_go0: "추가", ac_back: "뒤로",
    ac_made: "{0}개를 추가했습니다", ac_made_p: "사용량을 보려면 계정마다 한 번 로그인해야 합니다.", ac_login: "지금 로그인", ac_later: "나중에", ac_nologin: "화면 로그인이 꺼져 있습니다. 목록에서 계정을 펼치면 터미널에서 로그인하는 방법이 보입니다.",
    ac_del_h: "{0} 계정을 삭제할까요?", ac_del_p: "이 계정의 저장된 로그인도 함께 지워집니다. 다시 쓰려면 계정을 새로 추가하고 로그인해야 합니다.", ac_keep: "사용 기록 남기기", ac_keep_d: "한 주 사용 기록에 '삭제됨'으로 남습니다.", ac_drop: "사용 기록도 지우기", ac_drop_d: "되돌릴 수 없습니다.",
    ac_backup: "백업 받기", ac_backup_t: "계정 목록과 사용 기록을 파일로 받습니다. 로그인 정보는 들어 있지 않습니다.", ac_backup_run: "백업을 만드는 중…", ac_backup_ok: "백업을 받았습니다. 계정 목록과 사용 기록만 있고 로그인 정보는 없습니다.", ac_close: "닫기",
    ac_e_max: "계정을 더 추가할 수 없습니다. 허브의 최대 계정 수(AISCOUTER_MAX_ACCOUNTS)에 도달했습니다.", ac_e_label: "쓸 수 없는 문자가 들어 있습니다.", ac_e_empty: "이름을 입력하세요.", ac_e_gone: "이미 삭제된 계정입니다.",
  },
  en: {
    lg_err_gone: "This login has ended. Start it again.", lg_pw_bad: "That password is not right. Try again.", unit_d: "d", unit_h: "h", unit_m: "m", unit_s: "s", ago: "{0} ago", just_now: "just now", lg_err_locked: "The unlock time has passed. Enter the password again.", lg_err_cap: "Only {0} logins can run at once. Finish one, then try again.", lg_err_gw: "The login server is off. Tell the administrator.", lg_err_throttle: "Too many attempts. Try again later.", proj_hit: "At this rate the limit is reached {0}.", proj_none: "At this rate it resets before the limit is reached.", proj_full: "The limit is used up.", dir_asc: "ascending", dir_desc: "descending", reset_in: "Resets in", cd_days: "{0}d ",
    refresh: "Refresh", updated: "Updated {0}", never: "No data yet", theme_light: "Light", theme_dark: "Dark", lang: "한국어", loading: "Loading…",
    api_down: "Can't reach the hub. Showing what was received {0}. Check your network connection; the page updates by itself once it is back.",
    api_down_first: "Can't reach the hub. Check your network connection and that the hub is running.",
    stale: "A new version is out. Reload to use it.", stale_btn: "Reload",
    
    l_next: "Next reset", l_today: "today {0}", 
    search: "Search accounts", search_ph: "Name, email, plan", all: "All", v_list: "List", n_of: "{0} of {1}", n_all: "{0} accounts",
    sort: "Sort", s_default: "Usable accounts first", sb_add: "Add a key", sb_clear: "Default order", sb_prio: "priority {0}",
    sk_prov: "Provider", sk_acct: "Account name", sk_u5: "5h used", sk_r5: "5h reset time", sk_uw: "Weekly used", sk_rw: "Weekly reset time", sk_ex: "Per-model weekly", sk_st: "Status",
    sk_tip: "Sort by {0}. Shift+click adds a key.", sb_flip: "Click to flip the direction", sb_rm: "Remove {0}",
    c_acct: "Account", c_wk: "Weekly", c_5h: "5 hours", 
    g_api: "API spending", g_api_h: "nearest to the budget first", c_sp: "Spent", c_per: "By period", sp_day: "Today", sp_wk: "This week", sp_mo: "This month", sp_all: "Total", sp_bud: "Spent in the budget period", sp_per: "This period", sp_pct: "Budget used", sp_nolim: "no budget", sp_never: "never resets", d_resetb: "Budget resets", d_src: "Amounts", d_src_l: "Calculated by LiteLLM; the bill can differ.",
    lk_enter: "Enter key", lk_again: "Enter key again", lk_now: "Enter keys now", lk_title: "API key of {0}", lk_sub: "One key is one account.", lk_s: "Paste the API key", lk_key: "API key", lk_ph: "Paste the API key", lk_save: "Save", lk_sent: "Key sent.", lk_done: "Key saved. Checking the spending now.",
    lk_note_o: "The key is stored in this server's account folder only and sent to OpenRouter only. It cannot be shown again.", lk_note_l: "The key is stored in this server's account folder only and sent only to the LiteLLM address an admin set. Use a virtual key, not the master key. It cannot be shown again.", lk_http: "The LiteLLM address is http, so the key travels unencrypted.",
    lk_one: "One API key for each name. You enter the keys after adding.", lk_nourl: "To add LiteLLM keys, set the address of LiteLLM in the settings of the admin console.", lk_made_p: "Each account needs its API key once before its spending can be shown.", lk_hint_gw: "Keys cannot be entered because the login server is off. Check that the worker container is running.", lk_hint_off: "Keys cannot be entered because logging in from this page is off.",
    g_open: "Usable now", g_open_h: "most room first", g_wait: "Waiting for reset", g_wait_h: "soonest to open first", g_fault: "Needs attention", g_fault_h: "",
    w5: "5h", wk: "Weekly", idle: "idle", reset_done: "Reset", used: "used", 
    sh_auth: "Login expired", sh_stale: "Not collecting", sh_error: "Error", sh_sync: "Checking usage", last_ok: "Last good check {0}",
    empty_h: "No accounts yet", empty: "Add a Claude or Codex account and log it in. Its usage will show up here.", empty_f_h: "No matching accounts", empty_f: "Clear the search or pick another provider.", empty_btn: "Clear search",
    d_mail: "Email", d_id: "Account ID", d_plan: "Plan", d_resetw: "Weekly reset", d_reset5: "5h reset", d_pace: "Weekly pace", d_collected: "Last checked", d_agent: "Collector version", d_hist: "Last 7 days", d_fail: "Could not load the history. Try opening the row again.", d_peak: "peak {0}%",
    pace_ahead: "{0} points ahead of an even pace", pace_behind: "{0} points under an even pace", proj_idle: "Not in use right now.",
    sec_stats: "Week in review", prev_w: "Previous week", this_w: "This week", next_w: "Next week",
    st_sum: "The 5h limit was reached {0} times. The busiest day was {1}, the busiest hours were {2}.", bars: "Use per day", m5: "5h windows", mw: "Weekly windows", bars_note: "100 is one account using up its limit once.", hit_n: "{0} limits",
    heat: "Use by hour", less: "Less", more: "More", rank: "By account", r_peak: "Weekly peak", r_total: "5h total", r_hits: "Limits hit", r_spark: "Daily", r_all: "Show all {0}", stats_fail: "Could not load the week. Refresh to try again.", hour_h: "{0}:00",
    na: "not applicable", spent: "Full", c_left: "Resets in", c_status: "Status", cnt: "{0}", v_cards: "Cards", sh_rate: "Checks limited", old_t: "Last known value",
    do_auth: "Log in again", do_stale: "Restart its collector", do_error: "Check the collector log", do_rate: "Clears by itself soon",
    lg_login: "Log in", lg_relogin: "Log in again", lg_dtitle: "Log in to {0}", lg_dsub: "The provider's official program handles the login.", lg_running: "Login in progress", lg_open_running: "Continue login", lg_syncing: "Logged in, checking usage",
    lg_pw_title: "Login password", lg_pw_instr: "You need this password to manage accounts and log them in. It is not the one used to view this page. Once entered, it is not asked again for {0} minutes.", lg_pw_label: "Login password", lg_pw_ok: "Continue", lg_no_pw: "Close", 
    lg_s1: "Open the login page and approve", lg_s1_hint: "Logging in several accounts? Use a separate private window for each. One window reuses the account that signed in first.", lg_open_big: "Open the login page ({0})", lg_wait_link: "Preparing the link…",
    lg_s2: "Paste the code you are shown", lg_s2_dev: "Enter this code on the page that opened", lg_wait_code: "Preparing the code…", lg_input_l: "Login code", lg_input_ph: "Paste the code", lg_send: "Send", lg_sent: "Code sent.", lg_copy: "Copy code", lg_copied: "Copied",
    lg_out: "Official program output", lg_wait_out: "Waiting for output…", lg_warn_host: "This link goes to {0}, which is not an official login address, so the open button is hidden. Check with the administrator.",
    lg_st_starting: "Starting", lg_st_queued: "Waiting", lg_st_running: "In progress", lg_st_succeeded: "Logged in", lg_st_failed: "Failed", lg_st_cancelled: "Cancelled", lg_st_expired: "Expired",
    lg_done: "Logged in. Checking usage now.", lg_cancel: "Cancel login", lg_close: "Hide", lg_close_t: "The login keeps running while hidden.", lg_confirm: "Cancel this account's login?", lg_yes: "Cancel login", lg_no: "Keep going", lg_strip: "Logins in progress",
    demo: "demo data", sh_none: "No usage yet", do_none: "The collector has not sent any usage yet", utc: "UTC{0}", stats_empty: "No data was collected for this week.",
    lg_hint_pw: "To log in from this page, set AISCOUTER_LOGIN_PASSWORD and AISCOUTER_GATEWAY_TOKEN on the hub. From a terminal:", lg_hint_off: "Logging in from this page is turned off (AISCOUTER_WEB_LOGIN=off). From a terminal:", lg_hint_gw: "The login server is off. Check that the worker container is running. From a terminal:",
    lg_st_queued_d: "Waiting for the login server.", lg_raw: "Type to the program directly", lg_raw_ph: "Only if the program asks",
    bd_btn: "Monitor mode", bd_exit: "Exit", sk_size: "Size", bd_sz_small: "Small", bd_sz_auto: "Auto", bd_sz_large: "Large", bd_install: "Install app", bd_install_h: "Add to the home screen", bd_install_and: "In Chrome's menu (⋮, top right), choose \"Install app\" or \"Add to Home screen\".", bd_install_and_http: "In Chrome's menu (⋮, top right), choose \"Add to Home screen\". To install it as an app without the address bar, trust the certificate, open monitor mode at the https address and press this button again.", bd_install_ios: "Tap the Share button next to Safari's address bar and choose \"Add to Home Screen\". Opened from the aiscouter icon on the home screen, monitor mode runs without the address bar.", bd_open: "Usable", bd_wait: "Waiting", bd_fix: "To fix", bd_next: "Next reset", bd_near: "Nearly full", bd_used: "used", bd_opens: "opens in {0}", bd_unknown: "opening time unknown", bd_page: "Page {0} / {1}", bd_d: "d", bd_h: "h", bd_m: "m", bd_s: "s", bd_hidden: "{0} to fix {1}", bd_noprov: "No {0} accounts. Press All, or remove the provider value from the address, to see everything.", bd_wd: "Sun,Mon,Tue,Wed,Thu,Fri,Sat", bd_r0: "resets {1} {0} {2}", bd_r1: "{1} {0} {2}", bd_r2: "{0} {2}",
    bd_down: "Connection to the hub is lost. Last data: {0}", bd_down_first: "Can't reach the hub. The board appears by itself once it is back.",
    cr_name: "Reset credit", cr_until: "until {0}", cr_tip: "Reset credit: {0}, soonest expires {1}", cr_tip0: "Reset credit: {0}", cr_cnt: "{0}", cr_one: "{0}, until {1}", cr_hint: "Using a credit resets the account right away. Use it in Codex itself.", mdl_tip: "{0} weekly used {1}",
    lg_lock: "Lock ({0} min left)", lg_lock_t: "Lock now. Managing accounts or logging in asks for the password again.", lg_err: "The request failed ({0}). Try again.",
    sh_new: "Login needed", do_new: "Collection starts after the login", sh_paused: "Paused", g_paused: "Paused", g_paused_h: "", removed: "deleted", lg_queue: "Leave the other {0} for later", lg_queue_t: "Do not start the logins that are still waiting their turn",
    lg_err_moved: "The logins were exported to another computer. Resume collection on this one first.",
    mv_note: "The logins were exported {0}, so collection is paused on this computer. One login must be used in one place only.", mv_btn: "Resume here", mv_h: "Resume collection on this computer?", mv_p: "Do not resume if the exported file is already in use on another computer. One login used in two places logs both of them out.", mv_yes: "Resume",
    ac_btn: "Accounts", ac_count: "{0} accounts", ac_off: "To manage accounts, set AISCOUTER_LOGIN_PASSWORD in the hub's .env and restart the hub.", ac_col_off: "The collector does not answer. Check that the worker container is running.", ac_other: "Another collector also sends usage for: {0}. If an old agent container is still running, two programs use the same login and it will be logged out. Clean up now on the computer that runs the hub.", ac_two: "Two workers are running. Keep only one: a login used by two programs is logged out.", ac_deleting_open: "Agents run on their own in this setup. Remove this account's agent and volume yourself; its login is still there", ac_add: "Add accounts", ac_search: "Find by name", ac_none: "No matching accounts.", ac_zero: "No accounts yet. Press Add accounts to begin.",
    ac_ok: "Collecting", ac_wait: "Starting", ac_deleting: "Deleting", ac_deleting_off: "Will be deleted when the collector is back", ac_retry: "The collector stopped and is being restarted", ac_werr: "Collector problem: {0}",
    ac_rename: "Rename", ac_save: "Save", ac_cancel: "Cancel", ac_pause: "Pause", ac_resume: "Resume", ac_del: "Delete", ac_of: "{0}: {1}", ac_name: "Name",
    ac_prov: "Service", ac_names: "Names", ac_names_h: "one per line", ac_ph: "Lab 1\nLab 2", ac_pre: "{0} to add", ac_pre0: "Type names to see which accounts will be added.", ac_dup: "This name exists already", ac_dup2: "Typed twice", ac_long: "Longer than 64 characters", ac_many: "At most 200 accounts can be added at once.", ac_go: "Add {0}", ac_go0: "Add", ac_back: "Back",
    ac_made: "{0} added", ac_made_p: "Each account has to be logged in once before its usage can be shown.", ac_login: "Log in now", ac_later: "Later", ac_nologin: "Logging in from this page is off. Open an account in the list to see how to log in from a terminal.",
    ac_del_h: "Delete {0}?", ac_del_p: "The saved login of this account is removed as well. To use it again, add the account anew and log it in.", ac_keep: "Keep the usage history", ac_keep_d: "It stays in the week in review, marked as deleted.", ac_drop: "Delete the usage history too", ac_drop_d: "This cannot be undone.",
    ac_backup: "Download backup", ac_backup_t: "Saves the account list and the usage history to a file. Logins are not included.", ac_backup_run: "Preparing the backup…", ac_backup_ok: "Backup saved. It has the account list and the usage history, but no logins.", ac_close: "Close",
    ac_e_max: "No more accounts can be added: the hub's limit (AISCOUTER_MAX_ACCOUNTS) is reached.", ac_e_label: "The name contains characters that are not allowed.", ac_e_empty: "Enter a name.", ac_e_gone: "This account has been deleted already.",
  },
};
let lang = store("sw-lang") === "en" ? "en" : "ko";
function t(k, ...a) {
  if (k + "_u" in T.ko && isUser()) k += "_u"; /* words for a user, see text-people.js */
  let s = T[lang] && k in T[lang] ? T[lang][k] : (k in T.ko ? T.ko[k] : k);
  a.forEach((v, i) => { s = s.split("{" + i + "}").join(String(v)); });
  return s;
}
const locale = () => (lang === "ko" ? "ko-KR" : "en-GB");
function fmtAgo(ms) {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 5) return t("just_now");
  if (s < 60) return t("ago", s + t("unit_s"));
  const m = Math.floor(s / 60);
  if (m < 60) return t("ago", m + t("unit_m"));
  const hh = Math.floor(m / 60);
  if (hh < 48) return t("ago", hh + t("unit_h"));
  return t("ago", Math.floor(hh / 24) + t("unit_d"));
}
function clockParts(ms) {
  const d = new Date(ms), n = new Date();
  const time = pad2(d.getHours()) + ":" + pad2(d.getMinutes());
  if (d.toDateString() === n.toDateString()) return { wd: "", time };
  const dayDiff = Math.round((new Date(d.getFullYear(), d.getMonth(), d.getDate()) - new Date(n.getFullYear(), n.getMonth(), n.getDate())) / 864e5);
  const wd = d.toLocaleDateString(locale(), { weekday: "short" });
  if (dayDiff > 0 && dayDiff < 7) return { wd, time };
  return { wd: "", time: (d.getMonth() + 1) + "/" + d.getDate() + " " + time };
}
function fmtCountdown(ms) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const d = Math.floor(s / 86400), hms = pad2(Math.floor((s % 86400) / 3600)) + ":" + pad2(Math.floor((s % 3600) / 60)) + ":" + pad2(s % 60);
  return d >= 1 ? t("cd_days", d) + hms : hms;
}
/* "6일 08:22" / "01:42": the list's reset lines, minutes only */
function fmtCdShort(ms) {
  const s = Math.max(0, Math.floor(ms / 1000)), d = Math.floor(s / 86400), hm = pad2(Math.floor((s % 86400) / 3600)) + ":" + pad2(Math.floor((s % 3600) / 60));
  return d >= 1 ? t("cd_days", d) + hm : hm;
}
/* "오늘 18:20" / "수 20:00" / "12/24 01:00" */
function fmtAt(ms) {
  const d = new Date(ms), n = new Date(), hm2 = pad2(d.getHours()) + ":" + pad2(d.getMinutes());
  if (d.toDateString() === n.toDateString()) return t("l_today", hm2);
  if (ms - Date.now() < 6 * DAY_MS && ms > Date.now() - DAY_MS) return d.toLocaleDateString(locale(), { weekday: "short" }) + " " + hm2;
  return d.getMonth() + 1 + "/" + d.getDate() + " " + hm2;
}
function fmtNum(n, dec) { return Number(n).toLocaleString(locale(), { maximumFractionDigits: dec == null ? 0 : dec, minimumFractionDigits: 0 }); }
function dayLabel(dateStr) {
  const [y, m, d] = dateStr.split("-").map(Number);
  const dt = new Date(y, m - 1, d);
  return { md: m + "/" + d, wd: dt.toLocaleDateString(locale(), { weekday: "short" }), full: dt.toLocaleDateString(locale(), { weekday: "long", month: "short", day: "numeric" }) };
}
/* like t(), but {0} {1} may be DOM nodes */
function tn(k, ...nodes) { return t(k).split(/(\{\d\})/).map(p => { const m = p.match(/^\{(\d)\}$/); return m ? nodes[m[1]] : p; }); }
const fmtClock = ms => { const c = clockParts(ms); return c.wd ? c.wd + " " + c.time : c.time; };
const fmtWhen = ms => (new Date(ms).toDateString() === new Date().toDateString() ? t("l_today", fmtClock(ms)) : fmtClock(ms));
const pct = v => fmtNum(v) + "%";

