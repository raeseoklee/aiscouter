**English** | [한국어](ko/security.md)

# Security

[README](../README.md) | [Configuration](configuration.md) | [API](api.md) | Security | [Migration](migration.md) | [Automatic in-use](auto-inuse.md)

This page describes what protects credentials and usage data, what it does not protect against, and how the web login works inside.

> **Follow each provider's terms.** aiscouter shows usage; it is not a tool for sharing accounts. Sharing one personal subscription among several people is generally not allowed: use plans with a seat per person. aiscouter reads usage through the same endpoints the official apps use; use it only where your providers' terms allow.

## Contents

- [The two containers](#the-two-containers)
- [People and what they see](#people-and-what-they-see)
- [What the hub stores and sends](#what-the-hub-stores-and-sends)
- [General notes](#general-notes)
- [Passwords and tokens](#passwords-and-tokens)
- [Personal tokens](#personal-tokens)
- [Web login in detail](#web-login-in-detail)
- [Security notes for web login](#security-notes-for-web-login)
- [Provider adapters](#provider-adapters)

## The two containers

| Container | Can reach | Cannot reach |
|---|---|---|
| `hub` | The database (history, people, settings); everybody who opens the page; the mail server and webhooks you configure | Any saved login, the vendors, Docker |
| `worker` | All saved logins, the vendors, the hub | The history database, Docker |

Collecting and logging in share one container because both have to reach the same logins anyway: separate containers would add work without adding a boundary. What is kept apart inside the worker:

- Every account has its own process, so a crash or a hang stays with that account. This is isolation against faults, not against attacks: all of them run under the same uid (65534).
- The two tokens stay away from the vendor CLIs. Only the supervisor has them in its environment. It is the container's first process and makes itself non-dumpable (`prctl(PR_SET_DUMPABLE, 0)`) before it starts anything, so no other process of the same uid can read its memory or environment through `/proc` or `ptrace`. A child's environment is built from nothing and holds no token: the supervisor writes the one token the child needs into a pipe. The program files of supervisor, collectors and gateway are execute-only in the image (mode 0711), so the kernel starts them non-dumpable and there is no moment in which they can be read or traced. This was tested in a Linux container with a program in the place of a CLI that kept reading `/proc/*/environ` and `/proc/*/mem` of all processes and killed the 60 collectors again and again; it found no token. With ordinary readable program files the same test did find one.
- **A vendor CLI can reach every saved login.** It runs under the uid that owns the accounts volume, so it can read and change the files of all accounts, and it can end the other processes of the container. Run only CLI versions you trust.
- A command started with `docker compose exec worker ...` gets the container's environment, with both tokens, from Docker. `aiscouter-gateway login` is protected like the others; a shell is not, so a CLI that runs at the same time could read the tokens from it.
- A vendor CLI runs with a lower CPU priority, a process limit of 640 and the highest `oom_score_adj`, so it is what the kernel ends first when memory runs out. What was tested is in [Configuration](configuration.md#worker-environment).

No container gets the Docker socket. The one-off `tools` service (export, import, migration) has no network. It starts as root with four capabilities to write into your backup folder, and does all other work as uid 65534.

## People and what they see

One table in the hub lists every route with the right it needs, and one check runs before every handler. What is not granted is refused. A test goes through every route with every kind of requester: nobody, users without a grant, with a group grant and with a direct one, the owner of an account, a suspended person, an admin, a monitor link, the three program tokens, the two common passwords and an admin's preview. A second table goes through every route about groups with the manager of the group, the manager of another group, a plain member, a former manager, a suspended manager, somebody in no group and an admin, including a manager acting on an account of the whole installation, inviting an admin and adding somebody to another group (all refused).

| Requester | Sees | May change |
|---|---|---|
| Admin | Everything | Everything; accounts of other people can be renamed, paused, deleted and given to somebody else, but not logged in. Not their notices. |
| User | Team accounts allowed by a group or directly; their own accounts; accounts whose owner lets them look, without email address and error text | Their own accounts, who may look at them, their own notices, their own "in use" mark |
| Group manager | What a user sees | Besides what a user changes, for their groups only: the group's own team accounts (add, log in, rename, pause, delete, notices, anybody's "in use" mark), its members (add people who have joined, remove members who are not managers) and invites into the group as a user. Not roles, other groups, grants to other groups, own accounts of others, or settings. Of people outside the group only names, in the list for adding them. Of members only the name, the state and the role in the group: no address and no last visit. Of the log only entries about the group. |
| Monitor link | Team accounts: all, or those of its groups, also the groups' own ones. No email addresses. Somebody who signs in on its screen gets a short session of their own (see Sessions); the link gains nothing. | Nothing |
| View password, until an admin switches it off | All team accounts, without email addresses; of the "in use" marks only the names | Nothing |
| Login password | Nothing, once there is an admin | Nothing. Before that: everything there is, and the first admin |
| Preview ("see as this person") | What that person sees | Nothing |

- Filtering happens on the server, also for the sums in the weekly statistics. An account that somebody may not see answers 404, like one that does not exist. People's own accounts get random ids, because a numbered id would tell that the name is taken.
- **Sessions.** Signing in always creates a new random token, kept in an `HttpOnly`, `SameSite=Lax` cookie that is `Secure` over HTTPS. The database has only its SHA-256 hash. A session ends after 7 days without use, 30 days after signing in, at sign-out, and when the person is suspended, removed or gets a new password. A session started with "Sign in to mark with your name" on a monitor link is marked as such and ends 8 hours after signing in, or 30 minutes after the last change made with it (the screen's own refreshes do not count). The screen says "Signed in on this screen" next to "Sign out", and goes back to the monitor link when the session ends.
- **Passwords** of people have at least 10 characters and are stored as Argon2id hashes (19 MiB, 2 passes, a salt each).
- **Guessing** is held against the account first. From the tenth failure within 5 minutes on, that account has to wait, first 30 seconds, then twice as long each time, at most 5 minutes. A browser that signed in as this person before has its own count, so others who guess cannot keep the real person out. An unknown address behaves like a known one.
- **One address may be many people**, behind NAT, behind a proxy that is not configured, and always with Docker Desktop. So an address has a much higher limit: from 100 failures within 10 minutes on, every further one doubles the wait, up to one minute. It never stops somebody who is signed in, nor a known browser. While it lasts, others at that address cannot sign in for the first time or use the view password. A right password does not reset the count. If addresses do not tell people apart, the log marks failures with `shared`.
- **Allowed addresses**, if an admin sets them, are checked before everything else: before the page, signing in and the count of failures. The hub believes an address from [aiscouter-front](front.md) only together with the shared secret, and one from a reverse proxy only if the proxy is configured. The limit is an addition to signing in, not a replacement: addresses inside a network can be taken over, and everybody behind one NAT has the same.
- **The login password** can be tried at two places only, the set-up and the old unlock. Both exist only while no admin can sign in, every guess counts, and a monitor link cannot use them.
- **Work for the collector.** Nobody can bury it in work: deletions that are not finished count toward a person's limit of accounts, the number of accounts added per hour is limited, and a long list is handed over and reported in parts of 200.
- **Links** (invites, password resets, monitor links) are random 256-bit tokens, stored as hashes and shown once. The token is behind the `#` in the address, so no server or proxy logs it. Invites of an admin who is demoted, suspended or removed stop working.
- **A person's account with the login in it** can be made a team account by an admin. The person is always told, and the log of changes names both sides. A team account keeps its readable id when it becomes somebody's own; requests for it answer everybody else as if it did not exist.
- **Whoever runs the server** can technically reach all saved logins and the database. Tell people so before they register an account of their own.
- Without a certificate and over plain HTTP, passwords and session cookies can be read by whoever can listen on the network. The hub says so to admins once and does not refuse. With a certificate of its own it takes no password over plain HTTP any more. See [Address and HTTPS](configuration.md#address-and-https).
- The log of changes has sign-ins, failures (with the client's address, never with what was typed), and changes to people, access, accounts and settings. Only admins can read it; a group's managers read the entries about their group. It never has a secret.
- **Group managers.** Whether somebody manages a group is decided again inside the transaction of every change, so a manager who was demoted, suspended or removed meanwhile changes nothing. Leaving a group ends managing it, and the unused invites a manager made into the group stop working with the role. Accounts of a group get random ids, like a person's: a readable one would tell other groups which names exist. Notices of a group's accounts go to its members and to the chat channels admins allowed for it, never to anybody outside. A manager learns no address: members come without email and last visit, and an invite to an address that is registered or invited already is refused with the same answer (409 `invite_refused`) in both cases; admins get the exact reason. A manager may add or remove members 30 times and create 10 invites per hour (429 `too_many_changes`); every change is in the log. An invite or an addition into several groups is refused as a whole if one of them is not the requester's. An invite always makes a user. Its groups are checked again when it is accepted: groups the maker no longer manages are left out, and with none left the invite has expired (410 `invite_groups_gone`). Losing the role in a group takes that group out of the manager's open invites. A manager sees an invite that also puts into other groups only with their own groups, cannot renew it, and cancelling it takes out only their groups.
- **"Notify when open".** A person can watch only accounts they see; for an account they do not see, or one that does not exist, the answer is the same (403). Only that person sees their watches. The notice goes to their own list, and by mail if they take mail copies, never to a channel. A watch is removed without a notice when the person loses sight of the account, is suspended or deleted, or the account is deleted. At most 20 watches per person and 120 changes per hour. Watches are local to the installation and not part of a backup.
- **Help.** `/help` serves the same page as `/`. The manual is text in the page with nothing secret; which manual opens follows the role and grants nothing. It is not offered in monitor mode or on a monitor link.

## What the hub stores and sends

- Webhook addresses and the mail password are stored in the database as they are, because the hub needs them. The API never gives them back: it shows the host, and whether a password is set. They are part of a full (encrypted) export only. Protect the `hub-data` volume accordingly.
- If the mail server or the mail user is changed, the stored mail password is deleted unless a new one is given.
- Notices contain account names, what is wrong and a link. They never contain an email address or a token, and formatting characters and mentions in names are made harmless.
- Google Chat webhooks go only to `chat.googleapis.com`, Slack webhooks only to `hooks.slack.com` (or `hooks.slack-gov.com`), and Teams webhooks only to the hosts Microsoft uses for Workflows (under `api.powerplatform.com`, `logic.azure.com` and their national clouds). Other webhooks go to public addresses over HTTPS; private ones need permission for that webhook, and link-local addresses (where cloud machines keep credentials) are never used. The address is checked when it is resolved, at every message, and exactly that address is used. Redirects are not followed.
- Whoever can read a chat space or channel sees the names and usage of the team accounts sent there.

## General notes

- Vendor tokens never leave the accounts volume, except in a full export, which is encrypted. A collector sends only usage numbers, the account label and the email address to the hub, and never logs tokens.
- One credential has one owner. Do not share a credential file between machines or people.
- Until the first admin exists, hub read endpoints are open unless `AISCOUTER_VIEW_PASSWORD` is set. Without it, the page shows account email addresses to anyone who can reach the port. The default publish address is `127.0.0.1`.
- Hub and worker talk plain HTTP with a bearer token. That is meant for one host or one compose network, not for the internet. Put a TLS proxy in front for anything else.
- Known limit: a holder of the ingest token can post usage for any account of the registry, read the list of account ids, and report a deletion as finished. It cannot add, change or delete accounts (unless `AISCOUTER_OPEN_INGEST=1`).
- Deleting an account removes its directory, after checking that it is a real direct child of the accounts directory; symbolic links are never followed. Deleted ids stay blocked, so a late snapshot cannot bring an account back.
- Responses carry `nosniff`, `no-store`, `X-Frame-Options: DENY` and `Referrer-Policy: no-referrer`, and the page has a restrictive Content-Security-Policy.
- Both containers run with `cap_drop: ALL`, `no-new-privileges` and a read-only root filesystem.
- A full export is encrypted with XChaCha20-Poly1305 under a key derived from your passphrase with Argon2id (64 MB, 3 passes). Anyone with the file and the passphrase can use your logins. The backup from the page is not encrypted: it has no logins, password hashes or other secrets, but names, email addresses and usage.

## Passwords and tokens

| Setting | Used for | Who needs it |
|---|---|---|
| `AISCOUTER_TOKEN` | The collectors and their supervisor talking to the hub | Hub and worker (compose passes it on) |
| `AISCOUTER_VIEW_PASSWORD` | Viewing the team accounts, until an admin switches it off | People who only look |
| `AISCOUTER_LOGIN_PASSWORD` | Setting up the first admin; until then also managing accounts and logins | Whoever installs the hub |
| `AISCOUTER_GATEWAY_TOKEN` | The login gateway talking to the hub | Hub and worker; inside the worker only the gateway process gets it |
| `AISCOUTER_ADMIN_TOKEN` | Deleting accounts from scripts | Operators |

Passwords need at least 12 characters and the hub refuses to start otherwise. Tokens need at least 16 characters and must not be `change-me`. The gateway token must differ from the ingest token and the admin token, and the login password must differ from the view password. Failed password attempts, for the view password or the login password, are throttled per client address (the socket peer; a forwarded address counts only from a proxy in `AISCOUTER_TRUSTED_PROXIES`); see [above](#people-and-what-they-see).

## Personal tokens

People make personal tokens for [automatic in-use](auto-inuse.md) under "Automatic in-use" in the menu with their name.

- A token can do two things only: read what its person may see (accounts and their usage) and set or clear that person's own in-use marks on accounts they may mark. It cannot name another person. It works only on `POST /api/v1/inuse/ping` and `POST /mcp`; every other endpoint refuses it, and those two endpoints refuse sessions and every other credential.
- The hub stores a SHA-256 hash of the token, never the token. The page shows the token once, when it is made. Each person has at most 5 tokens.
- A token is made only with the person's password typed again, and never from a session signed in on a wall screen. Tokens do not expire; the page shows when each was last used. A new password (changed or reset) revokes all of the person's tokens, and so does suspending or deleting the person; resuming does not bring them back. The person or an admin can revoke a token at any time. Making and revoking tokens is in the history.
- The allowed address ranges apply. Each token may send 120 reports and 240 MCP requests an hour.
- A report about an account that does not exist, is ambiguous or that the person may not see does nothing, and the answer is the same 204 in every case.
- Tokens are local to the installation: backups do not contain them, and restoring a backup removes them.
- To match reports, the collector now also keeps the organization uuid (Claude) or the ChatGPT account id (Codex) of each account. The hub never shows it.

The hook scripts read only the identifier they need: `oauthAccount.emailAddress` and `organizationUuid` from `.claude.json`, and only `account_id` from Codex's `auth.json`. They never read or send the token fields of those files. The scripts keep the personal token in `~/.aiscouter-hook`, readable by its user only (`chmod 600`, or an ACL for the user on Windows). The sh script passes it to `curl` on standard input, not on the command line. Both scripts use the token only if it has the shape `asc_<hex>` and the address only if it is a plain `http://` or `https://` address; otherwise they do nothing.

The setup commands ask for the token with hidden input, so it stays out of the shell history and of process lists. They check the downloaded script against the SHA-256 the hub computes for it and install nothing on a mismatch. Over plain http the page itself could be changed on the way, so the panel says to run the setup only on a trusted network; https is better. The MCP configuration refers to the environment variable `AISCOUTER_TOKEN` instead of holding the token.

In MCP tool results, names typed by people (accounts, people) appear in the text cut to 40 characters, without control characters, line breaks or brackets; the raw values are only in `structuredContent`. An automatic mark never runs more than `auto_inuse_max_hours` (default 12) without an action by hand.

## Web login in detail

aiscouter does not implement the vendors' OAuth flows. The official CLI does the login; the dashboard shows what the CLI prints and sends what you type to it.

1. The browser asks the hub to start a login for the account (`POST /api/v1/login/start`). Sessions live only in the hub's memory. Up to `AISCOUTER_LOGIN_MAX_SESSIONS` (default 4) run at the same time, at most one per account: a second start for the same account answers 409 with that session's id, and the page attaches to it. Input is accepted only once the session is `running`.
2. The login gateway, a process in the worker container, long-polls the hub with `AISCOUTER_GATEWAY_TOKEN`; the ingest token is not accepted there. It runs every session on its own worker thread, up to `AISCOUTER_LOGIN_MAX_SESSIONS`, and keeps polling while they run. Each poll carries the ids of the sessions it is still running. The hub fails a `running` session that the gateway no longer reports (15 seconds after it started running), and fails all running sessions once the gateway has not polled for 60 seconds. The account directory `/accounts/<account_id>` must be a real direct child of `/accounts`, not a symlink; the gateway creates it if it is missing.
3. The gateway writes a lock file into the account directory. The collector skips vendor calls while it exists, so nothing refreshes or rewrites the credential mid-login. It creates a private directory under `AISCOUTER_WORK_DIR` (`/work` in the worker image, mode 0700, random name) and a private HOME under `/tmp`, and runs `claude auth login` (`CLAUDE_CONFIG_DIR=<private dir>`) or `codex login --device-auth` (`CODEX_HOME=<private dir>`) under a 500-column pseudo-terminal. The config directory is kept out of `/tmp` because the Codex CLI cannot create its helper binaries when `CODEX_HOME` is under the system temp directory. Concurrent sessions share no files: each has its own lock, config directory, HOME and pseudo-terminal. The child's environment is built from scratch and nothing is inherited from the gateway; it holds only `PATH`, `HOME=<private home>`, `TERM`, `NO_COLOR=1`, `BROWSER=/bin/false`, `LANG` and the two directory variables. The gateway is non-dumpable, so the child, which runs as the same uid, cannot read its token; see [The two containers](#the-two-containers).
4. CLI output is stripped of terminal escape codes, passed through a redaction filter and streamed to the hub. The filter covers bearer-token-like strings, JWTs, `sk-ant-` keys and `access_token`, `refresh_token` and `id_token` URL parameters; authorize URLs are left intact. The dashboard shows the output with clickable links and, for Codex, a copy button for the device code. Lines typed in the dashboard go to the CLI's stdin. Echoes of typed lines are masked: the whole line and every `#`- or whitespace-separated segment of 8 or more characters, and a partial line that is still a prefix of such a segment is held back until it completes.
5. When the CLI exits with code 0 and the expected credential file (`.credentials.json` or `auth.json`) exists in the private directory as a non-empty regular file, the gateway copies that one file into `/accounts/<id>/` as opaque bytes, never parsed. It writes a temporary file opened with `O_CREAT|O_EXCL|O_NOFOLLOW` (mode 0600), fsyncs it, renames it over the final name (a symlink planted there is replaced, never followed) and fsyncs the directory. The private directories are always deleted afterwards, whether the login succeeded, failed, was cancelled, timed out or was interrupted by SIGTERM (SIGTERM stops every running session this way before the gateway exits). Then the lock is removed and the result is reported. If the gateway itself was killed, the next one removes what was left behind when it starts. The collector picks the new credential up within a few seconds.

Requirements and day-to-day use are in [Configuration](configuration.md#web-login-requirements); the endpoints are in [API](api.md#web-login-browser-side).

## Security notes for web login

- The worker can read and write every account's login and has internet access. Compromising it, or the pinned CLI packages in its image, exposes all accounts. The limits above and in `compose.yaml` (2560 MB of memory, 1024 processes, `/tmp` and `/work` as 256 MB tmpfs mounts; neither is `noexec`, because the CLIs could not be run to check that they still work) reduce the damage but do not remove this risk.
- Until the first admin exists, anyone who knows the login password can add, change and delete accounts, start a login for any of them and see its output. This paragraph and the next one no longer apply afterwards.
- The unlock token is a bearer credential for the same actions. It sits in the browser's `localStorage` for a short time: 10 minutes after the last login action by default, never more than 8 hours. Anyone with access to that browser profile during that time can manage accounts, start logins and see their output without knowing the password. The token cannot read credential files (the hub never has them) and does not reveal the password. The hub keeps only its SHA-256 hash in memory, for at most 32 live tokens, and a hub restart revokes all of them. Use "Lock" when you are done, especially on a shared computer. Wrong passwords on `/login/unlock` count toward the per-address limiter.
- Viewers with only the view password can see usage, labels and email addresses but cannot manage accounts, start logins, poll or send input (403). The login password also opens the read side.
- The pasted authorization code (Claude) and the device code (Codex) pass through the hub over the compose network, and the link between browser and hub is plain HTTP unless you put a TLS proxy in front. Both codes are single-use and short-lived, and the CLI holds the PKCE verifier, so a captured code alone is of little use. Still, prefer a trusted network.
- An API key (OpenRouter, LiteLLM) is typed on the page and takes the same way as a pasted code: through the memory of the hub to the gateway, which writes it to the account's directory (mode 0600). It is never stored in the database, logged or sent back. Unlike a code it stays valid, so enter keys over HTTPS. The collector sends it only to OpenRouter, or to the LiteLLM address an admin had set when it was saved, and follows no redirects.
- The hub never has the Docker socket and never sees the token of a vendor login. The gateway copies the credential file as opaque bytes and never parses, logs or forwards it. Session text, typed lines and codes are kept in memory only and never logged. The gateway has its own token; collectors never receive it, and a leaked ingest token cannot drive login sessions.
- The dashboard hides the "open link" button and shows a warning for login links whose host is not a known vendor login domain (`claude.ai`, `claude.com`, `platform.claude.com`, `console.anthropic.com`, `auth.openai.com`, `chatgpt.com`, `openai.com`, or a subdomain of these).
- The browser-side login and account management endpoints require credentials, a `X-Aiscouter-Request: 1` header and, on every request that changes something, a JSON content type. A cross-site page cannot send these without a CORS preflight, and the hub never enables CORS. `GET /login/config` takes the view password, the login password or an unlock token; `/login/unlock` takes the login password in the body; all other login endpoints take the login password as Basic auth or a valid unlock token.

## Provider adapters

The Codex adapter also reads the count and expiry dates of an account's usage-reset credits. This is strictly read-only: nothing in aiscouter can use a credit, and the credit ids are never stored or forwarded. Claude does not give this information to this kind of client.

The adapters for Claude and Codex use undocumented, unofficial endpoints. They may change or break at any time and may be restricted by the providers' terms of service. Other providers can be added behind the `Provider` trait. The adapters are meant only for monitoring accounts you own; use them at your own risk and never to reach accounts that are not yours.
