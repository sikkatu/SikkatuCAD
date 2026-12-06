# SikkatuCAD

[English](README.md) | [Русский](README.ru.md)

![SikkatuCAD](docs/readme-image.jpg)

Android 移动端 CAD 图纸文字编辑器和查看器。支持 **DXF** 和 **DWG** 图纸，并可三维查看 **IFC** 模型。
界面语言：English / Русский / 中文。

## 功能

- **打开和查看** DXF / DWG 建筑图纸（立面图、平面图、剖面图）；
- **三维查看 IFC 模型**（只读）：旋转、平移、缩放，适配视图（"全部"），按高度剖切，点击构件查看属性；
- **面向智能体的查看**：构件属性以结构化文本展示，便于人和 AI 智能体阅读；
- **翻译文字标注**（TEXT / MTEXT / ATTRIB）：**任意语言互译**（目标语言可在面板中添加）；
- **保存**为 DXF（可靠）或 DWG（实验性）；
- 测量：距离、角度、面积；自动标注；
- 几何编辑：直线、矩形、圆、弧、多段线、文字；
- 图层控制、导出 PNG。

## 隐私

应用**不发送任何数据到互联网**。所有图纸操作都在设备本地完成。

应用声明 `INTERNET` 权限只有一个原因：可选的**智能体 API**（默认关闭，见 [docs/API.md](docs/API.md)）监听 `127.0.0.1`，而 Android 即使对此也要求该权限。应用不会发起任何对外连接，该服务也无法从网络访问。

## 编译

```bash
git clone https://github.com/sikkatu/SikkatuCAD.git
./gradlew assembleDebug
```

## 许可证

SikkatuCAD 是自由软件，采用 [GNU AGPL v3 或更高版本](LICENSE)（AGPL-3.0-or-later）许可。
可以使用、修改和分发。您分发或通过网络提供的修改版本，必须以相同许可证公开源代码。
“Sikkatu”“SikkatuCAD”名称及锥形标志为商标，不在本许可证授权范围内（见 [NOTICE.md](NOTICE.md)）。
第三方组件见 [NOTICE.md](NOTICE.md)。
