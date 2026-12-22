<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo/logo-dark.svg">
  <img src="assets/logo/logo-light.svg" alt="aiscouter" width="280">
</picture>

aiscouter is a self-hosted dashboard for people and teams who use Claude Code and Codex: it shows the usage limits (5-hour and weekly rate limits), reset times and in-use marks of many Claude and ChatGPT/Codex subscription accounts on one page.

**English** | [한국어](README.ko.md)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/list-dark.webp">
  <img src="docs/images/list-light.webp" alt="The aiscouter dashboard in list view with demo data">
</picture>

> **Follow each provider's terms.** aiscouter shows usage; it is not a tool for sharing accounts. Sharing one personal subscription among several people is generally not allowed: use plans with a seat per person. aiscouter reads usage through the same endpoints the official apps use; use it only where your providers' terms allow.

## What it does

- Shows every account at once, with its 5-hour and weekly usage side by side, in a list or as cards.
- Counts down to each reset, and tells you when a used-up account opens again.
- Forecasts when a limit runs out: if an account would hit its limit before the reset at its recent pace, the list, the cards and monitor mode show the expected time, for example "Out ~16:40".
- Marks accounts that have no 5-hour limit as not applicable instead of showing 0%.
- Shows the weekly use of a single model (for example "Fable 40%") as a small line next to the weekly figure, and, for Codex, the usage-reset credits an account still holds (count and expiry). Both are information only: aiscouter never uses a credit.
- Shows API keys of OpenRouter and LiteLLM beside the subscriptions: money spent, budget, and when the budget starts again. One key is one account.
- Adds, renames, pauses and deletes accounts on the web page; no files to edit.
- Lets people sign in by themselves. Admins invite them, put them in groups and decide which team accounts they see; everybody can add accounts of their own, which only they and the admins see. Accounts of one's own are named in blue.
- Lets a group have team accounts of its own, run by group managers whom an admin chooses: they add and log in the group's accounts, set their notices and manage the group's members, and nothing else. A manager of several groups invites a new person, always as a user, into all of them or the ones they tick.
- Shows who is working on which team account right now ("in use"): one's own mark is a blue chip with "me" and the time left, other people's a grey chip with their initials and names. Each row has "Start using", and on one's own mark "Extend" and "Stop". The mark switches off by itself, and can be set from monitor mode too.
- "Notify when open": on an account that is used up, a person can ask for one notice when it can be used again (in the app, and by mail if mail is set up). The button then reads "Notice set · Cancel"; pressing it again cancels the notice. One person can wait for up to 20 accounts.
- Can set that mark by itself: a hook for Claude Code and Codex on people's own computers (Windows, macOS, Linux) reports which account they use, and an MCP endpoint lets an assistant ask for usage and mark accounts. One command installs the hook and, if you agree, adds it to the Claude Code and Codex settings; one command removes it. For Claude Code there is also a plugin. See [Automatic in-use](docs/auto-inuse.md).
- Tells you when an account needs a new login or comes close to its limit: on the page, in Google Chat, Slack or Microsoft Teams, by webhook or by mail.
- Logs accounts in from the same page, using the vendors' official command-line tools; aiscouter never handles the OAuth flow itself.
- Handles several logins at the same time.
- Has a monitor mode for a wall display: every account on one screen, no email addresses, opened by a link that needs no sign-in and can be revoked. Somebody who signs in on it can mark an account as in use from the wall: with a mouse the buttons appear when a tile is pointed at; on a touch screen a tap on a tile asks first, for example "Start using …?".
- Works on small screens: below 1200 pixels the list keeps four columns and filters and sort move into one "Filter & sort" button; below 600 pixels each account is one block and its details open full screen.
- Has a manual with a table of contents at `/help` (the question-mark button). Admins get the admin manual and can switch to the user manual, group managers the user manual with a chapter for their group, users the user manual. Monitor mode and monitor links do not show it.
- Reports how well subscriptions are used over the last 4, 8 or 12 weeks, per account and per group: which have room to spare, which are too small, and, with a monthly price entered, the unused share of it for reference. Admins see everything, group managers their own group. CSV download.
- Adds weekly statistics: consumption per day, limit hits and an hourly heatmap.
- Runs one small process per account, so a problem with one account never stops the others.
- Moves to another machine with one encrypted file, logins and history included.

## Screenshots

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/cards-dark.webp">
  <img src="docs/images/cards-light.webp" alt="The dashboard in card view with demo data">
</picture>

*Card view: the same accounts, one card each.*

<img src="docs/images/monitor.webp" alt="Monitor mode with demo data">

*Monitor mode: every account on one screen for a wall display.*

<img src="docs/images/login.webp" alt="The login dialog showing the output of the official command-line tool">

*Login dialog: the official tool's output is shown on the page and you paste the code back.*

<img src="docs/images/accounts.webp" alt="A user's own accounts with demo data">

*Own accounts: add, rename, pause, log in or delete them.*

<img src="docs/images/admin.webp" alt="The admin console with demo data: a team account, who can see it and who is using it">

*Admin console: people, groups, team accounts, monitor links, notices, settings and a history of changes.*

<img src="docs/images/group.webp" alt="The group console of a group manager with demo data: the group's team accounts and who is using one">

*Group console: a group manager's accounts, people, notices and history, for their group only.*

<img src="docs/images/auto.webp" alt="The Automatic in-use panel with a personal token and the setup commands, with demo data">

*Automatic in-use: personal tokens and the commands that set up the hook on one's own computer.*

<img src="docs/images/help.webp" alt="The help screen: the manual with its table of contents">

*Help: the manual for one's role, with a table of contents.*

<img src="docs/images/signin.webp" alt="The sign-in page" width="480">

*Sign-in: an email address and a password, after an invite.*

<img src="docs/images/mobile.webp" alt="The dashboard on a phone" width="260">

*On a phone, each account is one block. A tap opens its details full screen.*

The screenshots use generated demo data. Open `/?demo=1` on your own hub to see the same.

## Quick start

You need Docker with the Compose plugin, on Linux or macOS (Windows: Docker Desktop works too). The prebuilt images for `linux/amd64` and `linux/arm64` come from GitHub Container Registry, so nothing is built and no clone is needed.

**1. Get the files.** Make a folder and download the compose files and the example settings of the latest release:

```sh
mkdir aiscouter && cd aiscouter
base=https://github.com/raeseoklee/aiscouter/releases/latest/download
curl -fsSLO "$base/compose.yaml" -fsSLO "$base/compose.release.yaml" -fsSL -o .env "$base/env.example"
printf '\nCOMPOSE_FILE=compose.yaml:compose.release.yaml\nAISCOUTER_VERSION=latest\n' >> .env
```

The last line makes every `docker compose` command in this folder use the prebuilt images (`compose.release.yaml`). On Windows, separate the two files in `COMPOSE_FILE` with `;` instead of `:`.

**2. Fill in `.env`.** Three values are needed: `AISCOUTER_TOKEN`, `AISCOUTER_LOGIN_PASSWORD` and `AISCOUTER_GATEWAY_TOKEN`.

```sh
openssl rand -hex 24       # run twice: AISCOUTER_TOKEN and AISCOUTER_GATEWAY_TOKEN
```

- `AISCOUTER_TOKEN` and `AISCOUTER_GATEWAY_TOKEN` are secrets between the containers. You never type them. At least 16 characters, and they must differ.
- `AISCOUTER_LOGIN_PASSWORD` is the password that sets up the first admin. At least 12 characters. Once there is an admin it has no rights any more.

Weekly statistics use a fixed offset of UTC+9 unless you change `AISCOUTER_UTC_OFFSET_MIN` (minutes east of UTC).

**3. Start it.**

```sh
docker compose pull && docker compose up -d
```

Open <http://localhost:8080>. The hub is published on `127.0.0.1` only. To reach it from other computers, set `AISCOUTER_BIND=0.0.0.0` in `.env` and also set `AISCOUTER_VIEW_PASSWORD`, the password for looking at the page (at least 12 characters, different from the login password).

**4. Create the first admin.** Press "Create the first admin" on the page (or open `/setup`), type the login password from `.env`, then your name, email address and a password of your own. The admin console opens.

**5. Add your accounts.** Under "Team accounts" press "Add team accounts", choose Claude or Codex and type one name per line. Then press "Log in now": open the link the official tool prints, approve the account on the vendor's page, and paste the code back (Claude) or enter the device code there (Codex). Usage appears a few seconds later.

**6. Invite people.** Under "Users" press "Invite", enter an address and choose groups. The link that appears is shown only once, works once and for 7 days: copy it and pass it on, or let the hub mail it if a mail server is set up. What somebody sees is decided by their groups, or account by account.

To look around first, open `/?demo=1` on your hub: made-up data, with people, account management and logins simulated. `/?demo=1&as=user` shows it as a user sees it.

**A fixed version.** `AISCOUTER_VERSION=latest` follows each new release when you pull. To stay on one release, set its number instead, for example `AISCOUTER_VERSION=0.1.0` (the [releases](https://github.com/raeseoklee/aiscouter/releases) list them; `0.1` follows the fixes of 0.1).

### Upgrade

Back up first ("Accounts", then "Download backup" on the page, or `docker compose run --rm tools export --no-credentials`; see [Backup](docs/migration.md#backup)). Read the notes of the new release, then:

```sh
docker compose pull && docker compose up -d
```

With a fixed version, change `AISCOUTER_VERSION` in `.env` first. The database is upgraded at the first start of the new version.

Upgrading from a version without sign-in? Everything works as before until you create the first admin. The set-up then asks whether colleagues may go on looking with the view password.

Coming from the version with `accounts.txt`? Read [Migration](docs/migration.md#upgrading-from-one-container-per-account) before you start the new version.

### Other ways to install

**Binaries.** Each [release](https://github.com/raeseoklee/aiscouter/releases/latest) has an archive per platform: `aiscouter-x86_64-unknown-linux-musl.tar.gz`, `aiscouter-aarch64-unknown-linux-musl.tar.gz` (static Linux binaries), `aiscouter-aarch64-apple-darwin.tar.gz` and `aiscouter-x86_64-apple-darwin.tar.gz` (macOS). Each has `aiscouter-hub`, `aiscouter-agent`, `aiscouter-gateway`, `aiscouter-tools` and `aiscouter-front`. Check the download against `SHA256SUMS`:

```sh
base=https://github.com/raeseoklee/aiscouter/releases/latest/download
target=x86_64-unknown-linux-musl     # or aarch64-unknown-linux-musl, aarch64-apple-darwin, x86_64-apple-darwin
curl -fsSLO "$base/aiscouter-$target.tar.gz" -fsSLO "$base/SHA256SUMS"
sha256sum --ignore-missing -c SHA256SUMS        # macOS: shasum -a 256 --ignore-missing -c SHA256SUMS
tar -xzf "aiscouter-$target.tar.gz"
```

Then follow [Running without Docker](docs/configuration.md#running-without-docker). Logging in accounts needs the vendors' CLIs (`claude`, `codex`) in `PATH`. With the GitHub CLI you can also check where an archive was built: `gh attestation verify aiscouter-$target.tar.gz --repo raeseoklee/aiscouter`.

**From source.** Clone the repository and build the images yourself (Rust is not needed on the host):

```sh
git clone https://github.com/raeseoklee/aiscouter.git && cd aiscouter
cp .env.example .env       # fill in the three values as in step 2
docker compose up -d --build --remove-orphans
```

Without `COMPOSE_FILE` in `.env`, `compose.yaml` builds the images `aiscouter-hub:local` and `aiscouter-worker:local`. To upgrade, `git pull` and run the same command.

### Let an AI agent set it up

A coding agent that can run commands on the server (any agent will do) can do the steps above for you. Paste this prompt, replace the parts in angle brackets and stay at the keyboard. More prompts (update, HTTPS, automatic in-use, a failing collector) are in [Let an AI agent set it up](docs/agent-setup.md).

```text
Install aiscouter on this machine with Docker Compose and the prebuilt images of the latest release, in <install-folder>.
Follow only the commands in README.md ("Quick start", from https://github.com/raeseoklee/aiscouter) and docs/configuration.md.
Never print, log or invent a secret: write AISCOUTER_TOKEN and AISCOUTER_GATEWAY_TOKEN with `openssl rand -hex 24`
straight into .env and tell me only that they are set. Ask me how to set AISCOUTER_LOGIN_PASSWORD; never show it here.
Ask me before changing ports, AISCOUTER_BIND or firewall rules, and before deleting or overwriting any volume,
data folder, container or image. Never run `docker compose down -v`.
I create the first admin in the browser and log in the Claude and Codex accounts on the page myself;
never ask for or copy vendor credentials.
Start it with `docker compose pull && docker compose up -d`.
Finish by checking that /healthz answers ok, `docker compose ps` shows hub and worker running and the page opens,
then list what I do next.
```

## How it works

```mermaid
flowchart LR
  B["Browser"]
  subgraph hub["Container: hub"]
    H[("Page, API and SQLite")]
  end
  subgraph worker["Container: worker"]
    S["Supervisor"]
    A["One collector per account"]
    G["Login gateway"]
    S --> A
    S --> G
  end
  L[("Saved logins")]
  V["Vendor services"]
  B <-->|dashboard and API| H
  H -->|account list| S
  A -->|snapshot| H
  H <-->|login sessions| G
  A -->|usage request| V
  G -->|official CLI login| V
  A --- L
  G --- L
```

There are two containers. The **hub** serves the page and the API and stores the account list and the history in SQLite. It never sees a login. The **worker** is the only one that can reach the saved logins. Its supervisor follows the hub's account list and runs one collector process per account, plus the login gateway.

Each collector asks the vendor for its account's usage every few minutes and posts a snapshot to the hub. When a request fails it reports the failure as a status, and the hub keeps showing the last good numbers. If a collector crashes, only that one is restarted. If the hub is down, the collectors go on with the last account list they know. For logins started from the page, the gateway runs the vendors' official command-line tools in a pseudo-terminal and relays their output through the hub to your browser.

## People

- **Admins** invite people, form groups and decide who sees which team account. "View as this user" in the admin console shows the page exactly as that person sees it, without being able to change anything.
- **Users** see the team accounts they were given and the accounts they added themselves. They can mark a team account as "in use" with "Start using", in the list or in monitor mode; the others see the name. "Extend" moves the end later and "Stop" ends it. One's own mark is a blue chip, other people's a grey chip. The mark informs, it locks nothing, and it goes out by itself (after 3 hours unless an admin sets another time).
- **Group managers** are members of a group whom an admin chose. Under "Manage group" they add, log in, rename, pause and delete the group's own team accounts, set their notices, clear "in use" marks on them, and add, remove or invite the group's members (as users). A manager of several groups chooses with checkboxes which of them an invite, or an added person, goes into. They see nothing of other groups and change nothing of the installation.
- **Own accounts.** Everybody, admins included, can add accounts of their own under "My accounts". They are visible to that person and to the admins. The owner can let groups they belong to, or everybody, look at the usage; the login is never passed on. An admin can turn a team account into somebody's own one and the other way round, without a new login; the person is told.
- **The logins** of these accounts are stored on the server, and the page says so before anything is added.

More in [Configuration](docs/configuration.md#people-and-permissions).

## Notices

Admins set the notices for team accounts in the admin console under "Notifications"; everybody sets those for their own accounts under "My notices" in the menu with their name. There are two kinds: something has to be done (a login expired, collection stopped), and a limit comes close (from 95 % of the weekly limit, adjustable). They arrive under the bell on the page and, if you want, in Google Chat, Slack or Microsoft Teams, at a webhook or by mail.

For a chat, create a webhook there: in Google Chat under Space settings, Apps & integrations, Webhooks; in Slack under Incoming Webhooks of your app; in Teams with the Workflows app. Add it under "Where to send" and choose it as a recipient. "Send a test" shows at once whether it works.

More in [Configuration](docs/configuration.md#notices).

## Monitor mode

For a wall display, create a link in the admin console under "Monitor links" and open it in the browser of the display. It needs no sign-in, shows all team accounts or those of one group, and survives a reload. Like an invite it is shown only once; "New link" replaces it and "Revoke" ends it.

For yourself, press "Monitor mode" in the page header, or open `http://<hub>:8080/?board=1`. The page shows every account at once and never scrolls. If the text would get too small it rotates pages every 15 seconds. Pick the size with "Small / Auto / Large", which appears when the mouse moves or the screen is tapped. "Auto" (the default) follows the zoom of the system and the browser and keeps the text from getting smaller than readable, turning pages when the accounts do not fit. "Small" puts every account on one screen even if the text gets small; "Large" shows everything bigger. The choice is kept in that browser; `size=small` or `size=large` in the address sets it too. Esc leaves it (not with a monitor link). Signed-in people mark accounts from the tiles: with a mouse, point at a tile to see "Start using", "Extend" and "Stop"; on a touch screen, tap a tile and confirm the short question it asks. For an account that waits for its reset the question offers "Notify when open". To show only one provider, add `&provider=claude` or `&provider=codex` to the address (with a monitor link `?provider=claude`, before the `#`; any other value shows all); each monitor can keep its own bookmark. The switch that appears when the mouse moves changes it too, and the choice stays in the address, not in the browser's storage. A fault among the hidden accounts is still noted in the header. Admins set the most tiles in one row for "Auto" under "Settings > Monitor screen" (default 10; 0 fits the screen). A narrow screen puts fewer in a row so the text stays readable.

Monitor mode installs as an app. With monitor mode or a monitor link open, pick "Install app" (Chrome, Edge) or "Add to Home Screen" (iPhone, iPad, Android) in the browser menu: it then opens full screen, without an address bar. Monitor mode itself is full screen and hides the address bar, so its row of buttons has "Install app" too (Chrome and Edge show the install prompt; on iPhone and iPad it explains the steps). An app installed from a monitor link opens the monitor link this browser opened last. A full install needs an HTTPS address; on plain http, use "Install page as app" or "Add to Home Screen" for a shortcut.

- Turn off sleep for the monitor and the computer. Over plain HTTP the browser does not offer the Wake Lock API, so the page cannot keep the display awake.
- For unattended use, open the URL in the browser's own fullscreen (F11, or kiosk mode). The page reloads itself after an update, which ends the fullscreen that the button started.

More in [Configuration](docs/configuration.md#monitor-mode).

## Good to know

- The usage and token endpoints of the vendors are undocumented and may change or break at any time, and the vendors' terms of service may restrict them. Use aiscouter only for accounts you own, not to share an account and not to get around limits.
- One login belongs to one place. Never copy a desktop login into the volume, and never run two installations on the same logins: refresh tokens rotate, and two users of one login invalidate each other.
- Tokens from `claude setup-token` do not work, because they lack the scope needed to read usage. Use the login from the page.
- Hub and worker talk plain HTTP. Keep it on a trusted network, or put a TLS proxy in front.

## FAQ

### How can I see the usage limits of several Claude accounts in one place?

Run aiscouter on a server (two Docker containers, see [Quick start](#quick-start)) and add each account on its web page. You log each account in from the same page with the vendor's official command-line tool. aiscouter then asks for each account's usage every few minutes (every 5 minutes by default) and shows the 5-hour and weekly use of all accounts side by side, with the time to each reset.

### When does the Codex weekly limit reset?

Each account has its own reset time, set by the vendor. aiscouter shows the reset time that the vendor reports for each account's 5-hour and weekly window, counts down to it, and tells you when a used-up account opens again. You can also ask for one notice when it opens ("Notify when open").

### Does aiscouter store my Claude or OpenAI credentials?

Yes, on your own server and nowhere else. The logins made from the page stay in the worker's accounts volume. The hub, which serves the page, never sees them, and collectors send only usage numbers, the account label and the email address to the hub. A full export, which includes the logins, is encrypted. Whoever runs the server can technically reach the saved logins, and the page says so before anyone adds an account. See [Security](docs/security.md).

### Can my team see who is working on which account?

Yes. An admin decides which team accounts each person or group sees. On a team account, "Start using" shows the team who is working on it and until when; the mark switches off by itself. With the hook for Claude Code and Codex, the mark comes on by itself while someone works ([Automatic in-use](docs/auto-inuse.md)). Monitor mode shows all of this on a wall display.

### Does it work with Claude Code and Codex CLI?

Yes. It reads the usage of Claude subscription accounts and ChatGPT accounts used with Codex. A small hook for Claude Code and Codex, which one command installs on Windows, macOS or Linux, reports which account is in use. An MCP endpoint lets Claude Code or Codex ask for the usage of accounts and set the in-use mark. For Claude Code there is also a plugin. Tokens from `claude setup-token` do not work, because they cannot read usage.

### Is aiscouter a tool for sharing accounts or getting around limits?

No. It only shows usage. Sharing one personal subscription among several people is generally not allowed by the providers; use plans with a seat per person. It does not pool accounts, switch accounts for you or raise any limit. Use it only for accounts you own, and follow the vendors' terms of service ([Good to know](#good-to-know)).

### Can I run it without Docker?

Yes. See [Configuration](docs/configuration.md#running-without-docker).

### Is it affiliated with Anthropic or OpenAI?

No. aiscouter is an independent open-source project. It is not affiliated with, endorsed by or sponsored by Anthropic or OpenAI. Claude, Claude Code, ChatGPT and Codex are trademarks of their owners and are used here only to name the services.

### What does it cost, and what is the license?

aiscouter is free and open source under the [MIT License](LICENSE). You need a server to run it and the subscriptions you want to watch.

## Documentation

| Page | Contents |
|---|---|
| [Configuration](docs/configuration.md) | Managing accounts, people and settings, every environment variable, logging in, small screens, help, demo and monitor mode |
| [Real client addresses](docs/front.md) | `aiscouter-front` for Docker Desktop: what it is for, how to install it |
| [Automatic in-use](docs/auto-inuse.md) | Personal tokens, the hook for Claude Code and Codex (setup, uninstall, versions), the Claude Code plugin, the MCP endpoint |
| [Migration and backup](docs/migration.md) | Upgrading from one container per account, moving to another machine, backups, notes per operating system |
| [API](docs/api.md) | Endpoints, account management, snapshot rules, how consumption is counted, web login endpoints |
| [Security](docs/security.md) | What each container can reach, how logins are protected, web login internals, limits |
| [Let an AI agent set it up](docs/agent-setup.md) | Copy-ready prompts for a coding agent: fresh install, update, HTTPS, automatic in-use, a failing collector |
| [llms.txt](llms.txt) | A short map of this project for AI assistants and search engines |

## Development

The workspace has four crates: `core` (shared types), `agent`, `hub` and `gateway`. Rust 2021, stable toolchain.

```sh
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets
```

To run it without Docker, see [Configuration](docs/configuration.md#running-without-docker).

## Credits

- The page is set in [Pretendard](https://github.com/orioncactus/pretendard) 1.3.9, Copyright 2021 Kil Hyung-jin, SIL Open Font License 1.1 (`crates/hub/web/fonts/`, served unmodified).
- The wordmark outlines in `assets/logo/` are based on the Outfit typeface, Copyright 2021 The Outfit Project Authors, SIL Open Font License 1.1.
- The Claude and Codex icons come from the MIT-licensed [lobehub icons](https://github.com/lobehub/lobe-icons) package.
- aiscouter is not affiliated with Anthropic or OpenAI. Claude, Claude Code, ChatGPT and Codex are trademarks of their owners and are used only to name the services.
- Third-party material and its licenses: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

aiscouter is released under the [MIT License](LICENSE). Third-party material keeps its own license; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
