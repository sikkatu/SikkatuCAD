# SikkatuCAD

[Русский](README.ru.md) | [中文](README.zh.md)

![SikkatuCAD](docs/readme-image.jpg)

Mobile CAD drawing text editor and viewer for Android. Works with **DXF** and **DWG** drawings and shows **IFC** models in 3D.
Interface: English / Russian / Chinese.

## Features

- **Open and view** DXF / DWG construction drawings (facades, plans, sections);
- **Open and view IFC models in 3D** (read-only): orbit, pan and zoom, fit view ("All"), section by height, tap an element to see its properties;
- **Agent-friendly inspection**: element properties are shown as clean structured text, equally readable by a human and by an AI agent;
- **Translate text labels** (TEXT / MTEXT / ATTRIB) between **any languages** (add any target languages in the panel):
  export texts to JSON → translate → import back into the drawing;
- **Save** edited drawings as DXF (reliable) or DWG (experimental);
- Measurements: distance, angle, area; auto-dimensioning;
- Geometry editing: line, rectangle, circle, arc, polyline, text;
- Layer control, PNG view export;
- **Optional API for AI agents** (off by default): read, search and render IFC models and drawings from Termux, PRoot or `adb`; see [docs/API.md](docs/API.md).

## Privacy

The app **does not send anything to the internet**. All drawing operations run locally on the device.
You can verify this yourself — the full source code is in this repository.

The app declares the `INTERNET` permission for one reason: the optional **API for agents** (off by default,
see [docs/API.md](docs/API.md)) listens on `127.0.0.1`, and Android allows even that only with this permission.
The app makes no outgoing connection, and the server cannot be reached from the network.

## Building

```bash
git clone https://github.com/sikkatu/SikkatuCAD.git
./gradlew assembleDebug
# APK: app/build/outputs/apk/debug/app-debug.apk
```

Requirements: JDK 17, Android SDK 34. Native DWG engine (Rust):

```bash
cd rust-bridge
cargo build --release --target aarch64-linux-android --lib
# copy libcadbridge.so to app/src/main/jniLibs/arm64-v8a/
```

## License

SikkatuCAD is free software under the [GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later).
You may use, modify and redistribute it. Modified versions that you distribute or offer over a network must be published with their source code under the same license.
The names "Sikkatu" and "SikkatuCAD" and the cone logo are trademarks and are not covered by this license (see [NOTICE.md](NOTICE.md)).
Third-party components: [NOTICE.md](NOTICE.md).
