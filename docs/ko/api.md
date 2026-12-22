[English](../api.md) | **한국어**

# API

[README](../../README.ko.md) | [설정](configuration.md) | API | [보안](security.md) | [이전과 백업](migration.md) | [자동 사용 표시](auto-inuse.md)

허브는 `/api/v1` 아래에서 JSON API를 제공합니다. 시각은 RFC 3339 UTC입니다. `/`의 화면도 같은 엔드포인트를 씁니다.

## 목차

- [인증](#인증)
- [데이터 엔드포인트](#데이터-엔드포인트)
- [스냅샷 규칙](#스냅샷-규칙)
- [사용량을 세는 방식](#사용량을-세는-방식)
- [계정 관리](#계정-관리)
- [사용자, 공개, 알림](#사용자-공개-알림)
- [자동 사용 표시](#자동-사용-표시)
- [수집기](#수집기)
- [웹 로그인, 브라우저 쪽](#웹-로그인-브라우저-쪽)
- [웹 로그인, 게이트웨이 쪽](#웹-로그인-게이트웨이-쪽)

## 인증

| 엔드포인트 | 인증 방법 |
|---|---|
| `POST /ingest` | `Authorization: Bearer <AISCOUTER_TOKEN>` |
| `DELETE /accounts/{id}` | `Authorization: Bearer <AISCOUTER_ADMIN_TOKEN>` |
| `/accounts`, `/history`, `/stats/week` | 로그인한 사람(세션 쿠키)이나 모니터 링크. 관리자가 끄기 전까지는 보기 비밀번호로 HTTP Basic 인증(사용자 이름은 아무거나)도 가능. 첫 관리자가 생기기 전에는 로그인 비밀번호도 가능. 첫 관리자가 없고 `AISCOUTER_VIEW_PASSWORD`도 설정하지 않았다면 인증 없음 |
| `/` | 보기 비밀번호를 쓰는 동안에는 그 비밀번호. 아니면 인증 없음(화면 파일에는 비밀이 없음). `/signin`, `/setup`, `/invite`, `/reset`, `/monitor`, `/admin`, `/team`, `/help`는 같은 화면을 내려 주며 항상 열려 있음. 무엇을 보여 줄지는 화면이 API에 물어 정함. `/help`는 로그인한 사람의 역할에 맞는 매뉴얼을 보여 주며, 모니터 모드와 모니터 링크에서는 열리지 않음 |
| 계정 관리(`/manage/*`)와 브라우저 쪽 로그인 엔드포인트 | 로그인한 사람. 첫 관리자가 생기기 전에는 로그인 비밀번호나 잠금 해제 토큰. [아래](#계정-관리) 참고 |
| 사용자, 공개, 설정, 알림 | 로그인한 사람. [아래](#사용자-공개-알림) 참고 |
| `/collector/*` | `Authorization: Bearer <AISCOUTER_TOKEN>` |
| 게이트웨이 엔드포인트 | `Authorization: Bearer <AISCOUTER_GATEWAY_TOKEN>`만 허용 |
| `POST /inuse/ping`, `POST /mcp`(`/mcp`는 `/api/v1` 밖) | `Authorization: Bearer <개인 토큰>`만 허용. [아래](#자동-사용-표시) 참고. 개인 토큰으로는 다른 엔드포인트를 쓸 수 없음 |
| `GET /hook/aiscouter-hook.sh`, `GET /hook/aiscouter-hook.ps1`, `GET /mcp`(405로 응답) | 없음(비밀이 없는 정적 스크립트) |
| `GET /healthz` | 없음 |
| `GET /help/img/<이름>` | 없음(데모 데이터로 찍은 매뉴얼 스크린샷) |

## 데이터 엔드포인트

- `POST /ingest`: 스냅샷 본문(최대 64 KB)을 `Authorization: Bearer <token>`과 함께 보냅니다. 등록된 계정만 받습니다. 응답은 204, 401, 403(모르는 계정), 409(계정 id가 다른 업체의 것), 410(삭제한 계정), 422 중 하나입니다. `AISCOUTER_OPEN_INGEST=1`이면 모르는 계정을 새로 추가합니다(계정 수 상한에 도달하면 507).
- `GET /accounts`: 요청한 사람이 볼 수 있는 계정과 마지막으로 성공한 윈도, `enabled`(일시 중지면 false), `last_ok_at`, `stale`, `login_state`(`running`, `syncing`, null)를 돌려줍니다. 지금 내려 준 화면의 빌드 id인 `page_build`도 함께 주며, 화면은 자신의 빌드와 다르면 새로 고침 안내를 띄웁니다. 내보내기 뒤 수집이 멈춰 있는 동안에는 `exported_at`이 있습니다. 한 번도 로그인하지 않은 계정은 `status: "auth_error"`, `last_ok_at: null`입니다. 계정마다 `shared`, `group`(팀 계정이 속한 그룹의 `{id, name}`, 설치 전체의 계정이면 null), `owner`(`{id, name}` 또는 null), `sharing`(주인과 관리자에게만), `mine`, `can_manage`, `via`(사용자에게 보이는 이유. 그룹 이름이며 직접 허용이면 null), `use`(쓰고 있는 사람 또는 null), `can_use`도 있습니다. 로그인한 사람에게는 계정마다 `watched`도 있습니다. 그 사람이 '열리면 알림'을 걸어 둔 계정이면 true입니다. 모니터 링크, 보기 비밀번호, 미리 보기에는 이 필드가 없습니다. 모니터 링크와 (관리자가 생긴 뒤의) 보기 비밀번호에는 `email`과 `error`가 null이고, 보기 비밀번호에는 `use`의 시각도 null입니다. 각 윈도에는 `runs_out_at`이 붙을 수 있습니다. 최근 속도로 계속 쓸 때 한도에 닿는 시각(RFC 3339)입니다. 허브가 `five_hour`는 지난 1시간, `weekly`와 `budget`은 지난 24시간의 기록으로 계산하며, 현재 윈도의 기록이 3개 이상이고 `five_hour`는 30분, 나머지는 24시간 이상 이어져야 합니다. 관리자가 설정 `forecast`를 끄면 이 필드가 없고, 응답 맨 위의 `forecast`가 false입니다. `resets_at` 전에 한도에 닿지 않거나 초기화 시각이 없는 윈도에는 이 필드가 없습니다. 일시 중지했거나 수집이 끊겼거나 상태가 `ok`가 아니거나 한도를 다 쓴 계정에도 없습니다.
- `GET /history?account_id=&kind=&from=&to=&bucket_secs=3600`: 구간별 최대 사용량입니다. 기본은 최근 7일입니다. `bucket_secs`는 60 이상이어야 하고, 구간 수가 2000개를 넘지 않도록 자동으로 키웁니다. 볼 수 없는 계정이면 404입니다.
- `GET /stats/week?offset=0`: 현지 달력 기준 한 주의 일별 사용량, 한도 도달 횟수, 시간대별 히트맵입니다(`-1`은 지난주). 기록을 남기고 삭제한 계정은 데이터가 있는 주에 `removed: true`로 나옵니다.
- `DELETE /accounts/{account_id}`: 스크립트용입니다. 계정을 기록과 함께 삭제하고, 전에 기록을 남기고 삭제한 계정이면 남은 기록을 지웁니다. 응답은 204, 401, 403(관리자 토큰이 설정되지 않음) 중 하나입니다.
- `GET /healthz`: `ok`.
- `GET /`: 화면. `GET /help`: 같은 화면을 도움말로 엽니다. `GET /help/img/<이름>.<ko|en>.webp`: 매뉴얼의 스크린샷입니다. 다른 이름에는 404로 응답합니다.

응답에는 `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`가 붙습니다.

## 스냅샷 규칙

- `instance`는 선택 필드로, 수집기가 속한 감독 프로세스의 id입니다. 없거나 다른 스냅샷도 받지만, 허브는 같은 로그인을 쓰는 프로그램이 또 있다고 경고합니다.
- 허브는 샘플에 자기 시계로 시각을 찍고, 수집기가 보낸 `collected_at`은 무시합니다.
- 값은 유한해야 하고 0~1000 범위여야 합니다. 스냅샷 하나에 윈도는 최대 16개이며, 긴 문자열은 잘립니다.
- 윈도가 하나도 없는 정상(ok) 스냅샷은 저장된 윈도를 그대로 둡니다.
- `reset_credits`는 선택 필드이며 `{"available": n, "expires_at": ["2026-12-26T06:04:31Z", ...]}` 형식입니다. `available`은 0~1000입니다. `expires_at`은 아직 쓸 수 있는 쿠폰의 만료 시각이며, 빠른 순으로 RFC 3339 시각을 최대 20개까지 담고 만료가 없는 쿠폰은 뺍니다. 필드가 없으면 그 업체가 쿠폰 정보를 보고하지 않는다는 뜻입니다. 이 필드가 없는 정상 스냅샷은 저장된 값을 지우고, 실패 스냅샷은 마지막으로 성공한 값을 그대로 둡니다. `GET /accounts`는 저장된 값을 돌려주되 이미 지난 만료 시각은 뺍니다. 보고하는 쪽은 Codex 수집기뿐입니다. Claude는 이런 종류의 클라이언트에는 이 정보를 주지 않으므로 Claude 계정에는 이 필드가 없습니다. 필드를 더하는 방식이라 예전 수집기와 새 허브, 새 수집기와 예전 허브가 서로 그대로 동작합니다. 쿠폰 자체는 보내거나 저장하거나 표시하지 않고 개수와 만료 시각만 다루며, 이 API로 쿠폰을 쓸 수는 없습니다.
- `spend`는 API 키 계정에 쓰는 선택 필드이며 `{"currency": "USD", "day", "week", "month", "total", "period", "limit", "remaining"}` 형식입니다. 통화 코드 세 글자인 `currency`만 필수이고, 금액의 단위는 그 통화입니다. `period`는 `limit`에서 차감되는 금액입니다. 한도가 있는 키는 사용률과 `resets_at`을 담은 `budget` 윈도도 함께 보냅니다. `spend`가 있는 정상 스냅샷은 윈도가 없어도 저장된 윈도를 대체합니다. 이때는 키에 한도가 없다는 뜻입니다.
- 실패는 상태로 도착하며, 허브는 마지막으로 성공한 윈도를 계속 보여 줍니다.

## 사용량을 세는 방식

'사용량'은 연속한 두 샘플의 차이 중 양수인 것을 모두 더한 값입니다. 값이 줄어들면(윈도 초기화) 새 값을 더합니다. 값이 줄지 않았더라도 `resets_at`에서 초기화가 확인되면 마찬가지입니다. 뒤 샘플의 초기화 시각이 앞 샘플의 것보다 120초를 넘게 늦고, 앞 샘플의 초기화 시각이 이미 지났을 때가 그렇습니다.

## 계정 관리

로그인한 사람의 세션 쿠키가 필요합니다. 로그인할 수 있는 관리자가 없는 동안에만 로그인 비밀번호(HTTP Basic)나 잠금 해제 토큰(`X-Aiscouter-Unlock`)도 받습니다. 사용자는 자신이 등록한 계정만 보고 바꾸며, 추가한 계정은 자신의 것이 됩니다. 관리자는 모든 계정을 다루고, 추가한 계정은 `"scope": "own"`이 없으면 팀 계정이 됩니다. 또한 `X-Aiscouter-Request: 1` 헤더가 필요하고, GET이 아닌 요청은 모두 `Content-Type: application/json`이어야 합니다. 웹 로그인을 꺼 두어도 쓸 수 있습니다. 오류는 `{error, code}`입니다. 인증이 없거나 유효하지 않으면 403 `locked`, 로그인 비밀번호가 설정되지 않았으면 403 `not_configured`입니다.

- `GET /manage/accounts`: `{accounts: [{account_id, provider, label, enabled, created_at, deleting, worker: {state, restarts, error} | null}], collector, exported_at, max_accounts, other_senders, two_supervisors, open_ingest}`. `deleting`은 수집기가 아직 마치지 않은 삭제입니다. `worker.state`는 `running`, `backoff`, `stopping`, `error` 중 하나입니다. `collector`는 `online`, `offline`(2분 동안 연락 없음), `unknown`(허브가 막 시작함) 중 하나입니다. `other_senders`는 지금의 감독 프로세스가 아닌 곳에서 최근 70분 안에 스냅샷을 보낸 계정이고, `two_supervisors`는 worker 두 개가 번갈아 보고한다는 뜻입니다.
  `?scope=own`은 요청한 사람의 계정만 주고 `max_accounts`는 한 사람의 한도입니다. `?scope=shared`는 팀 계정만 줍니다. `?scope=group&group=<id>`는 그 그룹의 팀 계정을 주고 `max_accounts`는 그룹의 한도입니다(그룹 관리자와 관리자만, 아니면 403). 계정마다 `group_id`가 있습니다. 한 사람의 계정에는 `sharing`(`{all, groups: [{id, name}]}`)이 있고, `share_options`는 요청한 사람이 고를 수 있는 범위입니다.
- `POST /manage/accounts` `{provider, label}`: 201과 새 계정. id는 자동으로 만듭니다. provider는 `claude`, `codex`, `openrouter`, `litellm`, `mock`입니다. 설정에 LiteLLM 주소가 없으면 `litellm` 계정은 409 `no_litellm_url`입니다.
- `POST /manage/accounts/bulk` `{accounts: [{provider, label}, ...]}`: 1~200개를 모두 추가하거나 하나도 추가하지 않습니다. 201 `{created: [...]}`이며, 잘못된 항목이 있으면 오류에 그 `index`가 담깁니다.
- `PATCH /manage/accounts/{id}` `{label}`, `{enabled}` 중 하나 이상: 200과 계정.
- `POST /manage/accounts/{id}/delete` `{keep_history}`: 204.
- 추가할 때 `scope`를 정할 수 있습니다. `own`(사용자의 기본값이자 유일한 값), `shared`(관리자의 기본값, 사용자는 403 `not_allowed`), 또는 `group: id`와 함께 `group`(그 그룹의 관리자와 관리자만. 아니면 403 `not_allowed`, 한도를 넘으면 409 `group_limit`)입니다. 그룹 계정의 id는 사람의 계정처럼 무작위입니다. 여러 개를 추가할 때는 둘 다 `accounts` 옆에 적습니다.
- `POST /manage/accounts/{id}/owner` `{owner: person_id | null, group?: id}`(관리자): 그 사람의 계정으로, `null`이면 설치 전체의 팀 계정으로, `group`을 함께 주면 그 그룹의 팀 계정으로 바꿉니다. 설치 전체와 그룹 사이에서 옮기면 허용, 사용 중 표시, 기록은 그대로입니다. 200과 계정. 409 `login_active`, `receiver_suspended`, `receiver_limit`(한도에 닿은 그룹 포함), 404 `unknown_account`, `unknown_person`, `unknown_group`.
- `POST /manage/accounts/{id}/share` `{all, groups: [id]}`: 자기 계정을 볼 수 있는 사람. 200 `{sharing}`. 관리자는 다른 사람의 공개 범위를 줄일 수만 있습니다(403 `not_allowed`). 403 `share_all_off`, 404 `unknown_group`.
- 관리자는 계정을 추가할 때 `groups: [id]`로 새 팀 계정을 볼 그룹을 함께 정할 수 있습니다(여러 개를 추가할 때는 `accounts` 옆에 적음).
- `POST /manage/resume`(관리자. 로그인 비밀번호로는 관리자가 없을 때만): 내보내기 뒤 이 컴퓨터에서 다시 수집합니다. 204.
- `GET /manage/backup`(권한은 위와 같음): 비밀 정보를 뺀 전체를 파일로 줍니다. [백업](migration.md#백업) 참고.

코드: `empty_label`, `label_too_long`(64자 초과), `invalid_label`, `invalid_provider`, `invalid_count`, `invalid_body`(이상 422), `unknown_account`(404), `forbidden`(403, 볼 수는 있지만 바꿀 수 없는 계정), `own_limit`(409, 한 사람의 계정 수 한도. 끝나지 않은 삭제도 포함), `group_limit`(409, 한 그룹의 같은 한도), `too_many_creations`(429), `too_many_accounts`(507).

## 사용자, 공개, 알림

GET이 아닌 모든 요청에는 `X-Aiscouter-Request: 1`(또는 `2`)과 `Content-Type: application/json`이 필요합니다. 여기 있는 GET도 `GET /me`를 빼고는 이 헤더가 필요합니다. 값 `2`는 로그인 화면이 있는 페이지용입니다. 이때 401에는 `WWW-Authenticate` 헤더가 없어서 브라우저의 비밀번호 창이 뜨지 않습니다. 오류는 `{error, code}`입니다. 로그인하지 않았으면 401 `signed_out`, 권한이 없으면 403 `forbidden`입니다. 인증서를 설정한 허브에 HTTP로 요청하면 403 `use_https`입니다. 쿠키는 `aiscouter_session`과 `aiscouter_device`이며 HTTPS에서는 앞에 `__Host-`가 붙습니다.

| 엔드포인트 | 누가 | 내용 |
|---|---|---|
| `GET /me` | 누구나 | 요청한 사람, 첫 설정이 필요한지, 한도, 읽지 않은 알림 수, `manages`(`[{id, name}]`, 사용자가 관리하는 그룹), `board_session`(이 세션이 `board: true`로 시작했는지) |
| `POST /setup` `{login_password, email, name, password, keep_view_password}` | 로그인할 수 있는 관리자가 없는 동안 누구나 | 첫 관리자. 201, 403 `bad_password`, 409 `setup_done` |
| `POST /signin` `{email, password, board?}`, `POST /signout` | 누구나 | 401 `bad_credentials`, 403 `suspended`, 429. `board: true`(모니터 링크에서 로그인)이면 짧은 세션을 만듦. 8시간이 지나거나, GET이 아닌 마지막 요청 뒤 30분이 지나면 끝남 |
| `POST /invite/open` `{token}`, `POST /invite/accept` `{token, name, password}` | 링크를 가진 사람 | 410 `link_gone`과 `by` |
| `POST /reset/open` `{token}`, `POST /reset/accept` `{token, password}` | 링크를 가진 사람 | 410 `link_gone`과 `by` |
| `PATCH /me` `{name, mail_copies, http_hint_seen}`, `POST /me/password` `{old, new}` | 로그인한 사람 | 자신의 정보 |
| `GET /me/sessions`, `POST /me/sessions/{id}/end` | 로그인한 사람 | 자신의 세션(짧은 세션은 `board`로 표시) |
| `GET /me/tokens`, `POST /me/tokens {name, password}`, `POST /me/tokens/{id}/delete` | 로그인한 사람 | 자신의 개인 토큰(최대 5개): `{tokens: [{id, name, created_at, used_at, ping_at, ping_client}], max}`. 만들 때 비밀번호를 다시 받으며(틀리면 403 `bad_password`), 벽걸이 모니터 세션에서는 거절함(403 `board_session`). 201 `{token, secret}`으로 응답하며, secret은 이 응답에만 있음. 목록에는 `hook_sha256: {sh, ps1}`와 `board`도 있음. 비밀번호를 바꾸면 토큰이 모두 폐기됨 |
| `GET /people/{id}/tokens`, `POST /people/{id}/tokens/{tid}/delete` | 관리자 | 다른 사람의 개인 토큰(비밀 값 없음) |
| `GET /me/notices?before=&limit=`, `POST /me/notices/read` `{up_to}` | 로그인한 사람 | 알림 목록 |
| `POST /use/start`, `/use/extend`, `/use/stop` `{kind, id, person_id?}` | 팀 계정이나 공개된 사용자 계정을 볼 수 있는 로그인한 사람 | '사용 중' 표시. `person_id`는 관리자, 계정 주인, 계정이 속한 그룹의 관리자가 다른 사람의 표시를 끌 때 |
| `GET /watches`, `PUT /watches/{account_id}`, `DELETE /watches/{account_id}` | 그 계정을 볼 수 있는 로그인한 사람 | '열리면 알림'. 아래 설명 참고 |
| `GET /people`, `GET /people/{id}`, `PATCH /people/{id}` `{role}` | 관리자 | 409 `self`, `last_admin`. 사람마다 관리하는 그룹의 id인 `manages`가 있음 |
| `POST /people/{id}/suspend`, `/resume`, `/delete` `{keep_history}`, `/reset-link` `{send_mail}` | 관리자 | |
| `POST /invites` `{email, role, groups, send_mail}`, `POST /invites/{id}/renew` `{send_mail}`, `/delete` | 관리자 | 링크는 이 응답에만 있음 |
| `GET /groups`, `POST /groups` `{name}`, `PATCH /groups/{id}` `{name}`, `POST /groups/{id}/delete` | 관리자 | 그룹마다 `managers`와 `accounts`(그룹 계정)가 있음. 그룹 계정이 남아 있으면 삭제는 409 `group_has_accounts` |
| `POST /groups/{id}/people` `{person_id, member}`, `POST /groups/{id}/items` `{kind, id, member}` | 관리자 | 그룹을 나가면 그룹 관리도 끝남 |
| `POST /groups/{id}/managers` `{person_id, manager}` | 관리자 | 그룹 사람을 그룹 관리자로 정하거나 해제. 409 `not_member`, `is_admin`. 계정은 그룹에 남음 |
| `GET /team` | 로그인한 사람 | 요청한 사람이 관리하는 그룹(관리자는 전체) |
| `GET /team/{id}` | 그 그룹의 관리자, 관리자 | 그룹 사람(`manager` 포함, `email`과 `last_seen_at`은 관리자에게만), 후보(`in`: 요청한 사람의 그룹 중 이미 들어 있는 그룹), 이 그룹에 넣는 초대(`groups`/`group_names`에는 요청한 사람의 그룹만, `all_mine`이 참이어야 새 링크를 만들 수 있고, 취소하면 요청한 사람의 그룹만 빠짐), `candidates`(그룹 밖의 사람, `{id, name}`만), 그룹으로 보낸 열린 초대, 쓸 수 있는 채널, `accounts`, `counted`, `limit` |
| `POST /team/{id}/people` `{person_id, member}` | 위와 같음 | 이미 가입한 사람을 넣거나 그룹 사람을 뺌. 그룹 관리자는 다른 그룹 관리자를 빼거나 관리자를 넣을 수 없음(403 `not_allowed`). 그룹 관리자는 한 시간에 30번까지 바꿀 수 있음(429 `too_many_changes`) |
| `POST /team/invites` `{email, groups, role?, send_mail}` | 그룹 관리자, 관리자 | 여러 그룹에 한꺼번에 넣는 초대. `groups`의 모든 id가 요청한 사람이 관리하는 그룹이어야 하며, 하나라도 아니면 요청 전체를 거부함(403). 비어 있으면 422 `no_groups`. 언제나 사용자로 가입. 응답의 `invite.group_names`에 그룹 이름이 있음. 수락할 때 초대를 만든 사람(또는 마지막으로 새 링크를 만든 사람)이 더 이상 관리하지 않는 그룹은 빠지고, 남은 그룹이 없으면 410 `invite_groups_gone`(`POST /invite/open`도 같음) |
| `POST /team/people` `{person_id, groups}` | 위와 같음 | 이미 가입한 사람을 자기 그룹 여러 개에 넣음. 그룹마다 한 번씩 한 시간 30번 한도에 들어감 |
| `POST /team/{id}/invites` `{email, role?, send_mail}`, `POST /team/{id}/invites/{inv}/renew` `{send_mail}`, `/delete` | 위와 같음 | 이 그룹에만 넣는 초대. 언제나 사용자로 가입(`role`이 `user`가 아니면 403 `not_allowed`). 링크는 이 응답에만 있음. 그룹 관리자가 이미 등록되었거나 이미 초대한 주소로 보내면 두 경우 모두 409 `invite_refused`로 같게 답함. 그룹 관리자는 한 시간에 초대를 10개까지 만들 수 있음(429 `too_many_changes`) |
| `GET`, `PUT /team/{id}/notices`, `PUT /team/{id}/notices/accounts/{acct}` | 위와 같음 | 그룹 계정의 알림. 받는 곳은 그룹 사람(모두는 `groups: [id]`, 몇 명은 `people`)과 관리자가 이 그룹에 허용한 채널. `admins: true`나 다른 그룹은 403 `not_allowed` |
| `GET /team/{id}/audit?before=&limit=` | 위와 같음 | 변경 기록 가운데 그룹에 관한 항목 |
| `POST /grants` `{person_id, kind, id, allowed}` | 관리자 | 한 사람에게 직접 허용 |
| `GET /shared`, `PATCH /shared/use` `{kind, id, enabled, times}` | 관리자 | 팀 계정과 볼 수 있는 사람. `removed`는 기록을 남기고 삭제한 계정과 아직 그 기록을 볼 수 있는 사람. 계정별 '사용 중' 설정 |
| `GET /monitors`, `POST /monitors` `{name, scope, groups}`, `POST /monitors/{id}/renew`, `/delete` | 관리자 | `scope`는 `all` 또는 `groups` |
| `GET /audit?kind=&before=&limit=` | 관리자 | `kind`: `signin`, `perm`, `acct`, `system` |
| `GET /report?weeks=4\|8\|12&format=csv&lang=ko\|en` | 관리자 | 최근 끝난 주(월요일부터 일요일까지, 설정한 시간대 기준) 동안 구독을 얼마나 썼는지. `weeks`는 요청한 `weeks_asked` 가운데 기록이 있는 주의 수. 계정마다 `average_peak`(주마다 가장 높았던 주간 사용률의 평균, 퍼센트), `highest` `{used, week}`, `limit_hits`(5시간 한도 도달 횟수), 기록이 있는 주의 수 `weeks`, `class`(40 미만 `room`, 90 이상이거나 한도에 닿으면 `short`, 그 사이 `fit`, 2주 미만 `hold`), `price`, `unused`(요금에 쓰지 않은 비율을 곱한 참고값)가 있고, 없으면 null. `groups`와 `total`에는 `accounts`, `average_peak`와 통화마다 따로 더한 `prices`, `unused`가 있음. 여러 그룹이 보는 계정은 그룹마다 들어가고 `total`에는 한 번만 들어감. 쓴 만큼 내는 계정은 `metered`에만 있고, 마지막으로 보고한 `spend`가 함께 옴. `format=csv`는 같은 내용을 파일로 주며, 스프레드시트가 수식으로 실행할 글자는 텍스트로 바꿈. 422 `invalid_weeks` |
| `GET /team/{id}/report` | 그 그룹의 관리자, 관리자 | 그룹이 보는 계정(그룹 계정과 그룹에 허용한 팀 계정)에 대한 같은 리포트 |
| `PUT /report/prices/{account_id}` `{price: {amount, currency} \| null}` | 관리자 | 계정의 월 요금. null이면 지움. 422 `invalid_price` |
| `GET /settings`, `PATCH /settings`, `POST /settings/smtp/test` | 관리자 | `forecast`: 소진 예상 시각을 보일지(기본 true). `litellm_url`: LiteLLM 주소(`http(s)://host[:port][/path]`) 또는 null. 잘못된 주소는 422 `invalid_service_url`. `share_with_all`: 자기 계정을 전체에 공개하는 것을 허용. false면 지금 그렇게 공개된 것도 끝남. `use_times` `{auto_off_min, extend_min, max_min}`: 사용 중 표시의 시간(분). 각각 10~1440이고 `max_min`이 null이면 제한 없음(기본 180, 180, 720). 범위를 벗어나면 422 `time_out_of_range`, 앞의 두 값이 `max_min`보다 길면 422 `time_over_max`이며 `field`가 함께 옴. `own_account_limit`(0~500, 기본 10). `audit_days`(7~3650, 기본 365. 벗어나면 422 `invalid_days`). `group_account_limit`(0~1000, 기본 50). 한도가 범위를 벗어나면 422 `invalid_limit`. `auto_inuse_minutes`(5~240, 기본 30): 마지막 보고 뒤 자동 사용 중 표시가 유지되는 시간. `auto_inuse_max_hours`(1~24, 기본 12): 직접 무언가를 하지 않을 때 자동 표시 한 번이 이어지는 최대 시간 |
| `GET /settings/ranges`, `PUT /settings/ranges` `{ranges: [{range, note}]}` | 관리자 | 접근 가능 대역. 아래 참고 |
| `GET`, `PUT /notices/shared`, `PUT /notices/shared/accounts/{id}`, `/notices/shared/channels...` | 관리자 | 설치 전체 팀 계정의 알림. 설치 전체의 채널마다 그 채널을 쓸 수 있는 그룹인 `groups`가 있음(`PATCH /notices/shared/channels/{id}` `{groups}`) |
| `GET`, `PUT /notices/own`, `PUT /notices/own/accounts/{id}`, `/notices/own/channels...` | 로그인한 사람 | 직접 등록한 계정의 알림 |

추가 헤더:

- `X-Aiscouter-Monitor: <token>`: 모니터 링크에서 온 요청입니다. `/accounts`, `/history`, `/stats/week`만 읽을 수 있습니다. 해제된 링크는 401 `monitor_gone`을 받습니다.
- `X-Aiscouter-View-As: <사용자 id>`: 관리자가 조회 엔드포인트를 그 사람에게 보이는 대로 봅니다. 나머지는 모두 403 `read_only`입니다.

'사용 중' 표시의 대상은 `kind`와 `id`로 가리킵니다. 지금 있는 종류는 `account`뿐입니다.

'열리면 알림'은 로그인한 사람이 자신이 볼 수 있는 소진된 계정에 걸어 두는 알림입니다. 계정을 다시 쓸 수 있게 되면 한 번 알려 줍니다. `GET /watches`는 요청한 사람의 알림만 `{watches: [{account_id, created_at, waits_for}]}`로 돌려줍니다. `waits_for`는 계정이 기다리는 초기화 시각(유닉스 초)입니다. 100% 이상인 5시간·주간 윈도 가운데 가장 늦은 초기화 시각이며, 초기화 시각을 모르면 요청한 시각입니다. `PUT /watches/{account_id}`는 이 항목 하나를 200으로 돌려주고, 같은 요청을 다시 보내도 바뀌는 것은 없습니다. 오류는 다음과 같습니다. 볼 수 없는 계정은 403 `forbidden`입니다(없는 계정도 같은 답). 기다리는 중이 아닌 계정(지금 쓸 수 있거나, 일시 중지되었거나, 문제가 있는 계정)은 409 `not_waiting`입니다. 20개를 넘기면 429 `too_many`입니다. `DELETE`는 알림이 없었어도 204로 답합니다. 두 변경 요청에는 다른 변경 요청과 같은 헤더(`X-Aiscouter-Request`, `Content-Type: application/json`)가 필요하며, 한 사람당 한 시간에 120번까지만 받습니다(넘으면 429 `too_many_requests`). 알림 라운드는 `waits_for` 이후에 성공한 수집 결과에서 100% 이상인 5시간·주간 윈도가 하나도 없으면 알림을 보냅니다. 그 사람의 알림 목록에 `event: "watch_open"`과 줄 하나 `{account_id, name, provider}`가 들어가고, 메일 서버가 설정되어 있고 그 사람이 메일 사본을 받기로 했으면 메일도 갑니다. 채널로는 보내지 않습니다. 보낸 뒤에는 알림을 지웁니다. 그 사람이 정지되거나 삭제될 때, 계정이 삭제될 때, 그 사람이 더는 계정을 볼 수 없을 때는 알리지 않고 지웁니다.

알림 설정(`PUT /notices/...`)은 `{action: {on, after_min, daily_reminder, login, stopped, vendor, worker, to}, usage: {on, windows: {weekly, five_hour, model_weekly}, reset, to}, quiet: {on, from, to}}`입니다. 윈도 하나는 `{on, threshold, repeat, every}`이며, `threshold`는 50~100, `repeat`는 `every_1`, `once`, `every_n`(이때 `every`는 2~50) 중 하나입니다. `to`는 `{channels, admins, people, groups, in_app, mail}`입니다. 빠진 필드에는 기본값이 들어갑니다.

설정의 `icon_base`는 Google Chat이 아이콘을 가져갈 폴더입니다. `null`이면 `icon_base_default`, `""`이면 아이콘 없음, 그 밖에는 `https` 주소입니다(422 `invalid_icon_base`). 채널은 `POST .../channels` `{kind, name, url, allow_private?}`로 추가합니다. `kind`는 `google_chat`, `slack`, `teams`, `generic` 중 하나입니다(`generic`과 `allow_private`는 설치 전체의 채널에만). 주소는 해당 서비스의 `https` 주소여야 하며, 아니면 422로 응답합니다.

| `kind` | 주소 | 코드 |
|---|---|---|
| `google_chat` | `key`와 `token`이 있는 `https://chat.googleapis.com/v1/spaces/...` | `invalid_chat_url` |
| `slack` | `https://hooks.slack.com/services/T.../B.../...`(또는 `hooks.slack-gov.com`) | `invalid_slack_url` |
| `teams` | Teams의 Workflows 앱에서 만든 주소. `api.powerplatform.com`, `logic.azure.com`이나 국가별 클라우드의 호스트이고 `sig`가 있음 | `invalid_teams_url` |

Slack에는 Block Kit 블록과 대체 글 `text`를, Teams에는 Adaptive Card가 든 메시지를 보냅니다. 주소는 다시 돌려주지 않으며 `url_hint`에는 호스트만 있습니다. 스페이스가 카드를 거절해 텍스트로 보내는 Google Chat 채널에는 `plain_text: true`가 있습니다.

`GET /settings/ranges`는 `{ranges, own_address, told_apart, reason, front_configured, direct: {count, last_at} | null, seen: [{address, last_at, browsers, shared}], refused: {since, total, last: [{address, count, last_at}]}}`로 답합니다. `told_apart`는 `yes`(`reason`은 `front`, `native`, `seen`), `no`(`gateway`, `one_address`), `unknown`(`one_browser`) 중 하나입니다. `direct`는 설정해 둔 `aiscouter-front`를 거치지 않고 받아들여진 최근 하루의 요청입니다. `PUT`은 목록 전체를 바꾸고 같은 내용으로 답합니다. 빈 목록은 모두 허용입니다. 오류는 422 `invalid_ranges`와 `lines: [{index, code}]`(`invalid_range`, `invalid_prefix`, `invalid_note`, `duplicate`, `too_many`), 409 `own_address_outside`와 `address`, 409 `addresses_unclear`입니다. 허용하지 않은 주소에는 모든 경로가 403 `address_refused`로 답합니다.

일반 웹훅은 `{source: "aiscouter", event, at, title, text, url, thread, accounts: [{account_id, name, provider, cause | window, model, used_percent, resets_at}]}`를 받습니다. `event`는 `problem`, `reminder`, `recovered`, `usage`, `usage_summary`, `usage_present`, `test` 중 하나입니다. 사용량 항목에 `used_percent`가 없으면 초기화되었다는 뜻입니다. 같은 문제에 관한 메시지는 `thread`가 같습니다.

## 자동 사용 표시

각자 컴퓨터가 Claude Code나 Codex가 쓰는 계정을 알립니다. [자동 사용 표시](auto-inuse.md)를 참고하세요. 두 엔드포인트는 개인 토큰(`Authorization: Bearer asc_<16진수 64자>`)만 받으며, 허용 주소 범위가 적용됩니다.

`POST /api/v1/inuse/ping` `{provider: "claude"|"codex", email?, account_id?, org?, end?, client?: "claude-code"|"codex"}`는 항상 204로 응답하고, 계정이 있는지 알려 주지 않습니다. 허브는 그 업체의 살아 있는 계정을 찾습니다. Claude는 주소로 찾고, 같은 주소의 계정이 여럿이면 `org`(조직 uuid)로 가립니다. Codex는 ChatGPT `account_id`나 주소로 찾습니다. 그 사람이 볼 수 있고 표시할 수 있는 계정이면 자동 표시를 켜고, 마지막 보고 뒤 `auto_inuse_minutes`(설정, 기본 30, 5~240) 동안 유지합니다. `end: true`는 자동 표시만 지웁니다. 직접 켠 표시는 줄이거나 바꾸지 않습니다. 자동 표시 한 번은 `auto_inuse_max_hours`가 지나면 끝나고, 그 뒤에는 보고가 `auto_inuse_minutes` 동안 멈추거나 직접 표시를 켤 때까지 보고를 무시합니다. 토큰마다 한 시간에 120번까지 받습니다(넘으면 429).

`POST /mcp`는 MCP Streamable HTTP 방식의 JSON-RPC 2.0이며, 세션이나 SSE 없이 일반 JSON으로 응답합니다. `GET /mcp`는 405입니다. 메서드: `initialize`(프로토콜 버전 2025-06-18, 2025-03-26, 2024-11-05), `notifications/initialized`, `ping`, `tools/list`, `tools/call`. 도구: `accounts {provider?, usable_only?}`, `use_account {account, minutes?}`, `stop_using {account}`. 결과에는 `content` 텍스트와 `structuredContent`가 있고, 거절은 `isError: true`입니다. 알림은 202, 배치는 -32600, 잘못된 JSON은 -32700으로 응답합니다. 토큰마다 한 시간에 240번까지 받습니다.

## 수집기

`AISCOUTER_TOKEN` 베어러 토큰을 씁니다. worker의 감독 프로세스가 사용합니다.

- `GET /collector/desired?rev=<revision>&wait=<초>`: `rev`와 달라지는 즉시 `{revision, paused, accounts: [{account_id, provider, enabled}], delete: [account_id], import_id}`로 답하고, 달라지지 않으면 최대 30초 뒤 204로 답합니다. `paused`는 null, `exported`, `open_ingest` 중 하나이며, null이 아니면 수집기를 실행하면 안 됩니다. `delete`에는 진행 중인 로그인이 없는 삭제 대상이 삭제를 보고할 때까지 담깁니다. 한 번에 200개까지이며 나머지는 이어서 나옵니다. `import_id`는 마지막으로 반영된 가져오기의 id이며, worker가 중단된 가져오기를 복구할 때 씁니다.
- `POST /collector/report` `{revision, workers: [{account_id, state, restarts, error}], deleted: [account_id], instance, undone_import, part, parts}`: 204. 200개를 넘으면 여러 요청으로 나눠 보내며, `part`는 0부터, `parts`는 전체 개수입니다. `instance`는 감독 프로세스의 임의 id입니다. 바뀔 때마다, 그리고 20초마다 보냅니다.

## 웹 로그인, 브라우저 쪽

이 엔드포인트들은 로그인한 사람의 세션 쿠키가 필요합니다. 로그인할 수 있는 관리자가 없는 동안에만 로그인 비밀번호(HTTP Basic)나 `X-Aiscouter-Unlock: <token>` 헤더도 받습니다. 누구든 자기 계정의 로그인에만, 관리자는 팀 계정의 로그인에도 닿을 수 있습니다. 다른 사람의 계정의 세션은 없는 것으로 답하고(404), 관리자가 그 로그인을 시작하면 403 `forbidden`입니다. `GET /login/config`만 보기 비밀번호도 받습니다. 모든 요청에 `X-Aiscouter-Request: 1` 헤더가 필요하고, POST 본문은 `Content-Type: application/json`이어야 합니다. 그렇지 않으면 403이며, 비밀번호나 토큰이 없거나 틀렸거나 만료되었을 때는 `"code": "locked"`가 함께 옵니다.

- `POST /login/unlock` `{password}`(로그인할 수 있는 관리자가 없는 동안에만 있고, 그 밖에는 `/login/lock`과 함께 404): 200 `{token, expires_in_secs}`. 비밀번호가 틀리면 403 `bad_password`이고, 실패 횟수 제한에 포함됩니다.
- `POST /login/lock`: 제시한 토큰을 무효로 만듭니다. 204.
- `GET /login/config`: `{enabled, can_login, manage_enabled, can_manage, reason?, gateway_online, max_sessions, unlock_secs, unlock_secs_left}`. `gateway_online`은 게이트웨이가 60초 안에 폴링했다는 뜻입니다. `can_login`은 이 요청이 로그인 비밀번호나 유효한 토큰을 담고 있다는 뜻입니다. 유효한 토큰이 없으면 `unlock_secs_left`는 null입니다. 설정을 읽는 것은 토큰의 유효 시간을 늘리지 않으며, 세션 목록과 계정 목록 읽기를 제외한 다른 로그인·관리 요청은 늘립니다. LiteLLM 주소가 설정되어 있으면 `litellm`이 `"https"` 또는 `"http"`이고, 없으면 이 필드도 없습니다.
- `POST /login/start` `{account_id}`: 201 `{session_id}`. 없는 계정은 404, LiteLLM 주소가 없으면 409 `no_litellm_url`, 로그인을 내보낸 상태면 409 `exported`, 이미 진행 중이면 409 `account_busy`(그 계정의 활성 세션 `{account_id, session_id}`가 함께 옴), 사용자가 이미 다른 계정을 로그인하는 중이면 409 `own_login_active`(그 세션의 `{account_id, session_id}`가 함께 옴), 동시 한도를 넘으면 409 `too_many_sessions`(`{max_sessions}`가 함께 옴. 한 자리는 관리자 몫), `mock` 계정은 422, 게이트웨이가 꺼져 있으면 503입니다.
- `GET /login/sessions`: 진행 중이거나 막 끝난 세션의 `{sessions: [{session_id, account_id, provider, state, started_at}]}`. 출력은 담기지 않습니다.
- `GET /login/sessions/{sid}?after=<seq>&state=<last seen>`: `{state, account_id, provider, started_at, chunks: [{seq, text}], message?}`. `state`는 `queued`, `running`, `succeeded`, `failed`, `cancelled`, `expired` 중 하나입니다. 새 내용이 없으면 최대 20초까지 기다린 뒤 답합니다.
- `POST /login/sessions/{sid}/input` `{line}`: 4096자 이하이고 제어 문자는 안 됩니다(끝의 줄바꿈은 지웁니다). 204이며, 세션이 `running`이 아니면 409입니다.
- `POST /login/sessions/{sid}/cancel`: 204.

한도: 세션은 시작 20분 뒤에 만료되고, 끝난 세션은 10분 뒤에 지워집니다. 동시에 진행하는 세션은 `AISCOUTER_LOGIN_MAX_SESSIONS`개까지이며 계정당 하나입니다. 세션마다 출력은 최대 256 KB까지 보관하고, 넘치면 오래된 출력을 지우며 표시를 남깁니다.

## 웹 로그인, 게이트웨이 쪽

`AISCOUTER_GATEWAY_TOKEN` 베어러 토큰만 받습니다. 수집용 토큰은 401을 받고, 게이트웨이 토큰이 설정되지 않았으면 모든 요청이 403입니다. 본문은 64 KB까지입니다.

- `GET /gateway/next?wait=&free=&live=<sid,sid,...>`: 작업 하나 또는 204. `live`는 게이트웨이가 아직 실행 중인 세션이고, `free`는 비어 있는 작업 슬롯 수입니다(0이면 보고만 합니다). `live`가 없으면 허브는 세션 하나만 처리하는 옛 게이트웨이로 봅니다.
- `POST /gateway/sessions/{sid}/output` `{seq, text}`.
- `GET /gateway/sessions/{sid}/input?wait=`: `{lines, cancel}`.
- `POST /gateway/sessions/{sid}/finish` `{ok, exit_code, message}`.
