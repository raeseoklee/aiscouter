[English](../auto-inuse.md) | **한국어**

# 자동 사용 표시

[README](../../README.ko.md) | [설정](configuration.md) | [API](api.md) | [보안](security.md) | [이전과 백업](migration.md) | 자동 사용 표시

내 컴퓨터의 Claude Code와 Codex가 어떤 계정을 쓰는지 aiscouter에 알릴 수 있습니다. 그러면 작업하는 동안 그 계정에 내 사용 중 표시가 "자동"과 함께 켜집니다("나 사용 중 · 자동"). 같은 토큰으로 Claude Code나 Codex를 MCP로 연결할 수도 있습니다. 연결하면 어시스턴트가 계정 사용량을 묻고 내 사용 중 표시를 켜고 끌 수 있습니다.

상주하는 프로그램은 없습니다. Claude Code가 프롬프트를 받거나 Codex가 답을 마칠 때 짧은 스크립트가 요청을 한 번 보내고 끝납니다. 설정 명령 하나로 스크립트를 설치하고, 동의하면 Claude Code와 Codex 설정에도 넣습니다. 제거도 명령 하나로 합니다.

<img src="../images/auto.ko.webp" alt="데모 데이터를 보여 주는 자동 사용 표시 창. 개인 토큰과 설정 명령이 보입니다">

## 목차

- [동작 방식](#동작-방식)
- [설정](#설정)
  - [설정 파일 변경](#설정-파일-변경)
  - [스크립트 버전](#스크립트-버전)
  - [제거](#제거)
- [Claude Code](#claude-code)
- [Codex](#codex)
- [Claude Code 플러그인](#claude-code-플러그인)
- [MCP](#mcp)
- [확인과 문제 해결](#확인과-문제-해결)
- [스크립트가 읽고 보내는 것](#스크립트가-읽고-보내는-것)

## 동작 방식

1. 내 이름 메뉴의 '자동 사용 표시'에서 개인 토큰을 만듭니다. 만들 때 비밀번호를 한 번 더 입력합니다. 벽걸이 모니터에서 로그인한 세션에서는 만들 수 없습니다. 토큰은 만들 때 한 번만 보여 줍니다. 한 사람이 5개까지 만들 수 있습니다.
2. 패널이 내 운영체제(Windows, macOS, Linux)에 맞는 명령을 보여 줍니다. 처음에는 브라우저의 운영체제를 고르고, 탭으로 바꿀 수 있습니다.
3. 훅 스크립트가 Claude Code나 Codex의 로컬 설정에서 계정 식별자를 읽습니다. 그리고 이 식별자를 토큰과 함께 `POST /api/v1/inuse/ping`으로 보냅니다.
4. 허브는 수집기가 아는 같은 식별자로 계정을 찾습니다. 내가 볼 수 있고 표시할 수 있는 계정이면 자동 표시가 켜집니다.
5. 표시는 작업을 따라갑니다.
   - **Claude Code**: 질문을 보내면 **작업 중**으로 켜집니다. Claude Code가 작업하는 동안에는 시간이 얼마나 걸리든 켜져 있습니다. 작업이 끝나면(`Stop` 훅) **작업 끝**으로 바뀌고 30분 뒤에 꺼집니다. 다시 질문하면 다시 작업 중으로 켜집니다. 세션이 끝나면 바로 꺼집니다.
   - **훅을 지원하는 Codex**(최근 버전, `codex features list`에 `hooks ... true`가 나옴): Claude Code와 같습니다. 질문하면 작업 중으로 켜지고, 답을 마치거나 Esc로 멈추면(`Interrupt`) 작업 끝이 되며, 세션이 끝나면 꺼집니다.
   - **훅을 지원하지 않는 Codex**(이전 버전): `notify` 줄이 답을 마칠 때 보고합니다. 표시는 그 뒤 30분 동안 유지됩니다. 답의 시작이나 세션의 끝을 알리는 이벤트는 없습니다.
   - 30분은 관리자가 **설정**에서 5분에서 240분 사이로 바꿀 수 있습니다.
   - Esc로 작업을 멈추면 Claude Code가 `Stop`을 보내지 않습니다. 이때 표시는 다음 질문, 세션 끝, 최대 연속 시간 가운데 먼저 오는 때까지 작업 중으로 남습니다.
6. 자동 표시는 직접 무언가를 하지 않으면 작업 중이어도 한 번에 12시간을 넘기지 않습니다. 12시간이 지나면 보고가 정한 시간 동안 멈추거나 직접 표시를 켤 때까지 보고를 무시합니다. 관리자가 **설정**에서 12시간을 1~24시간으로 바꿀 수 있습니다.
7. 스크립트는 Claude Code 세션 ID나 Codex 스레드 ID도 보냅니다. 허브는 이 값의 해시만 저장합니다. 같은 세션에서 다른 계정으로 로그인하면(예: `/login`) 자동 표시가 이전 계정에서 새 계정으로 옮겨 갑니다. 내 다른 세션이 아직 이전 계정을 보고하고 있으면 그 표시는 남습니다. 세션 하나가 끝나도 내 다른 세션이 같은 계정을 보고하는 동안에는 표시가 남습니다.
8. 나만 보기로 둔 내 개인 계정에는 표시를 하지 않습니다. 패널에 그 이유가 나옵니다. 그룹이나 전체에 공개하면 표시됩니다.

직접 켠 표시가 항상 우선합니다. 보고가 와도 직접 켠 표시는 줄어들지 않고 자동으로 바뀌지 않습니다. 세션이 끝나도 지워지지 않습니다. 자동 표시에서 "사용 시작"이나 "연장"을 누르면 일반 표시로 바뀌고, 끝나는 시각은 적어도 그대로 유지됩니다.

## 설정

패널의 한 줄 설정 명령을 한 번 실행하세요. 이 명령은 스크립트를 내려받아 확인한 뒤 `aiscouter-hook.sh setup`(Windows는 `aiscouter-hook.ps1 setup`)을 실행하고, 나머지는 스크립트가 처리합니다.

- 내려받은 스크립트를 명령에 들어 있는 허브의 SHA-256 해시와 비교합니다. 해시가 다르면 아무것도 설치하지 않습니다. 스크립트는 `~/.aiscouter/aiscouter-hook.sh`(Windows는 `%USERPROFILE%\.aiscouter\aiscouter-hook.ps1`)에 둡니다.
- 이 컴퓨터에 이미 토큰이 설정되어 있으면 그대로 쓸지 묻습니다(Enter를 누르면 그대로 씁니다). 토큰이 없으면 토큰을 묻습니다. 토큰을 만들 때 페이지에 보인 값을 붙여 넣으세요. 입력이 화면에 보이지 않으므로 토큰이 화면, 셸 기록, 프로세스 목록에 남지 않습니다.
- 설정 파일 `~/.aiscouter-hook`(Windows는 `%USERPROFILE%\.aiscouter-hook`)을 만듭니다. 파일에는 `AISCOUTER_URL=`과 `AISCOUTER_TOKEN=` 두 줄이 들어가고, 나만 읽을 수 있습니다(`chmod 600`, Windows는 내 사용자만 허용하는 ACL).
- "add the aiscouter hooks to the Claude Code and Codex settings? [Y/n]"(Claude Code와 Codex 설정에 aiscouter 훅을 넣을지)를 묻습니다. Enter나 Y를 누르면 [설정 파일 변경](#설정-파일-변경)에 적힌 대로 두 파일을 바꿉니다. N을 누르면 파일을 그대로 두므로 직접 넣으세요([Claude Code](#claude-code), [Codex](#codex)).
- MCP용으로 Windows에서는 사용자 환경 변수 `AISCOUTER_TOKEN`을 만듭니다. macOS와 Linux에서는 설정 파일에서 토큰을 읽는 줄을 출력하며, 이 줄을 셸 프로필에 직접 넣으면 됩니다. 프로필은 고치지 않습니다.
- 마지막으로 Claude Code와 Codex를 다시 시작하라고 알려 줍니다. 다시 시작해야 새 설정을 읽습니다.

설정 파일을 바꿀지 묻지 않게 하려면 설정 명령을 실행하기 전에 `AISCOUTER_WIRE`를 정하세요. 값은 `yes`, `no`, `claude`(Claude Code만), `codex`(Codex만)입니다. 예를 들어 `export AISCOUTER_WIRE=codex`, PowerShell에서는 `$env:AISCOUTER_WIRE = 'codex'`입니다.

페이지가 https가 아닌 http라면 설정 명령은 믿을 수 있는 네트워크에서만 실행하세요. 같은 네트워크의 누군가가 페이지와 명령을 바꿀 수 있기 때문입니다. https가 더 안전합니다.

허브는 스크립트를 `/hook/aiscouter-hook.sh`와 `/hook/aiscouter-hook.ps1`에서 제공합니다. 스크립트에는 비밀 값이 없습니다. 환경 변수 `AISCOUTER_URL`과 `AISCOUTER_TOKEN`이 있으면 파일보다 우선합니다. `AISCOUTER_HOOK_CONFIG`로 다른 설정 파일을 지정할 수 있습니다.

필요한 것:

- **Windows**: Windows에 기본으로 들어 있는 Windows PowerShell 5.1 또는 PowerShell 7. 관리자 권한은 필요 없습니다. 스크립트는 `powershell -NoProfile -ExecutionPolicy Bypass -File ...`로 실행하므로 실행 정책이 `Restricted`여도 동작합니다. 창을 띄우지 않습니다.
- **macOS와 Linux**: `sh`와 `curl`. BSD 도구(macOS), GNU 도구, busybox에서 모두 동작합니다. JSON 도구는 필요 없습니다.

### 설정 파일 변경

Y를 누르면 설정 명령은 aiscouter 항목만 바꿉니다.

- **Claude Code**(`CLAUDE_CONFIG_DIR`이 있으면 그 폴더, 없으면 `~/.claude`의 `settings.json`): [Claude Code](#claude-code)에 나온 `UserPromptSubmit`, `Stop`, `SessionEnd` 항목을 하나씩 추가합니다. 이전 설정이 `UserPromptSubmit`과 `SessionEnd`만 넣었다면 `Stop`을 추가합니다. 다른 훅과 설정은 그대로 둡니다. 파일이 없으면 새로 만듭니다.
- **훅을 지원하는 Codex**(설정 명령이 `codex features list`로 최대 5초 동안 확인하며, `AISCOUTER_CODEX_HOOKS=yes` 또는 `no`로 정할 수도 있음): `CODEX_HOME`이 있으면 그 폴더, 없으면 `~/.codex`의 `hooks.json`에 [Codex](#codex)에 나온 훅을 넣고, `notify` 줄은 쓰지 않습니다. 이전 설정이 aiscouter `notify` 줄을 넣었다면 그 줄을 빼고, 그 전에 있던 줄(예: Codex 앱의 컴퓨터 사용 도우미)을 원래 내용 그대로 되돌립니다. Codex는 새 훅을 신뢰한 뒤에만 실행합니다. Codex에서 `/hooks`를 열고(Codex 앱은 **설정 > Hooks**) aiscouter 훅을 신뢰하세요.
- **훅을 지원하지 않는 Codex**(`CODEX_HOME`이 있으면 그 폴더, 없으면 `~/.codex`의 `config.toml`): 맨 위에 `notify` 줄을 넣습니다. Windows에서는 내 스크립트의 실제 경로가 들어갑니다. 최상위 `notify` 줄이 다른 프로그램의 것이면(예: Codex 앱의 컴퓨터 사용 도우미) 그 프로그램을 계속 실행할지 묻습니다(기본값 Y, `AISCOUTER_WIRE`로도 답할 수 있음). Y를 누르면 그 프로그램과 인자를 `~/.aiscouter/codex-notify-next.json`에 저장하고 aiscouter 줄을 넣습니다. 스크립트는 보고를 보낸 뒤 그 프로그램을 원래 인자와 같은 JSON 이벤트로 실행합니다. Codex가 실행하던 방식 그대로이며, 셸을 거치지 않습니다. 제거하면 원래 줄이 돌아옵니다.
- 파일을 바꾸기 전에 바로 옆에 `settings.json.bak-aiscouter`, `config.toml.bak-aiscouter`로 복사해 둡니다. 가장 최근 사본 하나만 남깁니다.
- 이미 들어 있는 항목은 다시 넣지 않으므로 설정 명령을 여러 번 실행해도 됩니다.
- 안전하게 바꿀 수 없을 때는 파일을 바꾸지 않고 넣을 내용을 출력합니다. `settings.json`이 올바른 JSON이 아닐 때, `hooks`의 형식이 예상과 다를 때, 다른 프로그램의 `notify` 줄을 안전하게 읽을 수 없을 때(예: 여러 줄에 걸친 배열), 그 줄을 유지할지 묻는 질문에 N을 눌렀을 때가 그렇습니다. Codex는 `notify` 프로그램을 하나만 실행하므로 어느 것을 남길지는 직접 정하세요. 이때 Windows에서는 Codex 줄을 클립보드에도 복사합니다.
- Codex 앱은 업데이트할 때 자기 `notify` 줄을 다시 쓸 수 있습니다. Codex 앱을 업데이트한 뒤 Codex의 보고가 멈추면 설정 명령을 다시 실행하세요.

macOS와 Linux에서는 `settings.json`의 `hooks` 부분이 한 줄로 촘촘하게 바뀌고, 나머지 부분의 형식은 그대로입니다. Windows에서는 PowerShell이 파일 전체를 자체 들여쓰기로 다시 씁니다.

### 스크립트 버전

스크립트마다 버전 번호가 있고(sh 스크립트는 `HOOK_VERSION`, PowerShell 스크립트는 `$HookVersion`), 보고할 때 함께 보냅니다. 패널의 토큰 목록에는 토큰마다 마지막으로 보고한 스크립트의 버전이 보입니다. 이 버전이 허브가 제공하는 버전보다 낮거나 버전 없이 보고하는 예전 스크립트라면, 패널에 새 스크립트가 있다고 표시됩니다. 설정 명령을 다시 실행하세요. 같은 해시 확인을 거쳐 새 스크립트를 설치하고, 토큰을 그대로 쓸지 묻고, 이미 들어 있는 항목은 다시 넣지 않습니다. 관리자도 사용자 상세의 토큰 목록에서 버전을 볼 수 있습니다.

### 제거

패널의 **제거**에 명령이 있습니다.

```sh
sh ~/.aiscouter/aiscouter-hook.sh uninstall
```

Windows에서는 PowerShell에서 실행합니다.

```powershell
& (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File "$HOME\.aiscouter\aiscouter-hook.ps1" uninstall
```

Claude Code와 Codex 설정에서 aiscouter 항목만 빼고(같은 방식으로 백업을 남김), `~/.aiscouter`와 `~/.aiscouter-hook`을 지웁니다. Windows에서는 사용자 환경 변수 `AISCOUTER_TOKEN`도 지웁니다. 없는 항목은 건너뜁니다. 그다음 패널에서 토큰을 폐기하고, 셸 프로필에 `AISCOUTER_TOKEN` 줄을 넣었다면 빼고, Claude Code와 Codex를 다시 시작하세요.

## Claude Code

설정 명령에서 Y를 누르면 이 항목이 들어갑니다. 직접 넣으려면 `~/.claude/settings.json`(Windows는 `%USERPROFILE%\.claude\settings.json`)에 hooks를 넣으세요. 파일에 이미 `hooks`가 있으면 그 안에 합칩니다. macOS와 Linux의 예:

```json
{
  "hooks": {
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh claude", "timeout": 5 }] }],
    "Stop": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh claude stop", "timeout": 5 }] }],
    "SessionEnd": [{ "hooks": [{ "type": "command", "command": "sh ~/.aiscouter/aiscouter-hook.sh claude end", "timeout": 5 }] }]
  }
}
```

Windows에서는 명령이 `powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$USERPROFILE/.aiscouter/aiscouter-hook.ps1" claude`입니다. Claude Code가 Git Bash로 실행하며, Git Bash가 `$USERPROFILE`을 풀어 줍니다.

스크립트는 `CLAUDE_CONFIG_DIR`이 있으면 그 폴더에서, 없으면 홈 폴더에서 `.claude.json`을 읽습니다. Claude Code는 훅마다 입력을 JSON으로 표준 입력에 넘깁니다. 스크립트는 입력이 파이프로 올 때만 최대 64KB를 읽고, 그중 `session_id`만 씁니다.

## Codex

### 훅을 지원하는 Codex

Codex가 훅을 지원하면 설정 명령이 `~/.codex/hooks.json`(Windows는 `%USERPROFILE%\.codex\hooks.json`, `CODEX_HOME`이 있으면 그 폴더)에 다음 항목을 넣습니다. 직접 넣으려면 그 파일의 `hooks`에 합치세요. macOS와 Linux의 예입니다.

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

- Codex는 훅마다 입력을 JSON으로 표준 입력에 넘깁니다. 스크립트는 그중 `session_id`만 씁니다.
- Codex는 세션 끝(과 멈춘 답)의 훅에 최대 3초를 줍니다. 스크립트는 그 안에 보고를 보냅니다. macOS와 Linux에서는 백그라운드로, Windows에서는 1초 제한을 두고 보냅니다.
- Codex는 세션의 셸로 명령을 실행합니다. macOS와 Linux에서는 로그인 셸(`$SHELL -c`), Windows에서는 PowerShell(`-Command`)이나 `cmd.exe /C`입니다. Windows의 명령은 `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "<내 스크립트 경로>" codex start`(그리고 `stop`, `end`)이며, 전체 경로를 큰따옴표로 감싸 두 셸에서 모두 동작합니다. 이 경로는 설정 명령만 알므로 항목은 설정 명령으로 넣으세요.
- 넣은 뒤 Codex의 `/hooks`(Codex 앱은 **설정 > Hooks**)에서 훅을 신뢰하세요. Codex는 새 훅이나 바뀐 훅을 신뢰하기 전까지 실행하지 않습니다.

### 훅을 지원하지 않는 Codex

Codex가 훅을 지원하지 않으면 설정 명령에서 Y를 누를 때 이 줄이 들어갑니다. 직접 넣으려면 `~/.codex/config.toml`(Windows는 `%USERPROFILE%\.codex\config.toml`)의 맨 위에 `notify` 줄을 넣으세요. Codex는 답을 마칠 때마다 이 줄을 실행하고 JSON 인자 하나를 덧붙입니다. 스크립트는 그중 `thread-id`만 씁니다.

```toml
notify = ["sh", "-c", "sh \"$HOME/.aiscouter/aiscouter-hook.sh\" codex \"$1\"", "aiscouter"]
```

Windows의 Codex는 셸 없이 프로그램을 실행하므로, 이 줄에 스크립트의 전체 경로가 들어가야 합니다. 이 경로는 설정 명령만 압니다. 설정 명령이 이 줄을 직접 넣지 않았다면(N을 눌렀거나 다른 `notify` 줄이 있을 때) 내 경로를 채운 줄을 출력하고 클립보드에도 복사해 둡니다. 경로를 직접 입력하지 말고 그 줄을 그대로 붙여 넣으세요. 줄의 모양은 다음과 같고, `<내 스크립트 경로>` 자리에 내 경로가 들어갑니다.

```toml
notify = ['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', '<내 스크립트 경로>', 'codex']
```

패널에도 같은 모양이 보이며, 경로 부분은 따로 표시됩니다. 이 줄에는 복사 버튼이 없습니다. 클립보드를 쓸 수 없는 환경에서는 줄을 출력만 합니다. 줄이 다시 필요하면 설정 명령을 한 번 더 실행하세요.

스크립트는 `CODEX_HOME`이 있으면 그 폴더에서, 없으면 `~/.codex`에서 `auth.json`을 읽습니다.

## Claude Code 플러그인

Claude Code용 훅과 MCP는 플러그인으로도 제공합니다. 플러그인은 이 저장소의 [`integrations/claude-code-plugin`](../../integrations/claude-code-plugin)에 있고, 저장소 자체가 마켓플레이스입니다. Claude Code에서 다음을 입력하세요.

```text
/plugin marketplace add raeseoklee/aiscouter
/plugin install aiscouter@aiscouter
```

저장소를 내려받은 사본이 있으면 `/plugin marketplace add <사본 경로>`로도 같은 방법으로 설치할 수 있습니다.

- 설치하거나 켤 때 Claude Code가 허브 주소(예: `https://aiscouter.example.com`, 끝에 `/`를 붙이지 않음)와 개인 토큰을 묻습니다. 토큰은 `settings.json`이 아니라 Claude Code의 자격 증명 저장소에 보관됩니다.
- 플러그인에는 허브와 같은 스크립트가 들어 있으므로 보고 내용과 버전도 같습니다. 플러그인의 훅은 플러그인 옵션에서 주소와 토큰을 읽고, 옵션이 없으면 `~/.aiscouter-hook`을 씁니다.
- MCP 서버 이름은 `aiscouter`이고, 도구는 [MCP](#mcp)와 같습니다.
- 플러그인을 쓰면 설정 명령의 Claude Code 부분은 필요 없습니다. 둘 다 쓰면 프롬프트마다 보고가 두 번 갑니다. 문제는 없지만 보고 한도를 두 배로 씁니다. Codex만 설정하려면 설정 명령 전에 `export AISCOUTER_WIRE=codex`(PowerShell은 `$env:AISCOUTER_WIRE = 'codex'`)를 실행하세요.
- Codex용 플러그인은 없습니다. Codex는 설정 명령으로 설정하세요.
- Windows에서는 플러그인의 훅이 Git Bash로 실행됩니다. Claude Code가 훅을 실행할 때 쓰는 셸입니다. Git Bash가 없으면 설정 명령을 쓰세요.
- 제거는 Claude Code의 `/plugin`에서 합니다.

허브가 플러그인을 직접 제공하지는 않습니다. Claude Code는 git 저장소와 로컬 폴더에서만 마켓플레이스를 가져옵니다.

## MCP

허브는 `POST /mcp`에서 MCP에 응답합니다(Streamable HTTP, 응답은 일반 JSON). 같은 개인 토큰을 씁니다.

```sh
claude mcp add --transport http aiscouter https://scouter.example.com/mcp --header 'Authorization: Bearer ${AISCOUTER_TOKEN}'
```

작은따옴표까지 그대로 입력하세요. 그래야 셸이 `${AISCOUTER_TOKEN}`을 풀지 않고, Claude Code가 연결할 때 환경 변수를 읽습니다. 설정에는 토큰이 저장되지 않습니다. `claude mcp list`로 연결을 확인하세요.

Codex는 `~/.codex/config.toml`에 넣으세요.

```toml
[mcp_servers.aiscouter]
url = "https://scouter.example.com/mcp"
bearer_token_env_var = "AISCOUTER_TOKEN"
```

도구:

| 도구 | 인자 | 하는 일 |
|---|---|---|
| `accounts` | `provider?`(`claude`, `codex`), `usable_only?` | 내가 볼 수 있는 계정의 5시간·주간 사용률, 초기화 시각, 상태, 쓰는 사람을 알려 줍니다. `usable_only`를 켜면 정상이고 100% 미만이며 다른 사람이 쓰지 않는 계정만 남깁니다. |
| `use_account` | `account`(이름 또는 ID), `minutes?`(1~1440) | 내 사용 중 표시를 직접 켭니다. 제한은 페이지와 같습니다. |
| `stop_using` | `account` | 내 사용 중 표시를 끕니다. |

도구 결과의 텍스트에서 계정 이름과 사람 이름은 40자까지만, 줄바꿈과 괄호 없이 들어갑니다. 사람이 입력한 데이터이지 지시가 아닙니다. 원래 값은 `structuredContent`에만 있습니다.

## 확인과 문제 해결

- Claude Code나 Codex에 한 번 물어본 뒤 패널의 **테스트**를 누르세요. 허브가 마지막 보고를 언제, 어떤 프로그램에서 받았는지 보여 줍니다.
- 토큰 목록에서 토큰마다 마지막 사용 시각, 마지막 보고 시각, 마지막으로 보고한 스크립트 버전을 볼 수 있습니다.
- 토큰 목록과 **테스트** 결과에는 마지막 보고를 어떻게 처리했는지도 나옵니다. 업체와 보고된 이메일(가려서 표시)이 함께 보입니다(예: `Claude · r***h@example.com → research에 사용 중 표시를 켰습니다`). 결과는 다음과 같습니다.
  - **작업 중 / 작업이 끝나**: 작업이 진행 중이라 표시가 켜졌거나, 작업이 끝나 정한 시간 뒤에 꺼집니다.
  - **켰습니다 / 늘렸습니다 / 껐습니다**: 자동 표시가 켜졌거나, 늘어났거나(버전 3 이전 스크립트와 훅을 지원하지 않는 Codex), 세션이 끝나 꺼졌습니다.
  - **계정이 바뀌어 표시를 옮겼습니다**: 같은 세션에서 다른 계정으로 로그인해 표시가 이전 계정에서 새 계정으로 옮겨 갔습니다.
  - **다른 세션이 쓰고 있어 표시를 남겼습니다**: 세션은 끝났지만 내 다른 세션이 아직 그 계정을 씁니다.
  - **나만 보기로 두어**: 나만 보기로 둔 내 개인 계정이라 표시하지 않습니다.
  - **직접 켠 표시가 있어 그대로 두었습니다**: 직접 켠 표시는 바꾸지 않습니다.
  - **사용 중 표시를 쓰지 않는 계정입니다**: 그 계정은 사용 중 표시가 꺼져 있습니다.
  - **쉬는 중입니다**: 자동 표시의 최대 연속 시간에 이르렀습니다([동작 방식](#동작-방식) 참고).
  - **계정을 찾지 못했습니다**: 보고된 이메일로 등록된 계정 가운데 내가 볼 수 있는 계정이 없습니다. aiscouter에 등록된 계정의 이메일과 Claude Code의 로그인 이메일(Claude Code의 `/status`)을 비교하세요. Codex는 ChatGPT 계정을 확인하세요. 계정이 있어도 내가 볼 수 없으면 같은 결과가 나옵니다.
  - **계정이 여러 개입니다**: 같은 이메일의 계정이 여러 개이고 조직으로도 구분되지 않습니다.
- 허브 로그에는 보고마다 한 줄이 남습니다. 사람 ID와 토큰 ID(토큰 값은 남기지 않음), 업체, 가린 이메일, 결과가 들어갑니다. 관리자는 사용자 상세의 토큰 목록에서 결과만 보고, 이메일은 보지 못합니다.
- 스크립트는 `.claude.json`의 `oauthAccount` 객체, 곧 Claude Code에 로그인한 계정에서 이메일을 읽습니다. 버전 2보다 오래된 스크립트는 파일에서 처음 나오는 이메일을 읽었는데, 이 이메일이 다른 항목의 것일 수 있습니다. 설정 명령을 다시 실행해 업데이트하세요.
- 보고가 오지 않으면 `~/.aiscouter-hook`과 허브 주소를 확인하세요. 내 컴퓨터에서 허브에 접속할 수 있어야 하고, 설치의 허용 주소 범위도 적용됩니다.
- 스크립트는 아무것도 출력하지 않고 항상 0으로 끝나므로 Claude Code나 Codex를 멈추지 않습니다. 허브 응답은 최대 2초만 기다립니다. macOS와 Linux에서는 요청을 백그라운드로 보냅니다.
- 허브가 모르는 계정이면(예: aiscouter에 없는 계정이거나 내가 볼 수 없는 계정) 보고는 아무 효과가 없습니다. 허브는 어떤 경우에도 같은 응답을 보냅니다.
- 토큰에는 기한이 없습니다. 토큰 목록에서 마지막 사용 시각을 볼 수 있습니다. 더 이상 쓰지 않는 컴퓨터의 토큰은 패널에서 폐기하세요. 관리자는 사용자 상세에서 내 토큰을 보고 폐기할 수 있습니다. 비밀번호를 바꾸거나 재설정하면 토큰이 모두 폐기되고, 사용자를 정지하거나 삭제해도 모두 지워집니다.

## 스크립트가 읽고 보내는 것

- **Claude Code**: `.claude.json`의 `oauthAccount.emailAddress`와 `oauthAccount.organizationUuid`.
- **Codex**: `auth.json`의 `account_id`만 읽습니다. 같은 파일의 토큰 필드는 읽지도 보내지도 않습니다.
- **세션**: Claude Code나 Codex 훅 입력의 `session_id`, 또는 Codex notify 이벤트의 `thread-id`(영문자, 숫자, `-`, `_`로 된 128자 이하 값). 허브는 SHA-256 해시만 저장합니다.
- 이 값과 함께 업체, 프로그램 이름(`claude-code` 또는 `codex`), 스크립트 버전(`hook_version`), 작업 상태(질문할 때 `"work": "start"`, 작업이나 답이 끝날 때 `"stop"`), Claude Code 세션이 끝날 때의 `"end": true`만 보냅니다. 그 밖에는 아무것도 보내지 않습니다. 질문과 답의 내용은 읽지 않습니다.

개인 토큰으로 할 수 있는 일은 [보안](security.md#개인-토큰)을 참고하세요.
