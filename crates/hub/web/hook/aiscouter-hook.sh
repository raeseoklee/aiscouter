#!/bin/sh
# aiscouter hook: tells the hub which account Claude Code or Codex uses on this
# machine, so that it shows you as using it.
# Usage: aiscouter-hook.sh claude [stop|end]       (Claude Code hooks)
#        aiscouter-hook.sh codex start|stop|end    (Codex hooks)
#        aiscouter-hook.sh codex <event JSON>      (Codex notify)
#        A hook gets the session on standard input; notify gets the thread in
#        its event.
#        aiscouter-hook.sh setup <hub address>  (run once by the setup line of the panel)
#        aiscouter-hook.sh uninstall
# As a hook it reads only the account's address and organization (Claude Code)
# or the ChatGPT account id (Codex). It never reads or sends a token or a
# password. It prints nothing, does not wait for the hub and always exits 0.
# Settings: AISCOUTER_URL and AISCOUTER_TOKEN, from the environment, from the
# options of the aiscouter Claude Code plugin, or from ~/.aiscouter-hook
# (lines NAME=value; keep it chmod 600).
# The version of this script; the hub shows it, so that an old copy can be told apart.
# The setup line in the panel installs the new one again.
HOOK_VERSION=4
what=$1
end=$2
conf=${AISCOUTER_HOOK_CONFIG:-$HOME/.aiscouter-hook}
setting() { sed -n "s/^$1=//p" "$conf" 2>/dev/null | head -n 1 | tr -d '\r'; }
# Another Codex notify program that ran before aiscouter was set up, kept as
# a JSON array of strings in this file; it runs after each report.
next_file=$HOME/.aiscouter/codex-notify-next.json
# That array, one argument per line; fails on anything but plain strings.
json_args() {
  awk 'function ws() { while (p <= n && index(" \t\r\n", substr(s, p, 1)) > 0) p++ }
    { s = s $0 "\n" }
    END {
      n = length(s); p = 1; ws()
      if (substr(s, p, 1) != "[") exit 1
      p++
      while (1) {
        ws(); if (substr(s, p, 1) != "\"") exit 1
        p++; v = ""
        while (1) {
          c = substr(s, p, 1)
          if (c == "" || c == "\n") exit 1
          if (c == "\"") { p++; break }
          if (c == "\\") {
            d = substr(s, p + 1, 1); p += 2
            if (d == "\"" || d == "\\" || d == "/") v = v d
            else exit 1
            continue
          }
          v = v c; p++
        }
        if (v == "") exit 1
        print v
        ws(); c = substr(s, p, 1); p++
        if (c == "]") { ws(); exit (p <= n) ? 1 : 0 }
        if (c != ",") exit 1
      }
    }' "$1"
}
case $what in
setup | uninstall)
  # ---- setup and uninstall: run by hand; they say what they do ---------------
  [ -n "$HOME" ] || { echo 'aiscouter: HOME is not set'; exit 1; }
  say() { printf 'aiscouter: %s\n' "$*"; }
  # A personal token: asc_ and 64 hexadecimal digits.
  valid() { case $1 in asc_*[!0-9a-f]* | asc_) return 1 ;; asc_*) [ ${#1} -eq 68 ] ;; *) return 1 ;; esac; }
  backup() { [ -f "$1" ] && cp -p "$1" "$1.bak-aiscouter"; }
  # The new content goes over the file itself, so that a link or a mode stays.
  over() { cat "$1.aiscouter-new" > "$1" && rm -f "$1.aiscouter-new"; }
  dir=$HOME/.aiscouter
  cdir=${CLAUDE_CONFIG_DIR:-$HOME/.claude}
  settings=$cdir/settings.json
  xdir=${CODEX_HOME:-$HOME/.codex}
  toml=$xdir/config.toml
  hooks_json=$xdir/hooks.json
  # One hook entry: command, timeout.
  entry() { printf '{"hooks":[{"type":"command","command":"%s","timeout":%s}]}' "$1" "$2"; }
  # The aiscouter hooks of Claude Code or of Codex: the events in $evs, the
  # entry of each in e_<event>; $name, $file and $fdir say where they go.
  use_claude() {
    name='Claude Code' file=$settings fdir=$cdir evs='UserPromptSubmit Stop SessionEnd'
    c='sh ~/.aiscouter/aiscouter-hook.sh claude'
    e_UserPromptSubmit=$(entry "$c" 5) e_Stop=$(entry "$c stop" 5) e_SessionEnd=$(entry "$c end" 5) e_Interrupt=
  }
  # Codex gives a hook at the end of a session (and of an interrupted turn) 3 seconds at most.
  use_codex() {
    name=Codex file=$hooks_json fdir=$xdir evs='UserPromptSubmit Stop Interrupt SessionEnd'
    c='sh ~/.aiscouter/aiscouter-hook.sh codex'
    e_UserPromptSubmit=$(entry "$c start" 5) e_Stop=$(entry "$c stop" 5) e_Interrupt=$(entry "$c stop" 3) e_SessionEnd=$(entry "$c end" 3)
  }
  # Codex adds the event as one more argument: "$1" of the inner shell.
  notify='notify = ["sh", "-c", "sh \"$HOME/.aiscouter/aiscouter-hook.sh\" codex \"$1\"", "aiscouter"]'
  line_file=$dir/codex-notify-line
  # The top-level notify line replaced by the text in $L (or taken out when L is empty).
  notify_set() { L=$1 awk 'BEGIN { t = 1; d = 0 } /^[ \t]*\[/ { t = 0 } t && !d && /^[ \t]*notify[ \t]*=/ { d = 1; if (ENVIRON["L"] != "") print ENVIRON["L"]; next } { print }' "$toml" > "$toml.aiscouter-new" && over "$toml"; }
  # A one-line TOML array of strings as a JSON array; fails on anything else.
  toml_json() {
    awk '{ s = $0 } END {
      p = index(s, "="); s = substr(s, p + 1); n = length(s); p = 1
      while (p <= n && index(" \t", substr(s, p, 1)) > 0) p++
      if (substr(s, p, 1) != "[") exit 1
      p++; out = "["; k = 0
      while (1) {
        while (p <= n && index(" \t", substr(s, p, 1)) > 0) p++
        c = substr(s, p, 1)
        if (c == "]" && k > 0) { p++; break }
        if (c == "\"") {
          p++; v = ""
          while (1) {
            c = substr(s, p, 1)
            if (c == "") exit 1
            if (c == "\\") { v = v c substr(s, p + 1, 1); p += 2; continue }
            if (c == "\"") { p++; break }
            v = v c; p++
          }
        } else if (c == "\047") {
          p++; v = ""
          while (1) {
            c = substr(s, p, 1)
            if (c == "") exit 1
            if (c == "\047") { p++; break }
            if (c == "\\" || c == "\"") v = v "\\"
            v = v c; p++
          }
        } else exit 1
        out = out (k ? "," : "") "\"" v "\""; k++
        while (p <= n && index(" \t", substr(s, p, 1)) > 0) p++
        c = substr(s, p, 1); p++
        if (c == "]") break
        if (c != ",") exit 1
      }
      while (p <= n && index(" \t", substr(s, p, 1)) > 0) p++
      if (p <= n && substr(s, p, 1) != "#") exit 1
      print out "]"
    }'
  }
  snippet() {
    printf '{\n  "hooks": {\n'
    k=0
    for ev in $evs; do
      [ $k -gt 0 ] && printf ',\n'
      eval "printf '    \"%s\": [%s]' \"\$ev\" \"\$e_$ev\""
      k=1
    done
    printf '\n  }\n}\n'
  }
  # Adds (add) or takes away (remove) the aiscouter entries of the "hooks" of a
  # Claude Code or Codex settings file (the events in $evs; an event that has
  # an aiscouter entry already keeps it), without a JSON tool: the file is parsed in full
  # and only the "hooks" object is written again; everything else stays as it
  # is. Exit 0: the new file is on standard output; 3: nothing to do; 4: a
  # form this does not change; 5: not valid JSON.
  json_edit() {
    EVS=$evs AE_UserPromptSubmit=$e_UserPromptSubmit AE_Stop=$e_Stop AE_Interrupt=$e_Interrupt AE_SessionEnd=$e_SessionEnd awk -v mode="$1" -v MARK=aiscouter-hook '
      BEGIN { nev = split(ENVIRON["EVS"], EV, " "); for (i = 1; i <= nev; i++) isev[EV[i]] = 1 }
      function ev(k) { return (k in isev) }
      function ours(k) { return ENVIRON["AE_" k] }
      function ws() { while (p <= n && index(" \t\r\n", substr(s, p, 1)) > 0) p++ }
      function str(   c) {
        if (substr(s, p, 1) != "\"") return 0
        p++
        while (p <= n) {
          c = substr(s, p, 1)
          if (c == "\\") { p += 2; continue }
          if (c == "\"") { p++; return 1 }
          if (c == "\n") return 0
          p++
        }
        return 0
      }
      function num(   t) {
        t = substr(s, p, 64)
        if (match(t, /^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?/)) { p += RLENGTH; return 1 }
        return 0
      }
      function val(role,   c) {
        ws(); c = substr(s, p, 1)
        if (c == "{") return obj(role)
        if (c == "[") return arr(role)
        if (role != "") bad = 1
        if (c == "\"") return str()
        if (substr(s, p, 4) == "true" || substr(s, p, 4) == "null") { p += 4; return 1 }
        if (substr(s, p, 5) == "false") { p += 5; return 1 }
        return num()
      }
      function obj(role,   ks, key, c) {
        if (role != "" && role != "top" && role != "hooks") bad = 1
        if (role == "top") top = p
        if (role == "hooks") hs = p
        p++; ws()
        if (substr(s, p, 1) == "}") { p++; if (role == "top") topempty = 1; if (role == "hooks") he = p; return 1 }
        while (1) {
          ws(); ks = p
          if (!str()) return 0
          key = substr(s, ks + 1, p - ks - 2)
          ws(); if (substr(s, p, 1) != ":") return 0
          p++
          if (role == "top" && key == "hooks") {
            if (hooks) bad = 1
            hooks = 1
            if (!val("hooks")) return 0
          } else if (role == "hooks") {
            if (key in seen) bad = 1
            seen[key] = 1
            m++; mk[m] = ks; mname[m] = key
            ws(); mv[m] = p
            if (ev(key)) { if (!val("m" m)) return 0 }
            else if (!val("")) return 0
            me[m] = p
          } else if (!val("")) return 0
          ws(); c = substr(s, p, 1); p++
          if (c == "}") { if (role == "hooks") he = p; return 1 }
          if (c != ",") return 0
        }
      }
      function arr(role,   es, c) {
        if (role == "top" || role == "hooks") bad = 1
        p++; ws()
        if (substr(s, p, 1) == "]") { p++; return 1 }
        while (1) {
          ws(); es = p
          if (!val("")) return 0
          if (role != "") { k = ++ec[role]; el_s[role, k] = es; el_e[role, k] = p }
          ws(); c = substr(s, p, 1); p++
          if (c == "]") return 1
          if (c != ",") return 0
        }
      }
      # One member of "hooks", written again: its key as it was, and for the
      # three events the entries with ours added or taken away.
      function member(i,   r, x, j, el, gone, has) {
        if (!ev(mname[i])) return substr(s, mk[i], me[i] - mk[i])
        r = "m" i; x = ""
        for (j = 1; j <= ec[r]; j++) {
          el = substr(s, el_s[r, j], el_e[r, j] - el_s[r, j])
          if (index(el, MARK) > 0) {
            if (mode == "remove") { gone++; removed++; continue }
            has = 1
          }
          x = x (x == "" ? "" : ",") el
        }
        if (mode == "add" && !has) { x = ours(mname[i]) (x == "" ? "" : ",") x; added++ }
        if (mode == "remove" && x == "" && gone > 0) return ""
        return substr(s, mk[i], mv[i] - mk[i]) "[" x "]"
      }
      { s = s $0 "\n" }
      END {
        n = length(s); p = 1
        ws(); if (substr(s, p, 1) != "{") exit 5
        if (!val("top")) exit 5
        ws(); if (p <= n) exit 5
        if (bad) exit 4
        if (mode == "remove" && index(s, MARK) == 0) exit 3
        if (!hooks) {
          if (mode == "remove") exit 4
          x = ""
          for (i = 1; i <= nev; i++) x = x (i > 1 ? "," : "") "\"" EV[i] "\":[" ours(EV[i]) "]"
          printf "%s", substr(s, 1, top) "\"hooks\":{" x "}" (topempty ? "" : ",") substr(s, top + 1)
          exit 0
        }
        x = ""
        for (i = 1; i <= m; i++) {
          got[mname[i]] = 1
          t = member(i)
          if (t != "") x = x (x == "" ? "" : ",") t
        }
        if (mode == "add") {
          for (i = nev; i >= 1; i--) if (!(EV[i] in got)) { x = "\"" EV[i] "\":[" ours(EV[i]) "]" (x == "" ? "" : ",") x; added++ }
          if (!added) exit 3
        } else if (!removed) exit 4
        printf "%s", substr(s, 1, hs - 1) "{" x "}" substr(s, he)
        exit 0
      }' "$2"
  }
  # The top-level notify line of the Codex settings (before any [table]).
  notify_now() { awk '/^[ \t]*\[/ { exit } /^[ \t]*notify[ \t]*=/ { print; exit }' "$toml" 2>/dev/null; }
  hooks_add() {
    if [ ! -f "$file" ] || ! grep -q '[^[:space:]]' "$file" 2>/dev/null; then
      mkdir -p "$fdir" && backup "$file"
      snippet > "$file" && say "$name: wrote the aiscouter hooks to $file."
      return
    fi
    json_edit add "$file" > "$file.aiscouter-new"
    r=$?
    [ $r -eq 0 ] || rm -f "$file.aiscouter-new"
    case $r in
    0) backup "$file" && over "$file" && say "$name: added the aiscouter hooks to $file (the old file is $file.bak-aiscouter)." ;;
    3) say "$name: the aiscouter hooks are in $file already." ;;
    4) say "$name: $file has \"hooks\" in a form that this setup does not change. Nothing changed. Merge these hooks yourself:"; snippet; return 1 ;;
    *) say "$name: $file is not valid JSON. Nothing changed. Fix the file, then merge these hooks yourself:"; snippet; return 1 ;;
    esac
  }
  hooks_remove() {
    [ -f "$file" ] && grep -q aiscouter-hook "$file" 2>/dev/null || return 0
    json_edit remove "$file" > "$file.aiscouter-new"
    r=$?
    [ $r -eq 0 ] || rm -f "$file.aiscouter-new"
    case $r in
    0) backup "$file" && over "$file" && say "$name: took the aiscouter hooks out of $file (the old file is $file.bak-aiscouter)." ;;
    3) ;;
    *) say "$name: could not take the aiscouter hooks out of $file. Nothing changed. Remove the entries with aiscouter-hook yourself." ;;
    esac
  }
  claude_add() { use_claude; hooks_add; }
  # The notify line of an earlier aiscouter setup goes: the line that was
  # there before comes back as it was, or ours is taken out.
  notify_unwire() {
    case $(notify_now) in
    *aiscouter-hook*)
      prev=
      [ -f "$line_file" ] && prev=$(head -n 1 "$line_file")
      if [ -n "$prev" ]; then
        backup "$toml" && notify_set "$prev" && say "Codex: put the earlier notify line back into $toml (the old file is $toml.bak-aiscouter)."
      else
        backup "$toml" && notify_set "" && say "Codex: took the aiscouter notify line out of $toml (the old file is $toml.bak-aiscouter)."
      fi
      rm -f "$line_file" "$next_file" ;;
    esac
  }
  # Whether this Codex runs hooks: "codex features list" says so (at most 5
  # seconds); AISCOUTER_CODEX_HOOKS=yes or no decides without asking Codex.
  codex_hooks() {
    case ${AISCOUTER_CODEX_HOOKS-} in [yY]*) return 0 ;; [nN]*) return 1 ;; esac
    command -v codex > /dev/null 2>&1 || return 1
    o=$(mktemp "${TMPDIR:-/tmp}/aiscouter.XXXXXX") || return 1
    codex features list > "$o" 2>/dev/null < /dev/null &
    p=$!
    k=0
    while kill -0 $p 2>/dev/null && [ $k -lt 10 ]; do sleep 0.5 2>/dev/null || sleep 1; k=$((k + 1)); done
    kill $p 2>/dev/null
    wait $p 2>/dev/null
    awk '$1 == "hooks" && $NF == "true" { f = 1 } END { exit !f }' "$o"
    r=$?
    rm -f "$o"
    return $r
  }
  # Codex with hooks: the same hooks as Claude Code, in hooks.json, and no notify line.
  codex_wire() {
    if codex_hooks; then
      use_codex
      hooks_add && notify_unwire && say "Codex: open /hooks in Codex (in the Codex app: Settings > Hooks) and trust the aiscouter hooks; Codex runs a new hook only after that."
    else
      codex_add
    fi
  }
  codex_add() {
    now=$(notify_now)
    case $now in
    *aiscouter-hook*)
      if [ "$now" = "$notify" ]; then
        say "Codex: the aiscouter notify line is in $toml already."
      else
        backup "$toml" && notify_set "$notify" && say "Codex: updated the aiscouter notify line in $toml (the old file is $toml.bak-aiscouter)."
      fi ;;
    ?*)
      say "Codex: $toml has a notify line of another program: $now"
      c=${AISCOUTER_WIRE-}
      if [ -z "$c" ]; then
        printf 'aiscouter: keep it, and run it after each aiscouter report with the same data? [Y/n] '
        read -r c || c=
      fi
      case $c in [nN]*) c= ;; *) c=y ;; esac
      j=
      [ -n "$c" ] && j=$(printf '%s\n' "$now" | toml_json) && [ -n "$j" ] && printf '%s\n' "$j" > "$toml.aiscouter-args" && json_args "$toml.aiscouter-args" > /dev/null || j=
      rm -f "$toml.aiscouter-args"
      if [ -n "$j" ]; then
        mkdir -p "$dir" && printf '%s\n' "$j" > "$next_file" && printf '%s\n' "$now" > "$line_file" &&
          backup "$toml" && notify_set "$notify" &&
          say "Codex: aiscouter now reports first and then runs that program, as before (the old file is $toml.bak-aiscouter; uninstall puts the line back)."
      else
        [ -n "$c" ] && say "Codex: that line has a form this setup cannot keep. Nothing changed."
        say "Codex runs only one notify program. To use aiscouter, replace that line with this one:"
        printf '%s\n' "$notify"
      fi ;;
    *)
      mkdir -p "$xdir" || return
      if [ -f "$toml" ]; then
        backup "$toml" && { printf '%s\n' "$notify"; cat "$toml"; } > "$toml.aiscouter-new" && over "$toml" && say "Codex: added the notify line at the top of $toml (the old file is $toml.bak-aiscouter)."
      else
        printf '%s\n' "$notify" > "$toml" && say "Codex: wrote the notify line to $toml."
      fi ;;
    esac
  }
  if [ "$what" = uninstall ]; then
    use_claude; hooks_remove
    use_codex; hooks_remove
    notify_unwire
    rm -f "$conf" && rm -rf "$dir" && say "Removed $dir and $conf."
    say "Revoke the token in the panel (Automatic in-use), and take the AISCOUTER_TOKEN line out of your shell profile if you added it."
    say "Restart Claude Code and Codex."
    exit 0
  fi
  url=${end%/}
  case $url in *[\"\'\ \\\	]*) url= ;; http://?* | https://?*) ;; *) url= ;; esac
  [ -n "$url" ] || { say 'the hub address is missing or not an http(s) address'; exit 1; }
  t=
  old=$(setting AISCOUTER_TOKEN)
  if valid "$old"; then
    printf 'aiscouter: a token is set up on this computer already. Keep it? [Y/n] '
    read -r k || k=
    case $k in [nN]*) ;; *) t=$old ;; esac
  fi
  if [ -z "$t" ]; then
    printf 'aiscouter token: '
    stty -echo 2>/dev/null
    read -r t || t=
    stty echo 2>/dev/null
    echo
  fi
  valid "$t" || { unset t old; say 'that is not a token; run the setup again'; exit 1; }
  (umask 077 && printf 'AISCOUTER_URL=%s\nAISCOUTER_TOKEN=%s\n' "$url" "$t" > "$conf") && chmod 600 "$conf" || exit 1
  unset t old
  say "saved the hub address and the token in $conf (readable by you only)."
  # Whether to change the Claude Code and Codex settings: AISCOUTER_WIRE=yes, no,
  # claude or codex answers without asking.
  w=${AISCOUTER_WIRE-}
  if [ -z "$w" ]; then
    printf 'aiscouter: add the aiscouter hooks to the Claude Code and Codex settings? [Y/n] '
    read -r w || w=
  fi
  case $w in
  [nN]*) say "the Claude Code and Codex settings stay as they are. The panel shows what to add." ;;
  claude) claude_add ;;
  codex) codex_wire ;;
  *) claude_add; codex_wire ;;
  esac
  say 'done. Restart Claude Code and Codex, so that they read the new settings.'
  say 'For MCP, add this line to your shell profile:'
  echo 'export AISCOUTER_TOKEN="$(sed -n "s/^AISCOUTER_TOKEN=//p" ~/.aiscouter-hook)"'
  exit 0 ;;
esac
# Codex: the program that had the notify line before runs too, with the same
# event, whatever happens to the report; its argument list is never a shell string.
hook=
case $what:$end in claude:* | codex:start | codex:stop | codex:end) hook=1 ;; esac
if [ "$what" = codex ] && [ -z "$hook" ] && [ -f "$next_file" ]; then
  event=$2
  if args=$(json_args "$next_file"); then
    ifs=$IFS
    IFS='
'
    set -f
    # shellcheck disable=SC2086
    set -- $args
    set +f
    IFS=$ifs
    [ $# -gt 0 ] && ("$@" "$event" < /dev/null > /dev/null 2>&1 &)
    set -- codex "$event"
  fi
fi
url=${AISCOUTER_URL:-${CLAUDE_PLUGIN_OPTION_HUB_URL:-$(setting AISCOUTER_URL)}}
tok=${AISCOUTER_TOKEN:-${CLAUDE_PLUGIN_OPTION_TOKEN:-$(setting AISCOUTER_TOKEN)}}
# Only a token of the right shape and a plain http(s) address are used.
case $tok in asc_*[!0-9a-f]* | asc_) exit 0 ;; asc_*) ;; *) exit 0 ;; esac
case $url in *[\"\'\ \\\	]*) exit 0 ;; http://?* | https://?*) ;; *) exit 0 ;; esac
# The first "key": "value" of a JSON file; quotes and controls are dropped.
field() { grep -o "\"$1\"[[:space:]]*:[[:space:]]*\"[^\"]*\"" "$2" 2>/dev/null | head -n 1 | sed 's/^.*:[[:space:]]*"//; s/"$//' | tr -d '"\\[:cntrl:]'; }
# The same, from text.
pick() { printf '%s\n' "$2" | grep -o "\"$1\"[[:space:]]*:[[:space:]]*\"[^\"]*\"" | head -n 1 | sed 's/^.*:[[:space:]]*"//; s/"$//' | tr -d '"\\[:cntrl:]'; }
# A session or thread id from JSON text: letters, digits, - and _ only, at most 128.
sid() { v=$(printf '%s\n' "$2" | grep -o "\"$1\"[[:space:]]*:[[:space:]]*\"[A-Za-z0-9_-]*\"" | head -n 1 | sed 's/^.*:[[:space:]]*"//; s/"$//'); [ ${#v} -le 128 ] && printf '%s' "$v"; }
case $what in
claude)
  f=${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json
  # .claude.json can hold other addresses too: take them from the (flat)
  # "oauthAccount" object, the account Claude Code is signed in with; only
  # without that object, from the whole file.
  o=$(tr '\r\n' '  ' < "$f" 2>/dev/null | grep -o '"oauthAccount"[[:space:]]*:[[:space:]]*{[^}]*}' | head -n 1)
  [ -n "$o" ] || o=$(tr '\r\n' '  ' < "$f" 2>/dev/null)
  body="{\"provider\":\"claude\",\"client\":\"claude-code\",\"email\":\"$(pick emailAddress "$o")\",\"org\":\"$(pick organizationUuid "$o")\"" ;;
codex)
  # Only "account_id" is taken from auth.json; the token fields next to it are not read.
  body="{\"provider\":\"codex\",\"client\":\"codex\",\"account_id\":\"$(field account_id "${CODEX_HOME:-$HOME/.codex}/auth.json")\"" ;;
*) exit 0 ;;
esac
# The session: a hook's input (with session_id) comes on standard input, read
# only from a pipe or file, at most 64 KB, and for at most a second (an input
# that is never closed must not keep the script waiting). Codex notify has the
# thread in its event.
if [ -n "$hook" ]; then
  inp=
  [ -t 0 ] || inp=$( { head -c 65536 <&3 & h=$!; { sleep 1; kill "$h"; } >/dev/null 2>&1 & k=$!; wait "$h"; kill "$k"; } 3<&0 2>/dev/null | tr '\r\n' '  ')
  session=$(sid session_id "$inp")
else
  session=$(sid thread-id "$end")
fi
# The work: a prompt starts it, Stop (or a finished turn, for Codex notify) ends it.
case $hook:$end in
1:end) body="$body,\"end\":true" ;;
1:stop | :*) body="$body,\"work\":\"stop\"" ;;
*) body="$body,\"work\":\"start\"" ;;
esac
body="$body,\"hook_version\":$HOOK_VERSION"
[ -n "$session" ] && body="$body,\"session\":\"$session\""
# The token goes to curl on its standard input, not on the command line.
printf 'header = "Authorization: Bearer %s"\n' "$tok" | curl -K - -m 2 -s -o /dev/null -X POST -H 'Content-Type: application/json' --data "$body}" "${url%/}/api/v1/inuse/ping" >/dev/null 2>&1 &
exit 0
