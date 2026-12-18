**English** | [한국어](ko/front.md)

# Real client addresses: aiscouter-front

[README](../README.md) | [Configuration](configuration.md) | [API](api.md) | [Security](security.md) | [Migration](migration.md) | [Automatic in-use](auto-inuse.md)

## Do you need it?

Docker Desktop (macOS, Windows) replaces the address of every client. The hub then sees one address for everybody, cannot say where a failed sign-in came from, and cannot limit access to certain addresses. `aiscouter-front` is a small program that runs on the host itself, where the real addresses are known. It listens on the public port, passes every connection on to the hub and tells it who the client is.

With Docker on Linux the hub normally sees the real addresses, so you do not need it. The settings ("Allowed addresses") say what the hub sees.

**It does not help against NAT in front.** If a router or firewall rewrites the source address of incoming connections, all clients look the same to this machine as well. Change that rule so that it keeps the original address (often called "source NAT", "masquerade" or "hairpin NAT"; a plain port forwarding keeps it).

## How it works

The program does not look into what it passes on, so pages, long waits and the hub's own HTTPS work unchanged. Before the client's first byte it sends the hub a PROXY protocol v2 header with the client's address and a secret. The hub believes the header only with the right secret. What a client writes into headers such as `X-Forwarded-For` changes nothing.

The hub's port is published on `127.0.0.1` only, so that nobody gets past the program. The worker keeps talking to the hub inside the container network.

| Option | Variable | Default |
|---|---|---|
| `--listen ADDRESS` (several times) | `AISCOUTER_FRONT_LISTEN` (with commas) | `0.0.0.0:8080` |
| `--hub ADDRESS` | `AISCOUTER_FRONT_HUB` | `127.0.0.1:18080` |
| `--secret-file FILE` | `AISCOUTER_FRONT_SECRET_FILE`, or the secret itself in `AISCOUTER_FRONT_SECRET` | required |
| `--check` | | asks the hub whether it accepts the secret, and ends |

At most 1024 connections are open at a time, 64 from one address. A client that says nothing for 10 seconds after connecting, or on which nothing moves for 10 minutes, is disconnected. While the hub is away, browsers get a short 503. For IPv6 add `--listen '[ADDRESS]:8080'`.

## Install on macOS

The switch takes a few seconds and can be undone. Steps 1 to 3 change nothing for the people who use the page.

You need Rust on the machine that builds (`brew install rust`). To build on another Mac with the same processor, copy `target/release/aiscouter-front` over. Run everything in the folder of this repository, as the user who runs Docker Desktop. The commands assume that the page is on port 8080 now.

1. **Build** the program and create the secret:

   ```sh
   cargo build --release --locked -p aiscouter-front
   mkdir -p ~/.aiscouter && chmod 700 ~/.aiscouter
   install -m 755 target/release/aiscouter-front ~/.aiscouter/
   (umask 077; openssl rand -hex 24 > ~/.aiscouter/front-secret)
   sed "s|HOME_DIR|$HOME|g" deploy/macos/aiscouter-front.plist > ~/Library/LaunchAgents/aiscouter-front.plist
   ```

2. **Tell the hub the secret**, with everything else as it is. This is an ordinary update of the hub.

   ```sh
   printf "\nAISCOUTER_FRONT_SECRET=%s\n" "$(cat ~/.aiscouter/front-secret)" >> .env
   docker compose up -d --build
   ~/.aiscouter/aiscouter-front --check --hub 127.0.0.1:8080 --secret-file ~/.aiscouter/front-secret
   ```

3. **Try it on another port**, beside the present way:

   ```sh
   ~/.aiscouter/aiscouter-front --listen 0.0.0.0:8081 --hub 127.0.0.1:8080 --secret-file ~/.aiscouter/front-secret
   ```

   Open port 8081 from another computer and sign in. Settings, "Allowed addresses", must show that computer's own address. If the macOS firewall asks, allow the program (System Settings, Network, Firewall, Options). The warning that the hub can be reached directly is right at this point. End it with Ctrl+C.

4. **Switch.** Save `.env`, set the two lines in it, and run the last two commands together:

   ```sh
   cp -p .env .env.before-front
   # in .env:  AISCOUTER_BIND=127.0.0.1  and  AISCOUTER_PORT=18080
   docker compose up -d hub && launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/aiscouter-front.plist
   ```

   The page is away while the hub's container is replaced. From now on the program starts whenever you log in.

5. **Check** that the page opens from another computer, and that the hub's own port does not. From that other computer, this must fail:

   ```sh
   curl -m 3 http://<address of this Mac>:18080/healthz
   ```

   The program looks for this too when it starts (`cat ~/Library/Logs/aiscouter-front.log`), and the settings warn when requests reach the hub past it. Set the allowed addresses only after this.

**Undo.** Clear the allowed addresses first; without the program the hub does not see the real ones.

```sh
docker compose run --rm tools reset-ranges
launchctl bootout gui/$(id -u)/aiscouter-front
cp -p .env.before-front .env && docker compose up -d hub
rm ~/Library/LaunchAgents/aiscouter-front.plist
```

To restart the program after a change: `launchctl kickstart -k gui/$(id -u)/aiscouter-front`.

## Windows

Build it with `cargo build --release --locked -p aiscouter-front` and use the same `.env`. The program is not a Windows service by itself. Start it with a scheduled task ("At log on", without a time limit, restart on failure):

```bat
schtasks /Create /TN aiscouter-front /SC ONLOGON /TR "C:\aiscouter\aiscouter-front.exe --secret-file C:\aiscouter\front-secret"
```

Let only your user read the secret file, and allow the program in Windows Defender Firewall. It compiles for Windows but has not been run there.

## If something is wrong

| What you see | Reason |
|---|---|
| `the hub does not answer` | The hub is not running, or not published on `--hub`. With Docker Desktop this can also show as a closed connection. |
| `the hub does not accept the secret` | `AISCOUTER_FRONT_SECRET` in `.env` is another one. Run `docker compose up -d` after changing it. |
| `the hub does not expect this program` | `AISCOUTER_FRONT_SECRET` is not set for the hub, or the hub is older. |
| `cannot listen on ...` | Another program has the port, perhaps the hub's container with the old settings. |
