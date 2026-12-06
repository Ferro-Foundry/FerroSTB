<div align="center">

<img src="assets/ferrostb.svg" width="96" height="96" alt="FerroSTB Logo" />

# FerroSTB

*Tired of unskippable startup ads, locked home screens, and blocked app installs on your Jio Set-Top Box?
FerroSTB is a free, lightweight native Windows, Linux, and macOS desktop app that unlocks your Jio STB in under 3 minutes—no coding, no Docker, no WebView2, and no complicated setup required. Run one executable on your computer, restart your box, and get a clean, fast Android TV home screen where you can browse and sideload APKs directly from Aurora / Play, Obtainium, and F-Droid.*

**Single-Binary Native Slint & Rust TR-069 Provisioner, Self-Recovering Diagnostics, Aurora/Obtainium APK Store & Visual ADB Toolbox**

<p>
  <img src="https://img.shields.io/github/v/release/eadxmz/FerroSTB?style=flat-square&color=1F6FEB&label=Latest%20Release" alt="Latest Release" />
  <img src="https://img.shields.io/badge/UI-Slint%201.19%20Native-6D50F5?style=flat-square" alt="UI Slint 1.19 Native" />
  <img src="https://img.shields.io/badge/Built%20With-Rust%202021-DEA584?style=flat-square&logo=rust&logoColor=white" alt="Built With Rust" />
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Linux%20%7C%20macOS-2EA043?style=flat-square" alt="Platform Windows Linux and macOS" />
  <img src="https://img.shields.io/badge/Target-Jio%20STB%20%2F%20Android%20TV-8957E5?style=flat-square&logo=android&logoColor=white" alt="Target Jio STB" />
  <img src="https://img.shields.io/github/license/eadxmz/FerroSTB?style=flat-square&color=6E7781&label=License" alt="License" />
</p>

</div>

---

## Screenshots

<div align="center">

### 1. TR-069 Unlocker, Subnet Prescriber & Live 5-Stage Provisioner
<img src="assets/UI.png" alt="FerroSTB Provisioner UI" width="100%" />

<br /><br />

<table>
  <tr>
    <td align="center" width="50%">
      <strong>2. App Store &amp; Local APK Sideloader</strong><br /><br />
      <img src="assets/App-Manager.png" alt="App Store and APK Sideloader" width="100%" />
    </td>
    <td align="center" width="50%">
      <strong>3. Launchers, Boot Ads &amp; Shield</strong><br /><br />
      <img src="assets/Launchers-&-Shields.png" alt="Launchers and Auto-Redownload Shield" width="100%" />
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <strong>4. Tweaks, Private DNS &amp; Remote</strong><br /><br />
      <img src="assets/Tweaks-&-Remote.png" alt="Tweaks, Private DNS and Remote Helper" width="100%" />
    </td>
    <td align="center" width="50%">
      <strong>5. Advanced Mode: ADB Shell</strong><br /><br />
      <img src="assets/Advanced-ADB-Shell.png" alt="Advanced Mode Interactive ADB Shell" width="100%" />
    </td>
  </tr>
</table>

</div>

---

## Overview

**FerroSTB** is a standalone, single-binary Rust desktop suite (`ferrostb.exe` on Windows, `ferrostb` on Linux & macOS) featuring a native **Slint** interface with zero browser or WebView2 dependencies. It unifies the entire network spoofing stack, TR-069 CWMP TLS server, self-recovering diagnostic engine, a 3-source **Aurora / Play, Obtainium & F-Droid APK Store**, a visual post-unlock ADB Toolbox, and an interactive ADB terminal into a single executable with all runtime APKs, TLS chains, and platform ADB binaries embedded directly in memory.

> [!NOTE]
> **Scope & Sovereignty (Reversible Userspace Unlock):**
> FerroSTB performs a **reversible userspace unlock, debloat (`--user 0`), and OTA freeze**—not a bootloader unlock. Your STB keeps its locked bootloader, green Verified Boot, and Jio-signed firmware, and a factory reset restores stock behavior.
>
> * **Supported Hardware:**
>   * **JHS Series (`JHSB200` / `JHSC200` / `JHSD200` — JioOS 2.0):** Uses the bundled eMudhra certificate chain (`forged_chain.pem`), traverses `Device.JioSTB.*`, freezes Iwedia OTA services, and preserves `com.jio.tr069client` so wireless ADB (`:5555`) survives cold reboots.
>   * **JMS Series (`JMSC200A` / `JMSB200A` / `JMSD200A` — JioOS 1.x):** Uses the embedded `RILROOTCA` chain (`acs_chain.pem`), traverses `Device.JSTB.*`, and strips `com.jio.tr069client` cleanly after unlocking ADB.
> * **Optional DNS-Level Hardening (NextDNS / Private DNS):** Even with OTA updaters frozen, `com.jio.tr069client` and `tr069native` retry every 30s in the background. To cut ACS and heartbeat traffic cleanly without breaking Google, YouTube, Netflix, Hotstar, or ADB, block these three domains in NextDNS / Private DNS:
>   * `acs.oss.jio.com`
>   * `jiodeviceheartbeat-v4.jio.com`
>   * `jiodeviceheartbeat-v6.jio.com`
>   * **Important:** **Reboot the STB after adding these blocks** so `com.jio.tr069client` flushes its in-memory `resolvedIpCache`.

### Firmware Compatibility Matrix

| Hardware / Build | JioOS / Kernel | TR-069 Unlock Status | Notes & Safety Warnings |
| :--- | :--- | :--- | :--- |
| **`JHSB200` / `JHSC200` / `JHSD200`** (Pre-Nov 2026 builds, e.g. `11.3.46`) | JioOS 2.0 | **Supported** | Uses eMudhra `forged_chain.pem`; preserves `com.jio.tr069client` for reboot-persistent ADB `:5555`. |
| **`STB-JHSD200-11.4.5`** (Kernel compiled **Nov 4, 2026+**) | JioOS 2.0 (`4.9.269`) | **Currently Patched** | Rejects both eMudhra and RILROOTCA on `:8443` with SSL alert 48 (`unknown ca`). FerroSTB detects this automatically and stops cold-boot retries. |
| **`JMSC200A` / `JMSB200A` / `JMSD200A`** | JioOS 1.x | **Supported** | Uses `RILROOTCA` (`acs_chain.pem`). |

> [!CAUTION]
> **Do Not Flash v1 Images onto v2 Hardware:**
> **Never** flash v1 Amlogic USB Burning Tool / Android 9 ROMs onto v2 JioOS 2.0 boxes (`JHSB200` / `JHSC200` / `JHSD200`)—doing so carries a high hard-brick risk. On patched `11.4.5+` v2 boxes, stock recovery also enforces rollback/timestamp checks on older signed FOTA zips unless the TR-069 downgrade flag is enabled first.

> [!TIP]
> **Self-Recovery & Troubleshooting:**
> * **Wrong Hardware Family Selected?** FerroSTB automatically detects TLS certificate rejections on CWMP ports and hot-swaps between **JHS** (`forged_chain.pem`) and **JMS** (`acs_chain.pem`) in real time.
> * **Accidentally removed a system component?** Open **Installed Apps $\rightarrow$ Unbound / Restore** and click **Restore** next to any unbound or disabled firmware package to re-bind it without resetting the box.
> * **Provisioning stalled?** Check the **Prescribed STB Static IP Settings** card, IPv6 leak alert banner, and 45-second stall watchdog in the **Provisioner** view for pinpointed recovery steps.

> [!IMPORTANT]
> **On-Device APK Installer Restriction:**
> Jio firmware disables the stock Android package installer UI on the Set-Top Box, preventing direct APK installation from on-device file managers. Use **App Store & Sideload** (to search & 1-click install from Aurora/Play, Obtainium, or F-Droid) or **Installed Apps $\rightarrow$ Browse .apk File...** inside FerroSTB to install `.apk` files over wireless ADB.

---

## Release Bundles

Pre-compiled single-binary releases are published automatically to the **[Releases](https://github.com/eadxmz/FerroSTB/releases)** page on every update (replace `<tag>` with the latest release tag, e.g. `v1.3.2`):

| Release Archive | Target OS | Included Binary |
| :--- | :--- | :--- |
| **`FerroSTB-Windows-<tag>.zip`** | Windows 10 / 11 (`x86_64-pc-windows-msvc`) | `ferrostb.exe` |
| **`FerroSTB-Linux-<tag>.zip`** / **`.tar.gz`** | Linux (`x86_64-unknown-linux-gnu`) | `ferrostb` |
| **`FerroSTB-macOS-<tag>.zip`** / **`.tar.gz`** | macOS Universal (`arm64` Apple Silicon + `x86_64` Intel) | `ferrostb` |
| **`SHA256SUMS.txt`** | Windows, Linux & macOS | SHA-256 checksums for verifying all release archives |

---

## Core Provisioning & Self-Recovery Capabilities (`Provisioner` Tab)

* **Exact Subnet Static IP Prescriber:** Calculates your exact subnet gateway (`.1`), suggested non-colliding STB IP (or live detected STB IP), prefix `24`, `DNS 1`, and `DNS 2 = 0.0.0.0` with a one-click **Copy Values** button.
* **VPN-Safe Physical LAN IPv4 Detection:** Automatically excludes Cloudflare WARP (`172.16.0.2` / `100.64.0.0/10`), Tailscale, WireGuard, OpenVPN, WSL, Docker, and Hyper-V virtual interfaces, ranking your physical Ethernet/Wi-Fi adapter first with an interactive NIC selector dropdown.
* **Self-Recovering TLS, NTP & Stall Watchdog:**
  * Hot-swaps between **JHS** (eMudhra `forged_chain.pem`) and **JMS** (`RILROOTCA` `acs_chain.pem`) automatically if a user selects the wrong hardware series.
  * Evicts conflicting host time daemons (`w32time`, `systemd-timesyncd`, `timed`) and retries UDP `:123` if occupied.
  * Detects IPv6 (`AAAA`) DNS leaks from the STB in real time and alerts you if router IPv6 RA is bypassing IPv4 DNS.
  * Tracks true TR-069 `:Inform` reception (preventing false triggers from `api.jio.com/common/v1/network/check`) and runs a 45-second stall diagnostic if the box stops short of CWMP.
* **Wireless ADB Unlock:** Enables network ADB on TCP port `5555` with extended debug validity through `2037`.
* **tvOS Launcher & Shevery Provisioning:** Sideloads **tvOS Launcher** (`com.techgenius.tvoslauncher`) and **Shevery** (`com.shevery`), automatically granting `WRITE_SECURE_SETTINGS`, `PACKAGE_USAGE_STATS`, Notification Listener, Accessibility, Device Admin, and battery optimization whitelists.
* **Permanent Home Button Lock & Bloat Shield:** Neutralizes stock Jio/Iwedia launchers, startup boot ads, screensaver promos, and silent background app auto-redownloaders/OTA updaters.

---

## Integrated Visual ADB Toolbox & Shell

Once your STB is unlocked, use the built-in Toolbox tabs (with a prominent **Connect to STB** banner and auto-reconnect recovery across every view) for ongoing device management:

| View / Tab | Included Tools & Capabilities |
| :--- | :--- |
| **App Store & Sideload** | **3-Source APK Search & 1-Click Sideloader** with real app icons: browse curated Android TV essentials (**SmartTube**, **Aurora Store**, **Obtainium**, **Projectivy Launcher**, **Nova Video Player**, **LocalSend**, **NewPipe**, **Kodi**, **F-Droid**), search commercial & open-source apps across **Aurora / Play**, **Obtainium (GitHub Releases)**, and **F-Droid**, or paste any `owner/repo` GitHub link. Automatically selects the `.apk` matching your STB's ARM ABI (`ro.product.cpu.abilist`) and installs via `adb install -r -d -g`, or saves the `.apk` to `Downloads`. |
| **Installed Apps** | **Local APK Sideloader** (`Browse .apk File...` or paste local path), live search filter across **All Removable**, **Sideloaded (`-3`)**, **Unbound / Restore**, and **Known Bloat & Ads**, one-click **Safe-Mode Uninstall** (protects core Android OS, SSO, and Bluetooth remote services), **System Package Restore** (`cmd package install-existing`), and **APK Backup** to `apk_backups/` |
| **Launchers & Shield** | **Dynamic Launcher Switcher** (scans installed `CATEGORY_HOME` activities or sets any custom `package/.Activity`), **tvOS Launcher Supercharger**, **Kill Jio Launchers** (Home button lock), **Boot Ad & Promo Remover**, and **Auto-Redownload Blocker** (blocks ETV, FOTA, and custom app keywords) |
| **Tweaks & Remote** | **Performance & RAM Booster** (`0.5x` Fast, `0.0x` Instant, `1.0x` Stock animation scales + cache trim), **System-Wide Private DNS (DoT)** (`dns.adguard-dns.com`, `one.one.one.one`, `dns.google`, or Off), **Remote Helper** (open hidden Android Settings / Developer Options, Home/Back keys, send text to TV), **Live TV Screenshot Viewer**, and **Power Menu** (Normal Reboot, Restart ADB `:5555`, Recovery, Bootloader) |
| **ADB Terminal (`Advanced Mode`)** | Toggleable interactive ADB shell in the sidebar with one-click preset command chips (`devices`, `getprop`, `pm list packages -3`, `wm size`, etc.) that automatically target your connected STB |

---

## System Architecture

| Component | Port / Protocol | Implementation Details |
| :--- | :--- | :--- |
| **Native Slint UI (`ui/app.slint`, `src/main.rs`)** | Native Window (`winit` + `femtovg`) | Hardware-accelerated obsidian desktop GUI with embedded SVG branding (`assets/ferrostb.svg`), async app icons, native file dialogs (`rfd`), and Tokio async workers |
| **Multi-Store APK Bridge (`src/store.rs`)** | `HTTPS` (`rustls`) | Concurrent search across Aurora/Play Catalog, Obtainium (GitHub Releases), and F-Droid with ARM CPU ABI asset scoring and direct wireless ADB sideloading |
| **Asset Embedder (`src/assets.rs`)** | Compile-Time | Embeds platform ADB binaries from `vendor/`, `tls/forged_chain.pem`, `tls/acs_chain.pem`, `tvOS-Launcher.apk`, and `shevery-release.apk` |
| **VPN-Safe NIC & Firewall (`src/provisioner.rs`)** | OS Native | Filters out VPN/virtual adapters, evicts conflicting `:53`/`:123` daemons on Windows/Linux/macOS, runs a 45s stall watchdog, and cleans up rules on exit |
| **Selective DNS Spoofer (`src/dns.rs`)** | `UDP :53` | Redirects `acs.oss.jio.com`, NTP, and connectivity checks to the selected Host LAN IP, detects IPv6 (`AAAA`) leaks, and returns `NXDOMAIN` to unrelated traffic |
| **NTP Time Daemon (`src/ntp.rs`)** | `UDP :123` | Syncs the STB cold-boot clock (`1970`) to current UTC so TLS certificate chains and debug validity checks succeed |
| **Captive Portal Spoofer (`src/captive.rs`)** | `TCP :80` | Returns `HTTP/1.1 204 No Content` while upstream WAN/fiber is disconnected so Android TV keeps Wi-Fi active |
| **Self-Healing CWMP Server (`src/cwmp.rs`)** | `TCP :443, :7443, :8443, :9443` | OpenSSL (`@SECLEVEL=0` + auto-swapping JHS eMudhra / JMS RILROOTCA) server with `/common/v1/network/check` spoofing, shallow tree discovery, and atomic 1-parameter RPCs |
| **Parallel ADB Provisioner (`src/adb.rs`)** | `TCP :5555` | Polls port `5555` concurrently with CWMP, auto-reconnects stale sockets, deploys APKs, locks default Home, and purges bloatware |

---

## Prerequisites

1. **A Windows 10/11, Linux (`x86_64`), or macOS (Apple Silicon / Intel) computer** connected to the same router as your Jio STB.
2. **Release Archive** from the **[Releases](https://github.com/eadxmz/FerroSTB/releases)** page (`FerroSTB-Windows-<tag>.zip`, `FerroSTB-Linux-<tag>.tar.gz`, or `FerroSTB-macOS-<tag>.tar.gz`).
3. **Any empty USB flash drive** (used briefly in Step 3 to open the hidden stock Android Settings menu on the STB).

---

## Step-by-Step Setup Guide

### Step 1: Network Pairing

1. Connect both your computer and your Jio STB to the **same primary home router**.
2. Do not use **Guest Wi-Fi**, as client isolation blocks LAN communication between devices.

---

### Step 2: Launch FerroSTB & Note Your Prescribed Static IP Settings

* **On Windows:**
  1. Extract `FerroSTB-Windows-<tag>.zip`.
  2. Right-click **`ferrostb.exe`** and select **Run as administrator**.

* **On Linux:**
  ```bash
  tar -xzf FerroSTB-Linux-<tag>.tar.gz && cd FerroSTB-Linux
  sudo ./ferrostb
  ```

* **On macOS (Apple Silicon & Intel):**
  ```bash
  tar -xzf FerroSTB-macOS-<tag>.tar.gz && cd FerroSTB-macOS
  xattr -d com.apple.quarantine ./ferrostb
  sudo ./ferrostb
  ```

FerroSTB automatically ignores VPN interfaces (such as Cloudflare WARP or Tailscale) and displays your **Host LAN IP** along with the **Prescribed STB Static IP Settings** card calculated for your subnet.

---

### Step 3: Configure STB Static DNS via USB Storage Breakout

1. Insert any **empty USB flash drive** into the Jio STB USB port.
2. On the STB, open **My Music** $\rightarrow$ **Settings** $\rightarrow$ **Eject USB**.
3. Select **Internal Storage** $\rightarrow$ **Apps** $\rightarrow$ **Settings** (gear icon) $\rightarrow$ **Open**.
4. Go to **Network & Internet** $\rightarrow$ select your connected Wi-Fi network $\rightarrow$ open **IP Settings** (or **Advanced IP Settings**).
5. Note the STB's current **IP Address** (e.g., `192.168.31.181`) and **Gateway** (e.g., `192.168.31.1`) before changing modes.
6. Switch **IP Settings** from **DHCP** to **Static** using the values shown in FerroSTB's **Prescribed STB Static IP Settings** box:
   * **IP Address:** Enter the STB's existing LAN IP (overwrite any gray placeholder such as `192.168.1.128`).
   * **Gateway:** Enter your router's gateway IP (e.g., `192.168.31.1`).
   * **Network prefix length:** `24`
   * **DNS 1:** Enter your **Host LAN IP** shown in FerroSTB (e.g., `192.168.31.52`).
   * **DNS 2:** Enter `0.0.0.0` (or the same **Host LAN IP**) so DNS queries cannot leak upstream.
7. Save the configuration and verify the STB reconnects to Wi-Fi.

> [!WARNING]
> If Android clears the IP or Gateway fields and displays placeholder text (`192.168.1.128`) after switching to Static, enter your real subnet IP and Gateway manually so the STB stays on your router's subnet.

> [!TIP]
> **Fallback if `Open` Button Is Missing in `Settings` (`JHSB200v5` / Locked `All apps` Menu):**
> On some revisions (`JHSB200v5`), only `DroidSettings` has an **Open** button while the main `Settings` entry shows Force Stop / Clear Data / Permissions only. Try these workarounds in order:
> 1. Scroll to the bottom of **All apps** $\rightarrow$ **Show system apps** and check for a second `Settings` package (`com.android.tv.settings` vs. `com.android.settings`).
> 2. Press **Back** once or twice from **All apps** to attempt dropping into the Android Settings sidebar (**Network & Internet**).
> 3. **Most Reliable:** Skip the USB breakout completely—in your **router's LAN / DHCP settings**, set **Primary DNS = Host PC LAN IP** (and **Secondary DNS = `0.0.0.0`** or blank), save, then cold-boot the STB.

---

### Step 4: Isolate WAN / Fiber Connection

1. Unplug the **incoming fiber-optic or WAN Ethernet cable** from the back of your router.
2. Keep the router **powered ON** so local Wi-Fi traffic between your PC and the STB continues uninterrupted without reaching external ACS servers.

---

### Step 5: Start Provisioning & Cold-Reboot the STB

1. In FerroSTB's **Provisioner** tab, select your hardware family (**JHS Series** for `JHSB200`/`JHSC200`/`JHSD200` or **JMS Series** for `JMSC200A`/`JMSB200A`/`JMSD200A`).
2. Click **Start Unlocking** and wait for the pipeline to show **Step 1: Servers Live**.
3. Perform a **cold power cycle** on the Jio STB:
   * Unplug the 12V DC power barrel connector from the back of the STB.
   * Wait **5 full seconds** and plug it back in.
4. Watch the 5-stage pipeline progress through **DNS & NTP**, **CWMP Inform**, and **ADB :5555**.

---

### Step 6: Approve USB Debugging on TV

When the **"Allow USB Debugging?"** prompt appears on your TV screen:
1. Check **Always allow from this computer**.
2. Select **OK / Allow** using your remote.

FerroSTB will complete the installation of **tvOS Launcher** and **Shevery**, disable stock Jio launchers and boot ads, block silent app re-downloads, and launch **tvOS Launcher**.

---

### Step 7: Restore Internet & Install Apps from the Store

1. Reconnect the **fiber-optic / WAN cable** to your router.
2. On the Jio STB, change Wi-Fi **IP Settings** back from **Static** to **DHCP**.
3. Open **App Store & Sideload** inside FerroSTB to search and 1-click sideload **SmartTube**, **Aurora Store**, **Obtainium**, **Projectivy Launcher**, **Kodi**, or any APK directly onto your STB.

---

## Building from Source

On **Linux (Ubuntu / Debian)**, install the Slint and native file dialog development headers and place the Linux `adb` binary at `./vendor/adb_linux`:

```bash
sudo apt-get update && sudo apt-get install -y \
  pkg-config libdbus-1-dev libfontconfig1-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libxkbcommon-x11-dev
```

Compile the release binary with Cargo:

```bash
cargo build --release
```

The single unified executable is generated at `target/release/ferrostb` (or `target\release\ferrostb.exe` on Windows).

---

## Disclaimer

This software is provided for educational and personal device administration purposes on hardware you own or have explicit authorization to manage. See the [LICENSE](LICENSE) file for full license terms.