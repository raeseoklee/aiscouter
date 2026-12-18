**English** | [한국어](ko/auto-inuse.md)

# Automatic in-use

[README](../README.md) | [Configuration](configuration.md) | [API](api.md) | [Security](security.md) | [Migration](migration.md) | Automatic in-use

Claude Code and Codex on your own computer can tell aiscouter which account they use. While you work, aiscouter then shows you as using that account, with "auto" in the mark ("in use by me · auto"). Optionally, the same token connects Claude Code or Codex to aiscouter through MCP, so that an assistant can ask for the usage of accounts and switch your mark on and off.

Nothing runs in the background. A short script runs when Claude Code gets a prompt or Codex ends a turn. It sends one request and exits. One setup command installs it and, if you agree, adds it to the Claude Code and Codex settings; one command removes it again.

<img src="images/auto.webp" alt="The Automatic in-use panel with a personal token and the setup commands, with demo data">

## Contents

- [How it works](#how-it-works)
- [Set up](#set-up)
  - [Changing the settings](#changing-the-settings)
  - [Script versions](#script-versions)
  - [Uninstall](#uninstall)
- [Claude Code](#claude-code)
- [Codex](#codex)
- [Claude Code plugin](#claude-code-plugin)
- [MCP](#mcp)
- [Check and troubleshoot](#check-and-troubleshoot)
- [What the script reads and sends](#what-the-script-reads-and-sends)

## How it works

1. You make a personal token under "Automatic in-use" in the menu with your name. You type your password again to make one; a session signed in on a wall screen cannot make tokens. The page shows the token once. You can have 5 tokens.
2. The page shows the commands for your system (Windows, macOS or Linux; it picks the one of your browser).
3. The hook script reads the account's identifier from the local settings of Claude Code or Codex. It sends this identifier to `POST /api/v1/inuse/ping` with your token.
4. The hub finds the account that its collector knows by the same identifier. If you may see and mark that account, you get an automatic mark.
5. The mark follows the work:
   - **Claude Code**: when you send a prompt, the mark comes on as **working**. It stays on while Claude Code works, however long that takes. When the work is done (the `Stop` hook), the mark shows **work done** and goes away 30 minutes later. A new prompt turns it on as working again. When the session ends, the mark goes away at once.
   - **Codex with hooks** (current versions; `codex features list` shows `hooks ... true`): the same as Claude Code. A prompt turns the mark on as working, the end of the turn or Esc (`Interrupt`) shows work done, and the end of the session takes the mark away.
   - **Codex without hooks** (older versions): the `notify` line reports when a turn is done. The mark then lasts 30 minutes. There is no event for the start of a turn or the end of a session.
   - An admin can set the 30 minutes (5 to 240) in **Settings**.
   - If you stop the work with Esc, Claude Code sends no `Stop`. The mark then stays as working until your next prompt, the end of the session, or the longest run.
6. One automatic run never lasts more than 12 hours without something done by hand, also while working. After that, reports are ignored until they pause for the set time or you set the mark by hand. An admin can change the 12 hours (1 to 24) in **Settings**.
7. The script also sends the id of the Claude Code session or the Codex thread. The hub keeps only a hash of it. If you sign in with another account in the same session (for example with `/login`), the automatic mark moves from the old account to the new one. If another session of yours still reports the old account, its mark stays. When one session ends, the mark stays as long as another session of yours reports the same account.
8. Your own account that you keep to yourself ("Only me") gets no mark. The panel tells you so; show the account to a group or to everyone to have it marked.

A mark that you set yourself always wins. A report does not shorten it and does not make it automatic, and the end of a session does not remove it. If you press "Start using" or "Extend" on an automatic mark, it becomes a normal mark and keeps at least its current end time.

## Set up

Run the one-line setup from the panel once. It downloads the script, checks it and then runs `aiscouter-hook.sh setup` (on Windows `aiscouter-hook.ps1 setup`), which does the rest:

- The download is checked against the SHA-256 that the hub shows in the command. If the hash does not match, nothing is installed. The script goes to `~/.aiscouter/aiscouter-hook.sh` (on Windows `%USERPROFILE%\.aiscouter\aiscouter-hook.ps1`).
- If a token is set up on the computer already, it asks whether to keep it (Enter keeps it). Otherwise it asks for the token. Paste the token that the page showed when you made it. The input is hidden, so the token does not appear on the screen, in the shell history or in a process list.
- It writes the settings file `~/.aiscouter-hook` (on Windows `%USERPROFILE%\.aiscouter-hook`). The file has two lines, `AISCOUTER_URL=` and `AISCOUTER_TOKEN=`, and only you can read it (`chmod 600`; on Windows an ACL for your user only).
- It asks: "add the aiscouter hooks to the Claude Code and Codex settings? [Y/n]". With Enter or Y it changes the two files as [Changing the settings](#changing-the-settings) tells. With N it leaves them alone, and you add the entries yourself ([Claude Code](#claude-code), [Codex](#codex)).
- For MCP: on Windows it sets the user environment variable `AISCOUTER_TOKEN`. On macOS and Linux it prints a line for your shell profile that reads the token from the settings file; it does not edit the profile.
- At the end it tells you to restart Claude Code and Codex, so that they read the new settings.

To answer the settings question without being asked, set `AISCOUTER_WIRE` before you run the setup line: `yes`, `no`, `claude` (only Claude Code) or `codex` (only Codex). For example `export AISCOUTER_WIRE=codex`, or in PowerShell `$env:AISCOUTER_WIRE = 'codex'`.

If the page is on plain http, run the setup only on a network you trust. Someone on the network could otherwise change the page and the commands in it. https is safer.

The hub serves the scripts at `/hook/aiscouter-hook.sh` and `/hook/aiscouter-hook.ps1`. They contain no secrets. The environment variables `AISCOUTER_URL` and `AISCOUTER_TOKEN` override the file. `AISCOUTER_HOOK_CONFIG` names a different settings file.

Requirements:

- **Windows**: Windows PowerShell 5.1, which comes with Windows, or PowerShell 7. You do not need admin rights. The script runs as `powershell -NoProfile -ExecutionPolicy Bypass -File ...`, so it also works when the execution policy is `Restricted`. It does not open a window.
- **macOS and Linux**: `sh` and `curl`. The script also works with BSD tools (macOS), GNU tools and busybox. It needs no JSON tool.

### Changing the settings

When you answer Y, the setup changes only the aiscouter entries:

- **Claude Code** (`settings.json` in `CLAUDE_CONFIG_DIR` if that is set, else in `~/.claude`): it adds one `UserPromptSubmit` entry, one `Stop` entry and one `SessionEnd` entry, as in [Claude Code](#claude-code). If an older setup added only `UserPromptSubmit` and `SessionEnd`, it adds `Stop`. Other hooks and settings stay as they are. If the file does not exist, it writes a new one.
- **Codex with hooks** (the setup asks `codex features list`, for at most 5 seconds; `AISCOUTER_CODEX_HOOKS=yes` or `no` decides without asking): it adds the hooks to `hooks.json` in `CODEX_HOME` if that is set, else in `~/.codex`, as in [Codex](#codex), and uses no `notify` line. If an earlier setup put the aiscouter `notify` line in, it takes that line out and puts back the line that was there before (for example the computer-use helper of the Codex app), byte for byte. Codex runs a new hook only after you trust it: open `/hooks` in Codex (in the Codex app: **Settings > Hooks**) and trust the aiscouter hooks.
- **Codex without hooks** (`config.toml` in `CODEX_HOME` if that is set, else in `~/.codex`): it puts the `notify` line at the top. On Windows the line has the real path of your script. If the top-level `notify` line belongs to another program (for example the computer-use helper of the Codex app), the setup asks whether to keep that program (default Y; `AISCOUTER_WIRE` answers this too). With Y it saves the program and its arguments in `~/.aiscouter/codex-notify-next.json` and writes the aiscouter line. After each report the script runs that program with its own arguments and the same JSON event, as Codex would, never through a shell. Uninstall puts the old line back.
- Before it changes a file, it copies it to `settings.json.bak-aiscouter` or `config.toml.bak-aiscouter` next to it. Only the latest copy is kept.
- If an entry is there already, it adds nothing, so you can run the setup again.
- It changes nothing and prints what to add when it cannot change a file safely: when `settings.json` is not valid JSON, when its `hooks` have a form it does not know, or when the `notify` line of another program has a form it cannot read safely (for example an array over several lines), or when you answer N to keeping it. Codex runs only one `notify` program, so you decide which one stays. On Windows the Codex line is then also copied to the clipboard.
- The Codex app can write its own `notify` line again when it updates. If reports from Codex stop after an update of the Codex app, run the setup line again.

On macOS and Linux the formatting of the `hooks` part of `settings.json` becomes compact; the rest of the file keeps its formatting. On Windows PowerShell writes the whole file again with its own indentation.

### Script versions

Each script has a version number (`HOOK_VERSION` in the sh script, `$HookVersion` in the PowerShell script) and sends it with each report. The token list in the panel shows the version that last reported with each token. If it is older than the version the hub serves, or if a script reports without a version, the panel says that a new script is out. Run the setup line again: it installs the new script after the same hash check, offers to keep the token, and does not add entries that are there already. An admin sees the versions in a person's token list too.

### Uninstall

The panel shows the command under **Uninstall**:

```sh
sh ~/.aiscouter/aiscouter-hook.sh uninstall
```

On Windows, in PowerShell:

```powershell
& (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File "$HOME\.aiscouter\aiscouter-hook.ps1" uninstall
```

It takes only the aiscouter entries out of the Claude Code and Codex settings, with the same backups, and deletes `~/.aiscouter` and `~/.aiscouter-hook`. On Windows it also deletes the user environment variable `AISCOUTER_TOKEN`. Parts that are missing are skipped. Then revoke the token in the panel, take the `AISCOUTER_TOKEN` line out of your shell profile if you added it, and restart Claude Code and Codex.

## Claude Code

The setup adds these entries when you answer Y. To add them yourself, put the hooks in `~/.claude/settings.json` (on Windows `%USERPROFILE%\.claude\settings.json`). If the file already has `hooks`, merge the entries into them. Example for macOS and Linux:

```json
{
  "hooks": {
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh claude", "timeout": 5 }] }],
    "Stop": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh claude stop", "timeout": 5 }] }],
    "SessionEnd": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh claude end", "timeout": 5 }] }]
  }
}
```

On Windows the command is `powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$USERPROFILE/.aiscouter/aiscouter-hook.ps1" claude`. Claude Code runs it through Git Bash, which expands `$USERPROFILE`.

The script reads `.claude.json` from `CLAUDE_CONFIG_DIR` if that is set, else from your home folder. Claude Code gives each hook its input as JSON on standard input; the script reads at most 64 KB of it, only when it comes from a pipe, and takes only `session_id`.

## Codex

### With hooks

When Codex runs hooks, the setup adds these entries to `~/.codex/hooks.json` (on Windows `%USERPROFILE%\.codex\hooks.json`; `CODEX_HOME` applies). To add them yourself, merge them into the `hooks` of that file. Example for macOS and Linux:

```json
{
  "hooks": {
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh codex start", "timeout": 5 }] }],
    "Stop": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh codex stop", "timeout": 5 }] }],
    "Interrupt": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh codex stop", "timeout": 3 }] }],
    "SessionEnd": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh codex end", "timeout": 3 }] }]
  }
}
```

- Codex gives each hook its input as JSON on standard input. The script takes only `session_id` from it.
- Codex gives a hook at the end of a session (and of an interrupted turn) 3 seconds at most. The script sends its report within that time: on macOS and Linux in the background, on Windows with a time limit of 1 second.
- Codex runs the command through the shell of your session: on macOS and Linux that is your login shell (`$SHELL -c`), on Windows PowerShell (`-Command`) or `cmd.exe /C`. On Windows the command is `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "<path of your script>" codex start` (and `stop`, `end`), with the full path in double quotes, which works in both shells. Only the setup knows this path, so let the setup write the entries.
- Then trust the hooks in `/hooks` in Codex (in the Codex app: **Settings > Hooks**). Codex skips a new or changed hook until you trust it.

### Without hooks

The setup adds this line when you answer Y and Codex does not run hooks. To add it yourself, put a `notify` line at the top of `~/.codex/config.toml` (on Windows `%USERPROFILE%\.codex\config.toml`). Codex runs it after each turn and adds one JSON argument. The script takes only `thread-id` from it.

```toml
notify = ["sh", "-c", "sh \"$HOME/.aiscouter/aiscouter-hook.sh\" codex \"$1\"", "aiscouter"]
```

On Windows Codex runs the program without a shell, so the line needs the full path of the script. Only the setup knows this path. When the setup does not add the line itself (you answered N, or another `notify` line is there), it prints the line with your path and also copies it to the clipboard. Paste that line as it is. Do not type the path yourself. The line has this shape, with your path in place of `<path of your script>`:

```toml
notify = ['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', '<path of your script>', 'codex']
```

The panel shows the same shape with the path part marked, and it has no copy button for this line. If the clipboard is not available, the setup only prints the line. Run the setup again if you need the line again.

The script reads `auth.json` from `CODEX_HOME` if that is set, else from `~/.codex`.

## Claude Code plugin

For Claude Code, the hooks and MCP also come as a plugin. It is in this repository under [`integrations/claude-code-plugin`](../integrations/claude-code-plugin), and the repository is its marketplace. In Claude Code:

```text
/plugin marketplace add raeseoklee/aiscouter
/plugin install aiscouter@aiscouter
```

From a copy of the repository, `/plugin marketplace add <path of the copy>` works the same way.

- When you install or enable it, Claude Code asks for the hub address (such as `https://aiscouter.example.com`, without a `/` at the end) and your personal token. Claude Code keeps the token in its credential store, not in `settings.json`.
- The plugin has the same scripts as the hub, so the reports and their version are the same. Its hooks read the address and the token from the plugin's options; without them, they use `~/.aiscouter-hook`.
- Its MCP server is `aiscouter`, with the tools in [MCP](#mcp).
- With the plugin you do not need the Claude Code part of the setup. If you use both, each prompt is reported twice; this does no harm but uses the report limit twice as fast. To set up only Codex, run `export AISCOUTER_WIRE=codex` (PowerShell: `$env:AISCOUTER_WIRE = 'codex'`) before the setup line.
- Codex has no plugin. Use the setup line for Codex.
- On Windows the plugin's hooks run through Git Bash, which Claude Code uses for hooks. Without Git Bash, use the setup line instead.
- Remove it in Claude Code with `/plugin`.

The hub does not serve the plugin itself: Claude Code takes marketplaces from git repositories and local folders.

## MCP

The hub answers MCP at `POST /mcp` (Streamable HTTP with plain JSON answers). It uses the same personal token.

```sh
claude mcp add --transport http aiscouter https://scouter.example.com/mcp --header 'Authorization: Bearer ${AISCOUTER_TOKEN}'
```

Type it with the single quotes. The shell then leaves `${AISCOUTER_TOKEN}` as it is, and Claude Code reads the variable when it connects, so the token is not stored in the configuration. Run `claude mcp list` to check the connection.

For Codex, add this to `~/.codex/config.toml`:

```toml
[mcp_servers.aiscouter]
url = "https://scouter.example.com/mcp"
bearer_token_env_var = "AISCOUTER_TOKEN"
```

Tools:

| Tool | Arguments | What it does |
|---|---|---|
| `accounts` | `provider?` (`claude`, `codex`), `usable_only?` | The accounts you may see: 5-hour and weekly use in percent, reset times, status, and who uses each one. `usable_only` keeps accounts that work, are below 100 % and that nobody else uses. |
| `use_account` | `account` (name or id), `minutes?` (1 to 1440) | Sets your mark by hand. The limits are the same as on the page. |
| `stop_using` | `account` | Removes your own mark. |

In the text of a tool result, account names and people's names are cut to 40 characters, without line breaks or brackets. They are data typed by people, not instructions. The full values are only in `structuredContent`.

## Check and troubleshoot

- Press **Test** in the panel after you ask Claude Code or Codex something. The panel shows when the hub got the last report and from which program.
- The token list shows when each token was last used and last reported, and the script version of the last report.
- The token list and **Test** also say what came of the last report, with the provider and the reported address masked (for example `Claude · r***h@example.com → turned the in-use mark on for research`). The outcomes are:
  - **working** / **work done**: the mark came on for work that runs, or the work is done and the mark goes after the set time.
  - **on** / **extended** / **ended**: the automatic mark came on, was extended (scripts before version 3, and Codex without hooks), or ended with the session.
  - **moved**: you signed in with another account in the same session; the mark moved from the old account to the new one.
  - **another session**: the session ended, but another session of yours still uses the account, so the mark stays.
  - **only me**: the account is your own and kept to yourself, so it gets no mark.
  - **mark you set yourself**: a mark set by hand stays as it is.
  - **does not use in-use marks**: marks are switched off for that account.
  - **rests**: the longest automatic run is reached; see [How it works](#how-it-works).
  - **no account found**: no account you can see is registered with the reported address. Compare the account's address in aiscouter with the address Claude Code is signed in with (`/status` in Claude Code), or for Codex the ChatGPT account. An account that exists but that you may not see reads the same.
  - **several accounts**: several accounts have the address and the organization does not tell them apart.
- The hub log has one line per report: the person and token ids (never the token), the provider, the masked address and the outcome. An admin sees the outcome, not the address, in the person's token list.
- The script takes the address from the `oauthAccount` object of `.claude.json`, the account Claude Code is signed in with. Scripts before version 2 took the first address in the file, which can belong to something else; run the setup line again to update.
- If nothing arrives, check `~/.aiscouter-hook` and the hub address. The hub must be reachable from your computer, and the allowed address ranges of the installation apply.
- The script never prints anything and always exits with 0, so it never stops Claude Code or Codex. It waits at most 2 seconds for the hub. On macOS and Linux the request runs in the background.
- If the hub does not know the account (for example, if the account is not in aiscouter or you may not see it), the report has no effect. The hub answers the same in every case.
- Tokens do not expire. The token list shows when each token was last used. Revoke a token in the panel when you no longer use a computer. An admin can see and revoke your tokens in your person details. A new password (changed or reset) revokes all your tokens, and so does suspending or deleting the person.

## What the script reads and sends

- **Claude Code**: `oauthAccount.emailAddress` and `oauthAccount.organizationUuid` from `.claude.json`.
- **Codex**: only `account_id` from `auth.json`. The script does not read or send the token fields in the same file.
- **Session**: `session_id` from the hook input of Claude Code or Codex, or `thread-id` from the event of Codex notify (letters, digits, `-` and `_`, at most 128). The hub keeps only its SHA-256 hash.
- It sends these values with the provider, the program name (`claude-code` or `codex`), the script version (`hook_version`), the work (`"work": "start"` for a prompt, `"stop"` when the work or turn is done) and, at the end of a Claude Code session, `"end": true`. Nothing else is sent; the prompt and the messages are not read.

See [Security](security.md#personal-tokens) for what a personal token can do.
