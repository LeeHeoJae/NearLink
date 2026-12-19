# Changelog

All notable changes to NearLink are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- Countdown in the Android app's sharing notification after "Prepare to connect", so you can see how long is left while you add the device from another one.
- Battery summary in the Windows tray icon's hover text, which is also its name for screen readers. Each device shows its level and charging state, or why its reading may not be current.
- Charging state in the Android app's ongoing receiving notification. Expanding the notification lists each connected device on its own line, so long lists are no longer cut off.
- Windows tray icon option "Show lowest battery level", which shows the lowest fresh level across all devices as a number. Pinning a single device is still available. The choice is also in Settings under "Tray icon", not only in the tray menu.
- Per-device battery alerts in the Android app. Each device can follow the default alert settings or use its own low battery threshold and fully charged alert, from the device's settings menu.
- Update check for the Android and Windows apps. They read the latest GitHub release at start-up and once a day, tell you when a newer version exists and open its release page. Nothing is downloaded or installed automatically, and the check can be turned off. The Android app now requests the Internet permission for this.
- English as the default language for the Android and Windows apps, alongside Korean.
- Two-pane layout and wide device cards on tablets.
- Device management (nicknames, removing stopped devices) and low battery and fully charged alerts.
- Windows tray app that receives the battery of Android devices.
- Release build with code shrinking and signing driven by a local `keystore.properties`.
- CI that runs the Android unit tests and lint and the Windows tests, clippy and release build.

### Changed

- The Windows app draws its windows and dialogs with Slint instead of Win32 controls. Features, keyboard access and screen reader names stay the same, and the tray and menus are still drawn by Windows. The executable grows from about 0.5 MB to 9.5 MB.
- Windows now tells you when an Android device refuses to register this PC, which used to look like a generic failure that asked you to update the Android app. It asks you to tap "Prepare to connect" on Android and retries every 30 seconds instead of backing off to a minute, so the PC reconnects as soon as the device is prepared.
- The Android app logs why it refused a control request or a read from a peer at warning level, so the reason is visible in release builds too. Logs hold no Bluetooth addresses or battery values.
- The Windows low battery threshold range is now 5–50%, the same as the Android app. A saved threshold outside that range is moved to the nearest end instead of making the settings file fail to load.
- Initial reconnect attempts use the balanced BLE scan mode.
- Korean UI messages use the polite 해요 style.
- Release builds of the Android app no longer write info logs, which included battery values. Collect diagnostics with a debug build.

## [0.2.0]

- Multiple peer connections, in-app device adding with CompanionDeviceManager and
  charging state exchange.

## [0.1.0]

- First prototype that shows another device's battery in the default Samsung battery widget.
