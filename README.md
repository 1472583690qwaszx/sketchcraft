# Sketchcraft

纯 Rust 桌面绘画软件（clean-room 重建，灵感来自 Sketchbook Pro 的工作流，不包含其任何代码或素材）。
渲染与界面：`eframe/egui 0.32`（glow + x11）；图像：`image 0.25`（PNG/JPEG/TIFF）；文字：`fontdue 0.9`；压缩包：`zip 2`（deflate）。

## 构建与运行

```bash
cargo build --release
./target/release/sketchcraft                 # 正常启动（默认 1280×860 窗口）
./target/release/sketchcraft --screenshot out.png   # 约 120 帧后保存窗口 PNG 并退出，不抢焦点
cargo test --release                          # 35 项内核测试
```

## 架构（`src/`）

| 文件 | 职责 |
|---|---|
| `main.rs` | 入口、`--screenshot` 参数解析与视口配置 |
| `doc.rs` | 文档/图层/14 种混合模式、合成、裁剪、合并、拼合 |
| `brush.rs` | 笔刷参数（含稳定器）、35 支内置预设、椭圆/图像印章 stamp 引擎（硬度/间距/圆度/角度/抖动/颗粒/散布/对称/选区）、`StampTex` 覆盖图采样、Paint·Erase·Smudge 三模式、预览生成 |
| `tools.rs` | 16 种工具的栅格化与选区掩码：矩形/椭圆/多边形/魔棒、选区布尔（加/减/反选/全选）、油漆桶、线性渐变、直线/矩形/椭圆、移动（按选区）、删除/填充选区 |
| `history.rs` | 撤销/重做栈（32 步）：局部像素矩形差异 + 结构快照 |
| `fonts.rs` | DejaVu Sans 文本光栅化 + UI 字体回退 |
| `io.rs` | PNG/JPEG 导入导出、`.skcraft` 工程（`SKCRAFT1` 魔数 + JSON 头 + 每层 PNG） |
| `store.rs` | 本地数据目录（`SKETCHCRAFT_DATA_DIR` / `$XDG_DATA_HOME/sketchcraft` / `~/.local/share/sketchcraft`，Windows 为 `%APPDATA%\Sketchcraft`）：自动保存快照与最近文件列表 |
| `skbrushes.rs` | `.skbrushes` 笔刷包导入：ZIP 读取、XML 清单解析（名称/参数/印章引用）、PNG/TIFF 印章解码与覆盖图生成 |
| `app.rs` | `SketchApp` 状态机：画布输入分派、快捷键、选区修饰键、稳定器平滑、自动保存计时、Lagoon 动作、颜色空间、截图契约 |
| `ui.rs` | 菜单栏、工具栏、笔刷面板、图层面板、状态栏 |
| `canvas_ui.rs` | 画布视图变换、选区轮廓（真实蒙版轮廓）/裁剪/拖拽预览、笔刷光标、Lagoon 径向菜单与两个 puck |
| `windows.rs` | 笔刷库（含稳定器滑块与导入按钮）、颜色编辑器、自定义色、首选项、关于、快速指南、崩溃恢复窗口、自绘文件对话框、文字工具窗 |
| `tests.rs` | 内核测试（文档/画笔/工具/选区布尔/印章/笔刷包解析/历史/文字/IO/最近文件） |

## 快捷键

工具：`B` 画笔 `E` 橡皮 `S` 涂抹 `I` 吸管 `F` 油漆桶 `G` 渐变 `L` 直线 `R` 矩形 `O` 椭圆
`M` 矩形选区 `N` 椭圆选区 `Q` 套索 `W` 魔棒 `V` 移动 `T` 文字 `C` 裁剪。
`[` `]` 调笔刷大小；`Ctrl+Z`/`Ctrl+Y` 撤销/重做；`Ctrl+A` 全选、`Ctrl+Shift+I` 反选、`Ctrl+D` 取消选区；
按住 `Shift` 拖选/点魔棒为加选，按住 `Alt` 为减选；`Ctrl+N/O/S` 新建/打开/保存；
`Ctrl+Shift+S` 导出 PNG；`Delete` 删除选区像素；`Esc` 关闭菜单/取消选区；`0`/`1` 适配/100% 缩放；
空格+左键或中键拖动平移，滚轮以光标为中心缩放；右键或左下圆盘打开 Lagoon 径向菜单。

## 自动保存与恢复

- 文档有未保存改动时，每 15 秒写入 `<数据目录>/autosave.skcraft`（`File > New`、手动保存或成功打开工程后清除）。
- 再次启动时若检测到自动保存快照，会弹出 “Recover Unsaved Work” 窗口，可选择 **Restore**（恢复为 `Recovered` 文档，`modified = true` 提示另存）或 **Discard**。
- 最近打开/保存的文件记录在 `<数据目录>/recent.json`，通过 `File > Open Recent` 访问；可在 `Preferences` 关闭自动保存。
- `--screenshot` 无头模式下不显示恢复窗口，也不写自动保存，保证截图契约输出确定。

## 笔刷包导入（`.skbrushes`）

`File > Import Brush Pack (.skbrushes)…` 或笔刷库右上角 **Import .skbrushes…**：读取用户选择的 ZIP 包，
解析其中的 XML 清单（`personalized name`、`strokeParameters`、`brushParameters`、`customBrush`、`paperTexture`），
把引用的 PNG/TIFF 印章解码为覆盖率贴图（透明图取 alpha；不透明图取亮度并按边框明暗判断是否反相，随后做对比度拉伸），
>512 px 的印章会缩小到 512 px。导入后的笔刷追加到笔刷库 **Imported** 分组，保留名称与主要参数映射；无印章的笔刷按普通程序化笔刷导入。

## 工程格式

`.skcraft`：`SKCRAFT1`（8 字节） + u32 LE JSON 头长度 + `DocMeta` JSON + 每图层 u32 LE PNG 长度 + PNG 字节。
