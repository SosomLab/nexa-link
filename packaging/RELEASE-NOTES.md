Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.

This is an early preview. The packages are **not code-signed yet**, so the OS will warn when you open them. Check the download against `SHA256SUMS` first:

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

- **Portable / command line**: add `--relay https://<your relay>` to `expose` and to `connect`.
- **Installed service**: put the relay into the service's settings file and restart the service.

| | Settings file | Restart |
| --- | --- | --- |
| Windows | `%ProgramData%\nexa-link\settings.conf` | `schtasks /End /TN "Nexa Link (system)"` then `schtasks /Run /TN "Nexa Link (system)"` |
| macOS | `/Library/Application Support/nexa-link/settings.conf` | `sudo launchctl kickstart -k system/com.sosomlab.nexa-link.system` |
| Linux | `/var/lib/nexa-link/settings.conf` | `sudo systemctl restart nexa-link` |

The line to add (as administrator): `net.relay=https://<your relay>`

Both sides print `relay ready <url>` once they reach the relay and `path direct <peer>` once the direct path is open; `<prefix> status` shows the relay's state for the service. `nexa-link doctor` checks this device's side of the network.

## What has been checked

Every package was installed on a CI machine of its OS before it was attached here (service registered, a tunnel round trip, removal). Two PCs on different networks have not been tried yet, and Apple Silicon has only been run on CI machines. Restarting the macOS service with the command above, and an installed service reaching a real relay through `net.relay`, have not been tried yet either.

## Not in this release

Code signing and notarization, a window program (it exists in the source tree but is not packaged yet), a real Windows service (a boot task is used), rpm packages, and Windows on ARM.

License: PolyForm Noncommercial 1.0.0 (free for personal and noncommercial use). `THIRD-PARTY.txt` in each package lists the open-source crates it is built with and their license notices.
