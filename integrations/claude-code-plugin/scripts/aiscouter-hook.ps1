# aiscouter hook: tells the hub which account Claude Code or Codex uses on this
# machine, so that it shows you as using it.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File aiscouter-hook.ps1 claude [stop|end]
#        ... aiscouter-hook.ps1 codex start|stop|end   (Codex hooks)
#        ... aiscouter-hook.ps1 codex <event JSON>    (Codex notify)
#        ... aiscouter-hook.ps1 setup <hub address>   (run once by the setup line of the panel)
#        ... aiscouter-hook.ps1 uninstall
# As a hook it reads only the account's address and organization (Claude Code)
# or the ChatGPT account id (Codex). It never reads or sends a token or a
# password. It prints nothing, waits at most 2 seconds for the hub (1 at the end
# of a session, which Codex gives 3 seconds) and always exits 0.
# Works with Windows PowerShell 5.1 and PowerShell 7; needs no admin rights.
# Settings: AISCOUTER_URL and AISCOUTER_TOKEN, from the environment, from the
# options of the aiscouter Claude Code plugin, or from
# %USERPROFILE%\.aiscouter-hook (lines NAME=value; readable by you only).
param([string]$What = '', [string]$End = '')
# The version of this script; the hub shows it, so that an old copy can be told apart.
# The setup in the panel installs the new one again.
$HookVersion = 4
# Another Codex notify program that ran before aiscouter was set up, kept as a
# JSON array of strings; it runs after each report.
$nextFile = Join-Path $(if ($env:USERPROFILE) { $env:USERPROFILE } else { $HOME }) '.aiscouter/codex-notify-next.json'
# One argument for a Windows command line (the rules of CommandLineToArgvW).
function Quote-Arg([string]$a) {
  if ($a -and $a -notmatch '[\s"]') { return $a }
  return '"' + (($a -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1') + '"'
}
# The array as strings, or $null unless it is a non-empty array of non-empty strings.
function Read-Next([string]$Path) {
  try { $a = @(Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json) } catch { return $null }
  if ($a.Count -lt 1) { return $null }
  foreach ($x in $a) { if ($x -isnot [string] -or -not $x) { return $null } }
  return ,[string[]]$a
}
if ($What -eq 'setup' -or $What -eq 'uninstall') {
  # ---- setup and uninstall: run by hand; they say what they do ---------------
  function Say([string]$m) { Write-Host ('aiscouter: ' + $m) }
  $win = $IsWindows -ne $false   # Windows PowerShell 5.1 has no $IsWindows
  $home0 = if ($env:USERPROFILE) { $env:USERPROFILE } else { $HOME }
  $conf = if ($env:AISCOUTER_HOOK_CONFIG) { $env:AISCOUTER_HOOK_CONFIG } else { Join-Path $home0 '.aiscouter-hook' }
  $dir = Join-Path $home0 '.aiscouter'
  $script = Join-Path $dir 'aiscouter-hook.ps1'
  $cdir = if ($env:CLAUDE_CONFIG_DIR) { $env:CLAUDE_CONFIG_DIR } else { Join-Path $home0 '.claude' }
  $settings = Join-Path $cdir 'settings.json'
  $xdir = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $home0 '.codex' }
  $toml = Join-Path $xdir 'config.toml'
  # Claude Code runs hooks through Git Bash on Windows, which knows $USERPROFILE.
  $cmd = 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$USERPROFILE/.aiscouter/aiscouter-hook.ps1" claude'
  # Codex runs notify without a shell: the line needs the full path.
  $notify = "notify = ['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', '$script', 'codex']"
  $utf8 = New-Object System.Text.UTF8Encoding $false
  function Save([string]$Path, [string]$Text) { [IO.File]::WriteAllText($Path, $Text, $utf8) }
  function Backup([string]$Path) { if (Test-Path -LiteralPath $Path) { Copy-Item -LiteralPath $Path -Destination ($Path + '.bak-aiscouter') -Force } }
  function Read-Text([string]$Path) { if (Test-Path -LiteralPath $Path) { [string](Get-Content -LiteralPath $Path -Raw -Encoding UTF8) } else { '' } }
  # A question; with standard input redirected (a pipe), the answer is read from there.
  function Ask([string]$Q, [switch]$Secret) {
    if ([Console]::IsInputRedirected) { Write-Host -NoNewline ($Q + ': '); $r = [Console]::In.ReadLine(); Write-Host ''; return [string]$r }
    if ($Secret) { return [Net.NetworkCredential]::new('', (Read-Host $Q -AsSecureString)).Password }
    return [string](Read-Host $Q)
  }
  function Entry([string]$c, [int]$t = 5) { [pscustomobject]@{ hooks = @([pscustomobject]@{ type = 'command'; command = $c; timeout = $t }) } }
  # The aiscouter hooks of Claude Code and of Codex: event = (command, timeout).
  # Codex gives a hook at the end of a session 3 seconds at most.
  $claudeEvents = [ordered]@{ UserPromptSubmit = @($cmd, 5); Stop = @("$cmd stop", 5); SessionEnd = @("$cmd end", 5) }
  # Codex runs a hook through the shell of the session (PowerShell or cmd.exe):
  # the full path in double quotes works in both.
  $xcmd = 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + $script + '" codex'
  $codexEvents = [ordered]@{ UserPromptSubmit = @("$xcmd start", 5); Stop = @("$xcmd stop", 5); Interrupt = @("$xcmd stop", 3); SessionEnd = @("$xcmd end", 3) }
  function Snippet($Events) {
    $h = [ordered]@{}
    foreach ($ev in $Events.Keys) { $h[$ev] = @(Entry $Events[$ev][0] $Events[$ev][1]) }
    ConvertTo-Json -Depth 20 -InputObject ([pscustomobject]@{ hooks = [pscustomobject]$h })
  }
  function Ours($e) { foreach ($h in @($e.hooks)) { if ([string]$h.command -like '*aiscouter-hook*') { return $true } }; return $false }
  # The settings file as an object, or $null when it is not a JSON object.
  function Read-Settings([string]$raw) {
    if (-not $raw.Trim()) { return [pscustomobject]@{} }
    try { $j = ConvertFrom-Json -InputObject $raw } catch { return $null }
    if ($j -is [pscustomobject]) { return $j } else { return $null }
  }
  # The top-level notify line of the Codex settings (before any [table]).
  function Notify-Now([string]$raw) {
    foreach ($l in ($raw -split "`r?`n")) { if ($l -match '^\s*\[') { break }; if ($l -match '^\s*notify\s*=') { return $l } }
    return ''
  }
  # Adds the aiscouter entries to the "hooks" of a JSON settings file; an event
  # that has an aiscouter entry already keeps it. True when they are there.
  function Hooks-Add([string]$Name, [string]$Path, $Events) {
    $raw = Read-Text $Path
    $j = Read-Settings $raw
    if ($null -eq $j) { Say "${Name}: $Path is not a valid JSON object. Nothing changed. Fix the file, then merge these hooks yourself:"; Write-Host (Snippet $Events); return $false }
    if (-not $j.PSObject.Properties['hooks']) { $j | Add-Member -NotePropertyName hooks -NotePropertyValue ([pscustomobject]@{}) }
    $h = $j.hooks
    if ($h -isnot [pscustomobject]) { Say "${Name}: $Path has ""hooks"" in a form that this setup does not change. Nothing changed. Merge these hooks yourself:"; Write-Host (Snippet $Events); return $false }
    foreach ($ev in $Events.Keys) {
      $p = $h.PSObject.Properties[$ev]
      if ($p -and $null -ne $p.Value -and $p.Value -isnot [array]) { Say "${Name}: $Path has ""$ev"" in a form that this setup does not change. Nothing changed. Merge these hooks yourself:"; Write-Host (Snippet $Events); return $false }
    }
    $added = 0
    foreach ($ev in $Events.Keys) {
      $e = Entry $Events[$ev][0] $Events[$ev][1]
      if ($h.PSObject.Properties[$ev]) {
        $old = @($h.$ev | Where-Object { $null -ne $_ })
        if (@($old | Where-Object { Ours $_ }).Count) { continue }
        $h.$ev = @($e) + $old
      } else { $h | Add-Member -NotePropertyName $ev -NotePropertyValue @($e) }
      $added++
    }
    if (-not $added) { Say "${Name}: the aiscouter hooks are in $Path already."; return $true }
    $d = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $d)) { New-Item -ItemType Directory -Force $d | Out-Null }
    Backup $Path
    Save $Path ((ConvertTo-Json -Depth 50 -InputObject $j) + "`n")
    Say "${Name}: added the aiscouter hooks to $Path."
    return $true
  }
  # Takes the aiscouter entries out again; other hooks stay.
  function Hooks-Remove([string]$Name, [string]$Path, $Events) {
    $raw = Read-Text $Path
    if ($raw -notlike '*aiscouter-hook*') { return }
    $j = Read-Settings $raw
    $h = if ($null -ne $j) { $j.hooks } else { $null }
    if ($h -isnot [pscustomobject]) { Say "${Name}: could not take the aiscouter hooks out of $Path. Nothing changed. Remove the entries with aiscouter-hook yourself."; return }
    foreach ($ev in $Events.Keys) {
      if ($h.PSObject.Properties[$ev] -and $h.$ev -is [array]) {
        $keep = @($h.$ev | Where-Object { $null -ne $_ -and -not (Ours $_) })
        if ($keep.Count) { $h.$ev = $keep } else { $h.PSObject.Properties.Remove($ev) }
      }
    }
    Backup $Path
    Save $Path ((ConvertTo-Json -Depth 50 -InputObject $j) + "`n")
    Say "${Name}: took the aiscouter hooks out of $Path."
  }
  function Claude-Add { [void](Hooks-Add 'Claude Code' $settings $claudeEvents) }
  $hooksJson = Join-Path $xdir 'hooks.json'
  # Whether this Codex runs hooks: "codex features list" says so (at most 5
  # seconds); AISCOUTER_CODEX_HOOKS=yes or no decides without asking Codex.
  function Codex-Hooks {
    if ($env:AISCOUTER_CODEX_HOOKS -match '^[yY]') { return $true }
    if ($env:AISCOUTER_CODEX_HOOKS -match '^[nN]') { return $false }
    $c = Get-Command codex.exe, codex.cmd, codex -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $c) { return $false }
    $out = [IO.Path]::GetTempFileName()
    try {
      $p = Start-Process -FilePath $c.Source -ArgumentList 'features', 'list' -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError ($out + '.err')
      if (-not $p.WaitForExit(5000)) { try { $p.Kill() } catch { }; return $false }
      return [bool](Get-Content -LiteralPath $out | Where-Object { $_ -match '^\s*hooks\s+.*\btrue\s*$' })
    } catch { return $false } finally { Remove-Item -LiteralPath $out, ($out + '.err') -Force -ErrorAction SilentlyContinue }
  }
  $lineFile = Join-Path $dir 'codex-notify-line'
  # The top-level notify line replaced by $New (or taken out when it is empty).
  function Set-Notify([string]$Raw, [string]$New) {
    $top = $true; $done = $false
    $out = foreach ($l in ($Raw -split "`r?`n")) {
      if ($l -match '^\s*\[') { $top = $false }
      if ($top -and -not $done -and $l -match '^\s*notify\s*=') { $done = $true; if ($New) { $New }; continue }
      $l
    }
    Save $toml ($out -join "`n")
  }
  # A one-line TOML array of strings as a list, or $null.
  function Toml-Args([string]$Line) {
    $v = $Line.Substring($Line.IndexOf('=') + 1).Trim()
    $item = '"(?:[^"\\]|\\.)*"|' + "'[^']*'"
    $m = [regex]::Match($v, '^\[\s*((?:(?:' + $item + ')\s*,\s*)*(?:' + $item + ')\s*,?)\s*\]\s*(#.*)?$')
    if (-not $m.Success) { return $null }
    $list = @()
    foreach ($t in [regex]::Matches($m.Groups[1].Value, $item)) {
      $x = $t.Value
      if ($x.StartsWith("'")) { $list += $x.Substring(1, $x.Length - 2) } else { try { $list += [string](ConvertFrom-Json -InputObject $x) } catch { return $null } }
    }
    return ,[string[]]$list
  }
  function Codex-Add {
    $raw = Read-Text $toml
    $now = Notify-Now $raw
    if ($now -like '*aiscouter-hook*') {
      if ($now -eq $notify) { Say "Codex: the aiscouter notify line is in $toml already." } else { Backup $toml; Set-Notify $raw $notify; Say "Codex: updated the aiscouter notify line in $toml." }
      return $true
    }
    if ($script.Contains("'")) { Say "Codex: the path of the script has a quote in it; add the line below to $toml yourself."; return $false }
    if ($now) {
      Say "Codex: $toml has a notify line of another program: $now"
      $c = $env:AISCOUTER_WIRE
      if (-not $c) { $c = Ask 'aiscouter: keep it, and run it after each aiscouter report with the same data? [Y/n]' }
      if ($c -match '^[nN]') { Say 'Codex runs only one notify program. To use aiscouter, replace that line with the one below.'; return $false }
      $list = Toml-Args $now
      if ($null -eq $list -or $list.Count -lt 1 -or @($list | Where-Object { -not $_ }).Count) { Say 'Codex: that line has a form this setup cannot keep. Nothing changed. To use aiscouter, replace it with the line below.'; return $false }
      if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force $dir | Out-Null }
      Save $nextFile (ConvertTo-Json -Compress -InputObject $list)
      Save $lineFile $now
      Backup $toml
      Set-Notify $raw $notify
      Say "Codex: aiscouter now reports first and then runs that program, as before (uninstall puts the line back)."
      return $true
    }
    if (-not (Test-Path -LiteralPath $xdir)) { New-Item -ItemType Directory -Force $xdir | Out-Null }
    Backup $toml
    Save $toml ($notify + "`n" + $raw)
    Say "Codex: added the notify line at the top of $toml."
    return $true
  }
  # The notify line of an earlier aiscouter setup goes: the line that was there
  # before comes back as it was, or ours is taken out.
  function Notify-Unwire {
    $raw = Read-Text $toml
    if ((Notify-Now $raw) -notlike '*aiscouter-hook*') { return }
    $prev = if (Test-Path -LiteralPath $lineFile) { [string](Get-Content -LiteralPath $lineFile -Encoding UTF8 | Select-Object -First 1) } else { '' }
    Backup $toml
    Set-Notify $raw $prev
    Remove-Item -LiteralPath $lineFile, $nextFile -Force -ErrorAction SilentlyContinue
    if ($prev) { Say "Codex: put the earlier notify line back into $toml." } else { Say "Codex: took the aiscouter notify line out of $toml." }
  }
  # Codex with hooks: the same hooks as Claude Code, in hooks.json, and no notify line.
  function Codex-Wire {
    if (-not (Codex-Hooks)) { return (Codex-Add) }
    if ($script -match '["$`%]') { Say "Codex: the path of the script has a character that a command line cannot carry; merge these hooks into $hooksJson yourself, with the path in place:"; Write-Host (Snippet $codexEvents); return $true }
    $ok = Hooks-Add 'Codex' $hooksJson $codexEvents
    if ($ok) {
      Notify-Unwire
      Say 'Codex: open /hooks in Codex (in the Codex app: Settings > Hooks) and trust the aiscouter hooks; Codex runs a new hook only after that.'
    }
    return $true
  }

  if ($What -eq 'uninstall') {
    Hooks-Remove 'Claude Code' $settings $claudeEvents
    Hooks-Remove 'Codex' $hooksJson $codexEvents
    Notify-Unwire
    Remove-Item -LiteralPath $conf -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    if ($win) { [Environment]::SetEnvironmentVariable('AISCOUTER_TOKEN', $null, 'User') }
    Say "Removed $dir and $conf$(if ($win) { ', and the user environment variable AISCOUTER_TOKEN' })."
    Say 'Revoke the token in the panel (Automatic in-use).'
    Say 'Restart Claude Code and Codex.'
    exit 0
  }
  $url = ([string]$End).TrimEnd('/')
  if ($url -notmatch '^https?://[^\s"''\\]+$') { Say 'the hub address is missing or not an http(s) address'; exit 1 }
  $t = ''
  if (Test-Path -LiteralPath $conf) {
    $old = (Get-Content -LiteralPath $conf | Where-Object { $_ -cmatch '^AISCOUTER_TOKEN=asc_[0-9a-f]{64}\s*$' } | Select-Object -First 1)
    if ($old -and (Ask 'aiscouter: a token is set up on this computer already. Keep it? [Y/n]') -notmatch '^[nN]') { $t = $old.Substring(16).Trim() }
    Remove-Variable old
  }
  if (-not $t) { $t = Ask 'aiscouter token' -Secret }
  if ($t -cnotmatch '^asc_[0-9a-f]{64}$') { Remove-Variable t; Say 'that is not a token; run the setup again'; exit 1 }
  New-Item -ItemType File -Force $conf | Out-Null
  # By SID: a computer outside a domain has USERDOMAIN WORKGROUP, which icacls cannot map to an account.
  if ($win) { $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value; icacls $conf /inheritance:r /grant:r "*${sid}:(R,W)" | Out-Null; if ($LASTEXITCODE) { Say "could not limit $conf to you; check its permissions" } } else { chmod 600 $conf }
  Set-Content -LiteralPath $conf -Encoding ASCII -Value @("AISCOUTER_URL=$url", "AISCOUTER_TOKEN=$t")
  if ($win) { [Environment]::SetEnvironmentVariable('AISCOUTER_TOKEN', $t, 'User') }
  Remove-Variable t
  Say "saved the hub address and the token in $conf (readable by you only)$(if ($win) { ' and the user environment variable AISCOUTER_TOKEN (for MCP)' })."
  # Whether to change the Claude Code and Codex settings: AISCOUTER_WIRE=yes, no,
  # claude or codex answers without asking.
  $w = $env:AISCOUTER_WIRE
  if (-not $w) { $w = Ask 'aiscouter: add the aiscouter hooks to the Claude Code and Codex settings? [Y/n]' }
  $codexDone = $false
  if ($w -match '^[nN]') { Say 'the Claude Code and Codex settings stay as they are. The panel shows what to add.' }
  else {
    if ($w -ne 'codex') { Claude-Add }
    if ($w -ne 'claude') { $codexDone = Codex-Wire }
  }
  if (-not $codexDone) {
    # The line with this computer's path, to paste by hand.
    $c = ''
    try { Set-Clipboard -Value $notify -ErrorAction Stop; $c = ' (copied to the clipboard; paste it as it is)' } catch { }
    Say ('the notify line for Codex' + $c + ':')
    $notify
  }
  Say 'done. Restart Claude Code and Codex, so that they read the new settings.'
  exit 0
}
$ErrorActionPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
try {
  $home0 = if ($env:USERPROFILE) { $env:USERPROFILE } else { $HOME }
  $conf = if ($env:AISCOUTER_HOOK_CONFIG) { $env:AISCOUTER_HOOK_CONFIG } else { Join-Path $home0 '.aiscouter-hook' }
  $cfg = @{}
  if (Test-Path -LiteralPath $conf) {
    foreach ($l in Get-Content -LiteralPath $conf) { if ($l -match '^(AISCOUTER_URL|AISCOUTER_TOKEN)=(.*)$') { $cfg[$Matches[1]] = $Matches[2].Trim() } }
  }
  $url = if ($env:AISCOUTER_URL) { $env:AISCOUTER_URL } elseif ($env:CLAUDE_PLUGIN_OPTION_HUB_URL) { $env:CLAUDE_PLUGIN_OPTION_HUB_URL } else { $cfg['AISCOUTER_URL'] }
  $tok = if ($env:AISCOUTER_TOKEN) { $env:AISCOUTER_TOKEN } elseif ($env:CLAUDE_PLUGIN_OPTION_TOKEN) { $env:CLAUDE_PLUGIN_OPTION_TOKEN } else { $cfg['AISCOUTER_TOKEN'] }
  # Codex: the program that had the notify line before runs too, with the same
  # event, whatever happens to the report; never through a shell string.
  $hook = $What -eq 'claude' -or $End -in 'start', 'stop', 'end'
  if ($What -eq 'codex' -and -not $hook -and (Test-Path -LiteralPath $nextFile)) {
    $next = Read-Next $nextFile
    if ($next) {
      $si = New-Object System.Diagnostics.ProcessStartInfo
      $si.FileName = $next[0]
      $si.Arguments = (@($next | Select-Object -Skip 1) + @($End) | ForEach-Object { Quote-Arg $_ }) -join ' '
      $si.UseShellExecute = $false; $si.CreateNoWindow = $true
      try { [Diagnostics.Process]::Start($si) | Out-Null } catch { }
    }
  }
  # Only a token of the right shape and a plain http(s) address are used.
  if ($tok -cnotmatch '^asc_[0-9a-f]+$' -or $url -notmatch '^https?://[^\s"''\\]+$') { exit 0 }
  # One value of a JSON file: parsed, else found by its key (Windows PowerShell
  # 5.1 cannot parse a file with keys that differ only in case).
  # The regex looks inside the (flat) $Scope object first, such as
  # "oauthAccount", since the file can hold other addresses too.
  function Get-Field([string]$File, [scriptblock]$Pick, [string]$Key, [string]$Scope = '') {
    $raw = Get-Content -LiteralPath $File -Raw -Encoding UTF8
    if (-not $raw) { return '' }
    try { $v = & $Pick ($raw | ConvertFrom-Json) } catch { $v = $null }
    if (-not $v) {
      $hay = $raw
      if ($Scope) { $o = [regex]::Match($raw, '"' + $Scope + '"\s*:\s*\{[^}]*\}'); if ($o.Success) { $hay = $o.Value } }
      $m = [regex]::Match($hay, '"' + $Key + '"\s*:\s*"([^"]*)"'); if ($m.Success) { $v = $m.Groups[1].Value }
    }
    return [string]$v
  }
  if ($What -eq 'claude') {
    $dir = if ($env:CLAUDE_CONFIG_DIR) { $env:CLAUDE_CONFIG_DIR } else { $home0 }
    $f = Join-Path $dir '.claude.json'
    $body = @{ provider = 'claude'; client = 'claude-code'
      email = Get-Field $f { param($j) $j.oauthAccount.emailAddress } 'emailAddress' 'oauthAccount'
      org = Get-Field $f { param($j) $j.oauthAccount.organizationUuid } 'organizationUuid' 'oauthAccount' }
  } elseif ($What -eq 'codex') {
    $dir = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $home0 '.codex' }
    # Only "account_id" is picked from auth.json; the token fields next to it are not used.
    $body = @{ provider = 'codex'; client = 'codex'
      account_id = Get-Field (Join-Path $dir 'auth.json') { param($j) $j.tokens.account_id } 'account_id' }
  } else { exit 0 }
  # The work: a prompt starts it, Stop (Claude Code) or a finished turn (Codex) ends it.
  # (Codex notify: a turn is done.)
  if ($End -eq 'end') { $body.end = $true }
  elseif ($End -eq 'stop' -or -not $hook) { $body.work = 'stop' }
  else { $body.work = 'start' }
  $body.hook_version = $HookVersion
  # The session: a hook of Claude Code or Codex gets its input (with
  # session_id) on standard input, read only when redirected and at most 64 KB;
  # Codex notify gives its event (with thread-id) as the last argument.
  $sess = ''
  if ($hook -and [Console]::IsInputRedirected) {
    # At most a second: an input that is never closed must not keep the script waiting.
    $buf = New-Object char[] 65536
    $read = [Console]::In.ReadBlockAsync($buf, 0, $buf.Length)
    $n = if ($read.Wait(1000)) { $read.Result } else { 0 }
    $m = [regex]::Match((New-Object string ($buf, 0, [Math]::Max($n, 0))), '"session_id"\s*:\s*"([A-Za-z0-9_-]{1,128})"')
    if ($m.Success) { $sess = $m.Groups[1].Value }
  } elseif ($What -eq 'codex' -and -not $hook) {
    $m = [regex]::Match([string]$End, '"?thread-id"?\s*:\s*"?([A-Za-z0-9_-]{1,128})')
    if ($m.Success) { $sess = $m.Groups[1].Value }
  }
  if ($sess) { $body.session = $sess }
  $p = @{ Uri = $url.TrimEnd('/') + '/api/v1/inuse/ping'; Method = 'Post'; ContentType = 'application/json'
    Headers = @{ Authorization = 'Bearer ' + $tok }; Body = ($body | ConvertTo-Json -Compress); TimeoutSec = $(if ($End -eq 'end') { 1 } else { 2 }) }
  if ($PSVersionTable.PSVersion.Major -lt 6) {
    $p.UseBasicParsing = $true
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  }
  Invoke-WebRequest @p | Out-Null
} catch { }
exit 0
