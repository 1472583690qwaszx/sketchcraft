# Sketchcraft

纯 Rust 桌面绘画软件（clean-room 重建，灵感来自 Sketchbook Pro 的工作流，不包含其任何代码或素材）。
渲染与界面：`eframe/egui 0.32`（glow + x11）；图像：`image 0.25`；文字：`fontdue 0.9`。

## 构建与运行

```bash
cargo build --release
./target/release/sketchcraft                 # 正常启动（默认 1280×860 窗口）
./target/release/sketchcraft --screenshot out.png   # 约 120 帧后保存窗口 PNG 并退出，不抢焦点
cargo test --release                          # 27 项内核测试
```

## 架构（`src/`）

| 文件 | 职责 |
|---|---|
| `main.rs` | 入口、`--screenshot` 参数解析与视口配置 |
| `doc.rs` | 文档/图层/14 种混合模式、合成、裁剪、合并、拼合 |
| `brush.rs` | 笔刷参数、35 支内置预设、椭圆 stamp 引擎（硬度/间距/圆度/角度/抖动/颗粒/散布/对称/选区）、Paint·Erase·Smudge 三模式、预览生成 |
| `tools.rs` | 16 种工具的栅格化与选区掩码：矩形/椭圆/多边形/魔棒、油漆桶、线性渐变、直线/矩形/椭圆、移动（按选区）、删除/填充选区 |
| `history.rs` | 撤销/重做栈（32 步）：局部像素矩形差异 + 结构快照 |
| `fonts.rs` | DejaVu Sans 文本光栅化 + UI 字体回退 |
| `io.rs` | PNG/JPEG 导入导出、`.skcraft` 工程（`SKCRAFT1` 魔数 + JSON 头 + 每层 PNG） |
| `app.rs` | `SketchApp` 状态机：画布输入分派、快捷键、Lagoon 动作、颜色空间、截图契约 |
| `ui.rs` | 菜单栏、工具栏、笔刷面板、图层面板、状态栏 |
| `canvas_ui.rs` | 画布视图变换、选区/裁剪/拖拽预览、笔刷光标、Lagoon 径向菜单与两个 puck |
| `windows.rs` | 笔刷库、颜色编辑器、自定义色、首选项、关于、快速指南、自绘文件对话框、文字工具窗 |
| `tests.rs` | 内核测试（文档/画笔/工具/历史/文字/IO） |

## 快捷键

工具：`B` 画笔 `E` 橡皮 `S` 涂抹 `I` 吸管 `F` 油漆桶 `G` 渐变 `L` 直线 `R` 矩形 `O` 椭圆
`M` 矩形选区 `N` 椭圆选区 `Q` 套索 `W` 魔棒 `V` 移动 `T` 文字 `C` 裁剪。
`[` `]` 调笔刷大小；`Ctrl+Z`/`Ctrl+Y` 撤销/重做；`Ctrl+D` 取消选区；`Ctrl+N/O/S` 新建/打开/保存；
`Ctrl+Shift+S` 导出 PNG；`Delete` 删除选区像素；`Esc` 关闭菜单/取消选区；`0`/`1` 适配/100% 缩放；
空格+左键或中键拖动平移，滚轮以光标为中心缩放；右键或左下圆盘打开 Lagoon 径向菜单。

## 工程格式

`.skcraft`：`SKCRAFT1`（8 字节） + u32 LE JSON 头长度 + `DocMeta` JSON + 每图层 u32 LE PNG 长度 + PNG 字节。
