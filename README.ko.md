<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo/logo-dark.svg">
  <img src="assets/logo/logo-light.svg" alt="aiscouter" width="280">
</picture>

aiscouter는 여러 Claude 계정과 ChatGPT/Codex 구독 계정의 사용 한도(5시간·주간 rate limit), 초기화 시각, 사용 중 표시를 한 화면에 보여 주는, Claude Code와 Codex를 쓰는 개인과 팀을 위한 셀프 호스팅 대시보드입니다.

[English](README.md) | **한국어**

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/list-dark.ko.webp">
  <img src="docs/images/list-light.ko.webp" alt="데모 데이터를 보여 주는 aiscouter 목록 화면">
</picture>

> **각 업체의 약관을 지키세요.** aiscouter는 사용량을 보여 주는 도구이며, 계정을 공유하는 도구가 아닙니다. 개인 구독 하나를 여러 사람이 함께 쓰는 것은 대개 허용되지 않으므로 사람마다 좌석이 있는 요금제를 쓰세요. aiscouter는 공식 앱과 같은 엔드포인트로 사용량을 읽습니다. 업체 약관이 허용하는 범위에서만 쓰세요.

## 할 수 있는 일

- 모든 계정의 5시간 사용량과 주간 사용량을 목록이나 카드로 한꺼번에 보여 줍니다.
- 초기화까지 남은 시간을 세고, 한도를 다 쓴 계정이 언제 다시 열리는지 알려 줍니다.
- 한도가 언제 바닥날지 미리 알려 줍니다. 최근 속도로 쓰면 초기화 전에 한도에 닿을 계정에는 목록, 카드, 모니터 모드에 "16:40쯤 소진"처럼 예상 시각이 보입니다.
- 5시간 한도가 없는 계정은 0%로 표시하지 않고 '해당 없음'으로 표시합니다.
- 모델별 주간 사용률(예: "Fable 40%")을 주간 수치 옆에 작은 글씨로 보여 주고, Codex 계정이 가진 초기화 쿠폰(개수와 만료일)도 보여 줍니다. 둘 다 정보 표시일 뿐이며, aiscouter는 쿠폰을 쓰지 않습니다.
- OpenRouter와 LiteLLM의 API 키도 구독 계정 옆에 보여 줍니다. 쓴 금액, 한도, 한도가 초기화되는 시각이 나옵니다. 키 하나가 계정 하나입니다.
- 계정을 웹 화면에서 추가하고, 이름을 바꾸고, 멈추고, 삭제합니다. 고칠 파일이 없습니다.
- 사람마다 따로 로그인합니다. 관리자가 초대하고, 그룹으로 묶고, 볼 수 있는 팀 계정을 정합니다. 각자 자기 계정을 등록할 수도 있으며 이 계정은 본인과 관리자에게만 보입니다. 내 계정은 이름을 파란색으로 표시합니다.
- 그룹마다 그룹 계정을 둘 수 있습니다. 관리자가 정한 그룹 관리자가 그룹의 계정을 추가하고 로그인하며, 알림과 그룹 사람을 관리합니다. 그 밖의 권한은 없습니다. 여러 그룹을 관리하면 새 사람을 언제나 사용자로 초대하면서 그 그룹 모두나 고른 그룹에 넣을 수 있습니다.
- 누가 어느 팀 계정으로 작업하는지 "사용 중"으로 보여 줍니다. 내 표시는 "나"와 남은 시간이 적힌 파란 칩이고, 다른 사람의 표시는 이름 첫 글자와 이름이 적힌 회색 칩입니다. 줄마다 "사용 시작" 버튼이 있고, 내 표시에는 "연장"과 "끝내기"가 있습니다. 시간이 지나면 저절로 꺼지고, 모니터 모드에서도 켤 수 있습니다.
- "열리면 알림": 한도를 다 쓴 계정에서 이 버튼을 누르면, 그 계정을 다시 쓸 수 있게 될 때 한 번 알려 줍니다(앱 알림, 메일을 설정했다면 메일도). 누르면 버튼이 "알림 예약됨 · 취소"로 바뀌고, 한 번 더 누르면 취소됩니다. 한 사람이 20개까지 예약할 수 있습니다.
- 사용 중 표시를 저절로 켤 수 있습니다. 각자 컴퓨터(Windows, macOS, Linux)의 Claude Code와 Codex에 훅을 넣으면 어떤 계정을 쓰는지 알려 줍니다. MCP 엔드포인트로 어시스턴트가 사용량을 묻고 사용 중을 표시할 수도 있습니다. 명령 하나로 훅을 설치하고, 동의하면 Claude Code와 Codex 설정에도 넣어 줍니다. 제거도 명령 하나로 합니다. Claude Code용 플러그인도 있습니다. [자동 사용 표시](docs/ko/auto-inuse.md)를 참고하세요.
- 다시 로그인해야 하거나 한도에 가까워진 계정을 화면, Google Chat, Slack, Microsoft Teams, 웹훅, 메일로 알려 줍니다.
- 같은 화면에서 바로 계정에 로그인합니다. 각 업체의 공식 명령줄 도구를 쓰며, aiscouter가 OAuth 과정을 직접 처리하지는 않습니다.
- 여러 계정을 동시에 로그인할 수 있습니다.
- 벽걸이 모니터용 모니터 모드가 있습니다. 모든 계정을 한 화면에 보여 주고 이메일 주소는 표시하지 않습니다. 로그인 없이 링크로 열고, 링크는 언제든 해제할 수 있습니다. 모니터에서 로그인하면 그 화면에서 바로 사용 중을 표시할 수 있습니다. 마우스로는 타일을 가리키면 버튼이 나타나고, 터치 화면에서는 타일을 누르면 "… 사용을 시작할까요?"처럼 먼저 묻습니다.
- 작은 화면에서도 쓸 수 있습니다. 너비가 1200픽셀보다 좁으면 목록이 네 열로 줄고 필터와 정렬이 "필터·정렬" 버튼 하나로 모입니다. 600픽셀보다 좁으면 계정마다 한 덩어리로 보이고, 계정 정보는 전체 화면으로 열립니다.
- `/help`(물음표 버튼)에 목차가 있는 도움말이 있습니다. 관리자에게는 관리자 매뉴얼이 열리고 사용자 매뉴얼로 바꿔 볼 수 있습니다. 그룹 관리자에게는 사용자 매뉴얼과 그룹 관리 장이, 사용자에게는 사용자 매뉴얼이 열립니다. 모니터 모드와 모니터 링크에서는 보이지 않습니다.
- 최근 4주, 8주, 12주 동안 구독을 얼마나 썼는지 계정별, 그룹별로 보여 줍니다. 남는 구독과 모자란 구독을 나누고, 월 요금을 적으면 쓰지 않은 비율에 해당하는 금액을 참고값으로 냅니다. 관리자는 전체를, 그룹 관리자는 자기 그룹을 봅니다. CSV로 내려받을 수 있습니다.
- 주간 통계를 냅니다. 일별 사용량, 한도 도달 횟수, 시간대별 히트맵을 볼 수 있습니다.
- 계정마다 작은 프로세스를 하나씩 실행하므로, 한 계정에 문제가 생겨도 다른 계정은 계속 수집합니다.
- 암호화한 파일 하나로 로그인과 기록까지 다른 컴퓨터로 옮길 수 있습니다.

## 화면

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/cards-dark.ko.webp">
  <img src="docs/images/cards-light.ko.webp" alt="데모 데이터를 보여 주는 카드 화면">
</picture>

*카드 화면: 같은 계정을 카드 한 장씩 보여 줍니다.*

<img src="docs/images/monitor.ko.webp" alt="데모 데이터를 보여 주는 모니터 모드">

*모니터 모드: 벽걸이 모니터에 모든 계정을 한 화면으로 보여 줍니다.*

<img src="docs/images/login.ko.webp" alt="공식 명령줄 도구의 출력을 보여 주는 로그인 창">

*로그인 창: 공식 도구의 출력이 화면에 나타나고, 받은 코드를 붙여 넣으면 됩니다.*

<img src="docs/images/accounts.ko.webp" alt="데모 데이터를 보여 주는 내 계정 창">

*내 계정: 직접 등록한 계정을 추가하고, 이름을 바꾸고, 멈추고, 로그인하고, 삭제합니다.*

<img src="docs/images/admin.ko.webp" alt="데모 데이터를 보여 주는 관리 화면. 팀 계정 하나와 볼 수 있는 사람, 사용 중인 사람이 보입니다">

*관리 화면: 사용자, 그룹, 팀 계정, 모니터 링크, 알림, 설정, 바뀐 기록을 다룹니다.*

<img src="docs/images/group.ko.webp" alt="데모 데이터를 보여 주는 그룹 관리 화면. 그룹 계정과 사용 중인 사람이 보입니다">

*그룹 관리 화면: 그룹 관리자가 자기 그룹의 계정, 사람, 알림, 기록을 다룹니다.*

<img src="docs/images/auto.ko.webp" alt="데모 데이터를 보여 주는 자동 사용 표시 창. 개인 토큰과 설정 명령이 보입니다">

*자동 사용 표시: 개인 토큰을 만들고, 내 컴퓨터에 훅을 설정하는 명령을 확인합니다.*

<img src="docs/images/help.ko.webp" alt="목차가 있는 도움말 화면">

*도움말: 역할에 맞는 매뉴얼을 목차와 함께 보여 줍니다.*

<img src="docs/images/signin.ko.webp" alt="로그인 화면" width="480">

*로그인: 초대를 받은 뒤 이메일과 비밀번호로 들어옵니다.*

<img src="docs/images/mobile.ko.webp" alt="휴대폰에서 본 화면" width="260">

*휴대폰에서는 계정마다 한 덩어리로 보이고, 누르면 계정 정보가 전체 화면으로 열립니다.*

이 화면들은 생성한 데모 데이터입니다. 직접 띄운 허브에서 `/?demo=1`을 열면 같은 화면을 볼 수 있습니다.

## 빠른 시작

Linux나 macOS에 Docker와 Compose 플러그인이 있으면 됩니다(Windows는 Docker Desktop으로도 됩니다). `linux/amd64`와 `linux/arm64`용으로 미리 빌드된 이미지를 GitHub Container Registry에서 받으므로, 직접 빌드하거나 저장소를 복제할 필요가 없습니다.

**1. 파일을 받습니다.** 폴더를 하나 만들고 최신 릴리스의 컴포즈 파일과 설정 예제를 내려받습니다.

```sh
mkdir aiscouter && cd aiscouter
base=https://github.com/raeseoklee/aiscouter/releases/latest/download
curl -fsSLO "$base/compose.yaml" -fsSLO "$base/compose.release.yaml" -fsSL -o .env "$base/env.example"
printf '\nCOMPOSE_FILE=compose.yaml:compose.release.yaml\nAISCOUTER_VERSION=latest\n' >> .env
```

마지막 줄을 넣으면 이 폴더에서 실행하는 모든 `docker compose` 명령이 미리 빌드된 이미지(`compose.release.yaml`)를 씁니다. Windows에서는 `COMPOSE_FILE`의 두 파일을 `:` 대신 `;`로 구분합니다.

**2. `.env`를 채웁니다.** `AISCOUTER_TOKEN`, `AISCOUTER_LOGIN_PASSWORD`, `AISCOUTER_GATEWAY_TOKEN` 세 값이 필요합니다.

```sh
openssl rand -hex 24       # 두 번 실행해 AISCOUTER_TOKEN과 AISCOUTER_GATEWAY_TOKEN에 넣습니다
```

- `AISCOUTER_TOKEN`과 `AISCOUTER_GATEWAY_TOKEN`은 컨테이너끼리 쓰는 비밀 값입니다. 직접 입력할 일은 없습니다. 16자 이상이어야 하고 서로 달라야 합니다.
- `AISCOUTER_LOGIN_PASSWORD`는 첫 관리자를 만드는 비밀번호입니다. 12자 이상이어야 합니다. 관리자가 생긴 뒤에는 아무 권한이 없습니다.

주간 통계는 기본으로 UTC+9 기준입니다. 다른 시간대를 쓰려면 `AISCOUTER_UTC_OFFSET_MIN`(UTC보다 몇 분 빠른지)을 바꿉니다.

**3. 시작합니다.**

```sh
docker compose pull && docker compose up -d
```

<http://localhost:8080>을 엽니다. 허브는 기본으로 `127.0.0.1`에만 열립니다. 다른 컴퓨터에서 접속하려면 `.env`에 `AISCOUTER_BIND=0.0.0.0`을 넣고, 화면을 볼 때 쓰는 비밀번호인 `AISCOUTER_VIEW_PASSWORD`도 설정하세요(12자 이상, 로그인 비밀번호와 다르게).

**4. 첫 관리자를 만듭니다.** 화면에서 '첫 관리자 만들기'를 누르고(또는 `/setup`을 열고) `.env`의 로그인 비밀번호를 입력한 뒤, 이름과 이메일, 본인이 쓸 비밀번호를 정합니다. 바로 관리 화면이 열립니다.

**5. 계정을 추가합니다.** '팀 계정'에서 '팀 계정 추가'를 누르고 Claude나 Codex를 고른 뒤 이름을 한 줄에 하나씩 적습니다. 이어서 '지금 로그인'을 누르고, 공식 도구가 보여 주는 링크를 열어 업체 페이지에서 계정을 승인합니다. Claude는 받은 코드를 화면에 붙여 넣고, Codex는 업체 페이지에 기기 코드를 입력합니다. 몇 초 뒤에 사용량이 나타납니다.

**6. 사람을 초대합니다.** '사용자'에서 '초대하기'를 누르고 이메일과 그룹을 정합니다. 만들어진 링크는 그때 한 번만 보이고, 7일 동안 한 번만 쓸 수 있습니다. 복사해서 전달하거나, 메일 서버를 설정했다면 허브가 메일로 보내게 하세요. 볼 수 있는 계정은 그룹으로 정하거나 계정마다 직접 정합니다.

먼저 둘러보려면 허브에서 `/?demo=1`을 여세요. 가짜 데이터로 사용자, 계정 관리, 로그인까지 흉내 냅니다. `/?demo=1&as=user`를 열면 사용자에게 보이는 화면이 나옵니다.

**버전 고정.** `AISCOUTER_VERSION=latest`이면 이미지를 받을 때마다 새 릴리스를 따라갑니다. 한 릴리스에 머물려면 `AISCOUTER_VERSION=0.1.0`처럼 번호를 적습니다([릴리스 목록](https://github.com/raeseoklee/aiscouter/releases)에서 확인합니다. `0.1`로 적으면 0.1의 수정판만 따라갑니다).

### 업데이트

먼저 백업합니다. 화면의 '계정'에서 '백업 내려받기'를 누르거나 `docker compose run --rm tools export --no-credentials`를 실행합니다([백업](docs/ko/migration.md#백업) 참고). 새 릴리스의 안내를 읽은 뒤 다음을 실행합니다.

```sh
docker compose pull && docker compose up -d
```

버전을 고정했다면 먼저 `.env`의 `AISCOUTER_VERSION`을 바꿉니다. 데이터베이스는 새 버전이 처음 시작할 때 올라갑니다.

로그인 기능이 없던 버전에서 올렸다면, 첫 관리자를 만들기 전까지는 모든 것이 예전처럼 동작합니다. 첫 관리자를 만들 때 동료가 보기용 비밀번호로 계속 볼 수 있게 할지 묻습니다.

`accounts.txt`를 쓰던 버전에서 올린다면, 새 버전을 시작하기 전에 [이전과 백업](docs/ko/migration.md#계정마다-컨테이너를-쓰던-버전에서-올리기)을 먼저 읽으세요.

### 다른 설치 방법

**실행 파일.** [릴리스](https://github.com/raeseoklee/aiscouter/releases/latest)마다 플랫폼별 압축 파일이 있습니다. `aiscouter-x86_64-unknown-linux-musl.tar.gz`, `aiscouter-aarch64-unknown-linux-musl.tar.gz`(정적 Linux 실행 파일), `aiscouter-aarch64-apple-darwin.tar.gz`, `aiscouter-x86_64-apple-darwin.tar.gz`(macOS)입니다. 안에는 `aiscouter-hub`, `aiscouter-agent`, `aiscouter-gateway`, `aiscouter-tools`, `aiscouter-front`가 들어 있습니다. 받은 파일은 `SHA256SUMS`로 확인합니다.

```sh
base=https://github.com/raeseoklee/aiscouter/releases/latest/download
target=x86_64-unknown-linux-musl     # 또는 aarch64-unknown-linux-musl, aarch64-apple-darwin, x86_64-apple-darwin
curl -fsSLO "$base/aiscouter-$target.tar.gz" -fsSLO "$base/SHA256SUMS"
sha256sum --ignore-missing -c SHA256SUMS        # macOS: shasum -a 256 --ignore-missing -c SHA256SUMS
tar -xzf "aiscouter-$target.tar.gz"
```

그다음 [Docker 없이 실행하기](docs/ko/configuration.md#docker-없이-실행)를 따릅니다. 계정에 로그인하려면 업체 CLI(`claude`, `codex`)가 `PATH`에 있어야 합니다. GitHub CLI가 있으면 압축 파일이 어디서 빌드되었는지도 확인할 수 있습니다: `gh attestation verify aiscouter-$target.tar.gz --repo raeseoklee/aiscouter`.

**소스에서 빌드.** 저장소를 복제해 이미지를 직접 빌드합니다(호스트에 Rust는 필요 없습니다).

```sh
git clone https://github.com/raeseoklee/aiscouter.git && cd aiscouter
cp .env.example .env       # 2단계처럼 세 값을 채웁니다
docker compose up -d --build --remove-orphans
```

`.env`에 `COMPOSE_FILE`이 없으면 `compose.yaml`이 `aiscouter-hub:local`과 `aiscouter-worker:local` 이미지를 빌드합니다. 업데이트할 때는 `git pull` 뒤에 같은 명령을 실행합니다.

### AI 에이전트에게 맡기기

서버에서 명령을 실행할 수 있는 코딩 에이전트(어떤 에이전트든 됩니다)에게 위 단계를 맡길 수 있습니다. 아래 프롬프트를 붙여 넣고 꺾쇠괄호 안을 바꾼 뒤 자리를 지켜 주세요. 업데이트, HTTPS, 자동 사용 표시, 수집기 문제 해결용 프롬프트는 [AI 에이전트에게 맡기기](docs/ko/agent-setup.md)에 있습니다.

```text
이 컴퓨터의 <설치 폴더>에 최신 릴리스의 미리 빌드된 이미지와 Docker Compose로 aiscouter를 설치해 줘.
https://github.com/raeseoklee/aiscouter 의 README.ko.md "빠른 시작"과 docs/ko/configuration.md에 있는 명령만 써.
비밀값은 출력하지도, 로그에 남기지도, 지어내지도 마. AISCOUTER_TOKEN과 AISCOUTER_GATEWAY_TOKEN은
`openssl rand -hex 24`로 만들어 .env에 바로 쓰고, 설정했다는 사실만 알려 줘.
AISCOUTER_LOGIN_PASSWORD를 어떻게 정할지는 나에게 묻고, 이 대화에는 보여 주지 마.
포트, AISCOUTER_BIND, 방화벽 규칙을 바꾸기 전과 볼륨, 데이터 폴더, 컨테이너, 이미지를 지우거나 덮어쓰기 전에는 물어봐.
`docker compose down -v`는 절대 실행하지 마.
첫 관리자는 내가 브라우저에서 만들고, Claude와 Codex 계정 로그인도 내가 화면에서 해. 업체 인증 정보는 묻지도 복사하지도 마.
`docker compose pull && docker compose up -d`로 시작해.
마지막에 /healthz가 ok로 응답하는지, `docker compose ps`에서 hub와 worker가 실행 중인지, 화면이 열리는지 확인하고
내가 다음에 할 일을 정리해 줘.
```

## 동작 방식

```mermaid
flowchart LR
  B["브라우저"]
  subgraph hub["컨테이너: hub"]
    H[("화면, API, SQLite")]
  end
  subgraph worker["컨테이너: worker"]
    S["감독 프로세스"]
    A["계정마다 수집기 하나"]
    G["로그인 게이트웨이"]
    S --> A
    S --> G
  end
  L[("저장된 로그인")]
  V["업체 서비스"]
  B <-->|화면과 API| H
  H -->|계정 목록| S
  A -->|스냅샷| H
  H <-->|로그인 세션| G
  A -->|사용량 요청| V
  G -->|공식 CLI 로그인| V
  A --- L
  G --- L
```

컨테이너는 두 개입니다. **hub**는 화면과 API를 제공하고 계정 목록과 기록을 SQLite에 저장합니다. 로그인 정보는 전혀 보지 못합니다. 저장된 로그인에 닿을 수 있는 것은 **worker**뿐입니다. worker의 감독 프로세스가 허브의 계정 목록을 따라 계정마다 수집기 프로세스를 하나씩 실행하고, 로그인 게이트웨이도 실행합니다.

수집기는 몇 분마다 업체에 자기 계정의 사용량을 물어보고 결과를 스냅샷으로 허브에 보냅니다. 요청이 실패하면 실패를 상태로 알리고, 허브는 마지막으로 성공한 수치를 계속 보여 줍니다. 수집기 하나가 멈추면 그 수집기만 다시 시작합니다. 허브가 꺼져 있으면 수집기들은 마지막으로 받은 계정 목록으로 계속 일합니다. 화면에서 시작한 로그인은 게이트웨이가 업체의 공식 명령줄 도구를 가상 터미널에서 실행하고, 그 출력을 허브를 거쳐 브라우저로 전달합니다.

## 사용자

- **관리자**는 사람을 초대하고, 그룹을 만들고, 누가 어떤 팀 계정을 볼지 정합니다. 관리 화면의 '이 사용자로 보기'는 그 사람에게 보이는 화면을 그대로 보여 주며, 아무것도 바꿀 수 없습니다.
- **사용자**는 허용받은 팀 계정과 직접 등록한 계정을 봅니다. 목록이나 모니터 모드에서 팀 계정의 "사용 시작"을 누르면 다른 사람에게 이름이 보입니다. "연장"은 끝나는 시각을 늦추고, "끝내기"는 표시를 끕니다. 내 표시는 파란 칩, 다른 사람의 표시는 회색 칩입니다. 알려 주기만 할 뿐 아무것도 잠그지 않으며, 저절로 꺼집니다(관리자가 바꾸지 않으면 3시간 뒤).
- **그룹 관리자**는 관리자가 고른 그룹 사람입니다. '그룹 관리'에서 그룹 계정을 추가하고, 로그인하고, 이름을 바꾸고, 멈추고, 삭제합니다. 그 계정의 알림을 정하고 사용 중 표시를 끌 수 있으며, 그룹 사람을 넣고 빼고 사용자로 초대합니다. 여러 그룹을 관리하면 초대하거나 넣는 사람이 들어갈 그룹을 체크 상자로 고릅니다. 다른 그룹은 볼 수 없고 설치 전체의 설정도 바꿀 수 없습니다.
- **내 계정.** 관리자를 포함해 누구나 '내 계정'에서 자기 계정을 등록할 수 있습니다. 이 계정은 본인과 관리자에게만 보입니다. 원하면 속한 그룹이나 전체에 사용량을 보여 줄 수 있고, 이때도 로그인은 넘어가지 않습니다. 관리자는 다시 로그인하지 않고 팀 계정을 한 사람의 계정으로, 또는 그 반대로 바꿀 수 있으며 당사자에게 알림이 갑니다.
- 이 계정들의 **로그인 정보**는 서버에 저장되며, 등록하기 전에 화면에서 이 점을 알려 줍니다.

자세한 내용은 [설정](docs/ko/configuration.md#사용자와-권한)에 있습니다.

## 알림

팀 계정의 알림은 관리자가 관리 화면의 '알림'에서 정하고, 직접 등록한 계정의 알림은 각자 이름 메뉴의 '내 알림'에서 정합니다. 알림은 두 가지입니다. 조치가 필요할 때(로그인 만료, 수집 멈춤)와 한도에 가까워졌을 때(기본은 주간 한도의 95%부터, 바꿀 수 있음)입니다. 화면 위쪽의 종 모양에 나타나고, 원하면 Google Chat, Slack, Microsoft Teams, 웹훅, 메일로도 갑니다.

채팅으로 받으려면 먼저 웹훅을 만드세요. Google Chat은 스페이스 설정의 앱 및 통합, 웹훅에서, Slack은 앱 설정의 Incoming Webhooks에서, Teams는 Workflows 앱에서 만듭니다. 그 주소를 '보내는 곳'에 추가하고 받는 곳으로 고르세요. '테스트 메시지 보내기'로 잘 되는지 바로 확인할 수 있습니다.

자세한 내용은 [설정](docs/ko/configuration.md#알림)에 있습니다.

## 모니터 모드

벽걸이 모니터에는 관리 화면의 '모니터 링크'에서 링크를 만들어 모니터의 브라우저에서 여세요. 로그인이 필요 없고, 모든 팀 계정이나 한 그룹의 계정을 보여 주며, 새로 고쳐도 유지됩니다. 초대 링크처럼 만들 때 한 번만 보입니다. '새 링크'는 예전 링크를 바꾸고 '해제'는 링크를 끝냅니다.

직접 볼 때는 화면 위쪽의 '모니터 모드'를 누르거나 `http://<hub>:8080/?board=1`을 엽니다. 모든 계정을 한 화면에 보여 주며 스크롤하지 않습니다. 글자가 너무 작아지면 15초마다 페이지를 넘깁니다. 크기는 마우스를 움직이거나 화면을 누르면 나타나는 "작게 / 자동 / 크게"로 고릅니다. "자동"(기본)은 OS나 브라우저의 배율을 반영해 글자가 읽을 수 있는 크기 아래로 줄어들지 않게 하고, 다 들어가지 않으면 페이지를 넘깁니다. "작게"는 글자가 작아지더라도 모든 계정을 한 화면에 넣고, "크게"는 더 크게 보여 줍니다. 선택은 그 브라우저에 저장되며, 주소에 `size=small`, `size=large`를 붙여 정할 수도 있습니다. Esc를 누르면 나갑니다(모니터 링크에서는 나가지 않습니다). 로그인한 사람은 타일에서 바로 사용 중을 표시합니다. 마우스로는 타일을 가리키면 "사용 시작", "연장", "끝내기" 버튼이 나타납니다. 터치 화면에서는 타일을 누르고, 짧은 질문에 답하면 됩니다. 초기화를 기다리는 계정이면 질문 창에서 "열리면 알림"을 고를 수 있습니다. 한 제공사만 보려면 주소에 `&provider=claude` 또는 `&provider=codex`를 붙이세요(모니터 링크에서는 `#` 앞에 `?provider=claude`, 다른 값은 전체). 모니터마다 자기 즐겨찾기를 둘 수 있습니다. 마우스를 움직이면 나타나는 전환 버튼으로도 바꿀 수 있고, 선택은 브라우저 저장소가 아니라 주소에 남습니다. 가려진 계정에 확인이 필요한 문제가 있으면 위쪽에 따로 알립니다. 관리자는 "설정 > 모니터 화면"에서 "자동"일 때 한 줄에 놓을 카드 수의 최대값을 정합니다(기본 10, 0이면 화면에 맞춤). 화면이 좁아 글자가 너무 작아지면 그보다 적게 놓습니다.

모니터 모드는 앱으로 설치할 수 있습니다. 모니터 모드나 모니터 링크를 연 채 브라우저 메뉴에서 "앱 설치"(Chrome, Edge)나 "홈 화면에 추가"(iPhone, iPad, Android)를 고르면, 주소창 없이 전체 화면으로 바로 열립니다. 모니터 모드는 전체 화면이라 주소창이 보이지 않으므로, 아래쪽 버튼 줄의 "앱으로 설치"를 눌러도 됩니다(Chrome·Edge는 설치 창을 띄우고, iPhone·iPad는 방법을 안내합니다). 모니터 링크로 설치한 앱은 그 브라우저에서 마지막으로 연 모니터 링크를 엽니다. 정식 설치에는 HTTPS 주소가 필요하고, http 주소에서는 "페이지를 앱으로 설치"나 "홈 화면에 추가"로 바로가기를 만듭니다.

- 모니터와 컴퓨터의 절전을 끄세요. 일반 HTTP에서는 브라우저가 Wake Lock API를 제공하지 않아, 화면이 꺼지지 않게 할 수 없습니다.
- 사람이 지켜보지 않는 용도라면 브라우저 자체의 전체 화면(F11 또는 키오스크 모드)으로 주소를 여세요. 새 버전이 배포되면 페이지가 스스로 새로 고침되는데, 이때 버튼으로 켠 전체 화면은 풀립니다.

자세한 내용은 [설정](docs/ko/configuration.md#모니터-모드)에 있습니다.

## 알아 둘 점

- 업체의 사용량 조회 주소와 토큰 주소는 공개된 문서가 없어서 언제든 바뀌거나 동작하지 않을 수 있고, 업체의 약관이 제한할 수도 있습니다. 본인 소유의 계정에만 쓰세요. 계정을 공유하거나 한도를 우회하는 용도로는 쓰지 마세요.
- 로그인 하나는 한 곳에서만 씁니다. 데스크톱의 로그인을 볼륨에 복사하거나 같은 로그인으로 두 곳에서 aiscouter를 실행하지 마세요. 갱신 토큰이 바뀌기 때문에, 한 로그인을 두 곳에서 쓰면 서로 무효로 만듭니다.
- `claude setup-token`으로 만든 토큰은 사용량을 읽는 데 필요한 권한이 없어서 쓸 수 없습니다. 화면에서 로그인하세요.
- 허브와 worker는 암호화하지 않은 HTTP로 통신합니다. 믿을 수 있는 네트워크에서만 쓰거나, 앞에 TLS 프록시를 두세요.

## 자주 묻는 질문

### 여러 Claude 계정의 사용 한도를 한곳에서 볼 수 있나요?

네. 서버에서 aiscouter를 실행하고(Docker 컨테이너 2개, [빠른 시작](#빠른-시작) 참고) 웹 화면에서 계정을 하나씩 추가하세요. 로그인도 같은 화면에서 업체의 공식 명령줄 도구로 합니다. 그러면 aiscouter가 몇 분마다(기본 5분) 계정마다 사용량을 받아 와서, 모든 계정의 5시간·주간 사용률과 초기화까지 남은 시간을 나란히 보여 줍니다.

### Codex 주간 한도는 언제 초기화되나요?

초기화 시각은 계정마다 다르고, 업체가 정합니다. aiscouter는 업체가 알려 주는 계정별 5시간·주간 초기화 시각을 보여 주고, 그때까지 남은 시간을 셉니다. 한도를 다 쓴 계정이 다시 열리면 알려 주고, "열리면 알림"으로 한 번만 알림을 받을 수도 있습니다.

### aiscouter가 Claude나 OpenAI 로그인 정보를 저장하나요?

네. 내 서버에만 저장합니다. 화면에서 한 로그인은 worker의 계정 볼륨에만 남습니다. 화면을 제공하는 hub는 로그인을 보지 못하고, 수집기는 사용량, 계정 이름, 이메일 주소만 hub에 보냅니다. 로그인을 포함한 전체 내보내기 파일은 암호화됩니다. 서버를 운영하는 사람은 기술적으로 저장된 로그인에 접근할 수 있으며, 계정을 추가하기 전에 화면에서 이 점을 알립니다. 자세한 내용은 [보안](docs/ko/security.md)을 참고하세요.

### 팀에서 누가 어느 계정으로 작업하는지 볼 수 있나요?

네. 관리자가 사람이나 그룹마다 볼 수 있는 팀 계정을 정합니다. 팀 계정에서 "사용 시작"을 누르면 누가 언제까지 작업하는지 팀에 보이고, 표시는 시간이 지나면 저절로 꺼집니다. Claude Code와 Codex용 훅을 설치하면 작업하는 동안 표시가 저절로 켜집니다([자동 사용 표시](docs/ko/auto-inuse.md)). 모니터 모드에서는 이 모든 것을 벽걸이 화면에 보여 줍니다.

### Claude Code와 Codex CLI에서 쓸 수 있나요?

네. Claude 구독 계정과 Codex에 쓰는 ChatGPT 계정의 사용량을 읽습니다. Windows, macOS, Linux에서 명령 하나로 설치하는 Claude Code·Codex용 훅이 지금 쓰는 계정을 알립니다. MCP 엔드포인트를 연결하면 Claude Code나 Codex가 계정 사용량을 묻고 사용 중 표시를 켤 수 있습니다. Claude Code용 플러그인도 있습니다. `claude setup-token`으로 만든 토큰은 사용량을 읽을 수 없어서 쓸 수 없습니다.

### aiscouter로 계정을 나눠 쓰거나 한도를 우회할 수 있나요?

아니요. aiscouter는 사용량을 보여 주기만 합니다. 계정을 묶거나, 대신 계정을 바꿔 주거나, 한도를 늘리지 않습니다. 내가 가진 계정에만 쓰고, 업체의 이용 약관을 지키세요([알아 둘 점](#알아-둘-점)).

### Docker 없이 실행할 수 있나요?

네. [설정 문서의 "Docker 없이 실행"](docs/ko/configuration.md#docker-없이-실행)을 참고하세요.

### Anthropic이나 OpenAI와 관련이 있나요?

아니요. aiscouter는 독립적인 오픈 소스 프로젝트이며, Anthropic이나 OpenAI와 제휴하거나 그들의 보증이나 후원을 받지 않습니다. Claude, Claude Code, ChatGPT, Codex는 각 소유자의 상표이며, 여기서는 서비스를 가리키는 데에만 씁니다.

### 비용과 라이선스는 어떻게 되나요?

aiscouter는 [MIT 라이선스](LICENSE)의 무료 오픈 소스입니다. 실행할 서버와, 사용량을 볼 구독 계정만 있으면 됩니다.

## 문서

| 문서 | 내용 |
|---|---|
| [설정](docs/ko/configuration.md) | 계정·사람·설정 관리, 모든 환경 변수, 로그인, 작은 화면, 도움말, 데모 모드와 모니터 모드 |
| [실제 접속 주소 전달](docs/ko/front.md) | Docker Desktop용 `aiscouter-front`: 필요한 경우와 설치 방법 |
| [자동 사용 표시](docs/ko/auto-inuse.md) | 개인 토큰, Claude Code와 Codex용 훅(설정, 제거, 버전), Claude Code 플러그인, MCP 엔드포인트 |
| [이전과 백업](docs/ko/migration.md) | 계정마다 컨테이너를 쓰던 버전에서 올리기, 다른 컴퓨터로 옮기기, 백업, 운영체제별 참고 |
| [API](docs/ko/api.md) | 엔드포인트, 계정 관리, 스냅샷 규칙, 사용량 계산 방식, 웹 로그인 엔드포인트 |
| [보안](docs/ko/security.md) | 컨테이너마다 닿을 수 있는 범위, 로그인 보호, 웹 로그인 내부 동작, 한계 |
| [AI 에이전트에게 맡기기](docs/ko/agent-setup.md) | 코딩 에이전트에 붙여 넣는 프롬프트: 새로 설치, 업데이트, HTTPS, 자동 사용 표시, 수집기 문제 |
| [llms.txt](llms.txt) | AI 어시스턴트와 검색 엔진을 위한 프로젝트 요약(영어) |

## 개발

워크스페이스는 `core`(공통 타입), `agent`, `hub`, `gateway` 네 개의 크레이트로 이루어져 있습니다. Rust 2021 에디션, 안정(stable) 툴체인을 씁니다.

```sh
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets
```

Docker 없이 실행하는 방법은 [설정](docs/ko/configuration.md#docker-없이-실행)에 있습니다.

## 출처

- 화면 글꼴은 [Pretendard](https://github.com/orioncactus/pretendard) 1.3.9입니다. Copyright 2021 Kil Hyung-jin, SIL Open Font License 1.1이며, `crates/hub/web/fonts/`에서 수정 없이 제공합니다.
- `assets/logo/`의 워드마크 윤곽선은 Outfit 서체를 바탕으로 했습니다. Copyright 2021 The Outfit Project Authors, SIL Open Font License 1.1.
- Claude와 Codex 아이콘은 MIT 라이선스인 [lobehub icons](https://github.com/lobehub/lobe-icons) 패키지에서 가져왔습니다.
- aiscouter는 Anthropic, OpenAI와 관련이 없습니다. Claude, Claude Code, ChatGPT, Codex는 각 소유자의 상표이며, 서비스를 가리키는 데에만 씁니다.
- 제3자 자료와 그 라이선스는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있습니다.

## 라이선스

aiscouter는 [MIT 라이선스](LICENSE)로 배포합니다. 제3자 자료는 각자의 라이선스를 따르며, [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 정리했습니다.
