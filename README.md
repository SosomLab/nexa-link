# Nexa Link

English | [한국어](README.ko.md)

**Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.**

Nexa Link runs a small agent on both PCs: the one you connect from and the one you connect to. On your side you point the remote tool you already use (Remote Desktop, Screen Sharing, `ssh`) at `localhost`, and the agent carries the connection to the other PC. The two agents find each other, punch a hole through the NATs, and then talk directly, PC to PC. The path policy is **direct-only**: session data goes over the direct path and a relay can never read it; if no direct path can be made, no connection is made. (The one exception, up to 64 KiB of encrypted UDP by default at the moment a direct path dies, is described in [PRIVACY.md](PRIVACY.md).)

## Status

**Early release.** Packages and portable bundles are on the [releases page](https://github.com/SosomLab/nexa-link/releases); they are not code-signed yet. You run it from a terminal.

Works today (covered by tests on one machine, and by a real `ssh` client):

- `expose` / `connect`: TCP services (`rdp`, `vnc`, `ssh`, `tcp:<port>`) and UDP flows (`rdp`, `vnc`, `udp:<port>`) through the tunnel.
- `proxy` as an SSH `ProxyCommand` (checked with the real `ssh`), and `ssh-config` to print a ready `~/.ssh/config` block.
- Allow list (`allow`, `revoke`, `allowed`). A running `expose` picks up changes on the next request; revoking also cuts open sessions within 5 seconds.
- Settings file (`config`), direct-only enforcement, clean shutdown on a stop signal, automatic reconnect of `connect` while keeping its local port.

Not there yet:

- The window is only a first preview, and its tray icon (Windows and macOS only) has not been tried by hand yet (see [Window](#window-preview)): it shows the status and has two buttons. Everything else is done from a terminal.
- No relay is used unless you say so. Peers on the same LAN (or with a reachable address) connect with `--addr`. To meet through a relay, either switch on the public relay run by SosomLab on both devices (`net.public_relay=on` in `settings.conf`; off by default, see [PRIVACY.md](PRIVACY.md) for what it then sees) or give your own with `--relay <url>` / `net.relay`. To run your own relay, see [packaging/relay](packaging/relay/README.md) (settings, a systemd service, a check script). Two PCs on different networks have been tried in one pairing (a home router and an office network, through the public relay): the path opened directly in both directions, one of them only by dial-back (below). Other kinds of network have not been tried.
- Not yet tried with the real Remote Desktop and Screen Sharing apps. SSH is.
- With a relay configured, UDP runs only while the direct path is the selected one (`udp.direct_guard=selected`). At the moment a direct path dies, up to one send queue of datagrams (`udp.send_buffer_bytes`, 64 KiB by default, end-to-end encrypted) may leave through the relay. Set `udp.direct_guard=strict` to rule that out; UDP is then off whenever a relay path is open, and RDP and Screen Sharing use TCP. Both sides print `udp sending <service> <device>` when datagrams start to go out and `udp held <service> ...` when `udp.direct_guard` is holding them back (they are dropped). For a UDP session, `nexa-link status` and the window also show the last result of sending from this side: `sending`, or `held (udp.direct_guard)` when datagrams are being dropped. Nothing is shown until this side has something to send. If the connecting side is the one being held, only its own `udp held` line says so. After a direct path dies, `sending` can stay for several seconds.
- Some NATs open a direct path only when their own side sends first. So when `connect` or `proxy` has met the other device through a relay and no direct path has opened after `path.dial_back_secs` (3 by default), it asks the other device to dial back: the `expose` side connects to you from a new port, under a one-off device ID made for that single connection, and the session uses that connection. `expose` prints `dial-back to <device>`, the connecting side `dial-back from <device>`. Only a device on the allow list is answered, once per connection. Both devices must run this version or later; with an older `expose` the result is as before, only the failure takes up to `tunnel.header_timeout_secs` (10 by default) longer to show. The new port is opened on the addresses of `net.bind` (any address if that is empty), or on those in `net.dial_back_bind`. `path.dial_back_secs=0` switches it off on that device in both roles: it neither asks nor dials back. The dialed-back connection counts as one more connection from that device, so with `quic.max_conns_per_peer=1` it is always refused. A relay that admits only listed device IDs refuses the one-off ID, so dial-back does not work through it.
- With a relay configured, UDP for a second connection from the same device (two `connect` commands from one PC, or a new connection after the PC died without closing) is held at first; in tests it started within about 30 seconds. Until then RDP and Screen Sharing use TCP. Without a relay this does not happen. The PC that accepts the connection must run this version or later: with an older one there, the tunnel may reconnect by itself after about 45 seconds, which cuts open sessions that were idle.
- A relay gives one device ID one seat. If you run `connect` or `proxy` from the same settings folder as a running `expose` while a relay is set, other devices may not find that `expose` through the relay until you stop (a warning is printed). Use a separate `--home` for outgoing connections; it has its own device ID, which the other side must allow.
- The measurements below are on one PC (loopback and a simulated network). On real networks only connecting has been tried (see above), not speed.

Targets Windows, macOS and Linux. Development and measurements are on macOS; CI also builds and tests on Windows and Linux.

## Install

```bash
brew install kiros33/tap/nexa-link     # macOS, Linux: the command-line program (no service)
sudo apt install nexa-link             # Debian, Ubuntu: installs the system service (add the repository below first)
```

```powershell
winget install SosomLab.NexaLink       # Windows: the command-line program (no service)
choco install nexa-link                # Windows: the command-line program (no service)
```

The winget and Chocolatey packages go through those repositories' review before the commands work. For apt, add the SosomLab repository once:

```bash
sudo curl -fsSLo /usr/share/keyrings/sosomlab-archive-keyring.gpg https://pkg.sosomlab.com/sosomlab-archive-keyring.gpg
sudo curl -fsSLo /etc/apt/sources.list.d/sosomlab.sources https://pkg.sosomlab.com/apt/sosomlab.sources
sudo apt update
```

For dnf (Fedora, RHEL family), add the repository once, then install:

```bash
sudo curl -fsSLo /etc/yum.repos.d/sosomlab.repo https://pkg.sosomlab.com/rpm/sosomlab.repo
sudo dnf install nexa-link             # installs the system service, like the apt package
```

Installers that register the system service on Windows and macOS, and portable bundles for all three, are on the [releases page](https://github.com/SosomLab/nexa-link/releases). Nothing is code-signed yet.

## Build

Requires a Rust toolchain via `rustup`; the channel and components are pinned in [rust-toolchain.toml](rust-toolchain.toml) (stable, minimum Rust 1.91).

```bash
cargo build --release -p nexa-link
./target/release/nexa-link --version
```

Run `nexa-link` with no arguments to print the usage. A binary built this way has the build machine's paths (including your account name) inside it; to make one you will hand to someone else, use `bash scripts/release-build.sh` or the packaging scripts below, which strip them.

### Packages

Packages are on the [releases page](https://github.com/SosomLab/nexa-link/releases), with a `SHA256SUMS` file to check the download against (`shasum -a 256 <file>`, `sha256sum <file>`, or `certutil -hashfile <file> SHA256`). They are **not code-signed yet**: Windows SmartScreen may stop a downloaded file (*More info* → *Run anyway*), and macOS refuses to open an unsigned package by double-click (use the `installer` command below). Each package also carries `THIRD-PARTY.txt`, the license notices of the open-source crates it is built with. The same packages can be built from this repository:

| OS | Build | Install | Remove |
| --- | --- | --- | --- |
| Linux (Debian/Ubuntu) | `bash packaging/linux/build-deb.sh` | `sudo dpkg -i nexa-link_<version>_<arch>.deb` | `sudo dpkg --purge nexa-link` (`--remove` keeps the device identity) |
| macOS | `bash packaging/macos/build-pkg.sh` | `sudo installer -pkg nexa-link-<version>-macos-<arch>.pkg -target /` | `sudo /opt/nexa-link/uninstall.sh [--purge]` |
| Windows | `bash packaging/windows/build-zip.sh` (Git Bash) | unzip, then run `install.cmd` as administrator | `"%ProgramFiles%\Nexa Link\uninstall.cmd" [/purge]` as administrator |

Installing a package registers and starts the system service (see `autostart --system` below), so the PC can be reached before anyone logs in. Nobody can connect until you allow a device: `sudo nexa-link --system allow <peer-id> <service>`. The packages are not code-signed: macOS and Windows show a warning for them. On macOS run such administrator commands by full path, `sudo /opt/nexa-link/bin/nexa-link --system …`: the `nexa-link` on your PATH is a link in `/usr/local/bin`, a folder an ordinary user may own.

### Portable use (no install, no service)

A system service is for a PC you own and want to reach. To connect *from* a borrowed or public PC to your own, nothing needs installing: the program is a single file.

| OS | Build | Bundle |
| --- | --- | --- |
| macOS, Linux | `bash packaging/portable/build-portable.sh` | `nexa-link-<version>-<os>-<arch>-portable.tar.gz` |
| Windows | same script (Git Bash) | `nexa-link-<version>-windows-<arch>-portable.zip` |

Unpack it anywhere (a USB stick works) and run `./nexa-link` from that folder. The bundle has a folder named `nexa-link-data` beside the program. **While that folder exists it is the settings folder**: the identity key, the allow list and `settings.conf` travel with the program, and nothing is written to the user's settings folder of the PC you are using. The program says so on each run (`using the portable folder …`; `proxy` stays quiet). Any copy of the program behaves this way if you create that folder next to it; `--home` and `NLINK_HOME` still win, and `--system` ignores it.

1. **Before you leave home**, run the bundle once (`./nexa-link id`) and allow that ID on your home PC, for one service and ideally for a limited time: `nexa-link allow <id> rdp --for 8h` (if the home PC runs the installed system service, as administrator: `nexa-link --system allow …`; see above for the full path on macOS). A new identity cannot be allowed from the outside, so try one connection before you go.
2. Make sure the bundle can find the home PC: `net.relay=…` in `nexa-link-data/settings.conf`, or the address for `--addr`.
3. On the borrowed PC: `./nexa-link connect <home-pc-id> rdp`. Run it from the stick instead of copying the folder to that PC.
4. Afterwards (and certainly if the stick is lost), on the home PC: `nexa-link revoke <id>` (`--system revoke` for the service).

Whoever holds `nexa-link-data/identity.key` can connect as that device. A public PC cannot be trusted: it can record keystrokes and the screen, and copy the key while the stick is plugged in. "Nothing is written" covers Nexa Link's own settings only: the remote desktop or ssh program may keep its own history, so do not save passwords there. The bundle is not code-signed; on macOS a downloaded copy may need `xattr -d com.apple.quarantine ./nexa-link` once. Not yet verified: a real USB stick on each OS (FAT/exFAT mounts that show files as readable by everyone are refused on Linux), and a browser download on macOS.

### Window (preview)

`nexa-link-ui` is a small window for an agent that is already running (`nexa-link expose`, or the installed service). It talks to the agent through the same local control channel as `nexa-link status`, and can do nothing the command line cannot.

```bash
cd crates/nlink-ui
cargo build --release          # needs the sibling repository ../nexa-ui next to this one
../../target/ui/release/nexa-link-ui [--home <dir> | --system]
```

- Shows whether the agent is running, its ID, relays, open sessions and the allow list, refreshed every 2 seconds. The mouse wheel scrolls.
- **Start** (shown while the agent is not running) runs `nexa-link expose` for that folder: the program beside the window program, or the one on `PATH`. It does not start the installed service (`--system`). It starts `expose` with the settings file only: options the agent was started with on the command line before (`--relay`, `--bind`, `--allow`) are not carried over, so keep what you need in `settings.conf`. If the agent ends right away because `settings.conf` has a bad value, the window shows that line; for other causes it tells you to run `nexa-link expose` in a terminal.
- **Stop** ends the agent; **Revoke** beside an allow-list line takes back the services of that line (that device's open sessions for those services are cut, as with `nexa-link revoke`). Stop and Revoke act on the second press: the first press turns it red with a gauge that fills up in 3 seconds (`ui.confirm_ms`), and pressing it again within that time does it. Pressing anywhere else, `Esc`, or letting the gauge fill up takes it back. The result appears as the first line.
- The **Allowed devices** section ends with a line that adds a device: type or paste a device ID (a name given with `nexa-link alias` or the start of a known ID also works), tick the services (`rdp`, `vnc`, `ssh`) and press **Add** or `Enter`. That runs `nexa-link allow <device> <services>`; the result appears beside the button. The second field is optional: a name typed there is given to the device after it is allowed (`nexa-link alias <name> <device>`, same rules for names), and the list then shows the device by that name. If the name was on another device it moves to this one, and the message names the device it was on; if only the name fails, the device stays allowed and the message says why. `Tab` moves between the two fields. The line is there only while the agent is running and the list could be read - when the agent is off, use `nexa-link allow` on the command line. Adding a device that was allowed with a time limit (`--for`) removes the limit and allows it for good, as `nexa-link allow` does. Other services (`tcp:<port>`, `udp:<port>`) and a time limit (`--for`) are given on the command line.
- A device is shown by the name you gave it on this PC (`nexa-link alias`), or by the first 8 characters of its ID (such as `nlab3cde`) if it has none. Each line that shows a device has two copy buttons: **alias** copies what the line shows, **full** copies the whole ID. After a copy the button shows a check mark for a moment and a short notice appears. On the line of this device's own ID, use **full** to give the ID to someone: the short form is only understood by a PC that already knows this device. The other buttons always send the whole ID to the agent, whatever the line shows. Copying uses a tool of the OS (`pbcopy` on macOS, `clip.exe` on Windows, `wl-copy`, `xclip` or `xsel` on Linux, where one of them must be installed) and takes plain ASCII text only, which IDs and names always are.
- **Connect** beside a service under *Connect to a device* asks the agent to bring that device's service (rdp or vnc; ssh has no default local port, so use `nexa-link link <peer-id> ssh --port <port>` or `proxy`) to a local port and keep it connected, as `nexa-link link` does; the devices listed are those on the allow list. The line then moves to *Outgoing connections* with its local address (`127.0.0.1:<port>`), its state and the command that opens that address on this OS, and **Disconnect** (second press, like Stop) removes it as `nexa-link unlink` does. Where this OS has a program for it (Remote Desktop on Windows; the Windows App for rdp and Screen Sharing for vnc on macOS), **Open** on the command's line starts it on that address, as `nexa-link open` does; for other pairs (ssh, Linux, vnc on Windows) point your remote program at the address yourself. Other devices, services and ports need the command line.
- **Settings** at the top right opens a separate settings window: a search box and a tree of categories on the left (*General* › Appearance, Language · *Behavior* › Confirmation, Copy & notices, Scrolling & menus · *Startup* · *Network*; picking a top line shows everything under it), and one card per setting on the right, with its default at the right end of the control row. There is no Apply button. The settings of the window itself are saved as you choose, in `ui.conf` in the settings folder (with `--system`, in your own settings folder); a card whose value is not the default has a **Reset** button that puts the default back. For language and theme the first choice is *System*, with what it means now in brackets, such as "System (English)".

  | Key | Values | Default | What it does |
  | --- | --- | --- | --- |
  | `ui.lang` | `system`, `en`, `ko` | `system` | Language of the window: English or Korean |
  | `ui.theme` | `system`, `light`, `dark` | `system` | Light or dark. `system` follows the OS while the window is shown: on Windows it reads the app theme from the registry (again every 2 seconds), on macOS the window is told, on Linux it asks `gsettings` (GNOME `color-scheme`; `default` counts as light) when the desktop does not tell the window and watches the dconf folder for changes. If nobody can tell, it is dark |
  | `ui.dock_icon` | `on`, `off` | `on` | macOS only: `off` hides the app from the Dock and Cmd+Tab, but only while its menu bar icon is there |
  | `ui.close_to_tray` | `on`, `off` | `on` | Closing the window hides it to the tray while the tray icon is there; `off` makes closing quit the window (the agent keeps running) |
  | `ui.transparency` | 0-90 (%) | 5 | How see-through the window is while it has focus (0 = opaque); the settings window always uses this one |
  | `ui.transparency_blur` | 0-90 (%) | 10 | The same for the main window while another program has focus |
  | `ui.dialog_keeps_active` | `on`, `off` | `on` | On: while the settings window has focus the main window keeps the focused transparency |
  | `ui.blur_grace_ms` | 0-2000 (ms) | 150 | How long the main window waits after losing focus before it takes the unfocused transparency |
  | `ui.scrollbars` | `auto`, `always` | `auto` | `auto` = the scrollbar of the settings window shows while you scroll (thin; thicker under the pointer, where it can be dragged) and hides afterwards. `always` keeps it visible |
  | `ui.scrollbar_hide_ms` | 500-10000 (ms) | 2000 | How long the scrollbar stays after the last scroll before it hides |
  | `ui.menus_close_on_blur` | `on`, `off` | `on` | On: an open drop-down list closes when the settings window loses focus |
  | `ui.settings_nav_width` | 140-600 (px) | 190 | Width of the category list on the left of the settings window. Dragging the line between the two sides changes it (saved when you let go) |
  | `ui.settings_advanced` | on / off | off | The **Advanced** switch of the settings window (it writes this itself; there is no card for it) |
  | `ui.confirm_ms` | 1000-30000 | 3000 | How long Stop, Revoke and Disconnect wait for the second press (ms) |
  | `ui.copy_feedback_ms` | 300-10000 | 2000 | How long a copy button shows its check mark (ms) |
  | `ui.flash_hold_ms` | 0-30000 | 2000 | How long a notice such as "Copied" stays before it fades (ms; 0 = it starts to fade at once) |
  | `ui.flash_ms` | 200-30000 | 3000 | How long that notice takes to fade out (ms) |
  | `ui.flash_shape` | `rect`, `rounded`, `none` | `rounded` | Background box of that notice: rectangle, rounded corners, or none (text only) |

  Transparency works on Windows, macOS and Linux with X11; it has no effect on Wayland. The same settings can be changed without a window with `nexa-link-ui --set ui.confirm_ms=5000`, or by editing the file and opening the window again (a value it cannot use is shown as the first line and the default is used; saving any choice in Settings then removes such lines). `--dump` and `--press` always print English, and text that comes from the agent or the OS (error details, service names) is shown as it is.
- The bar at the bottom of the settings window has two switches and four buttons. **Advanced** shows the settings that are rarely needed (the timing of notices and focus, the scrollbar delay, the width of the category list); while it is off, a line above the cards says how many are hidden. **Changed** shows, from every category, the settings whose value differed from the default when you turned it on. **Export…** and **Import…** write the window's settings to a JSON file and read them back, for example to carry them to another PC: both open a file chooser inside the settings window (Esc or Cancel goes back; saving over an existing file asks for a second press). **Edit JSON…** writes all of them to `ui.json` beside `ui.conf` and opens it with the program your OS uses for `.json` files; while the settings window stays open, saving that file applies the lines you changed in it — what you changed in the window meanwhile is kept (the settings themselves stay in `ui.conf`). Each press writes `ui.json` anew: an existing `ui.json` is overwritten without asking, so keep your own copy under another name. **Close** closes the window. The result of each is shown on the line above the bar. An exported file holds the settings of the table above except the two that describe this window (the width of the category list and the Advanced switch); it never holds anything of the tunnel (`settings.conf`, the relay token, login items). Import takes only settings it knows with values it accepts, saves only those that differ, and reports how many it skipped and which. The same without a window: `nexa-link-ui --export <file>` (`-` prints it) and `nexa-link-ui --import <file>`. Export refuses the window's own `ui.conf` and a `ui.conf` it cannot read; any other existing file is overwritten and a link is followed, like the shell's `>`. The file chooser only picks: it cannot rename, move to the trash or delete anything (no key and no menu entry does). When exporting it can make a new folder to save into. The copy button of a card copies its key; pressed with Shift, or with Cmd (macOS) or Ctrl, it copies every setting now shown as text, two lines for each (`# Category > Name` and `key=value`, the names in English because the clipboard takes plain ASCII only).
- *Startup* in the settings has two switches for when you log in, **Open this window** and **Start the agent**: the window then starts with only its tray icon (`nexa-link-ui --hidden`), and the agent switch does what `nexa-link autostart --enable` does (on Windows the window program starts the agent, `nexa-link-ui --start-agent`, so that no console window stays open; if you run that command yourself on Windows, do not read its output through a pipe: the agent it starts keeps the pipe open, so the reader waits until the agent ends). Both take effect from the next login, are per user, and are refused for a development build; a window that watches the installed service (`--system`) has only the window switch. Neither has been tried through a real login yet. The **System service** card only shows whether the service is registered and the command that changes it.
- *Network* in the settings has one card, **Relay server**: the SosomLab public relay (`nlink.sosomlab.com`), **None**, or an address you enter (`https://` is added if you leave it out). This is a setting of the tunnel, not of the window: the window runs `nexa-link config --set` and does not edit `settings.conf` itself. The public relay sets `net.relay=` (empty) and then `net.public_relay=on`; None sets `net.public_relay=off` and then `net.relay=`; your own address sets only `net.relay=<address>`. After a change the card says what follows (for the public relay, what it sees and that the other PC must turn it on too; that a running agent must be stopped and started again), and it shows which relay the running agent uses. A relay that asks for a token needs `net.relay_token` written in `settings.conf` by hand; the window neither shows nor sets it. The choice is locked when the setting cannot be read, for example when `settings.conf` has a bad line.
- `--dump` prints the same lines as text and exits without opening a window.
- On Windows and macOS it adds a tray icon (a round icon with a white N whose diagonal joins two nodes: green = running, darker green with lit nodes = a session is open, grey = not running, amber = the state is unknown or a UDP session is held). With the icon, closing the window only hides it (unless `ui.close_to_tray` is `off`, which makes closing quit); open it again from the icon, and use the icon's menu to open the settings window or to quit the window program (the agent keeps running). The first line of that menu is the version of the window program. `--no-tray` turns the icon off, and closing then quits. Linux has no tray icon yet. Only one window opens per settings folder: starting it again while one is open (or hidden behind its tray icon) does nothing but say so (on Windows, which has no console for it, the line is left in `nexa-link-ui-error.txt` in the settings folder).
- The icon of the window follows the agent's state with the same picture and colours as the tray icon: the title bar and taskbar on Windows, the Dock on macOS, the window icon on Linux with X11 (on Wayland it does not change). A development build has "(Debug)" in its title.

It is not in the packages or the portable bundle yet. Adding a device still needs the command line (`nexa-link allow …`). So far it has been checked by tests that draw into an off-screen buffer and drive a real agent, and on CI runners for the three OSes the window opens and draws both the "not running" screen and a running agent with its allow list and buttons (checked from screenshots); the tray icon has been seen to come up on the Windows and macOS runners. The only build anyone has clicked through by hand is a development build on macOS. On Windows and Linux, copying, transparency and the changing icon have not been checked on a real PC yet.

## Quick start

Two PCs: **A** has the service (for example an SSH server), **B** connects to it.

1. On both PCs, print the device ID. The first run creates an identity key in the settings folder.

   ```bash
   nexa-link id
   ```

2. On A, allow B's ID for the services you want to share, then start serving:

   ```bash
   nexa-link allow <peer-id-of-B> ssh,rdp
   nexa-link expose
   ```

   `expose` prints `id …`, one `listen <ip:port>` line per local address (plus an `external <ip:port>` line for each address set in `net.external_addr`), and `ready`. Leave it running. You can also allow a peer for this run only with `expose --allow <peer-id>=<service>[,<service>...]` (the allow file is not changed).

3. On B, connect. For RDP and Screen Sharing, `connect` opens a local port and prints a hint for the client to use:

   ```bash
   nexa-link connect <peer-id-of-A> rdp --addr 192.0.2.10:<port>
   # forward 127.0.0.1:13389 rdp …
   # hint: mstsc /v:127.0.0.1:13389   (on Windows; macOS and Linux get their own hint)
   ```

   `--addr` is one of the `listen` addresses A printed (repeatable). Instead of `--addr`, both sides can pass the same `--relay https://relay.example` to find each other through a rendezvous relay.

4. For SSH, no local port is needed. Use `proxy` as a `ProxyCommand`, or let `ssh-config` print a block for `~/.ssh/config` (it does not edit the file):

   ```bash
   ssh -o ProxyCommand='nexa-link proxy <peer-id-of-A> ssh --addr 192.0.2.10:<port>' user@a
   nexa-link ssh-config <peer-id-of-A> --name office --addr 192.0.2.10:<port>
   # Host office
   #     ProxyCommand … proxy <peer-id-of-A> ssh --addr 192.0.2.10:<port>
   #     HostKeyAlias nexa-link-<peer-id-of-A>
   ssh office
   ```

   Use `tcp:<port>` instead of `ssh` when A's SSH server listens on another port. PowerShell remoting over SSH (`Enter-PSSession -HostName <alias>`) is meant to use the same alias; it has not been tried yet.

### Services

| Service | On the PC that exposes it | Default local port on the connecting PC | Notes |
| --- | --- | --- | --- |
| `rdp` | TCP and UDP 3389 | 13389 | Avoids 3389. Windows Home cannot be an RDP server. |
| `vnc` | TCP and UDP 5900 | 15900 | Screen Sharing / VNC. Avoids 5900. |
| `ssh` | TCP 22 | none (use `proxy`) | |
| `tcp:<port>` | TCP `<port>` | none (pass `--port`) | Any TCP service. |
| `udp:<port>` | UDP `<port>` | none (pass `--port`) | Any UDP service. |

If a default local port is busy, `connect` moves to the next free one and says so (`local.port_tries`). A port given with `--port` is never moved.

### Commands

| Command | What it does |
| --- | --- |
| `id` | Print this PC's device ID. |
| `config` | Print the settings file path and every key with its current value, accepted values and description. |
| `config --set <key>=<value>` | Change one setting in `settings.conf` and leave every other line as it is. Unknown keys and values that would not be accepted are refused and the file is not touched. `net.relay_token` is refused too, so a secret never lands in the shell history: write it into the file yourself. A running `expose` keeps its old settings until it is stopped and started again. A `settings.conf` that is a link (symbolic or hard) is refused: put a regular file there. |
| `allow <peer-id> <service>[,...] [--for <time>]` | Add services for a peer to the allow file. `--for 30m` / `2h` / `7d` makes the permission expire by itself; open sessions are cut then. |
| `revoke <peer-id> [<service>[,...]]` | Remove services, or the whole peer when no service is given. |
| `allowed` | Show the allow file. |
| `alias <name> <peer-id>` · `unalias <name>` · `aliases` | Name a device on this PC, so that every `<peer-id>` in this table can be typed as that name (`nexa-link connect office rdp`). A name has a-z, 0-9 and `-`, starts with a letter, and stays on this PC (`aliases.conf` in the settings folder): what is sent to the other device, stored in the allow list and compared is always the whole device ID. Without a name, the first characters of the ID (6 or more) work for a device this PC already knows (one in the allow list, a link, or a named one); if they fit two devices the command is refused. A device this PC does not know yet needs its whole ID once. When you use a name or a start of an ID, the command prints the device it stands for (`office = nl…`) on standard error (`proxy` does not). `expose --allow` takes whole IDs only. `status`, `allowed`, `link` and `unlink` print the whole ID as before and add the name at the end of the line (`  # office`; a script that reads a link's state should take the fifth word, not the last); the window shows a named device as `office (nl…)`. |
| `expose [--background] [--allow <peer-id>=<service>[,...]]...` | Serve allowed peers. `--background` starts it without a console window, detached from the terminal, and returns once it answers (`started <device-id>`); it keeps running after the terminal is closed. Its output is not shown then: if it ends right away the command says so and exits with 1 (run it without `--background` to see why). Use `status` and `stop` with it. |
| `connect <peer-id> <service> [--port <local-port>] [--addr <ip:port>]...` | Bring a peer's service to a local loopback port. With `rdp`, `--rdp-file <path>` also writes a `.rdp` file that opens that port (address only; a file you edited is never overwritten). |
| `proxy <peer-id> <service> [--addr <ip:port>]...` | Carry a service over stdin/stdout (SSH `ProxyCommand`). |
| `ssh-config <peer-id> [<service>] [--name <alias>] [--addr <ip:port>]...` | Print a `~/.ssh/config` block. |
| `link <peer-id> <service> [--port <local-port>] [--addr <ip:port>]...` | Ask the running `expose` of this home to bring a peer's service to a local loopback port and keep it connected (it reconnects by itself). Unlike `connect` it needs no second program and shares the agent's relay seat, so incoming connections keep working. Links last until `unlink`: they are kept in `links.conf` in the settings folder and come back on the same port when the agent starts again. Prints `link <peer-id> <service> 127.0.0.1:<port> <state>`; `status` shows the state later: `connecting`, `opening`, `direct`, `retrying`, or, once something used the port, `refused` (the peer does not allow this device or service) or `unavailable` (the service is not running there). `stopped` is a saved link the agent could not bring back when it started (its local port was taken); it tries again at the next start. |
| `unlink <peer-id> [<service>]` | Remove a link (all links to that peer when no service is given); its local port closes. |
| `open <peer-id> <service>` | Open a link in this OS's remote program: Remote Desktop (`mstsc`) on Windows; on macOS the Windows App for `rdp` and Screen Sharing for `vnc`. It prints `opened <service> 127.0.0.1:<port> (<state>)`. For other pairs (ssh, Linux, vnc on Windows) it starts nothing and prints what to run by hand. The link must exist (`link` first). On Windows, a script that reads its output through a pipe may wait until the Remote Desktop window is closed. Not tried on a real Windows PC yet; on macOS only the address was checked (it resolves to the Windows App), not a real session. |
| `verify <peer-id>` | Print a safety number for this device and that peer. If both sides read the same number (twelve groups of five digits), the IDs were not swapped on the way. |
| `status` | Ask the running `expose` of this home for its device ID, uptime, program version, relay connection state, open sessions and links |
| `stop` | Ask the running `expose` of this home to shut down cleanly. Prints `stopped` once it is gone, so the same home can be started again right away An `expose` started from the `autostart` definition is restarted only when it fails, not after `stop`. Only one `expose` runs per home; a second one is refused until the first ends. |
| `doctor` | Check this device's side of the network (addresses, relay) and say what is wrong and which setting to try. Exits with 1 when it finds a problem. |
| `relay-id [<peer-id>]` | Print a device ID in the form a relay server's allow list takes (this device when omitted). |
| `autostart` | Print how to start `expose` when you log in on this OS (LaunchAgent, systemd user unit, or `schtasks` line). Installs nothing. |
| `autostart --enable` / `--disable` / `--state` | Make `expose` start when you log in, for your account only, without administrator rights (`--enable`), undo it (`--disable`), or print `on` or `off` (`--state`). If the program is later moved or deleted (a portable folder, for example), the login item still points at the old place and nothing starts: `--state` then also prints a note saying so, and `--enable` from the new place fixes it. It takes effect from the next login; nothing is started or stopped now. It writes a LaunchAgent file (macOS), a systemd user unit with its `default.target.wants` link (Linux), or a value under the `Run` key of your registry (Windows, where it is written with `--background` so that no console window stays open; a window may flash at login, and this has not been watched on a real login yet. A value written by an earlier version keeps the console window until you run `--enable` again). `--home`, `--bind` and `--relay` given with `--enable` are written into it. A development build (under `target/`) is refused. The file it writes sits where the printed definition of `autostart` tells you to put yours: `--enable` replaces a definition you edited there (and says so), `--disable` removes it. `--state` only looks for that file or value; a login item you switched off in the OS settings (Login Items on macOS, Startup apps on Windows) still reads `on`. On Windows the whole command must fit in 260 characters. |
| `autostart --system` | Print a **system service** definition that starts `expose` at boot, before anyone logs in (needed on a PC you reach by RDP): LaunchDaemon, systemd system unit (unprivileged, sandboxed), or a boot-time `schtasks` task with a firewall rule. Installs nothing; an administrator registers it. The service uses the device-wide settings folder, managed with `--system` (for example `sudo nexa-link --system allow <peer-id> rdp`). Each definition is verified by a real installation on a CI runner (Linux, macOS, Windows); start-up after a reboot on a real PC is not verified yet. On Windows it is a Task Scheduler task, not a Windows service: it is not restarted if it fails. |
| `autostart --system --enable` · `--disable` · `--state` | Register and start the **system service** yourself, remove it, or see whether it is registered (`on` / `off`) — the same thing a package does. `--enable` and `--disable` need an administrator (`sudo`, or an elevated Command Prompt); `--state` does not, except on Windows, where an ordinary user may not be able to see the task (it then says so instead of `off`). The service never runs a program that an ordinary user could replace. Linux: writes `/etc/systemd/system/nexa-link.service` (or turns on the packaged unit); the program must be where only root can change it, for example `/usr/local/bin`. macOS: makes the role account `_nexalink`, puts a copy of the program under `/opt/nexa-link/bin`, and registers the LaunchDaemon. Windows: puts a copy of the program under `%ProgramFiles%\Nexa Link`, makes the settings folder administrators-only, then the boot-time task and the firewall rule. Running `--enable` again restarts the service with the new options. `--disable` stops the service and removes the registration; the device-wide settings folder (identity, allow list) is kept, and so are the program copy (macOS, Windows) and the macOS account. |

Common options: `--home <dir>` (settings folder; default `NLINK_HOME`, then a `nexa-link-data` folder beside the program if there is one, then the per-user settings folder), `--system` (use the device-wide settings folder of the system service instead: `/var/lib/nexa-link`, `/Library/Application Support/nexa-link`, or `%ProgramData%\nexa-link`; run as administrator; not together with `--home`), `--bind <ip:port>` (local UDP address of the tunnel endpoint, repeatable), `--relay <url>` (rendezvous relay, repeatable; never carries session data), `-V` / `--version`.

## Protection baseline

These cannot be turned off; there are no settings for them, and tests pin that down.

- **Mutual authentication**: each PC has its own device key, and peers are identified by device ID.
- **End-to-end encryption** between the two agents.
- **Allow list**: a peer reaches only the services it is allowed. Unknown peers and services are refused.
- **Loopback only**: local listeners on the connecting PC bind to `127.0.0.1`, and the exposing PC connects only to services on its own loopback.

The allow list is re-read on every request, so `allow` and `revoke` take effect on a running `expose`. Open sessions are re-checked every `acl.recheck_secs` (default 5 s) and closed when their access is revoked.

## Settings

Settings live in `settings.conf` in the settings folder (macOS `~/Library/Application Support/nexa-link`, Linux `$XDG_CONFIG_HOME/nexa-link` or `~/.config/nexa-link`, Windows `%APPDATA%\nexa-link`), next to `identity.key` and `allow.conf` (and `links.conf` once you use `link`). Run `nexa-link config` for the full list. A few keys:

| Key | Default | Meaning |
| --- | --- | --- |
| `path.policy` | `direct-only` | Session data goes over the direct path only, apart from the UDP exception in [PRIVACY.md](PRIVACY.md). `limited` is reserved and not implemented. |
| `net.relay` | empty | Rendezvous relays used to find peers. Must be `https://` addresses; plain `http://` is accepted only for a relay on this machine (`http://127.0.0.1:…`). |
| `net.public_relay` | `off` | `on` = find peers through the public relay run by SosomLab. It is used only while `net.relay` is empty: relays you name there (or with `--relay`) take its place. The relay sees your device ID and IP address and which device you look for; it cannot read your sessions ([PRIVACY.md](PRIVACY.md)); `net.relay_token` is not sent to it. `nexa-link config` shows the switch as written and says which relay it means. |
| `net.relay_token` | empty | Access token sent to the relays, for a relay that admits only token holders. Needs `https` relays. `config` never prints it. `config --set net.relay=…` (and the window's relay card) removes it when the relay address changes, so that the old relay's token is not sent to the new one; put the new relay's token back with an editor. |
| `net.relay_quic_port` | `7842` | UDP port on which your relays answer address discovery (the question "what does my address look like from outside?"). Change it only if your relay uses another port, or set `0` (do not ask) if the relay has address discovery turned off: with a port that does not answer, `expose` can be found through the relay only about 3 seconds after it starts instead of a fraction of a second (`connect` and `proxy` are not slowed down). With `0` the device no longer learns its public address from the relay, which can make a direct path harder to open behind a NAT. Applies to every relay in `net.relay`. |
| `audit.file` | empty | `expose` appends one line per connection event (UTC time, full device ID, service, result, bytes) to this file. A relative path is inside the home folder. Do not run `expose` by hand as root on the system service's settings folder: the service account controls that folder, and root would write to whatever path it points to. |
| `audit.max_bytes` | `1048576` | At this size the audit file is renamed to `<file>.1` and a new one starts. |
| `mem.reclaim_idle_secs` | `5` | After traffic stops for this many seconds, memory the agent no longer uses is handed back to the OS (`0` = never). |
| `quic.receive_window_bytes` | `4194304` | How many received-but-unread bytes one connection may hold across all its streams (`0` = no limit). Bounds the memory a device that only completed the handshake can pin. |
| `quic.max_streams` | `64` | How many streams the peer may have open at once on one connection (one TCP connection through the tunnel uses one stream). |
| `net.bind` | empty | Local UDP addresses of the tunnel endpoint. |
| `net.external_addr` | empty | Addresses (`ip:port`, comma-separated) this device can be reached at from outside: a public address, or a port you forwarded on your router. They are offered to peers as direct-path candidates together with the addresses the device finds by itself, so no server is needed to learn them. The two devices still have to meet first, through a relay or `--addr`; if you pass the forwarded address to `--addr` yourself, this key is not needed. Use it with a fixed `net.bind` port. The program does not check that the address really reaches this device. |
| `net.initial_mtu` | `1280` | Packet size (UDP payload, bytes) a connection starts with; larger sizes are found automatically. If large transfers are slow on a network that only passes small packets (inside some VPNs, some PPPoE lines), try `1200`. The trade-off: RDP's UDP packets do not fit at first, so RDP may start on TCP only. |
| `acl.recheck_secs` | `5` | How often open sessions are re-checked against the allow list. |
| `quic.max_conns_per_peer` | `16` | How many connections one device may hold at once (each `connect` or `proxy` run is one connection). Further ones are closed at once. |
| `acl.max_unknown_conns` | `4` | How many connections devices that are **not on the allow list** may hold at once, all of them together. Allowed devices are not counted, so strangers cannot crowd them out. `0` = a device that is not allowed is cut off without the "not allowed" reply. |
| `acl.silent_deny` | `off` | `on` = a request that is not allowed gets no refusal reply; the stream is just cut. The peer cannot tell "not allowed" from a network failure. Still logged on this side. |
| `acl.hours` | empty | `expose` accepts connections only inside this daily window, e.g. `09:00-18:00+09:00` (UTC when no offset is given; may wrap past midnight). Open sessions are closed when the window ends. The offset is fixed: it does not follow daylight saving. |
| `connect.reconnect_max_secs` | `30` | Longest wait between reconnect tries when the tunnel drops (0 = exit instead). |
| `connect.redial_on_change` | `off` | `on`: while `connect` or a link waits to reconnect, a network change (a new local address, or the relay connecting again) ends the wait after at least 1 second instead of the full wait. The waits still grow as before, and a live connection is never touched. Off by default until it has been measured on real networks. |
| `udp.direct_guard` | `selected` | `selected` sends UDP while the direct path is selected; `strict` sends only while no relay path is open. |
| `quic.congestion` | `bbr` | Congestion control (`default`, `cubic`, `newreno`, `bbr`). |

## Measurements

Measured on one macOS PC over loopback, plus a simulated network (`scripts/netem.sh`). These are not measurements on real networks; those are still to do.

| What | Result |
| --- | --- |
| Release executable size | about 4 MB (3.99 MB) |
| Resident memory, idle `expose` | about 3.7 MB |
| Resident memory after load | about 11.5 MB |
| Round-trip time added by the tunnel (median) | about 0.17 ms; the same under a 20 Mbps load, about 12 ms while a saturating transfer runs |
| Tunnel throughput (loopback) | about 450 Mbps |
| Bytes through the relay during transfer (relay configured, test relay on the same PC) | 0 to 4.3 KB of probe packets (under 0.05% of the 8 MiB sent; no session data); about 11 to 16 KB to set up a connection, about 30 bytes per 5 s idle |
| Simulated path, 50 ms round trip, 50 Mbps | 35 Mbps; small round trips during a bulk transfer get about 1.5 ms extra (BBR); 7 Mbps at 1% loss |
| Simulated path, 3% loss, 90th percentile of a 10 ms-interval flow | UDP datagrams 52.3 ms vs. TCP stream 104.9 ms |

`scripts/budget.conf` holds the budgets that `scripts/measure.sh` enforces.

## Development

Developer documents are in Korean: [docs/README.md](docs/README.md) (index), [docs/STATUS.md](docs/STATUS.md) (current status), [docs/18-build-and-test.md](docs/18-build-and-test.md) (build and test).

```bash
bash scripts/gate.sh quick   # format, clippy (host, Windows, Linux), tests, smoke
bash scripts/gate.sh full    # adds the relay test, release size and the budget check
bash scripts/measure.sh      # loopback measurements against scripts/budget.conf
bash scripts/netem.sh        # simulated network (default 50 ms round trip, 50 Mbps; --delay-ms, --mbps, --loss-pct)
bash scripts/e2e-ssh.sh      # a real ssh client through the tunnel
```

The gate prints a summary and ends with one verdict line (`★ GATE OK(quick)` or a failure line naming the failed steps).

Crates: `nlink-core` (identity, access list, path policy, service table; no OS or runtime dependencies), `nlink-iroh` (transport adapter on iroh: QUIC, hole punching), `nlink-plat` (OS coupling: home folder, file permissions, control channel, signals, autostart), `nlink-agent` (stream relay, tunnel serving, settings), `nexa-link` (the command-line program).

## Privacy

Nexa Link sends nothing to its developer and uses no server you did not configure. [PRIVACY.md](PRIVACY.md) lists everything it sends over the network, to whom, and how to send less. ([Korean](PRIVACY.ko.md))

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md): free for personal and noncommercial use; commercial use needs a separate license. ([Korean](LICENSE.ko.md))

Copyright (c) 2026 SosomLab.
