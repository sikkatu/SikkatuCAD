# SikkatuCAD

[English](README.md) | [Русский](README.ru.md)

![SikkatuCAD](docs/readme-image.jpg)

Android 上的 CAD / BIM 编辑器。可打开、绘制并编辑 **DXF**、**DWG** 和 **IFC** 文件：点击选中对象、修改、添加新对象、撤销、保存。
应用还提供本地 API，因此同一设备上的 AI 智能体可以编辑你正打开的文件。
界面语言：English / Русский / 中文。

## 功能

### 图纸（DXF / DWG）

- **打开和查看**建筑图纸（立面图、平面图、剖面图），2D 和 3D；
- 点击**选中**对象并查看其属性（图层、颜色、线型、线宽、几何）；
- **编辑**：移动、旋转、缩放、复制（含按行阵列复制）、镜像、分解、删除；
  修改图层、颜色、线型和线宽；编辑文字；编辑坐标、半径、角度和多段线顶点；
- **绘制**（实时：添加前图形会在手指下预览）：直线、多段线、矩形、多边形、圆、弧、椭圆、文字、多行文字、点、标注；
  精确坐标和尺寸可在 **“数字”** 面板中输入；
- **新建图纸** —— 是真实的 `.dxf` 文件（位于 `Drawings/`，在“文件 → 最近”中可见，绘制时自动保存）；
- **图层**：新建、显示 / 隐藏、冻结、修改颜色、删除空图层；
- **翻译文字标注**（TEXT / MTEXT / ATTRIB）：**任意语言互译**（目标语言可在面板中添加）：
  导出 JSON → 翻译 → 导入回图纸；
- 测量：距离、角度、面积；自动标注；导出 PNG；
- **撤销 / 重做**，**保存**为 DXF（可靠）或 DWG（实验性）。
- **图标和提示**：每个按钮都有图标（标签中没有省略号），长按显示提示；
  完整版 README 可在应用内阅读（EN / RU / ZH）。
### IFC 模型

- **三维打开和查看**（OpenGL ES 3.0）：旋转、平移、缩放，适配视图（“全部”），按高度剖切，点击构件查看属性；
- **编辑**：修改属性和特性、移动、旋转、复制、删除、更改类型（例如 IfcWall → IfcWallStandardCase）、归入楼层；
- **添加**：楼层、墙、楼板、柱、梁、洞口、门和窗；
- **撤销 / 重做**，**保存**为 IFC。

### 面向 AI 智能体

- **可选的 AI 智能体 API**（默认关闭）：Termux 或 PRoot 中的智能体、脚本或 `adb` 可以读取、搜索、测量、渲染并**编辑**
  IFC 模型和图纸，既可处理文件，也可处理应用中打开的文档。该 API 是 JSON，通过 `cadtool` 命令行、
  Intent 或 `127.0.0.1` 上的 HTTP 调用，需要令牌。没有内置 MCP 服务器：API 是普通 JSON，
  说明见 [docs/API.md](docs/API.md)。

```bash
cadtool call FZK-Haus.ifc '{"op":"find","selector":"IfcWall"}'
cadtool call plan.dxf '{"op":"bbox"}'
```

## 缺少某个功能？

如果您在闭源竞品中看到收费功能，请告诉我们：我们会以开源且免费的方式把它做出来。请提交 [issue](https://github.com/sikkatu/SikkatuCAD/issues)，或在 [Telegram 群聊](https://t.me/sikkatuCAD)中留言。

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
