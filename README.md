# Sketchcraft

纯 Rust 桌面绘画软件（clean-room 重建，灵感来自 Sketchbook Pro 的工作流，不包含其任何代码或素材）。
渲染与界面：`eframe/egui 0.32`（glow + x11）；图像：`image 0.25`（PNG/JPEG/TIFF）；文字：`fontdue 0.9`；压缩包：`zip 2`（deflate）。

## 构建与运行

```bash
cargo build --release
./target/release/sketchcraft                 # 正常启动（默认 1280×860 窗口）
./target/release/sketchcraft --screenshot out.png   # 约 120 帧后保存窗口 PNG 并退出，不抢焦点
cargo test --release                          # 78 项内核测试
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
| `brushimport.rs` | 其他绘画软件笔刷导入：Photoshop `.abr`（v6/v7 的 `samp` 采样笔尖，raw / PackBits 行压缩，8/16 位）、Clip Studio Paint `.sut`（SQLite 包内嵌 PNG 笔尖提取）、GIMP `.gbr`（灰度掩码 + 间距）、SAI2/CSP 通用笔尖位图（`.bmp/.png/.jpg/.tif`，按覆盖度采样）、以及统一分派 `import_file()`（`.skbrushes`/`.skbrush` 交给 `skbrushes.rs`），超大笔尖自动缩到 512 px |
| `pen_win.rs` | Windows 触控笔扩展：子类化窗口过程读取 `WM_POINTER*` 的 `POINTER_PEN_INFO.penFlags`（`PEN_FLAG_BARREL` 侧键=右键、`PEN_FLAG_INVERTED/ERASER` 笔尾橡皮擦），转发原窗口过程不影响正常绘制 |
| `settings.rs` | 界面布局与压感首选项（`settings.json`）：Brush Palette / 工具栏 / 两个 Puck 位置、Lagoon 停靠角、各浮动窗口位置、压感开关与最小倍率；范围夹紧、默认值、读写、`pressure_size_scale` / `pressure_opacity_scale` |
| `tablet.rs` | 数位板压感后端：Windows 由 winit/egui 的 `Event::Touch.force` 提供；Linux 后台线程从 `/proc/bus/input/devices` 识别笔设备（含 `ABS_PRESSURE`、非 touchscreen）并读 `/dev/input/eventX` 的 `ABS_PRESSURE` / `BTN_TOOL_PEN` / `BTN_TOUCH`，`EVIOCGABS` 取最大值归一化；`device_pressure()` 供画布查询 |
| `app.rs` | `SketchApp` 状态机：画布输入分派（逐事件 PointerMoved 采样、两个 Puck 拖动/点击与**单轴锁定**、Color Puck 色相环与 S/V 圆盘拖动、Puck 握柄 / 工具栏 / 笔刷面板拖动布局、Lagoon 弧形盘六按钮 + 迷你 Puck + 撤销/重做命中 + 内腔拖动四角停靠）、工具栏长按浮层状态、`Tab` 面板显隐、`Alt`+点击临时吸管、图层与笔刷右键动作、重命名对话框、压感采样与生效（`effective_pressure`）、布局设置采集 / 节流落盘 / 复位、快捷键、选区修饰键、笔刷稳定器、剪贴板与变换动作、自动保存计时、径向菜单、颜色空间、截图契约 |
| `ui.rs` | 菜单栏（File/Edit/Image/View/Window/Help，含 Open Recent ▸ / Export ▸ / Selection ▸ / Transform ▸ / Rotate·Flip ▸ / Zoom ▸ / Layout ▸ 二级子菜单）、可拖动居中浮动工具栏（左侧 `⋮⋮` 握柄；撤销/重做/缩放浮层 · 选区 + 取消选区 · 裁剪 · 移动/魔棒/文字 · 画笔类 6 工具 · 形状 + 对称 · 图层面板/颜色/Lagoon；分组按钮右下角小三角，长按 0.4s 或右键弹出浮层）、可拖动 Brush Palette（顶部点状握柄；属性滑块 / 预设网格 双标签 + 底部最小化条；预设右键菜单）、Layer Editor 面板（手绘图层行：眼睛 / 缩略图 / 名称 / 锁；整行点击、双击重命名、右键菜单；顶部按钮行）、矢量工具图标 |
| `canvas_ui.rs` | 画布视图变换（工作区 `#F6F6F6` + 白页投影/描边）、选区轮廓（真实蒙版轮廓）/裁剪/拖拽预览、笔刷光标、**可停靠四角的四分之一圆环 Lagoon**（外带 6 个矢量图标按钮、内腔不透明并含迷你笔刷 Puck/迷你色盘/撤销重做轮廓箭头、悬停标签、拖内腔换角并实时吸附）、**Brush Puck**（单轴锁定：水平 ↔ 只调笔刷大小 / 垂直 ↕ 只调不透明度，环上不透明度弧，右上四点握柄拖动位置，单击开笔刷库）与 **Color Puck**（色相环拖动取色、圆盘单轴锁定：水平 ↔ 饱和度 / 垂直 ↕ 明度、单击圆盘开颜色编辑器、右下小盘交换前景/背景色、握柄拖动位置）、右下缩放/尺寸提示 |
| `windows.rs` | 可拖动的 Brush Palette 与 Layer Editor / 笔刷库（含稳定器滑块、导入按钮与列表行右键菜单）/ 颜色编辑器 / 自定义色 / 首选项（含 Tablet & Pressure 段与鼠标压感测试滑块）/ 关于 / 快速指南 / 崩溃恢复窗口 / 自绘文件对话框 / 文字工具窗 / 重命名对话框；各窗口位置从设置恢复并回写 |
| `tests.rs` | 内核测试（文档/画笔/细笔画平滑/涂抹位移/工具/选区布尔/印章/笔刷包解析/历史/文字/IO/剪贴板/翻转旋转/TIFF/最近文件/Lagoon 几何与四角停靠/工具栏浮层分组/Puck 单轴锁定/设置往返与压感倍率/笔触压感 dab 调制/evdev 笔设备解析） |

## 快捷键

工具：`B` 画笔 `E` 橡皮 `S` 涂抹 `I` 吸管 `F` 油漆桶 `G` 渐变 `L` 直线 `R` 矩形 `O` 椭圆
`M` 矩形选区 `N` 椭圆选区 `Q` 套索 `W` 魔棒 `V` 移动 `T` 文字 `C` 裁剪。
`[` `]` 调笔刷大小；`Ctrl+Z`/`Ctrl+Y` 撤销/重做；`Ctrl+A` 全选、`Ctrl+Shift+I` 反选、`Ctrl+D` 取消选区；
按住 `Shift` 拖选/点魔棒为加选，按住 `Alt` 为减选；`Ctrl+C` 复制、`Ctrl+X` 剪切、`Ctrl+V` 粘贴（内部剪贴板，
粘贴后自动切换为移动工具并选中粘贴区域）；`Ctrl+N/O/S` 新建/打开/保存；`Ctrl+Shift+S` 导出 PNG；
`Delete` 删除选区像素；`Esc` 关闭菜单/浮层/取消选区；`0`/`1` 适配/100% 缩放；
空格+左键或中键拖动平移（按住空格或拖动时显示抓手光标），滚轮以光标为中心缩放；
`Tab` 一键隐藏/恢复全部浮动面板（工具栏、Puck、笔刷面板、Lagoon），方便整屏作画；
按住 `Alt` 用画笔/橡皮/涂抹点击画布可临时吸管取色；右键画布打开 Lagoon 径向菜单；
工具栏带小三角的分组按钮（矩形选区、直线、放大镜）**长按约 0.4 秒或右键**弹出浮层选择同组工具/缩放操作。
图层行或笔刷预设 **右键** 打开上下文菜单（图层：新建/复制/重命名/上移/下移/向下合并/显隐/锁定/清空/删除；笔刷：选中/属性滑块/在笔刷库打开/复制/重命名/删除/恢复默认）；**双击图层行**打开重命名对话框，原名称已全选可直接覆盖输入。

## 界面布局与操作（仿 Sketchbook Pro）

- 顶部菜单栏（File / Edit / Image / View / Window / Help，带二级子菜单）+ 可拖动悬浮图标工具栏，顺序对齐原版：`撤销 / 重做 / 缩放` ｜ `矩形选区 / 套索 / 椭圆选区 / 取消选区` ｜ `裁剪` ｜ `移动 / 魔棒 / 文字` ｜ `画笔 / 橡皮 / 涂抹 / 油漆桶 / 渐变 / 吸管` ｜ `直线 / 矩形 / 椭圆 / 对称` ｜ `图层 / 颜色 / Lagoon`。撤销/重做/取消选区在不可用时自动置灰。工具栏左端 `⋮⋮` 握柄可拖动整条工具栏。
- 左上两个 Puck：**Brush Puck**（拖动时**单轴锁定**：水平 ↔ 只调笔刷大小、垂直 ↕ 只调不透明度，倾斜拖动不会同时改两个参数；环上蓝色弧为不透明度；右上四点握柄可拖动 Puck 位置；**单击**打开笔刷库）；**Color Puck**（外圈色相环拖动取色；中间色盘**拖动**同样单轴锁定：水平 ↔ 只调饱和度、垂直 ↕ 只调明度，**单击**打开颜色编辑器；右下小圆盘交换前后景色；右上握柄可拖动位置）。
- **Brush Palette**（宽 84px，默认贴左，可拖顶部点状握柄移动）：顶部两个标签页——滑块图标为**笔刷属性**（大小/不透明度/流量/硬度/间距/圆度/角度/涂抹/抖动/散布/稳定器 12 条滑块），网格图标为 **笔刷预设**（2 列预览图，右键有上下文菜单）；底部小横条 `—`/`▾` 可最小化/展开面板。
- **Lagoon**：四分之一圆环浅灰托盘，默认停靠左下角，**拖动内腔可停靠到四角任意一角**（拖动时实时吸附最近角并提示 `Release to dock the Lagoon in this corner`）。外环 6 个图标按钮自左向右为：**重置视图（适配） / 垂直对称 / 笔刷库 / 颜色编辑器 / 指针（移动工具） / 图层编辑器**，悬停显示标签；内腔有**迷你笔刷 Puck**（拖动调大小/不透明度，单击开笔刷库）与**迷你颜色盘**（单击开颜色编辑器），底部两枚**轮廓撤销/重做箭头**随历史可用状态加深/变灰。
- **浮动窗件**：Layer Editor（手绘图层行，整行点击选中、双击重命名、右键菜单）、Brush Library（行右键菜单）、Color Editor、Custom Colors 均可拖标题栏移动；位置全部随设置持久化。
- 白色工作区 + 居中页面投影/描边；右下角显示 `缩放% · 宽 × 高`；状态提示以底部胶囊 toast 显示。
- `Tab` 隐藏全部浮动 UI 进入纯净画布模式（再按恢复）；右键画布仍可打开 Lagoon 径向菜单。

## 自由布局与设置持久化

- 可拖动组件：工具栏（`⋮⋮` 握柄）、Brush Palette（顶部点状握柄）、Brush Puck / Color Puck（右上四点握柄）、Lagoon（内腔，四角停靠）、Layer Editor / Brush Library / Color Editor / Custom Colors（标题栏）。
- 松手后位置写入 `<数据目录>/settings.json`（0.4s 节流），下次启动自动恢复；`--screenshot` 无头模式不读写设置。
- `Window > Layout > Reset Panel Positions` 复位所有组件与窗口位置；`Default Layout` 同时复位面板显隐与 Lagoon 角；`Window` 菜单可分别开合各面板。

## 数位板压感

- 压感来源优先级：首选项 `Test pressure (mouse)` 模拟值 > 实时笔压 > 鼠标默认 1.0。
- Windows：由 Windows Ink / WinTab 笔驱动产生的 pointer 事件在 winit 中转为带 stress/force（0–1024 → 0–1）的 Touch 事件，本程序读取 egui `Event::Touch.force` 作为笔压；鼠标按下时清空残留笔压。
- Linux：后台线程解析 `/proc/bus/input/devices`，选出名称含 pen/stylus/tablet/wacom/huion/xp-pen/ugee/gaomon 且具备 `ABS_PRESSURE` 位的设备（排除 touchscreen），读取 `/dev/input/eventX` 的 `ABS_PRESSURE`、`BTN_TOOL_PEN`、`BTN_TOUCH`，并用 `EVIOCGABS(ABS_PRESSURE)` 最大值归一化。
- 笔触生效：`Stroke` 在每个 dab 沿笔画线性插值压力；大小乘以 `size_min + (1-size_min)·p`，不透明度/流量乘以 `opacity_min + (1-opacity_min)·p`。首选项 `Tablet & Pressure` 可分别开关大小/不透明度压感并调节最小倍率（默认大小开 20%、不透明度关 35%），并显示实时压感状态；`Test pressure (mouse, 0 = off)` 滑块可在无板环境验证粗细/浓淡变化。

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

## round-8：交互对齐原版（展开环 / 标记菜单 / 导航 Puck / 引导 / 对称 / 触控手势）

### 右键/长按展开的 Puck 环（Lagoon Menu）
- **右键按住 Brush Puck 或 Color Puck**（或**长按 Lagoon 菜单图标**约 0.35 秒）弹出 8 槽环形快捷面板，按钮为方块图标：`Ruler (R)`、`Ellipse (E)`、`Layers`、`Symmetry X (X)`、`Symmetry Y (Y)`、`Actual Size (Ctrl+Alt+0)`、`Zoom / Rotate / Move Canvas (Spacebar)`、`Fit to View (Ctrl+0)`；拖到槽位高亮并显示 `名称 (快捷键)` 胶囊提示，松开执行，松开在空白处则收起。
- 环与标记菜单位于**前景层**，浮在 Layer Editor 等浮动窗口之上。

### 轻按长按标记菜单（marking menu）
- **长按 Lagoon 任一图标**弹出径向子菜单（原版 Tap-hold 行为）：适配/旋转/全屏/切换 UI；笔刷预设（按当前分组取 8 支）；8 个颜色色卡；指针/选区/裁剪/文字工具；图层操作。**长按 Layer Editor 的图层行**同样弹出 8 槽图层菜单（New / Duplicate / Delete / Rename / Move Up / Move Down / Merge Down / Lock-Unlock），松开在按钮上执行并吞掉该次行点击。
- 中心圆显示被按住的 Lagoon 图标；悬停按钮高亮并显示底部胶囊标签。

### 空格导航 Puck（Zoom / Rotate / Move Canvas）
- **按住空格**在指针处（不在画布则在画布中心）显示导航 Puck：**蓝色中心放大镜圆**拖动 = 缩放；**外环**拖动 = 平移（四向小三角）；**底部旋钮**拖动 = 旋转视图；外圈 `×` 关闭固定（持久）的 Puck。松开空格收起。
- 视图旋转 `self.view_rot` 参与 `doc_to_screen / screen_to_doc / zoom_at / rotate_about / fit_view`；画布用 4 顶点 Mesh 贴图随旋转绘制，选区轮廓/预览/裁剪全部经同一变换。`9` 左旋、`0` 右旋 90°（toast 提示），View 菜单 `Reset Rotation`。
- `Ctrl+0` Fit to View，`Ctrl+Alt+0` Actual Size，`Ctrl+Alt+J` 切换全屏。

### 引导（Ruler / Ellipse）与对称
- `R` 切换直尺引导（刻度线 + 两个端点手柄旋转/缩放 + 中心点拖动），`E` 切换椭圆引导（轮廓 + 长短轴手柄 + 中心点）；二者互斥。自由笔触（Brush/Eraser/Smudge）实时吸附到引导轮廓（`guide.rs` 纯函数约束，端到端单测覆盖）。
- 对称扩展为 `SymMode { Off, X, Y, Radial }`：`X` 上下镜像、`Y` 左右镜像、`Radial` 四向；`brush.rs` 镜像 dab 并对 smudge 位移向量按轴翻转向量。Image ▸ Symmetry ▸ 与 View 菜单、工具栏按钮同步开关。

### 菜单栏补齐（对齐原版条目）
- **File**：New ▸（New Empty Flipbook… / New Flipbook from Image Sequence… / 新画布尺寸）、Open…、Open Recent ▸、Save、Save As…、Send a Copy As…、Add Image…、Add Images as Frames、Import Brush Pack、Export ▸、Page Setup…、Print…、Send Mail…、Exit；保留原版快捷键标注（Ctrl+N/O/S/Shift+S/P、Ctrl+Q）。
- **Edit**：Undo / Redo / Cut / Copy / **Copy Merged (Ctrl+Shift+C)** / Paste / Clear / Select All / Deselect / Invert Selection / Fill Selection / Transform Selection ▸ / **Stylus Responsiveness…** / Preferences… (Ctrl+,)。
- **Image**：**Image Size…**、**Canvas Size…**（居中）、Crop (C)、Crop to Selection、Apply Crop、**Adjust ▸**（Brightness/Contrast…、Hue/Saturation…、Color Balance…、Grayscale、Invert）、Rotate Image 90° CCW / CW、Mirror Canvas、Flip Canvas Vertically、Mirror Layer、Flip Layer Vertically、Symmetry ▸（X / Y / Radial / Free Symmetry / Off）、Flatten Image、Merge Down。
- **View**：Zoom In / Out、100% / Fit to View / Actual Size、Rotate Canvas Left (9) / Right (0) / Reset Rotation、Toggle Fullscreen (Ctrl+Alt+J)、Toggle UI (T)、Symmetry X / Y、**Brush Crosshair**、**Brush Stamp**、**Brush Outline ▸（Auto / Always / Off）**、**Guides ▸（Ruler / Ellipse）**。
- **Window**：Toolbar / Lagoon / Color Puck / Brush Puck / Brush Palette / Brush Library / Layer Editor / Color Editor / Custom Colors、Collect Windows、Default Layout。
- **Help**：Sketchcraft Help (F1)、What's New、Sketchbook Blog、Download Free Extras、About Sketchcraft。
- 对话框：`win_size_dialog`（Image Size / Canvas Size，当前/半/双快捷按钮，校验整数像素）、`win_adjust_dialog`（滑块实时调参 + Apply/Cancel，Esc 关闭）、`win_stylus`（Stylus Responsiveness：压感开关与最小倍率）；应用后统一入历史可 Undo。像素变换抽为 `tools::adjust_pixel` 纯函数单测覆盖。

### 触控手势（对照 Sketchbook Pro 手势文档）
- `gesture.rs`：`two_finger_delta(prev, cur)` 由两指质心/距离/角度差给出 `{pan, zoom, rot}`（zoom 限 0.5..2.0）；`TapTracker` 分类 2/3 指轻点、双击与三指滑动。
- 手势 → 动作：**双指拖 = 平移、张开/捏合 = 缩放、扭转 = 旋转视图**；**双指双击 = Fit to View**；**三指单击 = Undo**；**三指双击 = 切换全屏**；**三指左滑 = Undo、右滑 = Redo、上滑 = Color Editor、下滑 = Brush Library**。
- **单指在画布上可绘制**（带 `Event::Touch.force` 压感）；多指落下时立即取消单指笔触并吞掉后续单指直到全部抬起（`cancel_touch_stroke`）；首选项 `触控与手势` 可关闭触控手势或开启 **笔模式**（忽略单指绘制，仅用于手势/平移缩放）。手势期间状态条显示 `缩放% · 角度°`。（round-9 起单指不再自绘，而是统一交给系统合成指针路径，见下文）
- 设置持久化：`touch_gestures / pen_mode / brush_outline_mode / brush_crosshair / brush_stamp` 写入 `settings.json`。

### 快捷键（对齐原版）
`R` Ruler 引导、`E` Ellipse 引导、`X` / `Y` 对称 X / Y、`T` 切换 UI、`9` / `0` 旋转视图、`F1` 帮助、`C` 裁剪工具、`Space` 按住导航 Puck（仍可空格拖动平移）、`Ctrl+,` 首选项、`Ctrl+Shift+C` Copy Merged、`Ctrl+Alt+0` 实际大小、`Ctrl+Alt+J` 全屏；`Tab` 仍为隐藏/恢复面板。原先冲突的矩形(R)/橡皮(E)/文字(T)工具快捷键让位给原版语义，仍可从工具栏与标记菜单选择。

### 验证
- `cargo test --release`：**54 passed**（新增 6 项：`two_finger_delta_pan_zoom_rotate`、`tap_tracker_three_finger_tap_and_swipes`、`symmetry_x_and_radial_mirror_dabs`、`ruler_and_ellipse_guides_constrain`、`ring_and_marking_slot_hit_tests`、`adjust_pixel_kinds`）。
- Xvfb + xdotool 走查截图见 `checks/round-8/`；Windows 交叉编译在 Wine 下 `--screenshot` 通过。

## round-9：中文界面 · 触控与界面卡死修复

### 界面中文化
- 整个 UI 改为简体中文：菜单栏（文件/编辑/图像/视图/窗口/帮助，含全部二级子菜单）、工具栏提示、画笔面板、图层面板与右键菜单、笔刷库、颜色编辑器、自定义颜色、首选项（含「触控与手势」「操作说明」）、图像大小/调整/重命名/恢复等对话框、Lagoon 悬停标签、标记菜单/展开环标签、图层与混合模式名称、画笔预设与分组名称、toast 与状态文字。保留的英文仅有产品名 `Sketchcraft`、`HEX`、快捷键写法（`Ctrl+0` 等）与工程魔数 `SKCRAFT1`。
- **中文字体**：`assets/DroidSansFallbackFull.ttf`（Apache 2.0，4.03 MB）内嵌进二进制，`fonts.rs` 新增 `install_ui_fonts` 把 `cjk` 注册为 egui 回退字体（界面标签/菜单/窗口标题全中文可读），`measure` / `rasterize_text` 按字符在 DejaVu 与 CJK 字体间选择——**文字工具可直接在画布上输入并渲染中文**（如「中文测试」，单测 `cjk_text_rasterises` 覆盖）。

### 触控卡死（根因与修复）
- 根因 1：旧的 `handle_touch` 对任意未登记触摸 `id` 的 `Move` 也新建「接触」，hover / 杂散触摸事件会留下永不消失的幻影手指，画布从此被吞、双指手势被误判。现改为 `gesture::apply_contact`：只有 `Start` 才创建接触，`Move` 仅更新已存在的 `id`（未知 `id` 返回 `Ignored`），`End|Cancel` 移除；另加 `contacts_stale(count, pointer_down, now, last_event, 1.0s)` 时钟兜底，系统丢失 End 事件时自动清空。
- 根因 2：单指自绘与 egui 控件争抢事件（圆盘/菜单/关闭按钮在触摸下失灵）。现单指不再自行绘制，`handle_touch` 在单指时返回 `false`，把接触交回 egui-winit 合成的指针路径，画布/圆盘/展开环/标记菜单/所有控件统一按指针处理；仅 `pen_mode` 且无压感时吞掉单指。双指及以上：先 `cancel_touch_stroke` 回滚已起的笔画，置 `suppress`，按质心/距离/角度驱动 pan/zoom/rotate 并持续重绘；任一手指全部抬起前不再响应单指。
- 根因 3：窗口失焦或文本框持有键盘焦点时 `space_down`/拖动/长按等瞬态状态残留。现 `reset_transient_input` 只在**失焦边沿**触发一次（原来每帧复位，导致部分窗口管理器/Xvfb 下长按菜单永远打不开），并清空触摸、导航 Puck、拖动、长按、标记菜单等；`Space` / `Esc` 在任何焦点下都先同步/处理；Esc 会关闭全部面板与对话框并取消进行中的笔画；新增 `modal_open()` 让对话框/文字草稿打开时画布不再响应。

### 界面卡死（根因与修复）
- `press_hold` 分支每帧 `request_repaint_after(30ms)`：鼠标按住不动时计时器也会触发，长按 0.35 s 的 Lagoon 标记菜单/展开环/图层行菜单可靠弹出。
- 展开环改为 **点任意处必关**（含点空白与右键），不再滞留卡住输入；长按 Lagoon 图标打开的环与标记菜单、右键 Puck 打开的环，中心一律用 `clamp_ring_center` / `clamp_mark_center` 夹进画布范围，靠画布边缘（Lagoon 四角、图层面板行）也能完整显示 8 个槽位与标签。
- 标记菜单的小标签改放在按钮外侧并夹在画布内，悬停标签缩短，不再与中心 hub 或 Layer Editor 标题栏文字互相压叠。
- 首选项「测试压力」未启用时显示「关闭」而非 `off`。

### 验证
- `cargo test --release`：**57 passed / 0 failed**（round-8 的 54 项 + 新增 `touch_contacts_ignore_hover_and_stray_moves`、`touch_stale_contacts_recover`、`cjk_text_rasterises`）。
- `cargo build --release`：Linux 15.17 MB（含内嵌 CJK 字体）、Windows 交叉编译 17.99 MB 均通过。
- `--screenshot` 契约：Linux 退出码 0 / 1280×860 / 2973 色（`checks/round-9/contract-linux.png`）；Wine 下 Windows exe 退出码 0 / 1280×860（`checks/round-9/windows-wine.png`），两端菜单栏中文正常无缺字。
- Xvfb + xdotool 走查：中文绘制与文字工具「中文测试」、文件/编辑/图像/视图/窗口/帮助菜单、首选项（滚动至底部）、画笔库、颜色编辑器、图像大小对话框、Lagoon 长按展开环、Lagoon 画笔图标长按 8 支笔刷标记菜单、图层行标记菜单、Esc/点击关闭面板——截图见 `checks/round-9/`。

## round-10：交互与绘画引擎补完（移动/稳定器/渐变/拾色器/笔刷/对称/剪切蒙版）

### 工具栏二级菜单改为「点开即选」
- 所有分组按钮（选区 Select、形状 Shapes、缩放 Zoom、对称 Symmetry、稳定器 Steady、渐变 Gradient）点击即在前景浮层（`Order::Foreground`）展开二级菜单，点选条目后立即应用并收起；右键与 0.4 s 长按仍可用。浮层显示当前项的 `✓`、快捷键与用法提示（如渐变「前景色 → 背景色（按住 Alt：前景色 → 透明）」、对称「画布中央显示虚线对称轴」）。
- 对称与稳定器改为带 `▼` 角标的分组按钮：对称 4 档（关闭 / 左右 Y / 上下 X / 四向），稳定器 5 档（关闭 / 轻微 / 标准 / 强 / 极强，`STEADY_LEVELS`）。

### 稳定器（参考 SAI2 / CSP 的加权窗口跟随）
- `gesture::Stabilizer`：以 `cap = 1 + round(strength * 20)` 的滑动窗口保存最近原始输入，输出按 `(i+1)` 加权平均点（越新的点权重越高），始终保持**滞后跟随**而非指数平滑。
- 松笔时不再把末尾直接拉成直线：`catch_up(x, y)` 沿真实输入尾迹逐步把剩余点喂入窗口并逐点输出加权平均，直到收敛到松笔点（`stabilizer_tail_follows_curved_path_not_straight_chord` 单测断言圆弧尾部不切弦、步长 < 25 px、终点 = 松笔点）。
- 稳定器强度保存在当前画笔预设的 `params.stabilizer`，工具栏分组按钮与画笔设置面板双向同步。

### 移动工具与渐变的实时预览
- Move：按下时快照图层像素（`drag_before`）与选区（`move_sel_before`），拖动过程中每帧由快照重算位移并 `preview_drag_tool` 预览（选区同步平移显示），松手提交；净位移为 0 时恢复原样。状态胶囊显示 `Δx Δy`。
- Gradient：`tools::gradient_fill(..., GradientKind::{Linear, Radial}, ca, cb, selection)` 支持线性与径向（径向以起点为圆心、起点到当前点为半径），前景→背景（Alt：前景→透明）；按下快照、拖动画布手柄实时预览、松手提交并入历史。工具栏渐变浮层可切换渐变类型。

### 拾色器：色环 + 内嵌 SV 三角
- 颜色编辑器改为**色相环（72 段平滑渐变圆环）+ 内接饱和度/明度三角**：外环点击/拖动改色相（环上显示色相标记），三角内以重心坐标映射 S/V（顶点 = 纯色相、右顶点 = 白、左顶点 = 黑），拖动出三角时自动夹在三角内。保留 HEX、RGB、配色方案、调色板、最近使用与前景/背景交换。
- 点击 Color Puck（或 Lagoon 小色盘）打开拾色器后，**笔触一碰到画布就自动关闭**（`handle_canvas` 在 `primary_pressed && over_canvas && !want_ui` 时收起），在拾色器内部拖动/输入不受影响。

### 笔刷引擎（参考 SAI2 / CSP 取舍）与笔刷设置界面
- `BrushParams` 新增：`taper_in`（起笔收尖）、`taper_out`（收笔收尖）、`mix`（混色）。`Stroke` 用 `TAPER_MIN = 0.12` 的 smoothstep 包络调制笔尖半径：起笔按已绘制距离渐粗；收笔用一个 `tail` 队列把末尾输入滞后 `taper_out * (size*3+14)` 像素再在 `finish()` 中按「到终点剩余距离」逐点收细——**收尖沿真实曲线路径**，不会把尾部拉直（`brush_taper_narrows_start_and_end` 单测验证首尾墨量 < 中段一半）。
- 混色：每个落点按 `mix * 底色 alpha` 把颜料色与画布底色混合（透明度为 0 处不混），模拟 SAI「混色」/ CSP「混色」，适合油画、水彩上色（`brush_colour_mix_pulls_toward_canvas` 单测验证红色被蓝底拉向蓝色）。
- 预设更新：铅笔/炭笔/毛笔/书法笔/水彩等加入起笔或收笔收尖，油画笔/油画颜料/水彩/水粉/墨汁/粉笔加入混色。
- 画笔库重做为**画笔设置**面板：左侧分组标签 + 预设卡片（预览缩略图、尺寸/类型），右侧大预览条 + 分区滑块（笔触基本 / 笔尖形状 / 动态与散布 / 笔触控制），每个滑块带中文说明提示，新增起笔收尖、收笔收尖、混色滑块，「使用画笔」会同时切换对应工具（画笔/橡皮/涂抹）。

### 对称虚线轴与剪切蒙版
- `canvas_ui::draw_symmetry_axes`：`sym_mode = 1/2/3` 时在画布中央画虚线对称轴（左右一条竖轴、上下一条横轴、四向两条），白色描边 + 蓝色虚线（`egui::Shape::dashed_line`）+ 两端短刻度，坐标系随 `doc_to_screen` 旋转。
- 剪切蒙版（Clipping Mask）：`Layer.clip`（`#[serde(default)]` 兼容旧工程）；`composite_rect` 中非 clip 图层更新 `base_alpha`（隐藏基底层则为 0），clip 图层 `sa *= base_alpha`；`merge_down` 对 `top.clip` 同样乘底图 alpha。`LayerAction::ToggleClip` 入历史并 toast；图层行显示缩进 + 蓝色 `⤵` 徽标 + 「剪贴」副标题，按钮行新增 `⤵`，属性区新增「剪贴蒙版」复选框，轮盘新增「剪贴」槽位。

### 图层右键轮盘与图层移动修复
- 删除图层行上的 egui 右键气泡框，改为**右键图层行直接打开径向轮盘**（`open_marking_secondary` → 粘性模式：左键点槽位执行，点外部/再右键/Esc 关闭；长按 0.4 s 的标记菜单仍保留）；9 个槽位：新建/副本/删除/重命名/上移/下移/合并/锁定/剪贴。
- `apply_layer_action` 不再无故把活动图层改成操作目标（此前显隐/锁定/清空等会误切换活动图层）；移动图层后活动层跟随移动后的位置。
- 画布右键：修复右键画布 Lagoon / 右键 Puck 展开环后因缺少重绘而「悬停不动」的问题（`puck_ring`/`marking`/`lagoon` 打开与按住期间持续 `request_repaint`），并在 `handle_canvas` 中保证展开环点任意处必关、环中心 clamp 进画布。

### 验证
- `cargo test --release`：**64 passed / 0 failed**（新增 `clipping_mask_limits_layer_to_base_alpha`、`radial_gradient_is_centred`、`brush_taper_narrows_start_and_end`、`brush_colour_mix_pulls_toward_canvas` 4 项；round-10 前期新增 3 项 `gesture::stabilizer_tests`）。
- `cargo build --release`：Linux 15,201,176 B、Windows x86_64-pc-windows-gnu 18,011,648 B，均 0 错误。
- `--screenshot` 契约：Linux 退出码 0 / 1280×860 / 2973 色（`checks/round-10/contract-linux.png`）；Wine 运行 Windows exe 退出码 0 / 1280×860（`checks/round-10/windows-wine.png`）。
- Xvfb :97 + xdotool 走查：色环拾色器、落笔自动关闭拾色器、画笔设置分区与起收笔/混色预览、稳定器浮层、对称浮层 + 虚线轴 + 镜像收尖笔触、渐变浮层 + 径向实时预览、剪切蒙版开启前后对比、图层右键轮盘 + 上移、画布右键 Lagoon、Puck 右键展开环、形状浮层、移动工具实时预览（`checks/round-10/01…22`）。

## round-11：原版工具栏补完 · 细笔/快笔断点修复 · 图层右键锁定 · 画笔库与多格式导入

### 右键 Puck 展开环改为「单击即开、按住可拖、松开保留」
- 旧逻辑在右键按下后依赖 `secondary_down`：单击右键抬手即判定为空槽并关闭，导致「右键 Puck 无法使用」。现在 `PuckRing` / `MarkingMenu` 增加 `sec_armed`：**右键按下立即打开**，按住拖动实时高亮槽位，在槽位松开执行；单击右键松开后轮盘**保持粘性**（左键点槽执行，`Esc` / 再按右键 / 点空白关闭）。Brush Puck、Color Puck、画布 Lagoon 与图层行轮盘共用该状态机（`checks/round-11/02-puck-rightclick.png`、`19-canvas-lagoon.png`、`20-color-puck-rightclick.png`）。

### 细笔与快笔大笔触的断点修复（`brush.rs`）
- **步进跟随有效半径**：`emit_to` 的落点间距不再按名义 `size*spacing` 固定，而以 `r_eff = size/2 × 压感 × 收尖包络` 计算；对连续型笔刷（`spacing ≤ 0.5`）强制 `step ≤ 2·r_eff·0.85`，使 1 px 细笔与收尖尾部也保持重叠（点绘型 `spacing > 0.5` 保留原间距）。
- **最小半径与颗粒衰减**：`single_dab`、`one_dab` 半径下限 0.5 px；`grain` 颗粒按 `(r*0.6).clamp(0.15,1)` 衰减，1 px 细线不再交替深浅。
- **收笔收尖重写**：`finish()` 把滞后 `tail` 队列（含 `prev_in` 控制点）重建为 1 px 步长的密集折线，按累计弧长仅在最后 `tail_len` 像素内应用 `TAPER_MIN + (1-TAPER_MIN)·smoothstep`，并修复退化曲线末端（步长 < 0.05 px）不再提前返回，保证收尖末端最后一颗落点一定画出。快速甩笔的大笔触尾部连续收成尖点，不再是稀疏点列（`15-thin-stroke.png`、`16-fast-wide-stroke.png`）。
- 新增单测 `thin_brush_stroke_has_no_breaks`、`fast_wide_tapered_brush_stays_continuous`（340×180、size 120、spacing 0.1、taper_out 0.9、仅 3 个 100 px 跳变采样，断言每列都有墨）。

### 工具栏二级菜单再对齐原版（`ui.rs`）
- **选区组**合并为单一分组按钮，浮层列出 矩形选区 M / 椭圆选框 N / 套索 Q / **魔棒 W**，并附「魔棒容差」滑块（1..=100）与 Shift 加选 / Alt 减选提示，分组按钮在 4 个子工具下均保持选中态。
- **油漆桶**改为分组按钮：浮层含 油漆桶条目 + 「填充容差」滑块（0..=255）+ 说明。
- 新增**辅助线组**（斜尺 + 刻度图标）：浮层列出 标尺（直线）R / 椭圆参考线 E 并显示开启状态，分组按钮在任一辅助线开启时高亮。
- 浮层交互修正：按 `Esc` 立即关闭浮层；在浮层打开时直接点击另一个分组按钮，会在同一帧先收起旧浮层再打开新浮层（此前第一下只关不选）。

### 图层右键拖到槽位不再带动图层面板
- `egui::Window` 的图层面板改为 `title_bar(false).movable(false).resizable(false)`，并在面板内自绘标题栏（`⋮⋮ 图层面板 ✕`）；仅**左键**按在标题栏（关闭按钮除外）才进入 `UiDrag{panel: PanelKind::Layers}`，拖动移动 `layer_editor_pos`。右键按住图层行拖向任意方向：轮盘跟随、面板纹丝不动；拖到槽位松开即执行（`10-layer-ring-open.png`、`11-layer-rightdrag-done.png`：图层 1 下移后仍位于 `(682,147)`）。

### 画笔库：新建画笔 + 简洁选择 + 多格式导入
- 画笔面板新增「**＋ 新建画笔**」（复制当前画笔到「导入」分组，命名为「新建画笔 N」）与「**导入笔刷…**」；点击 Brush Puck 恒打开面板（不再 toggle）。面板顶部新增「简洁选择」区：下拉组合框列出全部预设（分组·名称）可直接切换，下方横向缩略图条可滑动点选；面板其余部分保留完整分区设置（`03-brush-panel.png`、`04-quick-pick-pencil.png`、`05-new-brush.png`、`18-quick-combo-open.png`）。
- 落笔自动隐藏：`handle_canvas` 在画布按下且非 UI 区域时同时收起颜色编辑器与画笔面板，点画布即画（`08-autohide.png`）。面板宽度收窄（`default_size 840×690`，横向条 `max_width 820` + `auto_shrink(false)`）。
- 导入分派 `brushimport::import_file`：
  - `.skbrushes` / `.skbrush` → `skbrushes`（原版 Sketchbook 笔刷包）；
  - `.abr` → Photoshop v6/v7 `samp` 采样笔尖（raw / PackBits，8/16 位取高字节）；
  - `.sut` / `.sutp` → CSP 包内嵌 PNG 笔尖提取（取最大面积图）；
  - `.gbr` → GIMP 灰度笔尖 + 间距百分比；
  - `.bmp/.png/.jpg/.tif` → 通用笔尖（SAI2 笔尖）；`.sai2/.conf/.ini` 给出友好提示；
  - 大于 512 px 的笔尖自动用 Triangle 滤镜缩到 512。
- 新增单测 `abr_imports_sampled_tip_bitmap`、`abr_imports_packbits_rows`、`sut_import_extracts_embedded_png_tip`、`gbr_import_reads_mask_and_spacing`；UI 端到端导入 GIMP `.gbr`（`06-import-dialog.png` 列表可见、`07-import-done.png` 出现 `Sample Round GBR · 24 px`）。

### 验证
- `cargo test --release`：**70 passed / 0 failed**（新增 6 项：`thin_brush_stroke_has_no_breaks`、`fast_wide_tapered_brush_stays_continuous` 与上述 4 项导入解析测试）。
- `cargo build --release`：Linux 15,293,336 B、Windows x86_64-pc-windows-gnu 18,071,552 B，均 0 错误。
- `--screenshot` 契约：Linux 退出码 0 / 1280×860 / 2948 色（`checks/round-11/contract-linux.png`）；Wine 运行 Windows exe 退出码 0 / 1280×860 / 2950 色（`checks/round-11/windows-wine.png`）。
- Xvfb :97 + xdotool 走查：右键 Puck 粘性环、画笔面板简洁选择/新建/导入/落笔自动隐藏、图层面板锁定与右键拖槽移位、选区/油漆桶/辅助线/稳定器浮层与 Esc/直切、快速细笔（每列有墨、最小灰度 20~136）与快速大笔（宽度 100→12 连续收尖、无空列）、画布 Lagoon 与颜色 Puck 右键环及槽位执行（`checks/round-11/01…20`）。

## round-12：画笔两级界面与 CSP 风格引擎 · 触控笔/标尺/移动工具 · 自定义画布 · 柳叶笔与多色标渐变

### 画笔面板：简洁选择（一级）+ 画笔调制 / 画笔库（二级）
- 点击 Brush Puck 打开 **「画笔选择」简洁窗**（`win_brush_picker`）：预览 + 预设组合框 + 大小/不透明度/流量/混色 4 个常用滑块 + 横向缩略图条；顶部左侧「**画笔调制 ▸**」、右侧「**▸ 画笔库**」进入下一级（`06-brush-picker.png`、`10-picker-autohide-stroke.png`）。落画布自动隐藏（与颜色编辑器一致）。
- **「画笔」完整窗**（`win_brush_library`，标题栏最上左「画笔调制」/ 最上右「画笔库」两标签）：
  - **画笔调制**：内含「基本 // 高级」子标签。基本 = **压力**（大小（重压）/ 大小（轻压）/ 不透明度（重压）/ 不透明度（轻压），单位 px 与比例可分别设定，写入逐笔刷 `pressure_size_min` / `pressure_alpha_min`）、**笔触**（间距/流量/硬度/混色）、**笔锋与形状**（起笔收尖/收笔收尖/圆度/角度/角度跟随）、**动态**（尺寸/流量/角度抖动、散布）；高级 = 压感响应强度（压力→大小/不透明度、压力下限）、**速度动态**（速度→大小、速度→不透明度、笔迹平滑）、**笔尖质感**（颗粒/颗粒缩放、笔锋曲线 平滑/线性/慢入）、**颜色与混合**（颜色延伸、混色、混合模式 正常/正片叠底/滤色/叠加）（`07-brush-mod-basic.png`、`08-brush-mod-advanced.png`）。
  - **画笔库**：分组标签 + 卡片网格（76×88 预览卡片，单击选用、右键 选择/编辑属性/创建副本/重命名/删除/恢复默认）+ 右上「＋ 新建画笔」「导入笔刷…」（`09-brush-library.png`）。
- **画笔引擎（学习 CSP 重做一版）**：`BrushParams` 新增 `pressure_size_min`、`pressure_alpha_min`、`speed_opacity`；`set_pressure_response` 支持逐笔刷压感下限覆盖全局首选项；`one_dab` 接入 速度→大小（最多 -60%）、速度→不透明度（最多 -70%）、角度跟随、颜色延伸（吸取画布底色）、混合模式（正片叠底/滤色/叠加）与笔锋曲线（`taper_curve`）；`Stroke` 用平滑速度采样 `set_speed` 驱动。

### 触控笔 / 触控板橡皮擦（Linux evdev + Windows WM_POINTER）
- `tablet.rs`：Linux evdev 新增 `BTN_STYLUS` / `BTN_STYLUS2`（笔杆双侧键）与 `BTN_TOOL_RUBBER`（笔尾/触控板橡皮擦）解析；`tablet::configure(side1, side2, eraser_auto)` 统一状态机；侧键与笔尾可由用户映射为「右键 / 临时橡皮擦 / 忽略」。
- `pen_win.rs`（Windows）：子类化 WndProc 读取 `WM_POINTERUPDATE/DOWN/UP` 的 `POINTER_PEN_INFO.penFlags`，捕获 `PEN_FLAG_BARREL`（触控笔右键）与 `PEN_FLAG_INVERTED|ERASER`（笔尾橡皮擦），转发原窗口过程。
- `begin_frame_tablet()` 每帧消费：合成右键（打开 Puck 环 / 图层轮盘 / Lagoon）、橡皮擦模式自动切到橡皮擦工具并在离开后恢复（toast 提示）、长按 0.5 秒 = 右键（在 Brush/Color Puck 与图层行上打开轮盘，无侧键的触控板/鼠标也可用）。首选项新增「画笔面板」「触控笔」两组设置（`22-prefs-pen.png`）；单测 `pen_side_buttons_and_eraser_state_machine`。

### 标尺：真正吸附 + 可见刻度 + 关闭按钮
- 所有绘画工具（画笔/橡皮擦/涂抹/直线/柳叶笔）在按下/移动/松开时经 `constrain_point` 吸附到标尺直线或椭圆轮廓（`17-ruler-snapped.png`：折返乱画只沿标尺线落墨 334 px）。
- 标尺中心上方绘制 **✕ 关闭按钮**，点击即关闭（`16-ruler-on.png`、`18-ruler-closed.png`）；辅助线浮层也有「✕ 关闭辅助线（标尺 + 椭圆）」。

### 移动工具对照原版：变换框（移动/缩放/旋转/翻转）
- `Tool::Move` 改为 Sketchbook 式变换框：首次按下按「选区范围」或「当前层内容边界」建立框，拖动框内平移、8 个手柄缩放、顶部圆点旋转，右侧浮动 **✓ 应用 / ✕ 取消 / ⇋ 水平翻转 / ⇵ 垂直翻转** 按钮，Enter 应用、Esc 取消，切换工具自动应用；实时双线性重采样预览（`14-move-transform.png`、`15-move-applied.png`）；含单测 `transform_layer_moves_and_scales_pixels`。

### 画布自定义大小与分辨率
- `Ctrl+N` / 文件 › 新建 › **自定义画布大小与分辨率…** 打开「新建文档」对话框：预设尺寸、宽/高 + 单位（像素/厘米/毫米/英寸，切换单位保持物理尺寸）、分辨率 DPI（72/150/300/600 快捷）、透明背景，实时显示换算像素（`11-newdoc-dialog.png`、`12-newdoc-custom.png`、`13-newdoc-created.png`：800×600 @ 240 DPI）。
- `Document` 持久化 `dpi`（`DocMeta.dpi`，向后兼容默认 300）；「画布大小 / 图像大小」对话框新增分辨率编辑。

### 柳叶笔（选区填充）与油漆桶选区填充
- 新工具 **柳叶笔 / 套索填充**（`Tool::LassoFill`，快捷键 `K`，油漆桶浮层第二项）：拖出自由闭合轮廓，松开即用前景色抗锯齿填充（4 子扫描线 + 边缘分数覆盖）(`19-lasso-fill.png`)。
- 有选区时在选区内点油漆桶 = **填充整个选区**（不比较颜色，等价 Sketchbook 选区填充）；选区外点击则只在未选区泛洪（`20-selection-fill.png`、单测 `bucket_fills_whole_selection_when_clicked_inside`）。

### 渐变：卡死修复 + 自定义多色标
- 修复卡死：旧实现每次指针移动都整幅重算并刷新纹理；改为 **会话式渐变**（`GradientSession`：保留渐变前快照 `base`，拖动/编辑从快照重算，松手或 0.3 s 防抖后一次写入并记录撤销；拖动中仅绘制低分辨率预览纹理）。
- **多色标渐变**（`tools::GradientStop`、`normalize_stops`、`sample_stops`、`gradient_fill_stops`，256 级 LUT）：画布上显示渐变轴（起/止端点、各色标圆点）；点击轴线添加色标、拖动色标改过渡位置、拖出 36 px 删除、选中色标带 ✕；右侧「**渐变设置**」窗口提供 线性/径向 切换、8 个预设（前景→背景 / 前景→透明 / 前景→白 / 前景→黑 / 青→洋红 / **彩虹 5 色标** / 日落 / 金属光泽）、逐色标 `颜色选择器 + 位置 % + 删除`、添加色标、实时过渡预览条（`02-gradient-default.png`、`03-gradient-add-stop.png`、`04-gradient-rainbow.png`、`05-gradient-radial-moved.png`）；单测 `gradient_multi_stop_fills_three_colours`。

### 验证
- `cargo test --release`：**78 passed / 0 failed**（round-11 的 70 项 + 新增 8 项：渐变多色标填充、柳叶笔抗锯齿填充、油漆桶选区填充、标尺/椭圆吸附、变换框移动+缩放、逐笔刷压感下限与速度调制参数、自定义画布单位/DPI/透明背景、触控笔侧键/橡皮擦状态机）。
- `cargo build --release`：Linux 15,534,968 B；Windows x86_64-pc-windows-gnu 18,210,816 B，0 错误。
- `--screenshot` 契约：Linux 退出码 0 / 1280×860 / **2957 色**；Wine 运行 Windows exe 退出码 0 / 1280×860 / **2950 色**。
- Xvfb :97 + xdotool 走查 24 张证据：`checks/round-12/01…22 + contract-linux.png + windows-wine.png`。
