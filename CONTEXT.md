# FerroSTB — Workspace Context & Agent Rules

## 1. Project Identity & Ecosystem
- **Repository:** `Ferro-Foundry/FerroSTB` (also maintained under `eadxmz/FerroSTB`).
- **Ecosystem:** Part of the `Ferro-Foundry` modular Rust suite alongside `FerroStore` (`ferrocore`), `ferroPM`, `ferrodeck`, and `ferrokey`.
- **Mission:** A free, lightweight, single-binary Rust desktop application that unlocks wireless ADB (`:5555`) on Jio Set-Top Boxes in under 3 minutes and replaces Jio's ad-heavy launcher with a clean Android TV setup—no Docker, MongoDB, external scripting runtimes, or complex multi-step CLI setups.

## 2. Hard Engineering & Workflow Constraints
- **Single-Executable Architecture:** Keep everything self-contained in one native Rust binary with compile-time embedded assets (Slint UI, ADB binaries, `scrcpy`, and TLS certificate chains). Never introduce runtime dependencies like Docker, Node.js, or external databases.
- **Cloud CI First (No Local Rust Toolchain Assumed):** Compilation and multi-platform packaging run via GitHub Actions cloud CI workflows (Windows `x86_64`, Linux `x86_64`, macOS Universal Apple Silicon + Intel, plus `SHA256SUMS.txt`) and lightweight Python helper scripts. Keep changes CI-friendly and verify cross-platform compilation paths (especially Windows API calls vs. Unix).
- **Low-Resource Target:** Optimize for minimal RAM and CPU footprint so FerroSTB runs smoothly on older or constrained Windows machines (e.g., dual-core / legacy laptops).
- **UI & UX Conventions:** Built with **Slint**. For explaining toolbox actions and toggles, use inline hover tooltips modeled after Chris Titus Tech (CTT) utilities.
- **Safety First:** Never suggest or automate flashing v1 Amlogic USB Burning Tool / Android 9 images onto v2 JioOS 2.0 boxes. Keep critical safety guards intact (including the Jio Bluetooth remote hard-guard and cryptographic vault verification for safe relocking).

## 3. Target Hardware & Certificate Chains
| Series | Models | TR-069 Certificate Chain | Embedded Asset |
| :--- | :--- | :--- | :--- |
| **JHS Series** | `JHSB200`, `JHSC200`, `JHSD200` | eMudhra | `tls/forged_chain.pem` |
| **JMS Series** | `JMSC200A`, `JMSB200A`, `JMSD200A` | RILROOTCA | `acs_chain.pem` |

## 4. Current Architecture & Release State (`v1.3.2`)
### Native 5-Stage Provisioning Engine
1. **DNS Spoofer (`0.0.0.0:53`):** Spoofs connectivity, time, and ACS domains (`www.google.com`, `connectivitycheck.gstatic.com`, `clients3.google.com`, `play.googleapis.com`, `api.jio.com`, `time.jio.com`, `acs.oss.jio.com`) to the host LAN IP while returning `NXDOMAIN` for telemetry/heartbeat domains (`jiodeviceheartbeat-v4.jio.com`, `jiodeviceheartbeat-v6.jio.com`, `siglyapi.jio.com`, `iptv.jio.com`).
2. **NTP Time-Sync Daemon (`UDP :123`):** Intercepts `time.jio.com` and serves current UTC time so offline TLS certificate validation succeeds.
3. **Captive Portal Spoofer (`TCP :80`):** Responds with `204 No Content` to Android connectivity checks.
4. **TR-069 CWMP TLS Server (`:8443`, `:9443`, `:7443`, `:443`):** Completes the CWMP Inform handshake to unlock ADB (`:5555`). Includes automatic self-recovery hot-swapping between JHS (`forged_chain.pem`) and JMS (`acs_chain.pem`) chains upon TLS rejection.
5. **Network & Discovery Helpers:** Temporary Windows Firewall rules, VPN interface filtering (ignores Cloudflare WARP / Tailscale), Prescribed Static IP Settings card per subnet, sub-second LAN subnet scanning, parallel `:5555` port detector, and cryptographic vault verification for relocking.

### Post-Unlock Setup & Toolbox
- **Launcher & Debloat:** Installs `tvOS Launcher` and `Shevery`; disables stock Jio launchers, boot ads, and OTA updaters (`ota_disable_automatic_update=1`, uninstalls updater packages for `user 0`) to block silent updates and app re-downloads.
- **Slint UI & Live Control:** Interactive click-to-tap D-Pad virtual remote, `scrcpy` H.264 live TV screen pop-out stream, Live Telemetry tab, and screenshot capture saved to `Pictures/FerroSTB`.
- **Universal STB Fixes & Utilities:** 1-click Wi-Fi captive portal & cold-boot NTP clock sync, 28-minute sleep popup & Home key repair, Jio Bluetooth remote hard-guard, `.apk`/`.xapk`/`.apks` split-bundle installer, Aerial Views 4K screensaver setup, FOSS Key Mapper button remapping, `.ferrostb` setup profiles, and manual ADB terminal access.

## 5. Verified Field Findings & Open Community Issues

### A. "Project Sovereignty" — Containment vs. Root of Trust (`JHSB200`, `11.3.46`)
- **Architectural Reality:** FerroSTB performs a **userspace unlock and OTA containment**, not a bootloader unlock. Stock hardware keeps a locked bootloader, green Verified Boot, and Jio-signed firmware; a factory reset wipes `user 0` overrides and restores stock behavior.
- **Background Daemon Behavior:** Even with OTA updaters disabled, `com.jio.tr069client` (system app) and `tr069native` (root native daemon) stay installed and retry every 30 seconds.
- **DNS-Level Hardening (Verified):** Blocking `acs.oss.jio.com`, `jiodeviceheartbeat-v4.jio.com`, and `jiodeviceheartbeat-v6.jio.com` in NextDNS cuts heartbeat and ACS traffic cleanly **after a reboot** (pre-reboot, `com.jio.tr069client` bypasses DNS via an in-memory `resolvedIpCache`). Google, YouTube, Netflix, Hotstar, third-party launchers, and ADB remain unaffected.
- **ADB Persistence Coupling (Do Not Break):** On `JHSB200`, `com.jio.tr069client` re-opens ADB port `5555` on cold boot (~20s). Do **not** disable `com.jio.tr069client` by default unless `Shevery`'s wireless-debugging boot-start is proven reliable across cold boots as a standalone replacement.
- **Primary Return Vectors:** Reconnecting to a JioFiber/AirFiber line (ISP-controlled DNS/provisioning), factory resetting, or manually flashing newer firmware.

### B. Patched Firmware Confirmed on `JHSD200 v2` (`STB-JHSD200-11.4.5`)
- **Build Details:** `JioOS 2.0`, build `STB-JHSD200-11.4.5`, security patch `2024-06-01`, kernel `4.9.269` compiled **`Wed Nov 4 12:30:59 UTC 2026`** (one day after the public eMudhra TR-069 method surfaced).
- **Failure Signature:** DNS spoofing, Captive Portal `204`, NTP clock sync, and `acs.oss.jio.com` resolution all succeed cleanly (tested on offline TP-Link Nano router). Port `:8443` rejects `tls/forged_chain.pem` with `tlsv1 alert unknown ca` (SSL alert 48), triggers `[RECOVER]` hot-swap to `acs_chain.pem`, and then rejects `acs_chain.pem` on `:8443` with the same `unknown ca` (alert 48). Repeated `:443` `certificate unknown` (alert 46) logs are harmless background app traffic.
- **Downgrade Reality:** Official signed `11.3.46` FOTA zips for JHSD200 v2 (e.g., `qdOdPlaXso.zip`) via stock recovery are safe to test (signature-checked), but stock recovery normally rejects downgrades via timestamp/rollback checks unless the TR-069 downgrade flag is enabled first. Never recommend v1 Amlogic USB Burning Tool / Android 9 ROMs for v2 hardware (high brick risk).

### C. `JHSB200v5` USB Storage Breakout Missing `Open` Button
- **Symptom:** Under `All apps`, only `DroidSettings` (Amlogic display/HDMI menu) can be opened. The main `Settings` entry only shows Force Stop / Clear Data / Permissions with no **Open** button.
- **Fallback Paths (in priority order):**
  1. Scroll to the bottom of `All apps` -> **Show system apps** and check for a second `Settings` package (`com.android.tv.settings` vs `com.android.settings`).
  2. Press **Back** once or twice from `All apps` to attempt dropping into the Android Settings sidebar (`Network & Internet`).
  3. **Most Reliable:** Skip the USB breakout completely and configure **Primary DNS = Host PC LAN IP** (Secondary = `0.0.0.0` or blank) in the router's **LAN / DHCP Settings**, then cold-boot the STB.

## 6. Priority Backlog

### Code & Diagnostics
1. **Patched Firmware Detection (`11.4.5+`):** In the CWMP TLS handler / Self-Diagnostic logic, detect when port `:8443` fails with SSL alert 48 (`unknown ca`) *both* before and after the JHS -> JMS hot-swap. Stop telling the user to keep cold-booting; instead print a targeted diagnostic confirming their network/DNS/NTP worked and asking them to check **Settings -> About** for patched `11.4.5` (Nov 2026+) firmware.
2. **Fix Windows Console UTF-8 Mojibake:** Replace Unicode em-dashes (`—`) in console/log output with ASCII (`--` or `-`), or initialize Windows console UTF-8 output (`SetConsoleOutputCP(65001)`), so copied user logs never display `ΓÇö`.
3. **Fix Loopback DNS Attribution:** Filter or label `127.0.0.1` / host-originated DNS queries separately so logs do not print `(STB 127.0.0.1)`.
4. **CI Packaging & Release Note Hygiene:**
   - Verify `tls/forged_chain.pem` in release builds includes the full intermediate chain.
   - Fix GitHub Release template version strings (`v1.3.2` release notes still reference `v1.2.0` zip filenames).
5. **Evaluate `com.jio.tr069client` Removal vs. `Shevery`:** Test cold-boot ADB `:5555` persistence on JHS hardware before offering `com.jio.tr069client` disabling in the toolbox.

### Documentation (`README.md`)
1. **Scope & Sovereignty Note:** State clearly that FerroSTB is a reversible userspace debloat/OTA-freeze (not a bootloader unlock) and document the three optional NextDNS/Private DNS domains (`acs.oss.jio.com`, `jiodeviceheartbeat-v4.jio.com`, `jiodeviceheartbeat-v6.jio.com`) plus the required post-block reboot to flush `resolvedIpCache`.
2. **Firmware Compatibility Matrix:** Mark `STB-JHSD200-11.4.5` (Nov 4, 2026+ kernel) as currently patched against eMudhra/RILROOTCA TR-069 unlocking, with a clear warning against flashing v1 Amlogic USB Burning Tool images onto v2 boxes.
3. **USB Breakout (`JHSB200v5`) Workarounds:** Add the **Show system apps** and **Router LAN/DHCP DNS** fallbacks to Step 3.