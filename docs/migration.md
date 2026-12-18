**English** | [한국어](ko/migration.md)

# Migration and backup

[README](../README.md) | [Configuration](configuration.md) | [API](api.md) | [Security](security.md) | Migration | [Automatic in-use](auto-inuse.md)

This page covers the upgrade from the version with one container per account, moving an installation to another machine, and backups. All commands run in a container, so they are the same on every system. Run them in the folder with `compose.yaml`.

## Contents

- [Upgrading from one container per account](#upgrading-from-one-container-per-account)
- [Going back](#going-back)
- [Upgrading to people and permissions](#upgrading-to-people-and-permissions)
- [Upgrading to group managers](#upgrading-to-group-managers)
- [Upgrading to automatic in-use](#upgrading-to-automatic-in-use)
- [Upgrading to "Notify when open" and help](#upgrading-to-notify-when-open-and-help)
- [Moving to another machine](#moving-to-another-machine)
- [Backup](#backup)
- [Notes per operating system](#notes-per-operating-system)

## Upgrading from one container per account

The earlier version kept each login in its own volume (`subwatch_agent-<id>`) and generated `compose.accounts.yaml` from `accounts.txt`. The upgrade copies the logins into one volume. Nobody has to log in again, and the history stays where it is. The old volumes are only read.

**1. Stop the old containers** with the old files, before you update the repository. Never add `-v`: it would delete the volumes.

```sh
docker compose -f compose.yaml -f compose.accounts.yaml down
```

Then check that nothing is left. This must print nothing:

```sh
docker ps -a --filter label=com.docker.compose.project=subwatch --format "{{.Names}}"
```

This step matters: an old agent that keeps running would use the same login as the new collector, and the two would log each other out. Remove whatever is still listed with `docker rm -f <name>`.

**2. Keep a way back.** Save the old images and a copy of the history database. Note the commit you are on (`git rev-parse HEAD`).

```sh
docker tag aiscouter-hub:local aiscouter-hub:before
docker tag aiscouter-agent:local aiscouter-agent:before
docker tag aiscouter-login:local aiscouter-login:before
docker run --rm -v subwatch_hub-data:/from:ro -v subwatch_hub-data-before:/to alpine cp -a /from/. /to/
```

**3. Update the repository and build.** Your `.env` stays as it is. `AISCOUTER_LOGIN_PASSWORD` and `AISCOUTER_GATEWAY_TOKEN` have to be set to manage accounts and log them in on the page.

```sh
docker compose build
```

**4. Copy the logins.**

```sh
docker compose run --rm -v /var/lib/docker/volumes:/old:ro tools migrate-volumes --expect 23
```

Put the number of accounts that are logged in after `--expect`. The command fails, and lists the accounts, when fewer logins arrive or when an account has no volume or no saved login. Go on only when it succeeds, or when you know why each listed account has none.

The tool takes the accounts from the history database and prints one line per account:

| Line | Meaning |
|---|---|
| `copied and verified` | The login was copied and read back. |
| `already there` | Copied in an earlier run. |
| `no saved login to copy` | The account was never logged in. |
| `no volume found` | There is no old volume for this account, for example because it was removed from `accounts.txt` long ago. |
| `REFUSED` | The new volume already has a different login that is not older. It is left alone. |
| `FAILED` | The reason follows. |

You can repeat the command at any time. It refuses to start while a login is in progress or the new worker is running. If Docker keeps its volumes elsewhere (`docker info` shows the "Docker Root Dir"), mount that folder's `volumes` directory instead. If your compose project was not called `subwatch`, add `--project <name>`.

**5. Start.** `--remove-orphans` removes containers of the old setup that are still there. Check once more that only `hub` and `worker` are running.

```sh
docker compose up -d --remove-orphans
docker ps -a --filter label=com.docker.compose.project=subwatch --format "{{.Names}}"
```

All accounts appear on the page as before, with their names and history. Old demo accounts come back paused. `accounts.txt` and `compose.accounts.yaml` are not needed any more. Open "Accounts" after about 10 minutes: a warning there means that another program still uses one of the logins.

**6. Clean up later.** Once everything has run well for a few days, remove the old volumes (`docker volume rm subwatch_agent-<id> ...`, `subwatch_hub-data-before`) and the `:before` images.

## Going back

The collectors renew the logins all the time, so the old volumes are soon out of date. Copy the current logins back first:

```sh
docker compose down
docker compose run --rm -v /var/lib/docker/volumes:/old tools migrate-volumes --reverse
```

Then check out the old commit, restore the image names and start the old way:

```sh
docker tag aiscouter-hub:before aiscouter-hub:local
docker tag aiscouter-agent:before aiscouter-agent:local
docker tag aiscouter-login:before aiscouter-login:local
docker compose -f compose.yaml -f compose.accounts.yaml up -d
```

The old hub works with the upgraded database. Accounts added on the page in the meantime are not in `accounts.txt` and are not collected. To upgrade again, start over at step 1; the newer login wins in both directions.

## Upgrading to people and permissions

Make a backup (see [Backup](#backup)) and upgrade: `docker compose pull && docker compose up -d` with the prebuilt images, or `git pull` and `docker compose up -d --build --remove-orphans` in a clone ([Upgrade](../README.md#upgrade)). The database is extended in one step that either happens completely or not at all. Ids, names, logins and history stay.

- Every account becomes a team account.
- Until you create the first admin, the view password and the login password work as before. Do it when it suits you; see [Configuration](configuration.md#people-and-permissions).
- From then on the login password has no rights, and admins do what it was used for. The view password goes on showing usage, without email addresses, unless you switch it off during the set-up or later in the settings.

**Going back:** the version before runs on the extended database. It knows nothing of people: it shows accounts that people registered themselves to everybody who has the view password, and it collects accounts of suspended people. A copy of the database from before the upgrade can be put back at any time, and backups of the earlier version can be imported.

## Upgrading to group managers

Nothing has to be done. At the first start the database gets a column for the group of a team account, a table of group managers and a table of the groups that may use a Google Chat space; this is additive and runs again harmlessly. Every existing team account stays one of the whole installation, and nobody manages a group until an admin says so. Sessions get a mark for sign-ins on a monitor link (the table of sessions is not part of a backup); sessions that exist stay normal ones.

- Backups made from now on have format 3. Backups of format 1 and 2 are still imported; their team accounts are all the installation's.
- **Going back:** the version before runs on the extended database, but it does not know groups' own accounts: it shows them only to admins and to people with a group or direct grant, manages them by admins only, and sends their notices with the installation's plan. Move the groups' accounts to the installation first ("Change type") if you have to go back for longer. It does not import backups of format 3.

## Upgrading to automatic in-use

Nothing has to be done. At the first start the database gets a column that marks automatic in-use marks, a column for the organization uuid or ChatGPT account id of an account (filled by the collectors from their next round), a table of personal tokens and a table that pauses automatic marks after their longest run. This is additive and runs again harmlessly. The backup format stays 3; the new account column is part of a backup, personal tokens are not, and restoring a backup removes them.

- **Going back:** the version before runs on the extended database. It shows automatic marks as normal ones and ignores tokens.

## Upgrading to "Notify when open" and help

Nothing has to be done. At the first start the database gets a table of watches ("Notify when open"). This is additive and runs again harmlessly. Watches belong to the installation like sessions: a backup does not contain them, and importing one removes them. The backup format stays 3. The help screen and the new layout for small screens need no data.

- **Going back:** the version before runs on the extended database and ignores the watches. Its page has no help screen and no "Notify when open".

## Moving to another machine

A login must be used in one place only. The export therefore pauses collection on the old machine, and it stays paused.

**On the old machine:**

```sh
docker compose run --rm tools export
```

The tool asks for a passphrase (at least 12 characters), waits until all collectors have stopped, and writes `backup/aiscouter-full-<time>.aisb`. The file has the account list, the history and all logins, and is encrypted. There is no way to open it without the passphrase. The page now shows that collection is paused.

**On the new machine:** install as in the [Quick start](../README.md#quick-start) (the files and `.env`, steps 1 and 2), copy the file into `backup/` and run:

```sh
docker compose pull && docker compose up -d
docker compose run --rm tools import aiscouter-full-<time>.aisb
```

The tool checks the whole file before it changes anything. Either everything is imported or nothing. That also holds when it is interrupted, for example by a power cut: the logins that were there are kept until the import is certain, and the worker or the next `tools` command puts everything in order. Collection then starts by itself. The contents of `.env` are not part of the file; the tool lists the non-secret settings that differ.

When the new machine works, remove the old installation with `docker compose down -v`. If you decide to stay on the old machine, delete the file and press "Resume here" on the page. Do not resume there once the new machine has started collecting.

- `import` only works on an empty installation. `--replace` replaces everything that is there, after a question (`--yes` answers it). A file with logins that is not encrypted is refused.
- Instead of typing the passphrase you can set `AISCOUTER_BACKUP_PASSPHRASE` in the calling shell, or put it into a file in `backup/` and run the tool with `-e AISCOUTER_BACKUP_PASSPHRASE_FILE=/backup/<file>`. It is never accepted on the command line.
- The export stops with a message if a login is in progress or the collectors do not stop within a minute. A pause it caused is then taken back.

## Backup

For a regular backup use the one without logins. It does not pause anything:

- on the page: "Accounts", then "Download backup";
- or `docker compose run --rm tools export --no-credentials`.

It has the account list, the history, people, groups, settings and the log of changes. It is not encrypted: it shows names, email addresses and usage. It has **no secrets**: no logins, no passwords of people (not even hashed), no webhook addresses and no mail password. Restore it with `tools import`. On an installation that still has its logins (`--replace`), accounts that are in the backup keep theirs; accounts that are not in the backup are removed. On a new installation each account has to be logged in again.

People in such a backup:

- Restored over the same installation, they keep their passwords, and channels and the mail server keep their secrets.
- On a new installation nobody has a password. Set up the first admin with `AISCOUTER_LOGIN_PASSWORD` and the address of an existing admin, who then is the same person as before. Send reset links to the others and enter webhook addresses and the mail password again.
- A backup from before people existed leaves the people and settings of the installation as they are. All its accounts become team accounts.

A full export has everything, including password hashes and these secrets, and is therefore always encrypted. Neither kind has sessions, open invites, "in use" marks, personal tokens, "Notify when open" requests or the list of notices.

**After every import, check who has access.** A backup brings back people, roles, groups and grants as they were then, also what was taken away since: somebody who was removed is there again, a former admin is an admin again. The tool lists the admins and users at the end. Everybody has to sign in again, and all monitor links are gone and have to be made anew. Somebody who is suspended here gets no password back from a backup without secrets.

A full export is made for moving, not for regular backups: it pauses collection, and its logins stop working as soon as they are renewed somewhere else.

## Notes per operating system

| System | What was checked |
|---|---|
| macOS with Docker Desktop (arm64) | Everything on this page with test accounts: start, migration from Docker volumes and back, export, and import into a second installation. The backup file belongs to your user. |
| Linux | The images build for amd64 and arm64 and start. The commands above were not run on a native Linux host. With SELinux or rootless Docker the volumes directory may be in another place or not readable; `migrate-volumes` then reports it and changes nothing. |
| Windows with Docker Desktop (WSL2) | Not tested. The repository keeps LF line endings in a Windows checkout (`.gitattributes`). Git Bash rewrites paths such as `/var/lib/docker/volumes`; use PowerShell for that command. |

Use the time zone offset of the old machine on the new one (`AISCOUTER_UTC_OFFSET_MIN`), or the weekly statistics are cut at other hours.
