[English](../front.md) | **한국어**

# 실제 접속 주소 전달: aiscouter-front

[README](../../README.ko.md) | [설정](configuration.md) | [API](api.md) | [보안](security.md) | [이전](migration.md) | [자동 사용 표시](auto-inuse.md)

## 필요한 경우

Docker Desktop(macOS, Windows)은 접속한 모든 사람의 주소를 하나로 바꿉니다. 그러면 허브는 로그인 실패가 어디서 왔는지 알 수 없고, 특정 주소에서만 접속하게 제한할 수도 없습니다. `aiscouter-front`는 실제 주소를 알 수 있는 호스트에서 직접 실행하는 작은 프로그램입니다. 공개 포트에서 접속을 받아 허브로 넘기면서 접속한 곳의 주소를 알려 줍니다.

Linux의 Docker에서는 대개 허브가 실제 주소를 보므로 필요 없습니다. 허브에 주소가 어떻게 보이는지는 설정의 '접근 가능 대역'에 나옵니다.

**앞단의 NAT는 해결하지 못합니다.** 공유기나 방화벽이 들어오는 접속의 출발지 주소를 바꾸면 이 컴퓨터에도 모두 같은 주소로 보입니다. 원래 주소를 유지하도록 그 규칙을 바꾸세요. 설정 이름은 보통 source NAT, masquerade, hairpin NAT입니다. 일반적인 포트 포워딩은 원래 주소를 유지합니다.

## 동작 방식

이 프로그램은 넘기는 내용을 들여다보지 않습니다. 그래서 화면, 오래 기다리는 요청, 허브의 HTTPS가 모두 그대로 동작합니다. 접속한 쪽의 첫 바이트보다 먼저, 실제 주소와 비밀 값을 담은 PROXY protocol v2 헤더를 허브에 보냅니다. 허브는 비밀 값이 맞을 때만 이 주소를 믿습니다. 접속한 쪽이 `X-Forwarded-For` 같은 헤더를 적어 보내도 달라지지 않습니다.

허브의 포트는 `127.0.0.1`에만 열기 때문에 이 프로그램을 거치지 않고는 들어올 수 없습니다. worker는 전처럼 컨테이너 네트워크 안에서 허브에 연결합니다.

| 옵션 | 변수 | 기본값 |
|---|---|---|
| `--listen 주소`(여러 번 가능) | `AISCOUTER_FRONT_LISTEN`(쉼표로 구분) | `0.0.0.0:8080` |
| `--hub 주소` | `AISCOUTER_FRONT_HUB` | `127.0.0.1:18080` |
| `--secret-file 파일` | `AISCOUTER_FRONT_SECRET_FILE`, 또는 비밀 값 자체를 `AISCOUTER_FRONT_SECRET`에 | 필수 |
| `--check` | | 허브가 비밀 값을 받아들이는지 확인하고 끝남 |

연결은 동시에 1024개, 한 주소에서 64개까지 받습니다. 연결한 뒤 10초 동안 아무것도 보내지 않거나 10분 동안 아무것도 오가지 않으면 끊습니다. 허브가 꺼져 있으면 브라우저에 짧은 503을 보냅니다. IPv6를 쓰려면 `--listen '[주소]:8080'`을 더하세요.

## macOS에 설치

전환은 몇 초면 끝나고 되돌릴 수 있습니다. 1~3단계를 하는 동안 쓰던 사람에게는 달라지는 것이 없습니다.

빌드하는 컴퓨터에 Rust가 있어야 합니다(`brew install rust`). 프로세서가 같은 다른 Mac에서 빌드했다면 `target/release/aiscouter-front`를 복사하면 됩니다. 모든 명령은 이 저장소 폴더에서, Docker Desktop을 실행하는 사용자로 실행합니다. 지금 화면이 8080 포트에 있다고 보고 적었습니다.

1. **준비.** 프로그램을 빌드하고 비밀 값을 만듭니다.

   ```sh
   cargo build --release --locked -p aiscouter-front
   mkdir -p ~/.aiscouter && chmod 700 ~/.aiscouter
   install -m 755 target/release/aiscouter-front ~/.aiscouter/
   (umask 077; openssl rand -hex 24 > ~/.aiscouter/front-secret)
   sed "s|HOME_DIR|$HOME|g" deploy/macos/aiscouter-front.plist > ~/Library/LaunchAgents/aiscouter-front.plist
   ```

2. **허브에 비밀 값 알리기.** 나머지 설정은 그대로 둡니다. 허브를 평소처럼 업데이트하는 것과 같습니다.

   ```sh
   printf "\nAISCOUTER_FRONT_SECRET=%s\n" "$(cat ~/.aiscouter/front-secret)" >> .env
   docker compose up -d --build
   ~/.aiscouter/aiscouter-front --check --hub 127.0.0.1:8080 --secret-file ~/.aiscouter/front-secret
   ```

3. **다른 포트에서 시험.** 지금 쓰는 경로는 그대로 둔 채 실행합니다.

   ```sh
   ~/.aiscouter/aiscouter-front --listen 0.0.0.0:8081 --hub 127.0.0.1:8080 --secret-file ~/.aiscouter/front-secret
   ```

   다른 컴퓨터에서 8081 포트를 열고 로그인합니다. 설정의 '접근 가능 대역'에 그 컴퓨터의 주소가 보여야 합니다. macOS 방화벽이 물으면 프로그램을 허용하세요(시스템 설정 → 네트워크 → 방화벽 → 옵션). 허브에 직접 접속할 수 있다는 경고는 이 단계에서는 정상입니다. Ctrl+C로 끝냅니다.

4. **전환.** `.env`를 따로 저장하고 두 줄을 바꾼 다음, 마지막 줄의 두 명령을 한 번에 실행합니다.

   ```sh
   cp -p .env .env.before-front
   # .env에서:  AISCOUTER_BIND=127.0.0.1  그리고  AISCOUTER_PORT=18080
   docker compose up -d hub && launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/aiscouter-front.plist
   ```

   허브 컨테이너가 바뀌는 동안만 화면이 열리지 않습니다. 이제부터는 로그인할 때마다 프로그램이 자동으로 시작합니다.

5. **확인.** 다른 컴퓨터에서 화면이 열리고, 허브의 포트는 열리지 않아야 합니다. 그 컴퓨터에서 아래 명령은 실패해야 합니다.

   ```sh
   curl -m 3 http://<이 Mac의 주소>:18080/healthz
   ```

   프로그램도 시작할 때 이를 확인해 로그에 남기고(`cat ~/Library/Logs/aiscouter-front.log`), 허브가 이 프로그램을 거치지 않은 요청을 받으면 설정에 경고가 나옵니다. 접근 가능 대역은 이 확인이 끝난 뒤에 정하세요.

**되돌리기.** 이 프로그램이 없으면 허브가 실제 주소를 보지 못하므로 접근 가능 대역부터 비웁니다.

```sh
docker compose run --rm tools reset-ranges
launchctl bootout gui/$(id -u)/aiscouter-front
cp -p .env.before-front .env && docker compose up -d hub
rm ~/Library/LaunchAgents/aiscouter-front.plist
```

설정을 바꾼 뒤에는 `launchctl kickstart -k gui/$(id -u)/aiscouter-front`로 다시 시작합니다.

## Windows

`cargo build --release --locked -p aiscouter-front`로 빌드하고 `.env`는 똑같이 설정합니다. 이 프로그램은 그 자체로 Windows 서비스가 아니므로 예약 작업으로 시작합니다(로그온할 때, 시간제한 없이, 실패하면 다시 시작).

```bat
schtasks /Create /TN aiscouter-front /SC ONLOGON /TR "C:\aiscouter\aiscouter-front.exe --secret-file C:\aiscouter\front-secret"
```

비밀 값 파일은 본인만 읽을 수 있게 하고 Windows Defender 방화벽에서 프로그램을 허용하세요. Windows용으로 컴파일되는 것까지만 확인했고 실제로 실행해 보지는 않았습니다.

## 문제가 있을 때

| 나오는 말 | 이유 |
|---|---|
| `the hub does not answer` | 허브가 꺼져 있거나 `--hub` 주소에 열려 있지 않습니다. Docker Desktop에서는 연결이 그냥 끊기는 것으로 보일 수도 있습니다. |
| `the hub does not accept the secret` | `.env`의 `AISCOUTER_FRONT_SECRET`이 다릅니다. 바꾼 뒤에는 `docker compose up -d`를 실행하세요. |
| `the hub does not expect this program` | 허브에 `AISCOUTER_FRONT_SECRET`이 없거나 허브가 예전 버전입니다. |
| `cannot listen on ...` | 다른 프로그램이 그 포트를 쓰고 있습니다. 예전 설정으로 떠 있는 허브 컨테이너일 수 있습니다. |
