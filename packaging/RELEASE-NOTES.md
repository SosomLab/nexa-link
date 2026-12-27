# Nexa Link 0.2.0

Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.

## New in 0.2.0

- **Public relay switch.** `nexa-link config --set net.public_relay=on` on both PCs lets them find each other through the relay run by SosomLab, with no relay of your own. Both PCs need 0.2.0 or later. It is off by default, and relays you name in `net.relay` (or with `--relay`) take its place. What the relay sees is listed in `PRIVACY.md`.
- **`config --set <key>=<value>`** changes one setting in `settings.conf` and leaves the other lines as they are.
- **`autostart --enable` / `--disable` / `--state`** registers `expose` as a login item of the current user (no administrator needed).
- **Run your own relay**: [`packaging/relay`](https://github.com/SosomLab/nexa-link/tree/main/packaging/relay) has a configuration example, a systemd unit and a check script.
- **Package managers**: Homebrew, apt, Chocolatey and winget (below).
- When the settings folder path is too long for the control channel, the error now says what to do.

## Package managers

```bash
brew install kiros33/tap/nexa-link     # macOS, Linux: the command-line program (no service)
sudo apt install nexa-link             # Debian, Ubuntu: installs the system service (pkg.sosomlab.com, see below)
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

- **Install** it on a PC you want to reach: the service starts at boot, before anyone logs in.
- Use the **portable** bundle on a PC that is not yours, or just to try it: unpack it and run `nexa-link` from that folder. Its settings and device identity stay in the `nexa-link-data` folder beside the program.

## Install

- **Windows**: a downloaded file may be stopped by SmartScreen (*More info* → *Run anyway*; or open the zip's *Properties* and tick *Unblock* before unpacking). Unpack the zip, right-click `install.cmd` and choose *Run as administrator*. To remove it, run `"%ProgramFiles%\Nexa Link\uninstall.cmd"` the same way.
- **macOS**: `sudo installer -pkg nexa-link-<version>-macos-arm64.pkg -target /` (double-clicking an unsigned package is refused). To remove it: `sudo /opt/nexa-link/uninstall.sh`.
- **Linux**: `sudo apt install ./nexa-link_<version>_amd64.deb`. To remove it: `sudo apt remove nexa-link` (`sudo dpkg --purge nexa-link` also deletes the device identity and allow list).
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

- **Public relay (new)**: run `nexa-link config --set net.public_relay=on` on both PCs (with the `--system` prefix above for an installed service, then restart the service). Nothing else is needed.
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

Every package was installed on a CI machine of its OS before it was attached here (service registered, a tunnel round trip, removal). The Linux files were also tried in containers: the portable bundle on Debian 12, Ubuntu 22.04 and 24.04, Fedora and Rocky Linux 9 (glibc 2.34 or newer is needed; Debian 11 and Alpine do not run it), and `apt install nexa-link` from pkg.sosomlab.com on Debian 12. Installing through Homebrew, Chocolatey or winget has not been tried on a real PC yet. Two PCs on different networks have not been tried yet, and Apple Silicon has only been run on CI machines. The public relay switch was tried with two programs on one PC (they met through the relay and moved to the direct path); crossing two different routers has not been tried. A login item made by `autostart --enable` has not been watched through a real login yet. Changing a setting of an installed service with `<prefix> config --set` has not been tried yet. `apt upgrade` restarts a running service, which cuts open sessions (including an SSH session that goes through this tunnel). Upgrading from 0.1.0 has not been tried yet (CI installs each package on a clean machine); with the portable bundle, move your `nexa-link-data` folder into the new bundle to stay the same device. Restarting the macOS service with the command above, and an installed service reaching a real relay through `net.relay`, have not been tried yet either.

## Known issue

Linux package: after `apt remove nexa-link` (not `purge`), installing it again leaves the service switched off. Turn it on with `sudo systemctl enable --now nexa-link`. This is fixed in the next release, but a 0.2.0 package that was removed still needs that command once after the next version is installed.

## Not in this release

Code signing and notarization, a window program (it exists in the source tree but is not packaged yet), a real Windows service (a boot task is used), rpm packages, and Windows on ARM.

License: PolyForm Noncommercial 1.0.0 (free for personal and noncommercial use). `THIRD-PARTY.txt` in each package lists the open-source crates it is built with and their license notices.
