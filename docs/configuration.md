**English** | [한국어](ko/configuration.md)

# Configuration

[README](../README.md) | Configuration | [API](api.md) | [Security](security.md) | [Migration](migration.md) | [Automatic in-use](auto-inuse.md)

This page lists every setting, explains how accounts are added and logged in, and covers small screens, the help screen, demo mode and monitor mode in detail.

## Contents

- [Managing accounts](#managing-accounts)
- [People and permissions](#people-and-permissions)
- [Address and HTTPS](#address-and-https)
- [Notices](#notices)
- [Hub environment](#hub-environment)
- [Worker environment](#worker-environment)
- [Collector](#collector)
- [Login gateway](#login-gateway)
- [Variables the compose file passes on](#variables-the-compose-file-passes-on)
- [Logging in an account](#logging-in-an-account)
- [Running without Docker](#running-without-docker)
- [Upgrading from the earlier name](#upgrading-from-the-earlier-name)
- [Small screens](#small-screens)
- [Help](#help)
- [Demo mode](#demo-mode)
- [Monitor mode](#monitor-mode)

## Managing accounts

Accounts live in the hub's database and are managed on the page. Admins manage the team accounts in the admin console under "Team accounts"; everybody, admins included, manages their own under "My accounts" in the header. An admin can also pause and delete accounts of users, but logging in and renaming stays with the person. Until the first admin exists this needs `AISCOUTER_LOGIN_PASSWORD`; the view password alone is not enough. Account management works even when web login is off.

- **Add.** Choose Claude or Codex and type one name per line. A preview shows what will be created and warns about names that exist already. Names may be in any language, up to 64 characters. Each account also gets a fixed id made from the service and the name (`claude-lab10`), or a number when the name has letters outside ASCII (`claude-01`). The id never changes and is never used again after a deletion.
- **Log in.** After adding, "Log in now" goes through the new accounts, several at a time (for users one after the other). Until then an account is listed under "Needs attention" as "Login needed".
- **Pause.** Stops the collector of one account. Its login and history stay.
- **Delete.** Stops the collector, cancels a login in progress and removes the saved login. You choose whether the usage history stays; if it does, the week in review shows the account marked as deleted. If the worker is not running, the deletion is recorded and finished when it returns. Data that arrives late for a deleted account is refused.
- **Download backup.** Account list and history, without logins. See [Migration and backup](migration.md).

The worker follows every change within about 3 seconds; nothing has to be restarted.

The same place warns when somebody else sends usage for one of your accounts, for example an old agent container that was not removed. Two programs that use one login log each other out, so stop the other one at once.

## People and permissions

People sign in with an email address and a password. There are two roles:

- **Admins** manage everything: people, groups, team accounts, monitor links and settings. At least one admin always remains.
- **Users** see the team accounts that an admin allowed, through a group or directly, and the accounts they registered themselves. Nobody but the person and the admins sees those, unless the person shows them to others.
- **Group managers** are users whom an admin chose among the members of a group. They manage that group only; see below.

**Group accounts and group managers.** A team account either belongs to the whole installation (managed by admins only, as before) or to one group. A group's own account is seen by the group's members, by any other group or person an admin allows in addition, and by the admins; the list marks it "<group> group" instead of "Team". In the admin console, an admin makes members of a group its managers (under "Groups", or in the person's detail). A manager gets a "Manage group" button in the header that opens a page like the console, limited to their groups:

- **Accounts:** add the group's team accounts, log them in (one login at a time, like every user), rename, pause, delete them (keeping the history or not), set their notices, and clear anybody's "in use" mark on them.
- **People:** add people who have joined already (outside the group only their names are shown), take members out (not other managers), and make invite links that put a new person into the group as a user. A manager of several groups ticks the groups in both cases; all are ticked at first. With one group the form only says which group the person joins. The link card and the list of invites name the groups (only the manager's own). When the invite is accepted, the person joins only the groups its maker still manages; if none is left, the invite has expired.
- **Notifications:** the same form as the admins' notices for team accounts. Recipients are the group's members and the chat channels that admins allowed for the group (a check box at the channel in "Notifications").
- **History:** the entries of the log of changes that concern the group.

A manager cannot change roles, give an account to another group, make an account somebody's own, see other groups or their accounts, or change settings of the installation. Admins move an account between the installation and a group with "Change type". A group that still has accounts of its own cannot be deleted; move or delete them first. Accounts stay with the group when a manager is demoted, leaves the group or is deleted. A group may have 50 accounts of its own (an admin can change that); deletions that are not finished count, and in one hour a group can add twice its limit, at least 20.

**Own accounts of admins.** What an admin adds in the admin console is a team account; what they add under "My accounts" is their own, with the same limit, notices and rights as for everybody. Other admins see its usage. Logging in an own account is up to its owner, also for admins. A change of role changes nothing about whose an account is.

**Letting others look.** Under "My accounts", "Show to others" shows the state of an account to groups the owner belongs to (admins: any group) or to everybody who signs in. Others see its name, plan, usage, resets and history, not the email address or error texts, and can change nothing. Others see the usage only, never the login. The "in use" mark works on such an account; its owner and the admins can stop anyone's. Notices still go to the owner alone. Monitor links and the view password never show it, also when it is shown to everybody. A group no longer sees it when the owner leaves the group; a suspended owner's accounts are hidden from others. Admins can stop any of this but not extend it, and can switch off showing to everybody in the settings, which ends what is shown that way.

**Changing the type of an account.** "Change type" in the admin console makes a team account somebody's own, a team account of a group or of the whole installation, or a person's account a team account or another person's; several team accounts can be selected at once. Between the installation and a group, access, marks and history all stay; only the notice plan that covers the account changes. Its id, saved login and history stay. Groups, direct access, showing to others, "in use" marks and notice settings of its own are dropped, and the new owner's notices start from the present state. It is refused while a login of the account is running, for a suspended receiver, and above the receiver's limit. The people concerned find a notice under the bell. Making a person's account a team account takes it, and the login in it, out of that person's hands; the dialog says so.

**The first admin.** While there is no admin, whoever knows `AISCOUTER_LOGIN_PASSWORD` can create one on the page `/setup`, which the dashboard offers as long as there is none. That holds for a new installation as well as after an upgrade.

**Invites.** An admin creates a link that works once and for 7 days. A link for a new password works once and for 24 hours. The hub shows each link once and stores only its hash; a lost one is replaced by a new one. With a mail server configured the hub can mail them.

**If no admin can sign in any more**, make a link on the server and open it on the page:

```sh
docker compose run --rm tools reset-link you@example.com
```

**The passwords from `.env`.** `AISCOUTER_LOGIN_PASSWORD` loses every right the moment the first admin exists. It comes back only if no admin is left who can sign in, for example after restoring a backup without passwords. `AISCOUTER_VIEW_PASSWORD` goes on, so that nobody is cut off on the day of the upgrade: it shows the team accounts, read-only, without email addresses. The set-up asks whether to keep it, and an admin can switch it off in the settings at any time. If no view password is set, reading without a password ends with the first admin.

**Limits for users.** A person may register 10 accounts (an admin can change that). A deleted account counts until the worker has removed its login. In one hour a person can add twice their limit, at least 20. A user logs in one account at a time, and one of the login slots is always kept for admins (with `AISCOUTER_LOGIN_MAX_SESSIONS=1` there is none to keep).

Other settings an admin changes on the page, with the default and the allowed range:

- How many accounts a person may register: 10 (0 to 500).
- How many team accounts one group may have: 50 (0 to 1000).
- The times of the "in use" mark: it switches off after 3 hours, each "Extend" adds 3 hours, and it lasts at most 12 hours from switching on, extensions included (or without a limit). Each time is 10 minutes to 24 hours, and neither of the first two may be longer than the longest time. A single team account can have its own times, or no mark at all. A change applies from the next switch-on or extension.
- How long an automatic in-use mark lasts after the last report: 30 minutes (5 to 240), and the longest automatic run: 12 hours (1 to 24). See [Automatic in-use](auto-inuse.md).
- Showing when a limit is expected to run out: on. Off, it disappears from every page and from the API.
- How long the log of changes is kept: 365 days (7 to 3650).
- The language of notices: Korean or English.

## Address and HTTPS

Nothing needs a domain or HTTPS. Every feature works over plain HTTP and by IP address. Pick what fits:

| Setup | What to set |
|---|---|
| **Internal, by address, HTTP** | `AISCOUTER_BIND=0.0.0.0`. Everything works. Passwords then travel readable over your network; admins see a hint about that once. |
| **Internal name with your own certificate** | `AISCOUTER_TLS_CERT` and `AISCOUTER_TLS_KEY`, and mount the folder (see `compose.yaml`). The key must be readable for uid 65534. Open `https://<name>:8080`. |
| **Your own domain, certificate from a public authority** | The same. Let your ACME client write into the mounted folder; a renewal needs no restart. Set `AISCOUTER_PORT=443` if you like. |
| **Behind a reverse proxy** | `AISCOUTER_TRUSTED_PROXIES` with the proxy's exact address (give its container a fixed one). The proxy must set `X-Forwarded-Proto`, `X-Forwarded-For` and `X-Forwarded-Host`. Without this setting the hub treats the connection as plain HTTP. |

With a certificate the same port still accepts plain HTTP, but takes no password there: pages lead to `https://`, and the API answers 403 `use_https`. Two exceptions: `/healthz`, and the worker, whose connection stays inside the container network (from private addresses, but not from the network's gateway, which stands for clients outside). A worker on another machine then needs an `https` address whose certificate a public authority issued. The hub asks browsers to use HTTPS only (HSTS) when the public address is set to an `https` one and is the address in use. Browsers apply that to every port of the name. Cookies are marked `Secure` whenever the request came over HTTPS. To keep plain HTTP working as before during a move, set `AISCOUTER_TLS_ALLOW_HTTP=1`.

**Never trust a whole network as a proxy.** Everybody in it could claim any address. With Docker Desktop all clients come from the gateway of the container network (which need not be a private address), so trusting that network means trusting everybody. The hub warns about it when it starts.

**Docker Desktop hides the clients' addresses.** The hub sees one address for everybody, in whatever range Docker uses; it need not be the gateway nor in the container's network. The hub goes by what it sees: an address of its own network, or several browsers that all come from one address. It then marks failed sign-ins in the log with `shared`. Wrong passwords are held against the account, not the address; see [Security](security.md#people-and-what-they-see). The program [aiscouter-front](front.md) on the host passes the real addresses on.

**Allowed addresses.** In the settings an admin can limit from where the hub is reached: one address or network per line, IPv4 or IPv6, with a note after `#`. Empty, `0.0.0.0` or `::/0` means everybody, which is the default. Every other address gets a short 403 page, before signing in, for the page, the API, monitor links and fonts alike. A change takes effect at once, also for people who are signed in and for requests that wait. The worker inside the container network and `/healthz` from the machine or container itself are always let in; a collector on another machine has to be in the list. Refused connections are counted in the settings since the hub started, not in the log.

- It can be set only when addresses tell clients apart. Without a container and behind `aiscouter-front` they do; otherwise the hub must have seen two different ones since it started. Open the page on another computer or phone and press "Check again".
- Saving a list without your own address is refused. If nobody gets in all the same, for example because the network has changed, run this on the server. It works while the hub is running:

  ```sh
  docker compose run --rm tools reset-ranges
  ```
- The list belongs to the installation. A backup does not bring one along, and importing a backup keeps the one that is here.

**Host network, macvlan or ipvlan.** The compose file gives the containers a network of their own, and the hub takes everybody in it for a part of the installation. With `network_mode: host`, macvlan or ipvlan that network is your LAN, and nothing inside the container shows the difference. Then all neighbours in the LAN count as "inside": with a certificate the worker's routes answer them over plain HTTP too (protected by their token only), and their addresses are treated as shared, so allowed addresses cannot be set. Keep the network of the compose file, or run the hub without a container.

The public address is optional. It is used for links in notices and invites. Without it an invite link uses the address the admin has open at that moment, and notices carry no link.

## Notices

Whoever owns an account sets its notices: the admins one plan for the team accounts of the installation, the managers of a group one for the group's own accounts, and every person one for their own. Each can differ per account or be off for it.

- **Something has to be done:** a login expired, collection stopped, the vendor refuses requests, or (notices for team accounts) the worker is offline. Told once when it has lasted 10 minutes, and once more when it is over. Accounts that fail together make one message. A daily reminder is optional. Nothing is said about paused accounts, accounts nobody has logged in yet, or during an export.
- **Usage:** from a threshold (95 %) on, then every further point (`every_1`), every N points (`every_n`, 2 to 50, counted from the threshold), or not again (`once`). Reaching 100 % is told once. The weekly window is on at first, the 5-hour window and the weekly windows of single models are off. When a window that had reached its threshold starts again, that is told as well; after an outage only if it is less than 6 hours ago. Quiet hours hold usage notices and send a summary afterwards; the other notices are never held.

Notices go to the list on the page, by mail, and to chat or webhooks. For team accounts the admins choose the recipients; each of them only gets what they may see. People can switch off mail copies of team-account notices for themselves. Notices about a person's own accounts go only to that person, who can add up to 3 webhooks of Google Chat, Slack or Microsoft Teams.

| Channel | Details |
|---|---|
| Google Chat | An incoming webhook, `https://chat.googleapis.com/v1/spaces/...`. A message is a card with the provider's icon at each account. If a space refuses cards, the hub sends the same as text, remembers that for the channel and says so next to its last result; "Send a test" tries a card again. The recovery appears in the thread of the problem. The hub sends at most one message in 1.2 seconds to a space, because Google allows one per second. |
| Slack | An incoming webhook, `https://hooks.slack.com/services/...`. A message has one block for each account, without icons. At most one message in 1.2 seconds to a channel. |
| Microsoft Teams | A webhook of the Workflows app (template "Send webhook alerts to a channel"), which "Anyone" may call. Its host ends in `api.powerplatform.com` or `logic.azure.com`. A message is an Adaptive Card without icons. The old connectors (`webhook.office.com`) are not supported. At most one message in 1.2 seconds to a channel. |
| Webhook (admins) | JSON by POST to any `https` address. Private addresses, and plain HTTP to them, only if you allow it for that webhook. Redirects are not followed. |
| Mail | Any SMTP server: STARTTLS, TLS, or without encryption if you allow it; with or without sign-in. A mail has the notice as text and as simple HTML with the icons inside the mail; nothing is loaded from elsewhere. For a server with a certificate from your own authority set `AISCOUTER_CA_FILE`; the server needs a certificate issued by it (a CA certificate used directly as the server's is refused). |

A failed delivery is tried again after 30 seconds, 2 and 10 minutes, 1 and 3 hours. The last result is shown next to the channel.

A notice that is waiting is dropped when the account has another owner by then.

**Icons in Google Chat.** Google fetches them itself, so they need a public `https` address. The built-in one is a fixed version on a public server, `https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/`. Nothing about your accounts is part of the address. Below the example messages an admin can switch the icons off or name another folder with `claude-color.png` and `codex-color.png`.

## Hub environment

| Variable | Default | Meaning |
|---|---|---|
| `AISCOUTER_TOKEN` | required | Bearer token for ingest. Trimmed. The hub refuses to start if it is shorter than 16 characters or is `change-me`. |
| `AISCOUTER_ADMIN_TOKEN` | unset | Separate bearer token for `DELETE /api/v1/accounts/{id}` (for scripts; the page does not need it). Same rules; must differ from `AISCOUTER_TOKEN`. Unset: that route answers 403. |
| `AISCOUTER_VIEW_PASSWORD` | unset | If set (at least 12 characters, otherwise the hub refuses to start), `/` and the read endpoints need HTTP Basic auth with any username. Unset: open. After the first admin it shows usage without email addresses, until an admin switches it off. Failed attempts are throttled per client address: from 100 within 10 minutes on, every further one doubles the wait (429), up to one minute. |
| `AISCOUTER_LOGIN_PASSWORD` | unset | Sets up the first admin (at least 12 characters, different from the view password). Until then it also manages accounts and logs them in; afterwards it has no rights. |
| `AISCOUTER_GATEWAY_TOKEN` | unset | Bearer token of the login gateway, the only credential `/api/v1/gateway/*` accepts. Same rules as `AISCOUTER_TOKEN`; must differ from it and from `AISCOUTER_ADMIN_TOKEN`. Unset: web login is disabled and the gateway routes answer 403. |
| `AISCOUTER_WEB_LOGIN` | on | `off` disables logging in from the dashboard even when the passwords are set. |
| `AISCOUTER_LOGIN_MAX_SESSIONS` | `4` | Web logins that may be active (queued or running) at the same time, 1 to 8; at most one per account. |
| `AISCOUTER_LOGIN_UNLOCK_SECS` | `600` | Lifetime of an unlock token (60 to 3600 seconds), counted from the last action and never more than 8 hours from the unlock. |
| `AISCOUTER_MAX_ACCOUNTS` | `500` | Number of accounts. Adding more is refused with 507. |
| `AISCOUTER_OPEN_INGEST` | unset | `1` accepts snapshots of unknown accounts and adds them, for the old setup with one agent container per account. The worker's collector stays idle then, so no login has two users. Deleting an account does not touch the volume of its agent: remove that yourself. The account dialog shows the deletion as open until a worker confirms it. |
| `AISCOUTER_LISTEN` | `0.0.0.0:8080` | Listen address (inside the container). |
| `AISCOUTER_DATA_DIR` | `./data` | Directory of the database `aiscouter.db`. |
| `AISCOUTER_STALE_SECS` | `900` | An account is `stale` after this long without a snapshot. |
| `AISCOUTER_RETENTION_DAYS` | `120` | Samples older than this are deleted daily. |
| `AISCOUTER_UTC_OFFSET_MIN` | `540` | Fixed local offset in minutes east of UTC, used for weekly statistics, quiet hours and the times in notices. |
| `AISCOUTER_PUBLIC_URL` | unset | Address of the page for links, such as `https://scouter.example.com`, without a path. An admin can set another one on the page. See [Address and HTTPS](#address-and-https). |
| `AISCOUTER_TRUSTED_PROXIES` | unset | Comma-separated exact addresses (`192.0.2.5`) of reverse proxies, never a whole network. Only their `X-Forwarded-For`, `-Proto` and `-Host` headers are believed. |
| `AISCOUTER_TLS_CERT`, `AISCOUTER_TLS_KEY` | unset | Certificate chain and key (PEM). The hub then speaks HTTPS on its port and takes no passwords over HTTP. Set both or neither. Renewed files are taken over within 30 seconds. |
| `AISCOUTER_TLS_ALLOW_HTTP` | unset | `1`: with a certificate, plain HTTP is still served as without one (no redirect, no `use_https`). For a move to HTTPS step by step, while hook scripts or links still use `http://`. Passwords sent over HTTP can then be read on the network. |
| `AISCOUTER_CA_FILE` | unset | Further certificate authorities (PEM) to trust for the mail server and webhooks. |
| `AISCOUTER_FRONT_SECRET` | unset | Secret of [aiscouter-front](front.md), 16 to 512 characters and different from the tokens. Only whoever knows it is believed about a client's address. |

Compose also reads two variables that the hub itself does not: `AISCOUTER_BIND` (host interface the hub is published on, default `127.0.0.1`) and `AISCOUTER_PORT` (host port, default `8080`). Set `AISCOUTER_BIND=0.0.0.0` to serve the local network, and set `AISCOUTER_VIEW_PASSWORD` when you do.

## Worker environment

The worker container runs `aiscouter-agent supervise` as its first process. It starts one collector process (`aiscouter-agent run`) per enabled account and the login gateway (`aiscouter-gateway`), and restarts any of them that ends unexpectedly after 1, 2, 4, ... seconds, at most 5 minutes. A problem in one process does not touch the others.

| Variable | Default | Meaning |
|---|---|---|
| `AISCOUTER_HUB_URL` | required | For example `http://hub:8080`. |
| `AISCOUTER_TOKEN` | required | Same token as the hub. Given to the collectors only. |
| `AISCOUTER_GATEWAY_TOKEN` | unset | The hub's gateway token. Given to the gateway only. Unset: the gateway is not started. |
| `AISCOUTER_WEB_LOGIN` | on | `off`: the gateway is not started. |
| `AISCOUTER_ACCOUNTS_DIR` | `/accounts` | One directory per account, mode 0700. |
| `AISCOUTER_GATEWAY_BIN` | next to `aiscouter-agent` | Path of the gateway program. |

The settings of the collector and the gateway below are passed on. While the hub cannot be reached, the worker goes on with the last account list it received (kept in the accounts volume). On SIGTERM it ends at once; only a token refresh that is under way is finished first, and running logins are stopped and cleaned up (compose allows 30 seconds).

Limits in `compose.yaml`: 2560 MB of memory and 1024 processes and threads. Tested in Docker Desktop on arm64 with 60 mock accounts: about 30 MB while idle. A login program that used up all memory was ended by the kernel while all 60 collectors kept running, and one that started processes without end stopped at its own limit of 640 while collectors could still be restarted. The real vendor programs were not part of that test.

## Collector

| Variable | Default | Meaning |
|---|---|---|
| `AISCOUTER_INTERVAL_SECS` | `300` | Poll interval, minimum 60. |
| `AISCOUTER_USER_AGENT` | `subwatch-agent/<version>` | User-Agent for vendor requests. The default keeps the pre-rename value, which the vendors accept; some endpoints may reject unknown clients, so adjust it if needed. |

`aiscouter-agent run` also works on its own for a single account, as in the old setup. It then needs `AISCOUTER_PROVIDER` (`claude`, `codex` or `mock`), `AISCOUTER_ACCOUNT_ID`, `AISCOUTER_HUB_URL`, `AISCOUTER_TOKEN` and `AISCOUTER_DATA_DIR` (default `/data`, where the login is); `AISCOUTER_LABEL` is used only with open ingest. Other subcommands: `once` (collect and print one snapshot) and `version`.

Behaviour worth knowing:

- Vendor requests use https only and follow no redirects.
- If posting a snapshot to the hub fails (connection error, timeout or HTTP 5xx), the same snapshot is sent again after 10 s, 20 s and 40 s; the vendor is not polled again for it. After that the normal interval applies.
- The collector refreshes a token only if the data directory is writable. If saving a refreshed token fails, it keeps the new token in memory, retries the write every cycle and reports `error`.
- A refresh triggered by a 401 is skipped within 30 minutes of the last refresh. A rejected refresh token is not retried until the credential file changes, so a new login is picked up on the next cycle.
- Failures are reported as a status; the hub keeps showing the last good windows.
- For Codex the collector also reads how many usage-reset credits the account has. Only when that count is above 0 does it fetch the details with one extra GET (at most once an hour, or when the count changes), and a failure there only drops the expiry dates. Credits are only read, never used.

## Login gateway

| Variable | Default | Meaning |
|---|---|---|
| `AISCOUTER_LOGIN_TIMEOUT_SECS` | `900` | The CLI is stopped after this long (clamped to 60 to 1080, so a session never outlives the 20-minute lock). |
| `AISCOUTER_LOGIN_MAX_SESSIONS` | `4` | Sessions that run at the same time (1 to 8). Keep it equal to the hub's value. |
| `AISCOUTER_WORK_DIR` | `/tmp` | Where the per-session private config directories are created. The worker image sets `/work`, its own tmpfs in compose (256 MB, mode 0700, uid 65534). |
| `AISCOUTER_LOGIN_CMD_CLAUDE` | `claude auth login` | Login command for claude accounts. |
| `AISCOUTER_LOGIN_CMD_CODEX` | `codex login --device-auth` | Login command for codex accounts. |

The two command variables exist for tests and operators. They are split on whitespace and executed directly, without a shell, inside the worker container, with a private temporary directory as `CLAUDE_CONFIG_DIR` or `CODEX_HOME`. Whoever sets them runs arbitrary commands there.

## Variables the compose file passes on

`compose.yaml` reads `.env` and forwards only some variables. A variable not listed here has no effect when set in `.env`.

| Goes to | Variables |
|---|---|
| Hub | `AISCOUTER_TOKEN`, `AISCOUTER_ADMIN_TOKEN`, `AISCOUTER_VIEW_PASSWORD`, `AISCOUTER_LOGIN_PASSWORD`, `AISCOUTER_GATEWAY_TOKEN`, `AISCOUTER_WEB_LOGIN`, `AISCOUTER_LOGIN_MAX_SESSIONS`, `AISCOUTER_LOGIN_UNLOCK_SECS`, `AISCOUTER_UTC_OFFSET_MIN`, `AISCOUTER_RETENTION_DAYS`, `AISCOUTER_STALE_SECS`, `AISCOUTER_MAX_ACCOUNTS`, `AISCOUTER_OPEN_INGEST`, `AISCOUTER_PUBLIC_URL`, `AISCOUTER_TRUSTED_PROXIES`, `AISCOUTER_TLS_CERT`, `AISCOUTER_TLS_KEY`, `AISCOUTER_TLS_ALLOW_HTTP`, `AISCOUTER_CA_FILE`, `AISCOUTER_FRONT_SECRET` |
| Worker | `AISCOUTER_TOKEN`, `AISCOUTER_GATEWAY_TOKEN`, `AISCOUTER_WEB_LOGIN`, `AISCOUTER_INTERVAL_SECS`, `AISCOUTER_LOGIN_TIMEOUT_SECS`, `AISCOUTER_LOGIN_MAX_SESSIONS` |
| Compose itself | `AISCOUTER_BIND`, `AISCOUTER_PORT` |

`AISCOUTER_LISTEN`, `AISCOUTER_DATA_DIR` and `AISCOUTER_USER_AGENT` are not forwarded; change them by editing `compose.yaml`.

Compose cannot fail on a missing variable here, so a missing token is reported by the programs themselves: hub and worker exit at start with "AISCOUTER_TOKEN is required".

## Logging in an account

aiscouter does not implement OAuth. The vendor's own CLI runs once, and the file it writes is stored in the account's directory. From then on the collector is the only process that uses that login; it refreshes tokens and rewrites the vendor's file, keeping fields it does not know.

| Provider | Command | File in `/accounts/<account_id>/` |
|---|---|---|
| Claude | `claude auth login` | `.credentials.json` |
| Codex | `codex login --device-auth` | `auth.json` |

Two ways to run it:

- **From the dashboard.** Press "Log in" next to an account. This needs the login password and the gateway token; see [Web login requirements](#web-login-requirements). How it works internally is in [Security](security.md#web-login-in-detail).
- **From a terminal.** `docker compose exec worker aiscouter-gateway login <account_id>` does the same for an account that was added on the page. Put `claude` or `codex` after the id if the id does not start with it.

Rules:

- One credential has one owner. Do not copy a desktop login into the volume: refresh tokens rotate, and two users of one credential invalidate each other. Log in separately for each account.
- Tokens from `claude setup-token` do not work for usage, because they lack the `user:profile` scope. Use the full login flow.
- Until an account is logged in it shows `auth_error` ("not logged in"). A new login is picked up without a restart: while an account is not logged in, or while a login lock is held, the collector checks the lock and its credential file locally every 3 seconds (no network) and collects as soon as the lock is gone and the file has changed. A rejected credential is not sent to the vendor again before the file changes or the normal interval is due.
- After a web login the dashboard shows the account as "logged in, checking usage" (`login_state: syncing`, at most 120 seconds) until its next snapshot arrives, instead of "re-login needed".

### API keys (OpenRouter, LiteLLM)

One key is one account. No CLI runs: press "Enter key", paste the key, and the gateway writes it to `/accounts/<account_id>/api-key.json` (mode 0600). The page never shows it again. Keys can only be entered on the page, not from a terminal.

| Provider | What is read | Notes |
|---|---|---|
| OpenRouter | `GET https://openrouter.ai/api/v1/key` | Any key can read its own data. Limits that reset do so at midnight UTC, weekly ones on Monday. |
| LiteLLM | `GET <address>/key/info` | Use a virtual key: the master key has no record of its own. If a key may only call model routes, allow `/key/info` for it. |

- An admin sets the address of LiteLLM under "Settings > API services". Without it nobody can add a LiteLLM key. A key goes only to the address it was saved with, so enter the keys again after a change.
- With an `http` address the key travels unencrypted. An `https` address needs a certificate from a public authority; the collector does not read a private CA.
- A key without a budget shows amounts only, never 0%. LiteLLM calculates its amounts itself, and the bill can differ.
- A budget uses the weekly rule for its notices. API keys have no in-use mark and are not part of the weekly statistics.

### Web login requirements

- `AISCOUTER_GATEWAY_TOKEN` is set in `.env`, and `AISCOUTER_LOGIN_PASSWORD` until there is an admin (also set `AISCOUTER_VIEW_PASSWORD` if other people can reach the page), and `AISCOUTER_WEB_LOGIN` is not `off`. Otherwise `/api/v1/login/config` reports web login as disabled, with a reason.
- The worker container is running. It starts the gateway when the gateway token is set; run only one worker.
- A login times out after `AISCOUTER_LOGIN_TIMEOUT_SECS` (gateway) and a session expires 20 minutes after it started (hub).
- Until there is an admin: in the dashboard the browser holds one Basic credential per origin, so the login button asks for the login password when the credential in use is only the view password. The page sends it once to `POST /api/v1/login/unlock`, drops it, and keeps only the returned unlock token and its expiry in `localStorage`, shared by the tabs of that origin. The token stays valid for `AISCOUTER_LOGIN_UNLOCK_SECS` (10 minutes by default) after the last login action and at most 8 hours after the unlock. The "Lock" button next to the login controls revokes it at once. An expired or revoked token gets 403 `locked` and the page asks for the password again.
- Several accounts can be logged in at once. The login dialog shows one session at a time with a strip of the running ones; closing it does not stop them, "Cancel" does (after a confirmation). Approve each account in its own private or incognito window, because the vendor site is signed in to one account per browser profile.

The worker image pins the CLI versions with the build arguments `CLAUDE_CODE_VERSION` and `CODEX_VERSION` in `Dockerfile.worker`. The prebuilt images of a release come with the versions that were tested with it; a new release brings newer ones. To change them yourself, build from source: change the numbers and run `docker compose up -d --build --remove-orphans`. Collection pauses for a few seconds while the worker is replaced; the page reports a missing worker only after 2 minutes.

## Running without Docker

Use the binaries of a [release](https://github.com/raeseoklee/aiscouter/releases/latest) (see [Other ways to install](../README.md#other-ways-to-install); they are in the unpacked folder `aiscouter-<target>/`) or build them with `cargo build --release` (then they are in `target/release/`). The example below uses the built ones:

```sh
cargo build --release
export AISCOUTER_TOKEN=$(openssl rand -hex 24) AISCOUTER_GATEWAY_TOKEN=$(openssl rand -hex 24)
AISCOUTER_LISTEN=127.0.0.1:8080 AISCOUTER_LOGIN_PASSWORD=choose-a-password target/release/aiscouter-hub &
mkdir -p accounts work
AISCOUTER_HUB_URL=http://127.0.0.1:8080 AISCOUTER_ACCOUNTS_DIR=$PWD/accounts AISCOUTER_WORK_DIR=$PWD/work \
  target/release/aiscouter-agent supervise
```

Linux or macOS. On macOS, `deploy/macos/aiscouter-front.plist` shows how to start a program with launchd ([Real client addresses](front.md)). Logging in needs the vendors' CLIs in `PATH`. A mock account with made-up usage can be added through the [API](api.md#account-management) with the provider `mock`.

Without `AISCOUTER_LISTEN` the hub listens on all interfaces (`0.0.0.0:8080`).

## Upgrading from the earlier name

The project was called subwatch before. Existing deployments keep working:

- Every `AISCOUTER_*` variable is also read under its old `SUBWATCH_*` name when the new one is unset or empty. An existing `.env` keeps working.
- The compose project name stays `subwatch`, so volumes keep their `subwatch_*` names and existing logins and history stay attached. Do not change `name:` in `compose.yaml` on a live deployment.
- The database file `subwatch.db` is used in place when `aiscouter.db` does not exist.
- The login lock file is still `.subwatch-login.lock`.
- The browser-side `X-Subwatch-*` headers are still accepted next to `X-Aiscouter-*`.
- The collector's default User-Agent is still `subwatch-agent/<version>`.

## Small screens

The page adapts to the width of the window. Nothing is lost; it moves elsewhere.

- **Narrower than 1200 pixels.** "Monitor mode", refresh, language and theme move into the menu with one's name. Type, provider and sort become one "Filter & sort" button that shows how many conditions are on; it opens a sheet with "Usable first", "By name" and "Soonest reset". The list keeps four columns: "Account", "Weekly limit", "Reset" and "In use", with the 5-hour bar small under the weekly one. The right column moves below the list.
- **Narrower than 600 pixels (phones).** The menu becomes a row of tabs under the top bar. Each account is one block with its weekly use, reset, in-use chip and buttons. A tap opens its details full screen, with the in-use buttons, "Notify when open" and the login button. Accounts under "Needs attention" have their login button in the row. The week in review is folded.

The admin console keeps one menu row that scrolls sideways, and its tables keep the first column in place while they scroll.

## Help

The question-mark button in the top bar (on a narrow screen, in the menu with one's name) opens `/help`: a manual with a table of contents, in the language of the page. Which manual opens depends on who is signed in:

| Who | Manual |
|---|---|
| Admin | The admin manual; a switch shows the user manual |
| Group manager | The user manual with a chapter about managing a group |
| User | The user manual |

Help is not shown in monitor mode or on a monitor link. The manual is text in the page and holds nothing secret. Where the text alone is hard to follow, it shows a small screenshot made from the demo data; the hub serves these under `/help/img/` like the typeface, without signing in.

## Demo mode

The dashboard can run on synthetic data with a simulated web login, with no worker behind it: open `http://localhost:8080/?demo=1`. Add `&login=claude-06` to open the login dialog for that account directly (any password except `wrong` is accepted in demo mode). People, visibility, notices and account management are simulated as well; `/admin?demo=1` opens the admin console. The page shows a "demo data" tag.

| Parameter | Effect |
|---|---|
| `as=admin`, `as=user`, `as=new`, `as=manager` | Who is looking: an admin (default), a user, a user who cannot see anything yet, or the manager of two groups (with the console under `/team?demo=1&as=manager`). |
| `as=monitor` | The page behind a monitor link. |
| `as=signin`, `as=setup`, `as=invite`, `as=expired`, `as=reset` | The sign-in, the set-up, an invite, an invite that has expired, a password link. |
| `as=shared` | The page for somebody who only has the view password. |
| `state=faults` | Several accounts with login or collection problems. |
| `state=empty` | No accounts. |
| `state=many` | A large fleet. |
| `state=offline` | One good answer, then the hub is unreachable. |
| `state=spent` | Every account used up. |
| `state=exported` | Collection paused after an export. |
| `state=twice` | Another collector uses two of the accounts (shown in the admin console under "Team accounts"). |
| `n=<count>` | Number of accounts, up to 60. |
| `board=1` | The same data in monitor mode. |

## Monitor mode

For a large monitor that nobody operates, create a link in the admin console under "Monitor links". It looks like `http://<hub>:8080/monitor#<token>`, needs no sign-in and shows all team accounts or those of one group, with the names of people who are using one. Accounts people added themselves are never shown. Anyone who has the link can look, so treat it like a key. It is shown once, when it is made; "New link" replaces it, "Revoke" ends it, and a display that still has it open says so. Restoring a backup removes all monitor links.

To look yourself, open `http://<hub>:8080/?board=1` (bookmarkable), or press "Monitor mode" in the header, which also asks the browser for fullscreen. The page shows every account at once and never scrolls. When the type would become too small it rotates pages every 15 seconds. Pick the size with "Small / Auto / Large", which appears when the mouse moves or the screen is tapped. "Auto" (the default) follows the zoom of the system and the browser and keeps the text from getting smaller than readable, turning pages when the accounts do not fit. "Small" puts every account on one screen even if the text gets small; "Large" shows everything bigger. The choice is kept in that browser; `size=small` or `size=large` in the address sets it too. It is read only and shows no email addresses. Esc, or the button that appears when the mouse moves, leaves it; a monitor link has no page to go back to. To show only one provider, add `&provider=claude` or `&provider=codex` (with a monitor link `?provider=claude`, before the `#`; any other value shows all); each monitor can keep its own bookmark. The switch that appears when the mouse moves changes it too, and the choice stays in the address, not in the browser's storage. A fault among the hidden accounts is still noted in the header. Admins set the most tiles in one row for "Auto" under "Settings > Monitor screen" (default 10; 0 fits the screen). A narrow screen puts fewer in a row so the text stays readable.

Monitor mode installs as an app. With monitor mode or a monitor link open, pick "Install app" (Chrome, Edge) or "Add to Home Screen" (iPhone, iPad, Android) in the browser menu: it then opens full screen, without an address bar. Monitor mode itself is full screen and hides the address bar, so its row of buttons has "Install app" too (Chrome and Edge show the install prompt; on iPhone and iPad it explains the steps). An app installed from a monitor link opens the monitor link this browser opened last. A full install needs an HTTPS address; on plain http, use "Install page as app" or "Add to Home Screen" for a shortcut.

- Turn off the sleep of the monitor and of the computer. Over plain http the browser does not offer the Wake Lock API, so the page cannot keep the display awake; over https or on localhost it tries.
- **Marking "in use" on the wall.** Somebody who is signed in (`?board=1`) can mark every tile they may mark. It works exactly like the buttons in the list.
  - With a mouse, pointing at a tile shows "Start using", or "Extend" and "Stop" on one's own mark. The buttons also appear when they get the keyboard focus (Tab moves through them). A click elsewhere on the tile opens the account's details.
  - On a touch screen the tiles show no buttons, so that they stay readable. A tap on a tile asks a short question: "Start using <account>?", with "<name> is using it." when somebody else is. Confirming sets the mark at once. On one's own mark the question offers "Extend" and "Stop"; on an account that waits for its reset it says when the account opens again and offers "Notify when open" (or "Cancel notice"). "Show details" opens the account's details.
  - While a question or a button is open, or for 20 seconds after a tile was tapped, the pages do not turn and the page does not reload itself.
- **Signing in on a monitor link.** The controls that appear when the mouse moves have "Sign in to mark with your name". It signs in on the same screen and then shows the person's own monitor mode with the same provider filter; "Sign out" there leads back to the monitor link. This sign-in is short: it ends 8 hours later, or after 30 minutes without a change to a mark, and the screen then goes back to the monitor link. While it lasts, the controls show "Signed in on this screen" next to "Sign out". The link itself never gains a right: it still shows only what it showed before, and nothing can be changed through it.
- For unattended use, open the URL in the browser's own fullscreen (F11, or kiosk mode). The page reloads itself when a new version is deployed, and a reload ends the fullscreen that the button started.
- When the hub is unreachable a notice shows how old the data is; it disappears by itself.
- The page is dark by default. The light option is remembered separately from the normal page's theme.
