**English** | [한국어](ko/agent-setup.md)

# Let an AI agent set it up

[README](../README.md) | [Configuration](configuration.md) | [API](api.md) | [Security](security.md) | [Migration](migration.md) | [Automatic in-use](auto-inuse.md)

A coding agent that can run commands on your server (Claude Code, Codex, or any other) can do the installation work for you. Copy one of the prompts below into the agent, replace the placeholders in angle brackets, and stay at the keyboard: the agent asks you when a value is yours to choose or before a step that is hard to undo.

The prompts are written for any agent. They do not depend on a vendor.

## Contents

- [What every prompt asks of the agent](#what-every-prompt-asks-of-the-agent)
- [Fresh install](#fresh-install)
- [Update to a new version](#update-to-a-new-version)
- [HTTPS, real client addresses and allowed addresses](#https-real-client-addresses-and-allowed-addresses)
- [Automatic in-use on your own computer](#automatic-in-use-on-your-own-computer)
- [A collector fails](#a-collector-fails)

## What every prompt asks of the agent

- Use only the commands in the documents of this repository. The prompts name the pages, relative to the root of the repository.
- Never print, log or invent a secret. Secrets are generated with `openssl rand` straight into `.env`. The agent reports only that a value is set, never the value.
- You do what only a person should do. You create the first admin in the browser and choose the email address and password. You log in the Claude and Codex accounts on the page. The agent never handles vendor logins and never copies credential files.
- Before anything that is hard to undo, the agent asks: deleting or overwriting volumes or data folders, changing firewall rules or ports, removing containers or images.
- The agent ends with checks (`/healthz` answers `ok`, both containers run, the page opens) and a short list of what you do next.

You can copy this block into any of the prompts if your agent needs the rules spelled out again.

## Fresh install

```text
Install aiscouter on this machine with Docker Compose and the prebuilt images of the latest release, in <install-folder>.

Follow only the commands in README.md ("Quick start") and docs/configuration.md of https://github.com/raeseoklee/aiscouter. Do not invent other steps. Download compose.yaml, compose.release.yaml and env.example from https://github.com/raeseoklee/aiscouter/releases/latest/download/ as README.md shows, so that .env has COMPOSE_FILE=compose.yaml:compose.release.yaml and AISCOUTER_VERSION=latest. Build from source only if I ask for it or no image exists for this machine (linux/amd64 and linux/arm64 do).

Rules:
- Never print, log or make up a secret. Write AISCOUTER_TOKEN and AISCOUTER_GATEWAY_TOKEN with `openssl rand -hex 24` (two different values) straight into .env without echoing them. Show me only which variables are set, never their values.
- AISCOUTER_LOGIN_PASSWORD sets up the first admin. Ask me whether to generate it with `openssl rand` into .env (then tell me the command that shows it once on my terminal), or whether I type it into .env myself. Do not show it in this conversation.
- Ask me before you change AISCOUTER_BIND, AISCOUTER_PORT or any firewall rule. If I want the page reachable from other computers, AISCOUTER_VIEW_PASSWORD must be set too (generate it the same way).
- Ask me before you delete or overwrite any volume, data folder, container or image. Never run `docker compose down -v`.
- I create the first admin myself in the browser and choose its email and password. I log in the Claude and Codex accounts myself on the page. Never ask me for vendor passwords, tokens or credential files, and never copy them.

Start it with `docker compose pull && docker compose up -d`. The compose file runs two containers: hub and worker.

When done, check and report:
1. `curl -fsS http://127.0.0.1:<port>/healthz` answers ok.
2. `docker compose ps` shows hub and worker running.
3. The page opens at http://<your-host>:<port>.
Then give me a short list of what I do next: create the first admin, add accounts and log them in, invite people.
```

## Update to a new version

```text
Update the aiscouter installation in <install-folder> to <version or "the latest version">.

Follow only the commands in README.md and docs/migration.md, including every "Upgrading to ..." section that applies between the running version and the new one.

Before anything else, back up:
1. A backup without logins: `docker compose run --rm tools export --no-credentials` (docs/migration.md, "Backup").
2. A copy of the hub-data volume. Find its exact name with `docker volume ls` (it ends in `_hub-data`). Ask me before you stop anything, then run `docker compose stop hub`, archive the volume read-only into backup/ with
   `docker run --rm -v <volume-name>:/data:ro -v "$PWD/backup":/backup alpine tar czf /backup/hub-data-<date>.tgz -C /data .`
   and start the hub again with `docker compose start hub`. Tell me where the files are. Both contain personal data, and the volume copy also has password hashes and other secrets: never print their contents.

Then read the notes of the new release (https://github.com/raeseoklee/aiscouter/releases) and docs/migration.md. With the prebuilt images (COMPOSE_FILE in .env names compose.release.yaml): if AISCOUTER_VERSION in .env is a fixed number, set it to the new one, then run `docker compose pull && docker compose up -d`. Download compose.yaml and compose.release.yaml of the new release again only if its notes say so. With a clone that builds the images: `git pull`, then `docker compose up -d --build --remove-orphans`.

Rules:
- Never print, log or make up a secret. If the new version needs a new secret in .env, generate it with `openssl rand` straight into .env and tell me only that it is set.
- Ask me before you delete or overwrite any volume, data folder, container or image, and before you change ports or firewall rules. Never run `docker compose down -v`.
- Do not touch the logins of the accounts. If an account needs a new login, tell me; I do it on the page.

When done, check and report: `/healthz` answers ok, `docker compose ps` shows hub and worker running, the page opens and shows the new version. Then list what I should look at.
```

## HTTPS, real client addresses and allowed addresses

```text
Help me make the aiscouter installation in <install-folder> reachable as <https://your-host.example.com>.

Follow only docs/configuration.md ("Address and HTTPS") and docs/front.md. Explain the options in that section first and ask me which one fits: own certificate, a certificate from a public authority, or a reverse proxy. If the clients all show one address (Docker Desktop), explain aiscouter-front from docs/front.md and ask before installing it.

Rules:
- Never print, log or make up a secret or a private key. Do not show the contents of key files. If a variable needs a secret (for example AISCOUTER_FRONT_SECRET), generate it with `openssl rand` straight into the file where the document puts it and tell me only that it is set.
- Ask me before you change ports, firewall rules, certificate folders or proxy settings, and before you restart containers.
- Never trust a whole network as a proxy. Use the exact proxy address, as the document says.
- Allowed addresses are set by an admin on the settings page, not by you. Explain what to enter and remind me that the list must contain my own address. If nobody can get in after a change, the way back is `docker compose run --rm tools reset-ranges`. Run it only when I ask.

When done, check and report: `curl -fsS https://<your-host>/healthz` (or the address I use) answers ok, both containers run, the page opens over https without a certificate warning. Then list what I do next.
```

## Automatic in-use on your own computer

```text
Set up automatic in-use for aiscouter on this computer, for <Claude Code and/or Codex>. The hub is at <https://your-host.example.com>.

Follow only docs/auto-inuse.md and the commands shown in the "Automatic in-use" panel of the aiscouter page, which I paste to you.

Rules:
- I make the personal token myself on the page. Never ask me for the token and never write it into a file or a command yourself. The step 1 command asks for it on the terminal without echoing; I type it there.
- The step 1 command can add the hooks to the Claude Code and Codex settings itself (it asks; it backs up each file as *.bak-aiscouter and adds only its own entries). I answer that question myself. If it prints that it could not change a file, show me the change you propose and make a copy next to the file before you edit it. Merge the hooks into existing ones; do not replace the file.
- If I use the aiscouter Claude Code plugin, set only Codex up: export AISCOUTER_WIRE=codex before step 1.
- To remove everything later, use the uninstall command from the panel, not hand edits.
- Do not read or copy any Claude or Codex credential file.
- Ask me before you change anything outside these files.

When done: I ask Claude Code or Codex something, then press "Test" in the panel. Tell me what the panel should show, and what to check if nothing arrives (docs/auto-inuse.md, "Check and troubleshoot").
```

## A collector fails

```text
An account in the aiscouter installation in <install-folder> shows <the status or message on the page>. Find out why.

Follow only docs/configuration.md ("Collector", "Logging in an account") and docs/security.md. Read `docker compose ps` and `docker compose logs --tail 200 worker hub`.

Rules:
- Never print a secret, even if you think you see one in a log. Quote log lines only with secrets removed.
- Do not read, copy or change credential files or the accounts volume. If an account needs a new login, tell me; I do it on the page ("Log in now").
- Ask me before you restart or rebuild containers, and never delete volumes, containers or images without asking.
- Do not change the poll interval or other settings without asking me.

Report: what the logs and the page say, the most likely cause with the line of the document that explains it, and what I should do. If the fix is a command, show it and wait for my go.
```
