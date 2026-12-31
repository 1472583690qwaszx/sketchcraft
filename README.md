# Sketchcraft

纯 Rust 桌面绘画软件（clean-room 重建，灵感来自 Sketchbook Pro 的工作流，不包含其任何代码或素材）。
渲染与界面：`eframe/egui 0.32`（glow + x11）；图像：`image 0.25`（PNG/JPEG/TIFF）；文字：`fontdue 0.9`；压缩包：`zip 2`（deflate）。

## 构建与运行

```bash
cargo build --release
./target/release/sketchcraft                 # 正常启动（默认 1280×860 窗口）
./target/release/sketchcraft --screenshot out.png   # 约 120 帧后保存窗口 PNG 并退出，不抢焦点
cargo test --release                          # 41 项内核测试
```

## 架构（`src/`）

| 文件 | 职责 |
|---|---|
| `main.rs` | 入口、`--screenshot` 参数解析与视口配置 |
| `doc.rs` | 文档/图层/14 种混合模式、合成、裁剪、合并、拼合 |
| `brush.rs` | 笔刷参数（含稳定器）、35 支内置预设、椭圆/图像印章 stamp 引擎（硬度/间距/圆度/角度/抖动/颗粒/散布/对称/选区）、`StampTex` 覆盖图采样、Paint·Erase·Smudge 三模式（涂抹为“位移拖拽”模型：把上一位置像素沿运动方向拖到当前位置并在软边内混合，按下不动不改画布）、中点二次贝塞尔笔画平滑（稀疏采样点不再出现折线）、预览生成 |
| `tools.rs` | 16 种工具的栅格化与选区掩码：矩形/椭圆/多边形/魔棒、选区布尔（加/减/反选/全选）、油漆桶、线性渐变、直线/矩形/椭圆、移动（按选区）、删除/填充选区、剪贴板片段 `Clip`（提取/粘贴/水平垂直翻转/顺逆时针 90° 旋转） |
| `history.rs` | 撤销/重做栈（32 步）：局部像素矩形差异 + 结构快照 |
| `fonts.rs` | DejaVu Sans 文本光栅化 + UI 字体回退 |
| `io.rs` | PNG/TIFF 导出、PNG/JPEG/TIFF 导入、`.skcraft` 工程（`SKCRAFT1` 魔数 + JSON 头 + 每层 PNG） |
| `store.rs` | 本地数据目录（`SKETCHCRAFT_DATA_DIR` / `$XDG_DATA_HOME/sketchcraft` / `~/.local/share/sketchcraft`，Windows 为 `%APPDATA%\Sketchcraft`）：自动保存快照与最近文件列表 |
| `skbrushes.rs` | `.skbrushes` 笔刷包导入：ZIP 读取、XML 清单解析（名称/参数/印章引用）、PNG/TIFF 印章解码与覆盖图生成 |
| `app.rs` | `SketchApp` 状态机：画布输入分派（逐事件 PointerMoved 采样、两个 Puck 拖动、色相环取色）、快捷键、选区修饰键、笔刷稳定器、剪贴板与变换动作、自动保存计时、Lagoon 动作、颜色空间、截图契约 |
| `ui.rs` | 菜单栏（File/Edit/Image/View/Window/Help）、居中浮动图标工具栏、浮动 Brush Palette（2 列预览网格）、Layer Editor 面板、矢量工具图标 |
| `canvas_ui.rs` | 画布视图变换（工作区 `#F6F6F6` + 白页投影/描边）、选区轮廓（真实蒙版轮廓）/裁剪/拖拽预览、笔刷光标、左下 Lagoon 弧条与径向菜单、**Brush Puck**（拖动 ↔ 笔刷大小 / ↕ 不透明度，环上显示不透明度弧）与 **Color Puck**（中心前景色圆盘点击开颜色编辑器、外圈色相环拖动取色、右下小圆盘交换前景/背景色）、右下缩放/尺寸提示 |
| `windows.rs` | 浮动 Brush Palette 与 Layer Editor 窗口、笔刷库（含稳定器滑块与导入按钮）、颜色编辑器、自定义色、首选项、关于、快速指南、崩溃恢复窗口、自绘文件对话框、文字工具窗 |
| `tests.rs` | 内核测试（文档/画笔/细笔画平滑/涂抹位移/工具/选区布尔/印章/笔刷包解析/历史/文字/IO/剪贴板/翻转旋转/TIFF/最近文件） |

## 快捷键

工具：`B` 画笔 `E` 橡皮 `S` 涂抹 `I` 吸管 `F` 油漆桶 `G` 渐变 `L` 直线 `R` 矩形 `O` 椭圆
`M` 矩形选区 `N` 椭圆选区 `Q` 套索 `W` 魔棒 `V` 移动 `T` 文字 `C` 裁剪。
`[` `]` 调笔刷大小；`Ctrl+Z`/`Ctrl+Y` 撤销/重做；`Ctrl+A` 全选、`Ctrl+Shift+I` 反选、`Ctrl+D` 取消选区；
按住 `Shift` 拖选/点魔棒为加选，按住 `Alt` 为减选；`Ctrl+C` 复制、`Ctrl+X` 剪切、`Ctrl+V` 粘贴（内部剪贴板，
粘贴后自动切换为移动工具并选中粘贴区域）；`Ctrl+N/O/S` 新建/打开/保存；`Ctrl+Shift+S` 导出 PNG；
`Delete` 删除选区像素；`Esc` 关闭菜单/取消选区；`0`/`1` 适配/100% 缩放；
空格+左键或中键拖动平移，滚轮以光标为中心缩放；右键或左下圆盘打开 Lagoon 径向菜单。

## 界面布局（仿 Sketchbook Pro）

- 顶部菜单栏 + 居中悬浮图标工具栏（裁剪 / 选区 / 移动 / 魔棒 / 文字 / 画笔 / 橡皮 / 油漆桶 / 渐变 / 吸管 / 对称 / 涂抹 / 直线 / 矩形 / 椭圆 / 图层 / 颜色 / Lagoon）。
- 左上两个 Puck：**Brush Puck**（按住在圆盘上拖动：左右调大小、上下调不透明度，环上蓝色弧为不透明度）；**Color Puck**（色相环 + 前景色圆盘 + 右下背景色小盘）。
- 左侧浮动 **Brush Palette** 笔刷预设网格；右侧浮动 **Layer Editor**（`Window` 菜单或工具栏图层按钮开关）。
- 左下 **Lagoon** 弧条（撤销 / 重做 / 笔刷库 / 颜色编辑器 / 径向菜单），白色工作区 + 居中页面投影；右下角显示缩放比与画布尺寸。
- 状态提示以底部胶囊 toast 显示，不再占用固定状态栏。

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

## 剪贴板与变换（Image 菜单）

- `Ctrl+C` / `Ctrl+X` / `Ctrl+V`：复制/剪切选区像素（无选区时针对当前图层整层），粘贴回原位置并生成选区，可立即用移动工具或方向拖动。
- `Image > Flip Horizontal / Flip Vertical / Rotate 90° Clockwise / Counter-clockwise`：有选区时只作用于选区内容并同步更新选区，无选区时作用于当前图层整层；旋转保持原中心。
- `File > Export TIFF…`：导出拼合后的 TIFF（`image` 的 tiff 编码）；`Import Image` 可读取 PNG/JPEG/TIFF。

## 工程格式

`.skcraft`：`SKCRAFT1`（8 字节） + u32 LE JSON 头长度 + `DocMeta` JSON + 每图层 u32 LE PNG 长度 + PNG 字节。
