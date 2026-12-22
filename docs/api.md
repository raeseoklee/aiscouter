**English** | [한국어](ko/api.md)

# API

[README](../README.md) | [Configuration](configuration.md) | API | [Security](security.md) | [Migration](migration.md) | [Automatic in-use](auto-inuse.md)

The hub serves a JSON API under `/api/v1`. Timestamps are RFC 3339 UTC. The dashboard at `/` uses the same endpoints.

## Contents

- [Authentication](#authentication)
- [Data endpoints](#data-endpoints)
- [Snapshot rules](#snapshot-rules)
- [How consumption is counted](#how-consumption-is-counted)
- [Account management](#account-management)
- [People, visibility and notices](#people-visibility-and-notices)
- [Automatic in-use](#automatic-in-use)
- [Collector](#collector)
- [Web login, browser side](#web-login-browser-side)
- [Web login, gateway side](#web-login-gateway-side)

## Authentication

| Endpoint group | Credential |
|---|---|
| `POST /ingest` | `Authorization: Bearer <AISCOUTER_TOKEN>` |
| `DELETE /accounts/{id}` | `Authorization: Bearer <AISCOUTER_ADMIN_TOKEN>` |
| `/accounts`, `/history`, `/stats/week` | A signed-in person (session cookie), a monitor link, or, until an admin switches it off, HTTP Basic (any username) with the view password. Before the first admin exists also the login password. Before the first admin exists and without `AISCOUTER_VIEW_PASSWORD` they are open. |
| `/` | The view password, as long as it is in use; else open (the page itself has nothing secret). `/signin`, `/setup`, `/invite`, `/reset`, `/monitor`, `/admin`, `/team` and `/help` serve the same page and are always open; the page asks the API what to show. `/help` shows the manual for the signed-in person's role and is not offered in monitor mode or on a monitor link. |
| Account management (`/manage/*`) and browser-side login endpoints | A signed-in person; before the first admin exists the login password or an unlock token, see [below](#account-management) |
| People, visibility, settings, notices | A signed-in person, see [below](#people-visibility-and-notices) |
| `/collector/*` | `Authorization: Bearer <AISCOUTER_TOKEN>` |
| Gateway endpoints | `Authorization: Bearer <AISCOUTER_GATEWAY_TOKEN>` only |
| `POST /inuse/ping`, and `POST /mcp` (not under `/api/v1`) | `Authorization: Bearer <personal token>` only; see [below](#automatic-in-use). A personal token opens no other endpoint. |
| `GET /hook/aiscouter-hook.sh`, `GET /hook/aiscouter-hook.ps1`, `GET /mcp` (answers 405) | none (static scripts without secrets) |
| `GET /healthz` | none |
| `GET /help/img/<name>` | none (screenshots of the manual, made from demo data) |

## Data endpoints

- `POST /ingest`: snapshot body (at most 64 KB) with `Authorization: Bearer <token>`. Only accounts of the registry are accepted. Answers 204, 401, 403 (unknown account), 409 (the account id belongs to another provider), 410 (the account was deleted) or 422. With `AISCOUTER_OPEN_INGEST=1` an unknown account is added instead (507 when the account cap is reached).
- `GET /accounts`: all accounts the requester may see, with their last good windows, `enabled` (false while paused), `last_ok_at`, `stale` and `login_state` (`running`, `syncing` or null). It also returns `page_build`, the build id of the served page; the page shows a reload banner when it differs from its own. `exported_at` is present while collection is paused after an export. An account that was never logged in has `status: "auth_error"` and `last_ok_at: null`. Each account also has `shared`, `group` (`{id, name}` of the group a team account belongs to, or null for one of the whole installation), `owner` (`{id, name}` or null), `sharing` (for the owner and admins), `mine`, `can_manage`, `via` (why a user sees it: names of groups, null for a direct grant), `use` (who is using it, or null) and `can_use`. For a signed-in person each account also has `watched` (true when that person asked to be told when it opens); it is absent for monitor links, the view password and previews. For a monitor link and, once there is an admin, for the view password `email` and `error` are null; for the latter also the times in `use`. Each window has an optional `runs_out_at`: the time (RFC 3339) at which the limit is reached if use goes on at its recent pace. The hub works it out for the kinds `five_hour` (from the last hour) and `weekly` and `budget` (from the last 24 hours), from at least three samples of the current window that span 30 minutes for `five_hour` and 24 hours for the others. An admin can switch it off (setting `forecast`): the field is then absent and `forecast` at the top of the answer is false. The field is absent when the limit is not reached before `resets_at`, when a window has no reset time, and for accounts that are paused, stale, not `ok` or used up.
- `GET /history?account_id=&kind=&from=&to=&bucket_secs=3600`: maximum usage per bucket, by default for the last 7 days. `bucket_secs` must be at least 60 and is raised so that the range yields at most 2000 buckets. 404 for an account the requester may not see.
- `GET /stats/week?offset=0`: per-day consumption, limit hits and an hourly heatmap for a local calendar week (`-1` is last week). Deleted accounts whose history was kept appear in weeks they have data for, with `removed: true`.
- `DELETE /accounts/{account_id}`: deletes an account with its history, for scripts. Also removes the kept history of an account deleted earlier. Answers 204, 401 or 403 (admin token not configured).
- `GET /healthz`: `ok`.
- `GET /`: the dashboard. `GET /help`: the same page, opened at the manual. `GET /help/img/<name>.<ko|en>.webp`: a screenshot of the manual (404 for any other name).

Responses carry `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`, `X-Frame-Options: DENY` and `Referrer-Policy: no-referrer`.

## Snapshot rules

- `instance` is optional: the id of the supervisor the collector belongs to. A snapshot without it, or with another one, is accepted, but the hub warns about a second user of the login.
- The hub stamps samples with its own clock and ignores the collector's `collected_at`.
- Values must be finite and within 0 to 1000. At most 16 windows are accepted per snapshot. Long strings are truncated.
- An ok snapshot with no windows keeps the stored ones.
- Failures arrive as a status; the hub keeps showing the last good windows.
- `reset_credits` is optional: `{"available": n, "expires_at": ["2026-12-26T06:04:31Z", ...]}`. `available` is 0 to 1000; `expires_at` lists the credits that are still available, soonest first, at most 20 RFC 3339 timestamps, without credits that never expire. An absent field means the provider does not report credits. An ok snapshot without the field clears the stored value; a failure keeps the last good one. `GET /accounts` returns it as it is stored but drops expiries that have already passed. Only the Codex agent reports it. Claude does not give this information to this kind of client, so Claude accounts never carry it. Old agents and hubs interoperate with new ones in both directions, because the field is additive. The credit itself is never sent, stored or shown, only the count and the expiries; there is no way to use a credit through this API.
- `spend` is optional, for accounts with an API key: `{"currency": "USD", "day", "week", "month", "total", "period", "limit", "remaining"}`. Only `currency` (three letters) is required; amounts are in units of the currency. `period` is what counts against `limit`. A key with a limit also has a window of the kind `budget` with the percentage and `resets_at`. An ok snapshot with `spend` replaces the stored windows even if it has none: the key has no budget (any more).

## How consumption is counted

"Consumed" is the sum of positive differences between consecutive samples. A drop (a window reset) contributes the new value. So does a rollover seen in `resets_at`, where the later sample's reset time is more than 120 seconds after the earlier one's and the earlier one had passed, even if the value did not drop.

## Account management

These endpoints need a signed-in person (session cookie). Only while no admin can sign in they also take the login password as HTTP Basic auth or an unlock token (`X-Aiscouter-Unlock`). A user lists and changes only their own accounts, and what they add belongs to them; an admin has all of them, and adds team accounts unless the request says `"scope": "own"`. Also needed are the header `X-Aiscouter-Request: 1`, and `Content-Type: application/json` on every request that is not a GET. They do not need web login to be on. Errors are `{error, code}`. Without valid credentials the answer is 403 with code `locked`; without a configured login password it is 403 `not_configured`.

- `GET /manage/accounts`: `{accounts: [{account_id, provider, label, enabled, created_at, deleting, worker: {state, restarts, error} | null}], collector, exported_at, max_accounts, other_senders, two_supervisors, open_ingest}`. `deleting` marks a deletion the collector has not finished. `worker.state` is `running`, `backoff`, `stopping` or `error`. `collector` is `online`, `offline` (no contact for 2 minutes) or `unknown` (the hub has just started). `other_senders` lists accounts for which somebody other than the current supervisor sent a snapshot in the last 70 minutes; `two_supervisors` means that two workers take turns reporting.
  `?scope=own` lists only the requester's own accounts, with the personal limit as `max_accounts`; `?scope=shared` only team accounts; `?scope=group&group=<id>` the team accounts of that group, with the group's limit as `max_accounts` (managers of the group and admins; 403 otherwise). Every account has `group_id`. A person's account has `sharing` (`{all, groups: [{id, name}]}`), and `share_options` says what the requester may choose for theirs.
- `POST /manage/accounts` with `{provider, label}`: 201 with the new account. The id is generated. Providers are `claude`, `codex`, `openrouter`, `litellm` and `mock`. 409 `no_litellm_url`: a `litellm` account needs the address of LiteLLM in the settings first.
- `POST /manage/accounts/bulk` with `{accounts: [{provider, label}, ...]}`: 1 to 200 accounts, all or none. 201 `{created: [...]}`; for an invalid entry the error has its `index`.
- `PATCH /manage/accounts/{id}` with `{label}` and/or `{enabled}`: 200 with the account.
- `POST /manage/accounts/{id}/delete` with `{keep_history}`: 204.
- Both ways to add accept `scope`: `own` (the default and the only choice for users), `shared` (the default for admins; 403 `not_allowed` for users) or `group` together with `group: id` (managers of that group and admins; 403 `not_allowed` otherwise, 409 `group_limit`). The ids of a group's accounts are random, like those of a person's. In a bulk request both stand next to `accounts`.
- `POST /manage/accounts/{id}/owner` with `{owner: person_id | null, group?: id}` (admins): makes it that person's account, or a team account (`null`) of the whole installation or, with `group`, of that group. Between the installation and a group, access, marks and history stay. 200 with the account. 409 `login_active`, `receiver_suspended`, `receiver_limit` (also a group at its limit); 404 `unknown_account`, `unknown_person`, `unknown_group`.
- `POST /manage/accounts/{id}/share` with `{all, groups: [id]}`: who may look at an own account. 200 `{sharing}`. An admin can only narrow what somebody else shows (403 `not_allowed`). 403 `share_all_off`, 404 `unknown_group`.
- Both ways to add accept `groups: [id]` from an admin: the groups that see the new team accounts in addition (in a bulk request next to `accounts`).
- `POST /manage/resume` (admins; the login password only before there is an admin): collect again on this machine after an export. 204.
- `GET /manage/backup` (the same): everything without secrets as a file, see [Backup](migration.md#backup).

Codes: `empty_label`, `label_too_long` (over 64 characters), `invalid_label`, `invalid_provider`, `invalid_count` and `invalid_body` (422), `unknown_account` (404), `forbidden` (403: the account may be seen but not changed), `own_limit` (409: the limit of accounts per person; deletions that are not finished count), `group_limit` (409: the same for a group), `too_many_creations` (429), `too_many_accounts` (507).

## People, visibility and notices

Every request that is not a GET needs `X-Aiscouter-Request: 1` (or `2`) and `Content-Type: application/json`; so does every GET here except `GET /me`. The value `2` is for a page that signs people in: its 401 never carries a `WWW-Authenticate` header, so the browser opens no password dialog. Errors are `{error, code}`. Not signed in: 401 `signed_out`. Not allowed: 403 `forbidden`. Plain HTTP to a hub with a certificate: 403 `use_https`. Cookies are `aiscouter_session` and `aiscouter_device`, with the prefix `__Host-` over HTTPS.

| Endpoint | Who | What |
|---|---|---|
| `GET /me` | anybody | Who is asking, whether a setup is needed, limits, unread notices, `manages` (`[{id, name}]`: groups a user manages), `board_session` (this session was started with `board: true`) |
| `POST /setup` `{login_password, email, name, password, keep_view_password}` | anybody, while no admin can sign in | The first admin. 201, 403 `bad_password`, 409 `setup_done` |
| `POST /signin` `{email, password, board?}`, `POST /signout` | anybody | 401 `bad_credentials`, 403 `suspended`, 429. `board: true` (the sign-in on a monitor link) starts a short session: 8 hours, or 30 minutes after the last request that is not a GET |
| `POST /invite/open` `{token}`, `POST /invite/accept` `{token, name, password}` | anybody with the link | 410 `link_gone` with `by` |
| `POST /reset/open` `{token}`, `POST /reset/accept` `{token, password}` | anybody with the link | 410 `link_gone` with `by` |
| `PATCH /me` `{name, mail_copies, http_hint_seen}`, `POST /me/password` `{old, new}` | signed in | One's own profile |
| `GET /me/sessions`, `POST /me/sessions/{id}/end` | signed in | One's own sessions (`board` marks short ones) |
| `GET /me/tokens`, `POST /me/tokens {name, password}`, `POST /me/tokens/{id}/delete` | signed in | One's own personal tokens, at most 5: `{tokens: [{id, name, created_at, used_at, ping_at, ping_client}], max}`. Making one needs the password again (403 `bad_password`) and is refused from a wall-screen session (403 `board_session`); it answers 201 `{token, secret}`, the secret in this answer only. The list also has `hook_sha256: {sh, ps1}` and `board`. A new password revokes all tokens |
| `GET /people/{id}/tokens`, `POST /people/{id}/tokens/{tid}/delete` | admin | Somebody's personal tokens, without secrets |
| `GET /me/notices?before=&limit=`, `POST /me/notices/read` `{up_to}` | signed in | The list of notices |
| `POST /use/start`, `/use/extend`, `/use/stop` `{kind, id, person_id?}` | signed in, for a team account, or a person's account that is shown to them, if they see it | The "in use" mark. `person_id`: admins, the owner of the account and the managers of the group it belongs to stop somebody else's |
| `GET /watches`, `PUT /watches/{account_id}`, `DELETE /watches/{account_id}` | signed in, for an account they see | "Tell me when it opens". See below |
| `GET /people`, `GET /people/{id}`, `PATCH /people/{id}` `{role}` | admin | 409 `self`, `last_admin`. A person has `manages`: ids of the groups they manage |
| `POST /people/{id}/suspend`, `/resume`, `/delete` `{keep_history}`, `/reset-link` `{send_mail}` | admin | |
| `POST /invites` `{email, role, groups, send_mail}`, `POST /invites/{id}/renew` `{send_mail}`, `/delete` | admin | The link is in this answer only |
| `GET /groups`, `POST /groups` `{name}`, `PATCH /groups/{id}` `{name}`, `POST /groups/{id}/delete` | admin | A group has `managers` and `accounts` (its own team accounts). Deleting answers 409 `group_has_accounts` while it has accounts of its own |
| `POST /groups/{id}/people` `{person_id, member}`, `POST /groups/{id}/items` `{kind, id, member}` | admin | Leaving a group ends managing it |
| `POST /groups/{id}/managers` `{person_id, manager}` | admin | A member manages the group, or no longer. 409 `not_member`, `is_admin`. Accounts stay with the group |
| `GET /team` | signed in | The groups the requester manages (admins: all) |
| `GET /team/{id}` | managers of the group, admins | Members (with `manager`; `email` and `last_seen_at` for admins only), candidates with `in` (which of the requester's groups they are in), invites that put into this group with only the requester's groups in `groups`/`group_names` and `all_mine` (renewing needs it; cancelling takes out only the requester's groups), `candidates` (people outside the group, `{id, name}` only), open invites into the group, its channels, `accounts`, `counted`, `limit` |
| `POST /team/{id}/people` `{person_id, member}` | the same | Add a person who has joined, or take a member out. A manager takes out no manager and adds no admin (403 `not_allowed`), and makes at most 30 such changes per hour (429 `too_many_changes`) |
| `POST /team/invites` `{email, groups, role?, send_mail}` | managers, admins | An invite into several groups at once. Every id in `groups` has to be one the requester manages, or the whole request is refused (403); none: 422 `no_groups`. Always as a user. The answer's `invite.group_names` names the groups. On accepting, groups the maker (or the last one to renew it) no longer manages are left out; none left: 410 `invite_groups_gone`, also from `POST /invite/open` |
| `POST /team/people` `{person_id, groups}` | the same | Add a person who has joined to several of one's groups; each group counts once toward the 30 changes per hour |
| `POST /team/{id}/invites` `{email, role?, send_mail}`, `POST /team/{id}/invites/{inv}/renew` `{send_mail}`, `/delete` | the same | An invite into this group only, always as a user (`role` other than `user`: 403 `not_allowed`). The link is in this answer only. For a manager, an address that is registered or invited already answers 409 `invite_refused` in both cases, and at most 10 invites per hour are made (429 `too_many_changes`) |
| `GET`, `PUT /team/{id}/notices`, `PUT /team/{id}/notices/accounts/{acct}` | the same | The notices of the group's own accounts. Recipients: members (`groups: [id]` for all of them, or `people`) and channels admins allowed for the group; `admins: true` or another group is 403 `not_allowed` |
| `GET /team/{id}/audit?before=&limit=` | the same | The entries of the log about the group |
| `POST /grants` `{person_id, kind, id, allowed}` | admin | Allow one person directly |
| `GET /shared`, `PATCH /shared/use` `{kind, id, enabled, times}` | admin | Team accounts with everybody who sees them; `removed`: deleted ones with kept history and who still sees it; the mark per account |
| `GET /monitors`, `POST /monitors` `{name, scope, groups}`, `POST /monitors/{id}/renew`, `/delete` | admin | `scope` is `all` or `groups` |
| `GET /audit?kind=&before=&limit=` | admin | `kind`: `signin`, `perm`, `acct`, `system` |
| `GET /report?weeks=4\|8\|12&format=csv&lang=ko\|en` | admin | How well subscriptions are used over the last finished weeks (local Monday to Sunday). `weeks` is how many of the `weeks_asked` have records at all. Per account: `average_peak` (mean of the highest weekly-limit use of each week, percent), `highest` `{used, week}`, `limit_hits` (5-hour limit reached), `weeks` with records, `class` (`room` below 40, `short` from 90 or when a limit was reached, `fit`, `hold` with fewer than 2 weeks), `price` and `unused` (price times the unused percentage, for reference), or null. `groups` and `total` have `accounts`, `average_peak` and one sum per currency in `prices` and `unused`; an account several groups see is in each of them and once in `total`. Accounts paid by use are only in `metered`, with the `spend` they reported last. `format=csv` returns the same as a file; texts that a spreadsheet would run as a formula are quoted. 422 `invalid_weeks` |
| `GET /team/{id}/report` | managers of the group, admins | The same for what the group sees: its own accounts and the team accounts allowed for it |
| `PUT /report/prices/{account_id}` `{price: {amount, currency} \| null}` | admin | The monthly price of an account; null removes it. 422 `invalid_price` |
| `GET /settings`, `PATCH /settings`, `POST /settings/smtp/test` | admin | `forecast`: whether expected times of running out are shown (default true). `litellm_url`: address of LiteLLM (`http(s)://host[:port][/path]`) or null; 422 `invalid_service_url`. `share_with_all`: own accounts may be shown to everybody; false ends what is shown that way. `use_times` `{auto_off_min, extend_min, max_min}`: the in-use times in minutes, each 10 to 1440, `max_min` null for no limit (defaults 180, 180, 720; 422 `time_out_of_range`, or `time_over_max` when one of the first two is longer than `max_min`, with `field`). `own_account_limit` (0 to 500, default 10). `audit_days` (7 to 3650, default 365; else 422 `invalid_days`). `auto_inuse_minutes` (5 to 240, default 30): how long an automatic in-use mark lasts after the last report. `auto_inuse_max_hours` (1 to 24, default 12): the longest one automatic run lasts without an action by hand. `group_account_limit` (0 to 1000, default 50). A limit out of range: 422 `invalid_limit` |
| `GET /settings/ranges`, `PUT /settings/ranges` `{ranges: [{range, note}]}` | admin | Allowed addresses, see below |
| `GET`, `PUT /notices/shared`, `PUT /notices/shared/accounts/{id}`, `/notices/shared/channels...` | admin | Notices of the team accounts of the installation. A channel of the installation has `groups`: the groups whose managers may use it (`PATCH /notices/shared/channels/{id}` `{groups}`) |
| `GET`, `PUT /notices/own`, `PUT /notices/own/accounts/{id}`, `/notices/own/channels...` | signed in | Notices of one's own accounts |

Further headers:

- `X-Aiscouter-Monitor: <token>`: the request comes from a monitor link. It reads `/accounts`, `/history` and `/stats/week` and nothing else. A revoked link gets 401 `monitor_gone`.
- `X-Aiscouter-View-As: <person id>`: an admin sees the read endpoints as that person does. Everything else is 403 `read_only`.

An item for the "in use" mark is named by `kind` and `id`; `account` is the only kind so far.

"Tell me when it opens": a signed-in person asks to be told once when a spent account that they see becomes usable again. `GET /watches` answers `{watches: [{account_id, created_at, waits_for}]}` with the requester's watches only; `waits_for` is the reset the account waits for (unix seconds; the latest reset among its 5-hour and weekly windows at 100% or more, or the time of the request when that reset is unknown). `PUT /watches/{account_id}` answers 200 with one such entry; the same request again changes nothing. Errors: 403 `forbidden` when the requester does not see the account (the same answer when it does not exist), 409 `not_waiting` when the account is not waiting (usable, paused, or with a problem), 429 `too_many` beyond 20 watches. `DELETE` answers 204, also when there was no watch. Both changes need the same headers as other changes (`X-Aiscouter-Request`, `Content-Type: application/json`), and at most 120 of them per person and hour are accepted (then 429 `too_many_requests`). The notice round fires a watch when a good sample from after `waits_for` shows no 5-hour or weekly window at 100% or more: one notice with `event: "watch_open"` and one line `{account_id, name, provider}` goes into the person's list, and a mail copy goes when a mail server is set and the person takes mail copies. It never goes to a channel. The watch is then removed. A watch is removed without a notice when the person is suspended or deleted, when the account is deleted, and when the person can no longer see the account.

A notice plan (`PUT /notices/...`) is `{action: {on, after_min, daily_reminder, login, stopped, vendor, worker, to}, usage: {on, windows: {weekly, five_hour, model_weekly}, reset, to}, quiet: {on, from, to}}`. A window is `{on, threshold, repeat, every}` with `threshold` 50 to 100 and `repeat` `every_1`, `once` or `every_n` (then `every` 2 to 50). `to` is `{channels, admins, people, groups, in_app, mail}`. Missing fields get their defaults.

Settings: `icon_base` is the folder Google Chat takes the icons from: `null` for `icon_base_default`, `""` for no icons, otherwise an `https` address (422 `invalid_icon_base`). A channel is added with `POST .../channels` `{kind, name, url, allow_private?}`. `kind` is `google_chat`, `slack`, `teams` or `generic` (`generic` and `allow_private` only for channels of the installation). The address has to be one of the service, over `https`; otherwise the answer is 422:

| `kind` | Address | Code |
|---|---|---|
| `google_chat` | `https://chat.googleapis.com/v1/spaces/...` with `key` and `token` | `invalid_chat_url` |
| `slack` | `https://hooks.slack.com/services/T.../B.../...` (or `hooks.slack-gov.com`) | `invalid_slack_url` |
| `teams` | An address of the Teams app Workflows, under `api.powerplatform.com`, `logic.azure.com` or their national clouds, with `sig` | `invalid_teams_url` |

Slack receives Block Kit blocks with a fallback `text`, Teams a message with an Adaptive Card. Addresses are never given back; `url_hint` has the host only. A Google Chat channel has `plain_text: true` when its space refused a card and gets text.

`GET /settings/ranges` answers `{ranges, own_address, told_apart, reason, front_configured, direct: {count, last_at} | null, seen: [{address, last_at, browsers, shared}], refused: {since, total, last: [{address, count, last_at}]}}`. `told_apart` is `yes` (`reason`: `front`, `native`, `seen`), `no` (`gateway`, `one_address`) or `unknown` (`one_browser`). `direct` counts requests of the last day that were accepted past a configured `aiscouter-front`. `PUT` replaces the list and answers the same. An empty list lets everybody in. Errors: 422 `invalid_ranges` with `lines: [{index, code}]` (`invalid_range`, `invalid_prefix`, `invalid_note`, `duplicate`, `too_many`), 409 `own_address_outside` with `address`, 409 `addresses_unclear`. From an address that is not allowed every route answers 403 `address_refused`.

A generic webhook receives `{source: "aiscouter", event, at, title, text, url, thread, accounts: [{account_id, name, provider, cause | window, model, used_percent, resets_at}]}`. `event` is `problem`, `reminder`, `recovered`, `usage`, `usage_summary`, `usage_present` or `test`. A usage entry without `used_percent` means that the window was reset. Messages about the same problem share `thread`.

## Automatic in-use

People's own computers report which account Claude Code or Codex uses; see [Automatic in-use](auto-inuse.md). Both endpoints take only a personal token (`Authorization: Bearer asc_<64 hex>`), and the allowed address ranges apply.

`POST /api/v1/inuse/ping` `{provider: "claude"|"codex", email?, account_id?, org?, end?, client?: "claude-code"|"codex"}` always answers 204 and never says whether an account exists. The hub matches a live account of the provider: Claude by address (and by `org`, the organization uuid, when several accounts share one address), Codex by ChatGPT `account_id` or address. If the person may see and mark the account, they get an automatic mark that lasts `auto_inuse_minutes` (setting, default 30, 5 to 240) from the last report. `end: true` removes only an automatic mark. A mark set by hand is never shortened or replaced. One automatic run ends after `auto_inuse_max_hours`; reports are then ignored until they pause for `auto_inuse_minutes` or the person sets the mark by hand. At most 120 reports per token and hour (then 429).

`POST /mcp` speaks JSON-RPC 2.0 as MCP Streamable HTTP with plain JSON answers, without sessions or SSE; `GET /mcp` answers 405. Methods: `initialize` (protocol versions 2025-06-18, 2025-03-26, 2024-11-05), `notifications/initialized`, `ping`, `tools/list`, `tools/call`. Tools: `accounts {provider?, usable_only?}`, `use_account {account, minutes?}`, `stop_using {account}`; results have `content` text and `structuredContent`, refusals `isError: true`. Notifications answer 202, a batch -32600, bad JSON -32700. At most 240 requests per token and hour.

## Collector

Bearer `AISCOUTER_TOKEN`. Used by the worker's supervisor.

- `GET /collector/desired?rev=<revision>&wait=<seconds>`: `{revision, paused, accounts: [{account_id, provider, enabled}], delete: [account_id], import_id}` as soon as it differs from `rev`, or 204 after at most 30 seconds. `paused` is null, `exported` or `open_ingest`; then no collector may run. An account is listed in `delete` once no login is active for it, until the deletion is reported; at most 200 at a time, the next ones follow. `import_id` names the last committed import, so that the worker can repair an interrupted one.
- `POST /collector/report` with `{revision, workers: [{account_id, state, restarts, error}], deleted: [account_id], instance, undone_import, part, parts}`: 204. More than 200 entries come in several requests, numbered by `part` from 0 of `parts`. `instance` is a random id of the supervisor process. Sent on every change and every 20 seconds.

## Web login, browser side

These endpoints need a signed-in person. Only while no admin can sign in they also take the login password as HTTP Basic auth or the header `X-Aiscouter-Unlock: <token>`. Everybody, admins included, reaches only logins of their own accounts, admins also those of team accounts; for all others the session does not exist (404), and starting one answers 403 `forbidden` to an admin. The exception is `GET /login/config`, which also accepts the view password. Every request needs the header `X-Aiscouter-Request: 1`, and POST bodies need `Content-Type: application/json`. Otherwise the answer is 403, with `"code": "locked"` when the password or token is missing, wrong or expired.

- `POST /login/unlock` with `{password}`, only while no admin can sign in (404 otherwise, like `/login/lock`): 200 `{token, expires_in_secs}`, or 403 `bad_password` (counts as a failed attempt for the limiter).
- `POST /login/lock`: revokes the presented token. 204.
- `GET /login/config`: `{enabled, can_login, manage_enabled, can_manage, reason?, gateway_online, max_sessions, unlock_secs, unlock_secs_left}`. `gateway_online` means the gateway polled within 60 seconds. `can_login` means this request carries the login password or a valid token. `unlock_secs_left` is null without a valid token. `litellm` is `"https"` or `"http"` when the address of LiteLLM is set, and absent otherwise. Reading the config does not extend a token; every other login or management request does, except reading the session list or the account list.
- `POST /login/start` with `{account_id}`: 201 `{session_id}`; 404 unknown account; 409 `no_litellm_url`, `exported` (the logins were exported), `account_busy` (with `{account_id, session_id}` of the active session of this account) `own_login_active` (a user has one login at a time; with its `{account_id, session_id}`) or `too_many_sessions` (with `{max_sessions}`; one slot is kept for admins); 422 for a `mock` account; 503 when the gateway is offline.
- `GET /login/sessions`: `{sessions: [{session_id, account_id, provider, state, started_at}]}` for active and recently finished sessions, without output.
- `GET /login/sessions/{sid}?after=<seq>&state=<last seen>`: `{state, account_id, provider, started_at, chunks: [{seq, text}], message?}`. `state` is `queued`, `running`, `succeeded`, `failed`, `cancelled` or `expired`. The call waits up to 20 seconds when there is nothing new.
- `POST /login/sessions/{sid}/input` with `{line}`: at most 4096 characters, no control characters (a trailing newline is stripped). 204, or 409 unless the session is `running`.
- `POST /login/sessions/{sid}/cancel`: 204.

Limits: sessions expire 20 minutes after they start, finished ones are dropped 10 minutes later, at most `AISCOUTER_LOGIN_MAX_SESSIONS` are active (one per account), and at most 256 KB of output is buffered per session; older output is dropped with a marker.

## Web login, gateway side

Bearer `AISCOUTER_GATEWAY_TOKEN` only. The ingest token gets 401, and every request gets 403 if no gateway token is configured. Bodies are limited to 64 KB.

- `GET /gateway/next?wait=&free=&live=<sid,sid,...>`: a job, or 204. `live` lists the sessions the gateway still runs and `free` the idle worker slots (0 means report only). Without `live` the hub treats the caller as an older one-session gateway.
- `POST /gateway/sessions/{sid}/output` with `{seq, text}`.
- `GET /gateway/sessions/{sid}/input?wait=`: `{lines, cancel}`.
- `POST /gateway/sessions/{sid}/finish` with `{ok, exit_code, message}`.
