[English](../agent-setup.md) | **한국어**

# AI 에이전트에게 맡기기

[README](../../README.ko.md) | [설정](configuration.md) | [API](api.md) | [보안](security.md) | [이전](migration.md) | [자동 사용 표시](auto-inuse.md)

서버에서 명령을 실행할 수 있는 코딩 에이전트(Claude Code, Codex 등 무엇이든)에게 설치 작업을 맡길 수 있습니다. 아래 프롬프트 가운데 하나를 에이전트에 붙여 넣고, 꺾쇠괄호 안의 값을 바꿔 쓰세요. 작업하는 동안 자리를 지켜 주세요. 직접 정해야 하는 값이 있거나 되돌리기 어려운 단계가 오면 에이전트가 먼저 묻습니다.

프롬프트는 특정 에이전트나 업체에 맞춘 것이 아닙니다. 어떤 에이전트에서도 쓸 수 있습니다.

## 목차

- [모든 프롬프트에 공통으로 들어가는 규칙](#모든-프롬프트에-공통으로-들어가는-규칙)
- [새로 설치](#새로-설치)
- [새 버전으로 업데이트](#새-버전으로-업데이트)
- [HTTPS, 실제 접속 주소, 접근 가능 대역](#https-실제-접속-주소-접근-가능-대역)
- [내 컴퓨터에 자동 사용 표시 설정](#내-컴퓨터에-자동-사용-표시-설정)
- [수집기가 실패할 때](#수집기가-실패할-때)

## 모든 프롬프트에 공통으로 들어가는 규칙

- 이 저장소의 문서에 있는 명령만 씁니다. 프롬프트에는 저장소 루트를 기준으로 한 문서 경로가 들어 있습니다.
- 비밀값은 화면에 보여 주지도, 로그에 남기지도, 지어내지도 않습니다. `openssl rand`로 만들어 `.env`에 바로 씁니다. 에이전트는 값이 설정되었다는 사실만 알리고, 값 자체는 보여 주지 않습니다.
- 사람이 해야 하는 일은 사람이 합니다. 첫 관리자는 사람이 브라우저에서 만들고, 이메일과 비밀번호도 사람이 정합니다. Claude와 Codex 계정 로그인도 사람이 화면에서 합니다. 에이전트는 업체 로그인 정보를 다루지 않고, 인증 파일을 복사하지 않습니다.
- 되돌리기 어려운 작업은 먼저 묻습니다. 볼륨이나 데이터 폴더를 지우거나 덮어쓰는 일, 방화벽 규칙이나 포트를 바꾸는 일, 컨테이너나 이미지를 지우는 일이 여기에 해당합니다.
- 마지막에는 확인(`/healthz`가 `ok`로 응답, 두 컨테이너 실행 중, 화면 열림)을 하고, 사람이 다음에 할 일을 짧게 정리합니다.

에이전트가 규칙을 다시 알아야 하면 이 목록을 프롬프트에 그대로 붙여 넣어도 됩니다.

## 새로 설치

```text
이 컴퓨터의 <설치 폴더>에 최신 릴리스의 미리 빌드된 이미지와 Docker Compose로 aiscouter를 설치해 줘.

https://github.com/raeseoklee/aiscouter 의 README.ko.md "빠른 시작"과 docs/ko/configuration.md에 있는 명령만 써. 문서에 없는 단계는 만들지 마. README.ko.md에 나온 대로 https://github.com/raeseoklee/aiscouter/releases/latest/download/ 에서 compose.yaml, compose.release.yaml, env.example을 내려받고, .env에 COMPOSE_FILE=compose.yaml:compose.release.yaml과 AISCOUTER_VERSION=latest가 들어가게 해. 소스에서 빌드하는 건 내가 요청했거나 이 컴퓨터용 이미지가 없을 때만 해(linux/amd64와 linux/arm64용은 있어).

규칙:
- 비밀값은 출력하지도, 로그에 남기지도, 지어내지도 마. AISCOUTER_TOKEN과 AISCOUTER_GATEWAY_TOKEN은 `openssl rand -hex 24`로 서로 다른 값을 만들어 화면에 보이지 않게 .env에 바로 써. 나에게는 어떤 변수를 설정했는지만 알려 주고 값은 보여 주지 마.
- AISCOUTER_LOGIN_PASSWORD는 첫 관리자를 만들 때 쓰는 비밀번호야. `openssl rand`로 만들어 .env에 넣을지(그러면 내 터미널에서 한 번 확인하는 명령을 알려 줘), 내가 .env에 직접 적을지 먼저 물어봐. 이 대화에는 보여 주지 마.
- AISCOUTER_BIND, AISCOUTER_PORT, 방화벽 규칙을 바꾸기 전에는 나에게 물어봐. 다른 컴퓨터에서도 화면을 열게 하려면 AISCOUTER_VIEW_PASSWORD도 같은 방법으로 만들어야 해.
- 볼륨, 데이터 폴더, 컨테이너, 이미지를 지우거나 덮어쓰기 전에는 반드시 물어봐. `docker compose down -v`는 절대 실행하지 마.
- 첫 관리자는 내가 브라우저에서 직접 만들고 이메일과 비밀번호도 내가 정해. Claude와 Codex 계정 로그인도 내가 화면에서 해. 업체 비밀번호, 토큰, 인증 파일을 나에게 묻지 말고 복사하지도 마.

`docker compose pull && docker compose up -d`로 시작해. 컴포즈 파일은 hub와 worker 두 컨테이너를 띄워.

끝나면 다음을 확인하고 알려 줘.
1. `curl -fsS http://127.0.0.1:<포트>/healthz`가 ok로 응답한다.
2. `docker compose ps`에서 hub와 worker가 실행 중이다.
3. http://<내 호스트>:<포트>에서 화면이 열린다.
그다음 내가 할 일을 짧게 정리해 줘: 첫 관리자 만들기, 계정 추가와 로그인, 사용자 초대.
```

## 새 버전으로 업데이트

```text
<설치 폴더>의 aiscouter를 <버전 또는 "최신 버전">으로 업데이트해 줘.

README.ko.md와 docs/ko/migration.md에 있는 명령만 써. 지금 버전과 새 버전 사이에 해당하는 "...으로 올리기" 절은 모두 읽고 따라.

무엇보다 먼저 백업해.
1. 로그인 정보를 뺀 백업: `docker compose run --rm tools export --no-credentials` (docs/ko/migration.md의 "백업").
2. hub-data 볼륨 사본. `docker volume ls`로 정확한 이름을 찾아(이름이 `_hub-data`로 끝나). 무엇이든 멈추기 전에 나에게 묻고, `docker compose stop hub`로 허브를 멈춘 뒤 볼륨을 읽기 전용으로 backup/에 묶어:
   `docker run --rm -v <볼륨 이름>:/data:ro -v "$PWD/backup":/backup alpine tar czf /backup/hub-data-<날짜>.tgz -C /data .`
   그리고 `docker compose start hub`로 허브를 다시 시작해. 파일이 어디 있는지 알려 줘. 두 파일 모두 개인 정보가 들어 있고, 볼륨 사본에는 비밀번호 해시와 다른 비밀값도 들어 있어. 내용은 절대 출력하지 마.

그다음 새 릴리스의 안내(https://github.com/raeseoklee/aiscouter/releases)와 docs/ko/migration.md를 읽어. 미리 빌드된 이미지를 쓰는 경우(.env의 COMPOSE_FILE에 compose.release.yaml이 있음): .env의 AISCOUTER_VERSION이 고정된 번호이면 새 번호로 바꾸고 `docker compose pull && docker compose up -d`를 실행해. 새 릴리스의 compose.yaml과 compose.release.yaml은 릴리스 안내에 그러라고 적혀 있을 때만 다시 내려받아. 저장소를 복제해 이미지를 직접 빌드하는 경우: `git pull` 뒤에 `docker compose up -d --build --remove-orphans`를 실행해.

규칙:
- 비밀값은 출력하지도, 로그에 남기지도, 지어내지도 마. 새 버전에 새 비밀값이 필요하면 `openssl rand`로 만들어 .env에 바로 쓰고, 설정했다는 사실만 알려 줘.
- 볼륨, 데이터 폴더, 컨테이너, 이미지를 지우거나 덮어쓰기 전, 포트나 방화벽 규칙을 바꾸기 전에는 나에게 물어봐. `docker compose down -v`는 절대 실행하지 마.
- 계정 로그인 정보는 건드리지 마. 다시 로그인해야 하는 계정이 있으면 알려 줘. 로그인은 내가 화면에서 할게.

끝나면 `/healthz`가 ok로 응답하는지, `docker compose ps`에서 hub와 worker가 실행 중인지, 화면이 열리고 새 버전이 보이는지 확인하고 알려 줘. 그다음 내가 살펴볼 것을 정리해 줘.
```

## HTTPS, 실제 접속 주소, 접근 가능 대역

```text
<설치 폴더>의 aiscouter에 <https://내-호스트.example.com>으로 접속할 수 있게 도와줘.

docs/ko/configuration.md의 "주소와 HTTPS"와 docs/ko/front.md만 따라. 먼저 그 절에 나온 방법(직접 만든 인증서, 공인 기관 인증서, 리버스 프록시)을 설명하고 어느 것이 맞는지 나에게 물어봐. 모든 접속이 한 주소로 보이면(Docker Desktop) docs/ko/front.md의 aiscouter-front를 설명하고, 설치하기 전에 물어봐.

규칙:
- 비밀값이나 개인 키는 출력하지도, 로그에 남기지도, 지어내지도 마. 키 파일의 내용을 보여 주지 마. 비밀값이 필요한 변수(예: AISCOUTER_FRONT_SECRET)는 `openssl rand`로 만들어 문서가 말하는 파일에 바로 쓰고, 설정했다는 사실만 알려 줘.
- 포트, 방화벽 규칙, 인증서 폴더, 프록시 설정을 바꾸기 전과 컨테이너를 다시 시작하기 전에는 나에게 물어봐.
- 네트워크 전체를 프록시로 믿게 설정하지 마. 문서대로 프록시의 정확한 주소만 써.
- 접근 가능 대역은 관리자가 설정 화면에서 정하는 거야. 네가 바꾸지 마. 무엇을 적어야 하는지 설명하고, 목록에 내 주소가 꼭 들어 있어야 한다고 알려 줘. 바꾼 뒤 아무도 들어오지 못하면 `docker compose run --rm tools reset-ranges`로 되돌릴 수 있어. 이 명령은 내가 요청할 때만 실행해.

끝나면 `curl -fsS https://<내 호스트>/healthz`(또는 내가 쓰는 주소)가 ok로 응답하는지, 두 컨테이너가 실행 중인지, 화면이 인증서 경고 없이 https로 열리는지 확인하고 알려 줘. 그다음 내가 할 일을 정리해 줘.
```

## 내 컴퓨터에 자동 사용 표시 설정

```text
이 컴퓨터에서 <Claude Code, Codex 또는 둘 다>에 aiscouter 자동 사용 표시를 설정해 줘. 허브 주소는 <https://내-호스트.example.com>이야.

docs/ko/auto-inuse.md와, 내가 붙여 넣는 aiscouter 화면의 "자동 사용 표시" 창에 나온 명령만 따라.

규칙:
- 개인 토큰은 내가 화면에서 직접 만들어. 나에게 토큰을 묻지 말고, 네가 토큰을 파일이나 명령에 적지도 마. 1번 명령이 터미널에서 화면에 보이지 않게 토큰을 물으면 내가 거기에 입력할게.
- 1번 명령은 Claude Code와 Codex 설정에 훅을 직접 넣을 수 있어(넣을지 묻고, 각 파일을 *.bak-aiscouter로 백업한 뒤 aiscouter 항목만 추가해). 그 질문에는 내가 답할게. 파일을 바꾸지 못했다고 나오면, 고치기 전에 바로 옆에 사본을 만들고 바꿀 내용을 먼저 보여 줘. 기존 hooks에 합치고, 파일을 통째로 바꾸지 마.
- 내가 aiscouter Claude Code 플러그인을 쓰면 Codex만 설정해 줘. 1번 명령 전에 export AISCOUTER_WIRE=codex를 실행하면 돼.
- 나중에 지울 때는 손으로 고치지 말고 창에 나온 제거 명령을 써.
- Claude나 Codex의 인증 파일은 읽지도 복사하지도 마.
- 이 파일들 말고 다른 것을 바꾸기 전에는 나에게 물어봐.

끝나면 내가 Claude Code나 Codex에 한 번 물어본 뒤 창에서 "테스트"를 누를게. 창에 무엇이 보여야 하는지, 아무것도 오지 않으면 무엇을 확인할지(docs/ko/auto-inuse.md의 "확인과 문제 해결") 알려 줘.
```

## 수집기가 실패할 때

```text
<설치 폴더>의 aiscouter에서 한 계정에 <화면에 보이는 상태나 메시지>가 보여. 원인을 찾아 줘.

docs/ko/configuration.md의 "수집기", "계정 로그인"과 docs/ko/security.md만 따라. `docker compose ps`와 `docker compose logs --tail 200 worker hub`를 읽어.

규칙:
- 로그에서 비밀값처럼 보이는 것이 있어도 절대 출력하지 마. 로그를 인용할 때는 비밀값을 지우고 인용해.
- 인증 파일과 accounts 볼륨은 읽지도, 복사하지도, 바꾸지도 마. 다시 로그인해야 하는 계정이 있으면 알려 줘. 로그인은 내가 화면에서 할게("지금 로그인").
- 컨테이너를 다시 시작하거나 다시 빌드하기 전에는 물어봐. 볼륨, 컨테이너, 이미지는 묻지 않고 지우지 마.
- 수집 간격이나 다른 설정은 묻지 않고 바꾸지 마.

로그와 화면에서 확인한 내용, 가장 가능성이 높은 원인과 그 근거가 되는 문서 내용, 내가 할 일을 알려 줘. 해결 방법이 명령이면 명령을 보여 주고 내가 하라고 할 때까지 기다려.
```
