# Nexa Link 0.2.6

Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.

## New in 0.2.6

- **Changing the relay address removes the old relay's token.** `nexa-link config --set net.relay=<address>` used to leave `net.relay_token` as it was, so the token meant for the relay you were leaving was sent to the new address. When the value of `net.relay` changes, the `net.relay_token` line is now removed from `settings.conf` and the command says so (`note: net.relay_token was removed …`). If the new relay needs a token, put it back with an editor, as before. Nothing is removed when you write the same address again, when you change another setting, or when there was no relay address before (so you can still write the token first and the address second). The comparison is by the text of the value: adding a `/` to the address, or taking one relay out of several, also removes the token. A relay given on the command line (`--relay`) is not covered: the token in `settings.conf` is still sent to it. Upgrading does not clean up an earlier change: if you changed the relay address with an older version, check `net.relay_token` in `settings.conf` yourself.
- `autostart --state` now adds a line on standard error when the login item points at a program that is no longer there (for example after a portable folder was moved); what it prints on standard output (`on` or `off`) is unchanged. Turn the item off and on again to point it at the program's present place. It says nothing when it cannot tell (a definition edited by hand, or a path with non-ASCII characters on Windows). The Windows part has not been tried on a real PC.
- The window program (in the source tree, still not in the packages) got a settings window of its own, copy buttons for device IDs and window transparency.

## New in 0.2.5

- **Names for devices: `alias`, `unalias`, `aliases`.** `nexa-link alias office <peer-id>` lets you type `office` wherever a command takes a `<peer-id>` (`connect`, `proxy`, `link`, `unlink`, `open`, `allow`, `revoke`, `ssh-config`, `relay-id`, `verify`); `unalias office` takes the name away and `aliases` lists them. A name is 1 to 32 characters: lowercase letters, digits and `-`, starting with a letter, and not something that looks like the start of a device ID. Names stay on this PC (`aliases.conf` in the settings folder); they are not sent to other devices or to a relay.
- **A device without a name can be typed by the first characters of its ID** (6 or more, for example `nlab3cde`). This works only for devices this PC already knows (its allow list, its links and its names), and it is refused when more than one of them starts that way.
- **Only what you type changes.** A name or the start of an ID is turned into the whole device ID as soon as the command is read, and the command says so (`office = nl…`; `proxy` stays quiet). What is sent, compared, allowed and saved is always the whole ID, as before, and the other PC needs nothing new.
- `status`, `allowed`, `link` and `unlink` show a name you have given at the end of the line (`  # office`); the rest of each line is unchanged. A script that takes the state of a link from the last word of its line should take the fifth word instead.
- `expose --allow` still takes only a whole device ID. Typing a word that looks like a name where a device ID was expected now ends with exit code 1 (`no device is named …`) instead of the usage error 2.

## New in 0.2.4

- **`nexa-link open <peer-id> <service>`: open a kept connection in this PC's remote program.** For a connection made with `link`, it starts Remote Desktop Connection (`mstsc`) on Windows for `rdp`, the Windows App on macOS for `rdp`, and Screen Sharing on macOS for `vnc`, pointed at the local port of that link, and prints `opened <service> 127.0.0.1:<port> (<state>)`. For any other pair (Linux, `ssh`, `vnc` on Windows, a plain port) it starts nothing, says what to do by hand (or just the address), and exits with an error. It refuses when there is no such link or the link is `stopped`. What was checked: the command line it builds, and on one Mac that the address is a valid URL that the Windows App is registered for. A remote program actually opening and reaching the other PC through it has not been tried yet. On Windows, a script that reads this command's output through a pipe may wait until the remote program closes: send the output to a file instead.
- Fixed (macOS): the `open 'rdp://…'` line printed for an RDP connection did not open when typed as printed, in every version up to 0.2.3. The colons of the address are now written as `%3A`. macOS now reads it as a URL for the Windows App; opening a session with it has not been tried.

## New in 0.2.3

- **`autostart --system --enable | --disable | --state`: register the system service from the command line.** Until now a package did this, or you did it by hand from the printed definition. `--enable` registers the service and starts it, `--disable` stops and removes it (its settings folder stays), `--state` prints `on` or `off` (on Windows an ordinary user may not be able to see the task; it then says so instead). `--enable` and `--disable` need an administrator (`sudo`, or an elevated Command Prompt); the program does not ask for those rights itself. The service never runs a program that an ordinary user could replace: on macOS and Windows the program is copied to `/opt/nexa-link/bin` or `%ProgramFiles%\Nexa Link` first, on Linux it must already be where only root can change it. This was run on CI machines of the three OSes (register, the same device ID afterwards, register again, remove), not yet on a real PC, not through a reboot, nor on a PC where the installed package had already registered the service (that worked in a Debian 12 container).
- **`expose --background`** starts the agent without a console window, detached from the terminal, and returns once it answers (`started <device-id>`). On Windows the login item made by `autostart --enable` now starts it this way, so no console window stays open (one may flash at logon); turn the login item off and on again to get that. Not tried on a real Windows PC yet. On Windows, a script that reads this command's output through a pipe waits until the agent ends: send the output to a file instead.
- **Linux packages are built in a Debian 12 container**, and packaging stops if the program would need a glibc newer than 2.34. Built the usual way, the program of this version would have needed glibc 2.39 and would not have installed on Debian 12, Ubuntu 22.04 or Rocky Linux 9.

## New in 0.2.2

- **`link`: the running agent keeps your outgoing connections.** `nexa-link link <peer-id> <service>` asks the `expose` that is already running to bring a peer's service to a local port and keep it connected; `nexa-link unlink <peer-id> [<service>]` removes it. Unlike `connect` it needs no second program, and it shares the agent's relay seat, so incoming connections keep working while you connect out. Links are saved (`links.conf` in the settings folder) and come back on the same port when the agent starts again. `nexa-link status` lists them with their state: `connecting`, `opening`, `direct`, `retrying`, `refused` (the peer does not allow this device or service), `unavailable` (the service is not running there) or `stopped` (the local port was taken when the agent started).
- A link uses 0.2.1's dial-back too (for NATs that open a direct path only when their own side sends first): the agent hands the dial-back connection to the link. This was tried between programs on one PC, not yet between two real PCs.
- The privacy notice says what a link keeps and sends: it keeps trying to reach its device until you remove it, so a relay keeps seeing those attempts.

`link` needs 0.2.2 on the PC that runs it. The other PC can run an older version, but dial-back needs 0.2.1 or newer there.

## New in 0.2.1

- **Dial-back.** Some NATs open a direct path only when their own side sends first. When `connect` or `proxy` has met the other PC through a relay and no direct path opens within 3 seconds (`path.dial_back_secs`), it now asks the other PC to dial back: `expose` connects to you from a new port and the session uses that connection. In the one pairing tried on real networks (a home router and an office network), the direction that always failed with 0.2.0 opened every time, in 4 to 5 seconds. **Both PCs need 0.2.1.** `expose` prints `dial-back to <device>`, the connecting side `dial-back from <device>`. Set `path.dial_back_secs=0` to switch it off; `net.dial_back_bind` chooses the local address of the new port.
- **Fedora, RHEL family**: an `.rpm` package and a dnf repository (below). It installs the system service, like the `.deb`.
- Fixed: a device allowed only with `expose --allow` was counted as an unknown device when it asked for another service, so its connections ran into the limit for unknown devices (`too many connections`).
- Fixed: when `expose` was stopped while a session was open, the end of that session was missing from the log and from the access record file (`audit.file`).
- Fixed (Linux package): after `apt remove nexa-link`, installing it again left the service switched off.

## Package managers

```bash
brew install kiros33/tap/nexa-link     # macOS, Linux: the command-line program (no service)
sudo apt install nexa-link             # Debian, Ubuntu: installs the system service (pkg.sosomlab.com, see below)
sudo dnf install nexa-link             # Fedora, RHEL family: the same (pkg.sosomlab.com, see below)
```

```powershell
winget install SosomLab.NexaLink       # Windows: the command-line program (no service)
choco install nexa-link                # Windows: the command-line program (no service)
```

The winget and Chocolatey packages are submitted with each release and work once those repositories have reviewed them. For apt, add the SosomLab repository once:

```bash
sudo curl -fsSLo /usr/share/keyrings/sosomlab-archive-keyring.gpg https://pkg.sosomlab.com/sosomlab-archive-keyring.gpg
sudo curl -fsSLo /etc/apt/sources.list.d/sosomlab.sources https://pkg.sosomlab.com/apt/sosomlab.sources
sudo apt update
```

For dnf, add it once like this (a downloaded file is installed with `sudo dnf install ./<file>.rpm`; the package is not signed, so `rpm -i` may refuse it):

```bash
sudo curl -fsSLo /etc/yum.repos.d/sosomlab.repo https://pkg.sosomlab.com/rpm/sosomlab.repo
```

## Unsigned release

The packages are **not code-signed yet**, so the OS will warn when you open them. Check the download against `SHA256SUMS` first:

```
shasum -a 256 <file>              # macOS
sha256sum <file>                  # Linux
certutil -hashfile <file> SHA256  # Windows
```

## Which file

| Your PC | Install (runs as a system service) | Portable (no install, no administrator) |
| --- | --- | --- |
| Windows x64 | `nexa-link-<version>-windows-x64.zip` | `nexa-link-<version>-windows-x64-portable.zip` |
| macOS, Apple Silicon | `nexa-link-<version>-macos-arm64.pkg` | `nexa-link-<version>-macos-arm64-portable.tar.gz` |
| macOS, Intel | (not yet) | `nexa-link-<version>-macos-x64-portable.tar.gz` |
| Linux x86_64 (Debian 12, Ubuntu 22.04 or newer) | `nexa-link_<version>_amd64.deb` | `nexa-link-<version>-linux-x64-portable.tar.gz` |
| Linux x86_64 (Fedora, RHEL family 9 or newer) | `nexa-link-<version>-1.x86_64.rpm` | the same portable bundle |

- **Install** it on a PC you want to reach: the service starts at boot, before anyone logs in.
- Use the **portable** bundle on a PC that is not yours, or just to try it: unpack it and run `nexa-link` from that folder. Its settings and device identity stay in the `nexa-link-data` folder beside the program.

## Install

- **Windows**: a downloaded file may be stopped by SmartScreen (*More info* → *Run anyway*; or open the zip's *Properties* and tick *Unblock* before unpacking). Unpack the zip, right-click `install.cmd` and choose *Run as administrator*. To remove it, run `"%ProgramFiles%\Nexa Link\uninstall.cmd"` the same way.
- **macOS**: `sudo installer -pkg nexa-link-<version>-macos-arm64.pkg -target /` (double-clicking an unsigned package is refused). To remove it: `sudo /opt/nexa-link/uninstall.sh`.
- **Linux (Debian, Ubuntu)**: `sudo apt install ./nexa-link_<version>_amd64.deb`. To remove it: `sudo apt remove nexa-link` (`sudo dpkg --purge nexa-link` also deletes the device identity and allow list).
- **Linux (Fedora, RHEL family)**: `sudo dnf install ./nexa-link-<version>-1.x86_64.rpm`. To remove it: `sudo dnf remove nexa-link` (the device identity and allow list stay in `/var/lib/nexa-link`; delete that folder to forget them).
- **Portable, macOS**: a downloaded file is quarantined. After unpacking, run `xattr -d com.apple.quarantine nexa-link` once in that folder.

## First connection

Two PCs: **home** (the one you want to reach) and **away** (the one you sit at). Each has its own device ID.

### Home PC, installed package

The service is already running with its own device-wide settings. Talk to it with `--system`, as administrator, and do **not** run `expose` yourself (that would start a second agent with a different identity):

| | Command prefix |
| --- | --- |
| Windows (administrator prompt) | `"%ProgramFiles%\Nexa Link\nexa-link.exe" --system` |
| macOS | `sudo /opt/nexa-link/bin/nexa-link --system` |
| Linux | `sudo nexa-link --system` |

```
<prefix> id                                   # the home PC's ID
<prefix> allow <ID of the away PC> rdp        # let that device use RDP
<prefix> status                               # is it running, who is connected
```

### Home PC, portable bundle

```
nexa-link id
nexa-link allow <ID of the away PC> rdp
nexa-link expose
```

### Away PC (portable bundle is enough)

```
nexa-link id                                  # give this ID to the home PC's allow
nexa-link connect <ID of the home PC> rdp
```

Then open your remote desktop program on the address `connect` prints (for example `mstsc /v:127.0.0.1:13389`). See the [README](https://github.com/SosomLab/nexa-link#readme) for SSH, Screen Sharing, and settings.

## Through a relay

Two PCs behind different routers need a relay to find each other. Both sides must name the same relay. The relay is only where they meet and agree on a direct path: session data goes directly between the two PCs (one narrow exception for UDP is described in `PRIVACY.md`). If no direct path can be opened, the connection is refused instead of being carried by the relay.

- **Public relay**: run `nexa-link config --set net.public_relay=on` on both PCs (with the `--system` prefix above for an installed service, then restart the service). Nothing else is needed.
- **Your own relay, portable / command line**: add `--relay https://<your relay>` to `expose` and to `connect`.
- **Your own relay, installed service**: put the relay into the service's settings file and restart the service.

| | Settings file | Restart |
| --- | --- | --- |
| Windows | `%ProgramData%\nexa-link\settings.conf` | `schtasks /End /TN "Nexa Link (system)"` then `schtasks /Run /TN "Nexa Link (system)"` |
| macOS | `/Library/Application Support/nexa-link/settings.conf` | `sudo launchctl kickstart -k system/com.sosomlab.nexa-link.system` |
| Linux | `/var/lib/nexa-link/settings.conf` | `sudo systemctl restart nexa-link` |

The line to add (as administrator): `net.relay=https://<your relay>` (or run `<prefix> config --set net.relay=https://<your relay>`)

Both sides print `relay ready <url>` once they reach the relay and `path direct <peer>` once the direct path is open; `<prefix> status` shows the relay's state for the service. `nexa-link doctor` checks this device's side of the network.

## What has been checked

Every package was installed on a CI machine of its OS before it was attached here (service registered, a tunnel round trip, removal). The Linux files of 0.2.0, 0.2.1, 0.2.3 and 0.2.4 were also tried in containers (the files of 0.2.5 have only been through the CI install): the portable bundle on Debian 12, Ubuntu 22.04 and 24.04, Fedora and Rocky Linux 9 (glibc 2.34 or newer is needed; Debian 11 and Alpine do not run it), and `apt install nexa-link` from pkg.sosomlab.com on Debian 12. The `.rpm` was installed in Fedora and Rocky Linux 9 containers with systemd (the service came up and answered); a real Fedora PC with SELinux and firewalld has not been tried. From pkg.sosomlab.com, 0.2.1 was installed with `apt install` (Debian) and `dnf install` (Fedora) in containers; the repository gets each new version only after its release is out. The Homebrew package (0.2.0) was used on one Intel Mac; installing through Chocolatey or winget has not been tried on a real PC yet. Apple Silicon has only been run on CI machines. Two PCs on different networks were tried in one pairing, a Mac behind a home router and a Windows PC on an office network, through the public relay: with dial-back the path opened directly in both directions (9 of 9 and 5 of 5 attempts), and a plain TCP port, the first handshake of Remote Desktop (TLS included) and the first greeting of Screen Sharing went through. A whole Remote Desktop or Screen Sharing session has still not been tried, and neither have other kinds of network. `link` has been tried only between programs on one PC (including a relay-only setup where the path opened by dial-back, and against the published 0.2.1 `expose` with a direct address), not yet between two real PCs. Names and ID prefixes were tried between programs on one PC only. A login item made by `autostart --enable` has not been watched through a real login yet. Changing a setting of an installed service with `<prefix> config --set` has not been tried yet. `apt upgrade` restarts a running service, which cuts open sessions (including an SSH session that goes through this tunnel). Upgrading from 0.2.2 to 0.2.3 with `apt` was tried in a Debian 12 container with systemd: the service restarted as the new version and kept its device ID. The restart has not been seen with `dnf` (upgraded only in a Fedora container without systemd). CI installs each package on a clean machine. With the portable bundle, move your `nexa-link-data` folder into the new bundle to stay the same device. Restarting the macOS service with the command above, and an installed service reaching a real relay through `net.relay`, have not been tried yet either.

## Known issue

Linux package: if you removed the 0.2.0 package with `apt remove nexa-link` (not `purge`) and install this version afterwards, the service is still switched off once. Turn it on with `sudo systemctl enable --now nexa-link`. Removing and installing 0.2.1 or later does not need this.

Dial-back needs 0.2.1 on both PCs. With an older `expose` on the other side the result is as with 0.2.0, only the failure takes up to 10 seconds longer to show. A relay that admits only listed device IDs cannot be used for dial-back.

## Not in this release

Code signing and notarization, a window program (it exists in the source tree but is not packaged yet), a real Windows service (a boot task is used), and Windows on ARM.

License: PolyForm Noncommercial 1.0.0 (free for personal and noncommercial use). `THIRD-PARTY.txt` in each package lists the open-source crates it is built with and their license notices.
