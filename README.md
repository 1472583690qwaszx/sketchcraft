# Sketchcraft

纯 Rust 跨平台绘画软件：**Linux / Windows 桌面 + Android**（clean-room 重建，灵感来自 Sketchbook Pro 的工作流，不包含其任何代码或素材）。
渲染与界面：`eframe/egui 0.32`（桌面 glow + x11；Android glow + native-activity）；图像：`image 0.25`（PNG/JPEG/TIFF）；文字：`fontdue 0.9`；压缩包：`zip 2`（deflate）。

[![build](https://github.com/1472583690qwaszx/sketchcraft/actions/workflows/build.yml/badge.svg)](https://github.com/1472583690qwaszx/sketchcraft/actions/workflows/build.yml)

> 开源说明：本项目为 **MIT** 许可（见 `LICENSE`），采用 clean-room 方式编写，不包含 Sketchbook Pro / Clip Studio Paint 的任何代码、图标或笔刷素材。字体 `DejaVuSans*.ttf`（DejaVu Fonts License）与 `DroidSansFallbackFull.ttf`（Apache 2.0）因体积较大不纳入仓库：首次 `cargo build` 时 `build.rs` 会从系统字体目录拷贝或自动下载到 `assets/`（也可手动下载，见 `build.rs` 中的地址）。

## 构建与运行

```bash
# Linux 桌面
cargo build --release
./target/release/sketchcraft                 # 正常启动（默认 1280×860 窗口）
./target/release/sketchcraft --screenshot out.png   # 约 120 帧后保存窗口 PNG 并退出，不抢焦点
cargo test --release                          # 119 项内核测试

# Windows（在 Linux 上交叉编译，需要 gcc-mingw-w64-x86-64）
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# → target/x86_64-pc-windows-gnu/release/sketchcraft.exe

# Android（需要 Android SDK、NDK r27c、JDK 17、cargo-apk）
cargo install cargo-apk --locked
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
export ANDROID_HOME=/path/to/android-sdk ANDROID_NDK_ROOT=/path/to/android-ndk-r27c
cargo apk build --release --lib
# → target/release/apk/sketchcraft.apk（arm64-v8a + armeabi-v7a + x86_64）
```

- release APK 需要签名：`CARGO_APK_RELEASE_KEYSTORE=<keystore>` 与 `CARGO_APK_RELEASE_KEYSTORE_PASSWORD=<password>`（CI 使用临时自签名 keystore；正式发布请使用自己的 keystore）。
- `zipalign -P 16` 由 cargo-apk 0.11 调用，需要 Android **build-tools ≥ 35**（34 不支持 `-P`）。
- GitHub Actions 工作流模板在仓库的 **`ci/build.yml`**（四 job：Linux / Windows / Android / continuous 预发布）。把它复制到 `.github/workflows/build.yml` 提交后即启用：推送 `main` 或手动触发时自动构建三平台产物（`sketchcraft-linux-x86_64`、`sketchcraft-windows-x86_64.exe`、`sketchcraft-android.apk`），上传为 Actions artifacts，并刷新 GitHub Releases 中的 **continuous** 预发布（免登录直接下载）。
  - 启用命令：`mkdir -p .github/workflows && cp ci/build.yml .github/workflows/build.yml && git add .github/workflows/build.yml && git commit -m "ci: enable build workflow" && git push`
  - 说明：GitHub 对推送到 `.github/workflows/` 的个人令牌要求 `workflow` scope，因此模板放在 `ci/` 下；也可在 GitHub 网页新建文件 `.github/workflows/build.yml` 并粘贴 `ci/build.yml` 内容。

## 架构（`src/`）

| 文件 | 职责 |
|---|---|
| `lib.rs` / `main.rs` | `lib.rs` 持有全部模块与 `run_desktop()`（`--screenshot` 参数、视口）以及 Android 的 `android_main` 入口（cdylib）；`main.rs` 是桌面薄启动器 |
| `doc.rs` | 文档/图层/14 种混合模式、合成、裁剪、合并、拼合 |
| `brush.rs` | 笔刷参数（含稳定器）、35 支内置预设、椭圆/图像印章 stamp 引擎（硬度/间距/圆度/角度/抖动/颗粒/散布/对称/选区）、`StampTex` 覆盖图采样、Paint·Erase·Smudge 三模式（涂抹为“位移拖拽”模型：把上一位置像素沿运动方向拖到当前位置并在软边内混合，按下不动不改画布）、中点二次贝塞尔笔画平滑（稀疏采样点不再出现折线）、预览生成 |
| `tools.rs` | 16 种工具的栅格化与选区掩码：矩形/椭圆/多边形/魔棒、选区布尔（加/减/反选/全选）、油漆桶、线性渐变、直线/矩形/椭圆、移动（按选区）、删除/填充选区、剪贴板片段 `Clip`（提取/粘贴/水平垂直翻转/顺逆时针 90° 旋转） |
| `history.rs` | 撤销/重做栈（32 步）：局部像素矩形差异 + 结构快照 |
| `fonts.rs` | DejaVu Sans 文本光栅化 + UI 字体回退 |
| `io.rs` | PNG/TIFF 导出、PNG/JPEG/TIFF 导入、`.skcraft` 工程（`SKCRAFT1` 魔数 + JSON 头 + 每层 PNG） |
| `dynamics.rs` | CSP 式「影响源 / 动态设置」：6 通道 × 4 来源（笔压/倾斜/速度/随机）各 16 点单调样条曲线、多源乘积，旧参数到曲线的等价换算 |
| `ring.rs` | 首选项 ▸ 环形菜单：38 个图标 + 49 条命令 + 8 槽自定义绑定 |
| `brushstore.rs` | 用户画笔库持久化（`brushes.json`）：导入/新建画笔、位图笔尖 Base64、内置预设覆盖与删除、原子写与损坏容错 |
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

## round-13：触控笔轮盘修复 · 柳叶笔实时轨迹 · 稳定器收尾 · CSP 笔刷引擎扩充 · 透视/自定义变形与性能 · 环形菜单自定义

### 触控笔右键轮盘：闪烁 / 卡死 / 无法点击修复
- 根因：`pen_right_latch`（触控笔侧键合成的右键）只置位、从未清零 —— 每帧 `secondary_pressed` 都为真，环形菜单「每帧被关闭 → 下一帧又被重新打开」，整幅画布逐帧重绘造成闪烁与假死；同时 `sticky` 分支每帧 `request_repaint()` 也让轮盘开启期间持续满帧重绘。
- 修复：`handle_canvas` 用 `std::mem::take` **一次性消费**右键边沿；`sec_armed` 状态新增「笔尖/左键直接点击槽位」；悬停变化时才请求重绘（`hover_changed`），sticky 轮盘与标记轮盘不再空转重绘；触控笔在轮盘内点击槽位即可执行（`02-ring-rightclick.png`、`03-ring-slot-action.png`，开启期间进程 CPU 0%）。

### 柳叶笔：实时轨迹预览
- 拖动画轮廓时在画布叠加层实时绘制 **闭合描边 + 半透明填充预览 + 起点圆点 + 橡皮筋回连线 + 「柳叶笔 · N 个点 · 松开填充」提示**（`09-lasso-live.png`），松开后调用同一 `fill_polygon_aa` 抗锯齿填充，结果与预览一致（`10-lasso-filled.png`）。
- 新增 `tools::triangulate_polygon`（耳切三角化，≤96 顶点降采样）供预览填充；柳叶笔/套索不再被标尺/椭圆辅助线吸附，保证所见即所得。

### 稳定器：快速曲线「尾巴拉成直线」修复
- 重写 `gesture::Stabilizer::catch_up`：松手时不再把终点反复压入窗口做加权平均（那等价于从滞后笔尖向终点拉一条**直线弦**），而是沿 **仍队列中的真实原始采样折线** 从滞后笔尖走到释放点，按 0.75–2.5 px 步距补点；曲线尾部因此贴合手绘弧线。
- 新增单测 `stabilizer_fast_curve_tail_follows_arc_not_straight_chord`（8 段快速 1/4 圆弧，尾部偏离弧线 < 22% 半径；直线弦会偏 29%）与 `stabilizer_plus_taper_tail_stays_on_curve_in_pixels`（开稳定器 + 收笔收尖的真实落墨像素全部落在弧线 ±24 px 内，直线尾会偏 ~46 px）。

### 画笔引擎与设置：全面向 CSP 靠拢（依据 CSP 官方/教程参数语义）
- 资料要点：CSP 的「底子混色」包含 **颜料量**（与已有颜色的 RGB 混合）、**颜料浓度**（与已有透明度的混合，空白处保持透明）、**色延伸**；「笔刷浓度」= 单个笔尖的颜料量（其他软件叫流量），可「**依间距调整笔刷浓度**」避免重叠处越描越浓；还有 **笔压曲线**、**消除锯齿**（固定像素羽化，与硬度按尺寸缩放不同）、**笔尖形状/笔刷前端**、**速度动态**、**抖动修正**。
- `BrushParams` 新增：`tip_shape`（0 圆 / 1 方 / 2 毛刷粗糙边 / 3 喷枪柔边）、`antialias`（消除锯齿）、`pressure_curve`（笔压曲线指数 0.25–4.0）、`mix_density`（颜料浓度）、`density_by_spacing`（依间距调整笔刷浓度，用 `1-(1-a)^(1/n)` 反推单落点 alpha 使叠加后收敛到设定浓度）；`blend_mode` 新增 4 = 加算。
- 画笔调制窗口（「画笔」完整窗）：基本页新增 笔尖形状 / 消除锯齿 / 混色（颜料量）/ 颜料浓度，原「流量」更名「笔刷浓度」；高级页新增 **可拖拽的笔压曲线图**（横轴输入笔压、纵轴输出强度，实时显示指数）+ 依间距调整笔刷浓度 + 加算混合（`07-brush-basic.png`、`08-brush-adv-curve.png`）。
- 单测 `brush_csp_additions_tip_shape_density_curve_blend`、`triangulate_concave_polygon_matches_shoelace_area`。

### 移动变形工具：透视变形 + 自定义变形 + 性能
- **三种变形模式**（浮动操作条「变形模式：自由 / 透视 / 自定义」）：`自由` 仿射（移动/缩放/旋转/翻转）；`透视` 四角独立 + **投影单应（homography）** 逆映射；`自定义` 四角独立 + **双线性（inverse bilinear）** 任意扭曲；模式间切换保持当前形状（四角↔仿射互推），四角模式支持拖角、整体平移、绕质心旋转、翻转（`11-transform-free.png`、`12-transform-perspective.png`、`13-transform-custom.png`、`14-transform-applied.png`）。
- **性能**：预览只重算目标 AABB、逐行增量逆映射（无逐像素除法）、只恢复上一帧脏矩形（不再整层拷贝/清零）、只标脏新旧矩形并集；`sync_texture` 改为 **`set_partial` 局部上传**（不再每帧整幅 matte + 全纹理上传）。2400×1600 文档、800×600 内容块实测：仿射 **20.2 ms/帧**、透视 **16.8 ms/帧**（单测 `transform_preview_frame_is_fast_on_large_document` 输出）。
- 新增 `tools::blit_affine / blit_quad / restore_layer_rect`，单测 `perspective_and_custom_quad_transforms_warp_correctly`、`incremental_preview_restores_previous_frame_only`。

### 环形菜单自定义（首选项 ▸ 环形菜单）
- 新模块 `ring.rs`：38 个图标 + 49 条命令（文件/编辑/视图/工具/窗口 五组）与出厂 8 槽布局；`RingSlot { cmd, icon }` 存入 `settings.json`（`Settings.ring_slots`，8 槽规范化、未知命令/图标回退）。
- 首选项窗口改为标签页「常规 / 环形菜单」；环形菜单页 = **8 位置环形选择器**（点击选中，带图标与序号）+ 当前槽信息（清除 / 执行测试）+ **图标调色板** + **分组命令列表**（点击绑定，自动采用该命令默认图标，除非已自定义）+ 重置 / 确定 / 取消（`04-prefs-ring-tab.png`、`05-prefs-ring-bound.png`、`06-prefs-ring-test.png`）。
- 画布上的展开环渲染与执行改为读取绑定（`run_ring_action → run_ring_cmd`）：槽位显示自定义图标，悬停显示「命令（快捷键）」。
- 单测：`ring.rs` 内 3 项（出厂 8 槽合法、规范化修复、设置往返）；`cargo test` 共 **88 passed / 0 failed**。
- 构建：Linux 15,647,936 B；Windows 18,384,896 B。契约：Linux 2954 色 / Wine 2950 色。证据：`checks/round-13/` 15 张。

## round-14：CSP「影响源 / 动态设置」曲线系统 · 倾斜/速度/随机控制源 · 画面尺寸/连续喷绘/散布方向/颜色变化/水彩边界

### 资料研究：CSP「影响源（动态设置）」原理
- CSP 每个可被动态控制的参数（笔刷尺寸、不透明度、笔刷浓度、散布、角度、混色等）都有自己的 **影响源**（官方中文版叫「影响源」，繁体/旧版叫「动态设置」）。每个通道可勾选最多 4 种输入源：
  - **笔压**：横轴 0%→100% 笔压；只有「最小值」（最大值恒 100%）。
  - **倾斜**：横轴 左=水平 0 → 右=垂直 1；有最小值 + 最大值（上限可到 **200%**，所以垂直握笔可比设定尺寸更粗）。
  - **速度**：横轴 静止 0 → 高速 1；有最小值 + 最大值（同样可超过 100%）；曲线从左上到右下 = 越快越细，左下到右上 = 越快越粗。
  - **随机**：每次落点重新取 0..1 随机值，只有最小值。
- 曲线图是 0..1 → 0..1 的折线/样条，**最多 16 个控制点**：点空白加控制点、拖动移动、拖出图外删除；多个源同时启用时，通道输出按 **乘积** 叠加：`factor = Π (min + (max − min) · curve(input))`。
- 只要某通道勾选了任一来源，该通道就由控制源接管，旧的「单字段」压感/速度公式不再参与；未勾选的通道沿用旧公式。这正是 CSP 的实际行为（动态开启后，基础滑条成为曲线的最小值）。

### 数据模型与数学（`dynamics.rs`，768 行，含 6 项单测）
- `Curve`：`[CurvePoint; 16] + n`（可 `Copy`，避免每落点分配）；求值用 **单调三次 Hermite（Fritsch–Carlson 限幅）**，无过冲，随输入单调变化；`from_power(e)` 把 round-13 的压感曲线指数等价转成采样曲线；`line(y0,y1)` 生成正/反斜线（速度变细 / 变粗）。
- `DynChannel { on: [bool;4], min: [f32;4], max: [f32;4], curve: [Curve;4] }`：`source_value = min + (max − min)·curve(input)`；`factor_with` 对启用的源逐个相乘，随机源以闭包惰性抽取。
- `BrushDynamics { size, opacity, density, scatter, angle, mix }`（6 通道）：`from_legacy(...)` 把 round-12/13 的旧参数等价展开（笔压 → `min=压感下限` + `x^pressure_curve`；速度 → `min=1−0.6·speed_size` + 反斜线），让对话框一打开就反映当前笔刷行为，也作为兼容性测试的基准。
- `BrushParams.dyns` 纳入 `clamped()` 规范化，随画笔预设持久化（`serde` 用 `[[x,y],…]` 表示曲线点，未知/越界值自动修复）。

### 引擎接管与像素级兼容（`brush.rs`）
- `one_dab` 中每个受控通道：`any_on()` 为真则用 `dyns.<ch>.factor_with(...)`，否则沿用旧公式；`speed_scale`（速度补偿 0.25–4.0 倍）先缩放速度输入；倾斜输入来自 `Stroke.tilt`（垂直度 0..1）与 `tilt_dir`。
- 压力仍先经 `pressure_curve` 整形再喂给笔压源（横轴）；`random` 只在启用时调用 `rng.f32()`，**不改变未启用时的随机数序列** → 旧笔刷落墨逐像素不变（单测 `dynamics_from_legacy_matches_legacy_rendering` 四组参数误差 < 6%）。
- 角度通道：`angle += (factor − 0.5)·2π`（即 0.5 为不转、1.0 转半圈）；散布通道：`scatter × factor`；混色通道：`mix × factor`。

### 倾斜输入（Linux evdev / Windows WM_POINTER / 模拟）
- `tablet.rs`：新增 `ABS_TILT_X(0x1a)/ABS_TILT_Y(0x1b)` 解析（度，±90），静态 `device_tilt()` 状态；笔离开（Lift）归零。
- `pen_win.rs`：`POINTER_PEN_INFO.penMask` 位 `0x10/0x20` 时读取 `tilt_x/tilt_y` 写入同一静态状态。
- `app.rs`：`effective_tilt()` 把倾斜向量换算成 `(垂直度 = 1 − min(‖tilt‖,89)/90, 方位角 = atan2(y,x))`；鼠标或未上报 = `(1.0, 0)`（水平，与 CSP 一致：无倾斜时按水平处理）。
- 首选项 ▸ 触控笔：显示设备实时倾斜，另加「测试倾斜（垂直度）」滑条模拟，用于无板环境验证（`05-prefs-tilt-sim.png`）。
- 单测 `tilt_device_roundtrip_and_evdev_parse`。

### 控制源设置对话框（`win_dyn_editor`，仿 CSP 布局）
- 从画笔调制窗口点击参数标签右侧的 26×18 **曲线图标按钮**打开（对应 CSP 的「影响源」按钮）；标题「〈参数名〉控制源设置」，副标题给出该通道说明。
- 上部 4 行源：勾选框 + 图标（笔/倾/速/随）+ 名称 + 最小值%（倾斜/速度还有最大值%，上限 200%）；
- 下部 3 张 **可交互曲线图**（笔压 / 倾斜 / 速度）：4×4 网格、轴标注（「0% / 笔压 / 100%」「水平 / 倾斜 / 垂直」「静止 / 速度 / 高速」、纵轴「输出 100% / 0%」）；点击空白加点（最多 16 点，靠近已有点 2% 内则选中）、拖动移动（内点不能越过邻点，端点横坐标固定）、拖出图外删除（端点不可删）；当前选中的点画框；未启用的源灰显不可编辑。
- 预设按钮：「还原直线」；速度图另有「左上→右下（越快越细）」；倾斜图另有「水平→粗」（反斜线 + min 100% / max 200%）。底部：确定（强调色）/ 取消 / 全部还原为初始值；确定写回当前预设并 toast「已应用控制源设置」，取消 toast「已取消控制源设置」。

### 画笔调制窗口接入（`windows.rs`）
- 基本页：大小（重压）、不透明度（重压）、笔刷浓度、混色（颜料量）、角度、散布 六行均改为带控制源按钮的滑条——点标签右侧按钮打开对应通道对话框；笔压被接管后隐藏旧的「轻压」滑条，改为提示「由控制源设置接管」；「压力」小节下新增复选框 **以画面尺寸指定**、**最低 1 像素**（默认开：半径下限 0.5 px；关掉后允许 0.12 px 超细线）。
- 高级页：旧的「压力→大小 / 压力→∞不透明度 / 压力大小下限 / 压力浓度下限 / 速度→大小 / 速度→不透明度」滑条在对应通道被接管后 **灰显并注明「已由控制源接管」**（值仍可编辑，作为 `from_legacy` 初始值）；锁定「压力曲线」图；新增 **速度补偿** 滑条（0.25–4.0×）；新增「连续喷绘」复选框与「散布方向」下拉（随机（圆形）/ 水平 / 垂直 / 沿笔画方向）；新增「颜色变化」小节（色相 / 饱和度 / 亮度 抖动）与「水彩边界」小节（强度 0–1）。
- 预设持久化：`dyns` 与新增标量字段全部进入 `BrushParams`，随 `settings.json` 保存。

### 第二批 CSP 笔刷功能
| 功能 | 字段 | 行为 |
|---|---|---|
| 以画面尺寸指定 | `screen_size` | 实际直径 = 设置值 ÷ 视图缩放，`Stroke.set_zoom` 每笔记录当前缩放 |
| 最低 1 像素 | `min_one_px` | 开启时半径下限 0.5 px（细笔不会消失），关闭后 0.12 px |
| 连续喷绘 | `continuous` | 笔按住不动时 `Stroke.tick` 每帧在当前点补落点（停 0.05 s 后开始，16 ms 节拍，`tick_continuous_stroke`） |
| 散布方向 | `scatter_dir` | 0 随机（圆）/ 1 水平 / 2 垂直 / 3 沿笔画切线方向（每落点仍取 2 个随机数，保持序列） |
| 颜色变化（抖动） | `hue_jitter / sat_jitter / bright_jitter` | 每落点在 HSV 上抖动再转回 RGB（`app::rgb_to_hsv/hsv_to_rgb`） |
| 水彩边界 | `watercolor_edge` | 在落点覆盖率过渡带 `4·cov·(1−cov)` 上提高不透明度（最多 +55%）并压暗 RGB（最多 35%），形成水彩干边 |
| 速度补偿 | `speed_scale` | 速度输入乘以 0.25–4.0 的倍率，适配不同手速/笔刷 |

### 验证
- `cargo test`：**102 passed / 0 failed**（round-13 的 88 项 + `dynamics.rs` 内 6 项 + `tests.rs` 8 项：`dynamics_from_legacy_matches_legacy_rendering`、`dynamics_speed_curve_thins_fast_strokes`、`dynamics_tilt_curve_can_enlarge_brush_above_set_size`、`dynamics_pressure_curve_points_shape_light_touch`、`dynamics_random_channel_varies_size_within_range`、`csp_round14_scatter_direction_watercolor_edge_and_continuous_spray`、`csp_round14_screen_size_zoom_speed_scale_and_colour_jitter`、`tilt_device_roundtrip_and_evdev_parse`）。
- `cargo build --release`：Linux **15,743,920 B**；Windows x86_64-pc-windows-gnu **18,477,568 B**，0 错误；`app/src` 共 **22,594 行**。
- `--screenshot` 契约：Linux 退出码 0 / 1280×860 / **2946 色**；Wine 运行 Windows exe 退出码 0 / 1280×860 / **2947 色**。
- Xvfb :98 + xdotool 走查 10 张证据：`checks/round-14/01…08 + contract-linux.png + windows-wine.png`（详见 `checks/CHECK_REPORT.md` 第 18 章）。

## round-15：用户笔刷库持久化（brushes.json）· 曲线控制点拖动修复

### 导入 / 新建笔刷退出后丢失 → `brushstore.rs`（299 行）
- 新增 `store::BRUSHES_NAME = "brushes.json"` 与 `store::brushes_path()`（`SKETCHCRAFT_DATA_DIR` 优先，其次 `$XDG_DATA_HOME/sketchcraft`、`~/.local/share/sketchcraft`；Windows 为 `%APPDATA%\Sketchcraft`）。
- `BrushStore { version: 1, user: [StoredPreset], overrides: [Override], deleted: [String] }`：
  - `StoredPreset { name, group, params: BrushParams（含 dyns 控制源、本轮新增字段）, stamp: Option<StoredStamp> }`；`StoredStamp` 用自写 Base64 存笔尖位图 `w/h/data`（覆盖率字节），**导入的位图笔尖也能跨重启保留**。
  - 内置预设按名称比对：参数被改 → `overrides`；被删除 → `deleted`；非内置（导入/新建/重命名内置）→ `user`，最多保留 250 支。
  - `apply()` 幂等：每次先移除旧的用户预设再重建，不会重复叠加；损坏或字段缺失的 JSON 安全忽略（serde 默认值兜底）。
  - 原子写入（临时文件 + rename），`autosave_brushes` 每 0.8 s 比较 `snapshot_json`，有变化才落盘；正常退出在 `eframe::App::on_exit` 再存一次。
- 启动时 `SketchApp::new` 载入 `brushes.json` 并恢复，非 headless 下若有恢复则 toast「已恢复 N 支自定义 / 导入画笔」。

### 曲线图拖动导致整个窗口跟着鼠标跑
- 根因：`egui::Window` 默认可拖动；`dyn_curve_graph` 用 `allocate_exact_size(size, Sense::hover())` 不捕获指针，在图上按下拖动被窗口当作标题栏拖动。
- 修复：`win_dyn_editor` 加 `.movable(false)`；曲线图在可编辑时用 `Sense::click_and_drag()`（禁用时仍为 hover）。实机验证拖动曲线点后窗口标题栏保持原位。
- 单测 3 项：`brush_store_roundtrip_restores_imported_preset_with_stamp`（含覆盖/删除/位图/幂等 apply）、`brush_store_base64_and_corrupt_files_are_safe`、`brush_params_serde_tolerates_missing_fields`；`cargo test` 共 **105 passed**。
- 实机走查 10 张（`checks/round-15/`）：恢复预设、导入笔刷位图、新建画笔自动保存、曲线加点拖动窗口不动、曲线参数确定写回、重启后仍在（含曲线）。

## round-16：Sketchbook `.skbrushes` 参数完整导入（以原版实测与 SQLite 存储为准）

### 原版实测（Sketchbook Pro 9.4.7.0 on Wine 12）
- 在 `/opt/wine12/bin/wine` 下启动原版（系统 wine 9.0 启动即崩；启动时依次关闭 mono 提示与「上次未正常退出 → 不恢复」对话框）。
- 把用户的 `基本.skbrushes`（ZIP：1 个 XML + 21 组 PNG 图标 + 27 个 TIFF 笔尖）作为命令行参数打开 → 原版自动安装，Brush Library 底部出现新分组 **「基本」21 支**（证据 `checks/round-16/01-original-brush-library-basic.png`）。
- 打开原版 Brush Properties（`02`–`04`）：**Basic** 页 = Pressure（Size/Opacity/Flow with Light/Heavy Pressure 5 项）+ Stamp（Spacing 等）；**Advanced** 页 = Rotation（角度 0..360）、**Rotation Dynamics**（Off/随笔画/随倾斜）、Scaling Percentage、**Nib**（Edge Soft↔Sharp、Shape、Texture）、**Randomness**（Size/Opacity/Flow/Rotation/Spacing）。
- 原版把导入结果写入 `%APPDATA%\Sketchbook, Inc\Sketchbook Pro\9.0\UserBrushes_v103.sqlite3` 的 `CustomBrush` 表（21 行、59 列）；作为映射对照的「标准答案」：
  - `maximumRadius / minimumRadius`（= XML maxRadius/minRadius）、`maximumFlow / minimumFlow`（= XML brushParameters maxOpacity/minOpacity，即 **Flow**）、`maximumStrokeOpacity / minimumStrokeOpacity`（= XML strokeParameters，即 **Opacity**）、`flowJitter`（= XML opacityJitter）、`rotationJitter`、`radiusJitter`、`strokeOpacityJitter`、`spacingBias`、`squish`、`angle`、`hardness`、`tiltFactor`、`rotateToStroke`（0 固定 / 1 随笔画 / 2 随倾斜）、`textureType`/`texture`（textureType=1 时存文件名去扩展名小写）、`extraParams={"strength":…}`、`mediaType`（2147483647 custom、20 Smudge、12 Blur、13 Sharpen、6 Eraser）、`stampBlendType`（0 normal、2 smudge、3 eraser）。

### `skbrushes.rs` 重写（469 行）：XML → SketchCraft 模型
| XML / 原版字段 | SketchCraft 字段 | 说明 |
|---|---|---|
| `group displayName`（空则 group name） | `BrushPreset.group` | 导入后画笔库出现「基本」等动态分组（`brush::preset_groups_with`） |
| `personalized name`（空则 brush name） | 预设名 | 与原版一致 |
| `customBrush type/name` | `stamp` | 支持 shape/texture；type=off 无位图 |
| `maxRadius` / `minRadius` | `size = 2×maxRadius`、`pressure_size_min = min/max` | 差 ≤2% 视为无压感（=1.0）；size 夹 2..500 |
| `maxStrokeOpacity` / `minStrokeOpacity` | `opacity`、参与 `pressure_alpha_min` | 原版 Opacity 组 |
| `brushParameters maxOpacity/minOpacity` | `flow`、参与 `pressure_alpha_min` | 原版 Flow 组；轻压 alpha = minFlow·minStroke / (maxFlow·maxStroke) |
| `opacityJitter` | `flow_jitter`（夹 0..1） | 原版 Flow Randomness |
| `radiusJitter` | `size_jitter` | Size Randomness |
| `rotationJitter`（度） | `angle_jitter = 度/90` | 本引擎角度抖动为 ±90°×j |
| `angle`（0..360） | `angle`（规范到 [-180,180)） | 例：Paintbrush 2 的 196° → -164° |
| `squish` | `roundness` | |
| `hardness` + `profile` | `hardness` + `tip_shape` | `profile=airbrush` → `tip_shape=3`（柔边）且硬度夹 ≤0.35 |
| `rotateToStroke=true` | `rotation_motion=1`（随笔画） | 新字段 |
| `tiltType=1/2` | `rotation_motion=1/2`（随笔画/随倾斜） | 新字段 |
| `tiltFactor` | `tilt_factor`（0.25..4） | 新字段；随倾斜时笔尖按倾斜方位偏转 `(1-tilt)·tiltFactor` |
| `useStrokeTimer` | `continuous` | 连续喷绘 |
| `autoCleanStrokeTip` | `taper_out = 0.45` | 收笔自动收尖 |
| `wetness > 0.2` | `watercolor_edge = wetness×0.5` | |
| `stampBlendStyle` / `mediaType` | `blend`、`smear`、`mix` | smudge/eraser 由 stampBlendStyle 或 mediaType 判定；`strength→smear`、`blending→mix` |
| Blur / Sharpen | Smudge 近似 / Paint 近似，`approximated=true` | toast 与 CSV 提示「其中 2 支为近似实现」 |
- UI 适配：角度滑块改为 -180..180；间距滑块上限放宽到 2.0（`无压感硬圆` 1.6 / `压感圆` 1.1）；基本页「笔锋与形状」新增 **旋转动态** 下拉与 **倾斜灵敏度** 滑条；分组标签/下拉/画笔库全部改为动态读取 `preset_groups_with`；导入 toast 显示带位图数量与近似数量，并自动切到导入的分组。
- 逐项核对：真实 `基本.skbrushes` 解析 21 支，与原版 SQLite 的 radius/flow/opacity/hardness/spacing/squish/angle/jitter/rotateToStroke/tiltFactor/blend 等字段 **21/21 一致**（仅两支持同名「自定义画笔」对照时顺序互换）。
- 本轮新增单测 3 项：`skbrushes_maps_rotation_tilt_and_media_like_sketchbook_user_pack`（7 支合成样本覆盖 tilt/angle>180/rotateToStroke/smudge-via-stampBlendStyle/Blur/Sharpen/Eraser）、`rotation_motion_follows_stroke_direction`、`rotation_motion_follows_pen_tilt_with_tilt_factor`；`cargo test` 共 **108 passed / 0 failed**。
- 实机走查（`checks/round-16/05`–`14`）：导入 → 出现「基本」21 支与 toast；`brushes.json` 3.56 MB 自动写入（21 user、11 位图笔尖）；重启恢复 toast 与分组；Custom 10011 基本页（大小 50 / 轻压 30、流量 1、硬度 0、笔尖喷枪、圆度 0.66、旋转动态=随笔杆倾斜、倾斜灵敏度 4、流量抖动 1）；无压感硬圆 间距 1.60；试画 Custom 10011 纹理笔触、Wash 涂抹笔触；Windows exe 在 Wine 中原生 `%APPDATA%\Sketchcraft\brushes.json` 恢复「基本」21 支。
- 构建：Linux **15,996,752 B**；Windows **18,754,048 B**；`app/src` 共 **23,622 行**；契约 Linux 2949 色 / Wine 2921 色。
- 仍为近似/未映射的原版参数：Blur/Sharpen 滤镜笔触、纸张纹理逐项参数（scale/depth/contrast/invert/jitter 仅启用时给 grain 0.18）、spacingNoise、strokeOpacityJitter、useMarkerBlend、scaleSaturation、subImageOpacity、strokeBlendMode、dilution、metaParams（尺寸滑条元数据）——本包中这些值均为默认值（0/false/1.0），不影响该包 21 支的表现；详见 `checks/CHECK_REPORT.md` 第 20 章。


## 开源、许可与标注

- **代码许可**：MIT（`LICENSE`）。可自由使用、修改、分发与商用，请保留版权与许可声明。
- **clean-room 声明**：Sketchcraft 参考 Sketchbook Pro 的工作流与操作习惯独立实现；不包含 Autodesk Sketchbook、Clip Studio Paint 的代码、二进制、图标或专有笔刷/纸张素材。
- **字体许可**：`DejaVuSans.ttf` / `DejaVuSans-Bold.ttf` 为 DejaVu Fonts License；`DroidSansFallbackFull.ttf` 为 Apache License 2.0（AOSP）。首次构建由 `build.rs` 自动获取，未随源码提交。
- **用户数据**：画笔库保存在数据目录 `brushes.json`（Linux `~/.local/share/sketchcraft/`，Windows `%APPDATA%\Sketchcraft\`，Android `/data/data/com.sketchcraft.app/files/data/`）；导入的第三方笔刷包（`.skbrushes` / `.abr` / `.sut` 等）归各自版权方所有，不随本仓库分发。
- **本轮功能标注（round-15 / round-16）**
  - `brushstore.rs`：用户/导入画笔（含位图笔尖）持久化、内置覆盖与删除、重启恢复。
  - `dynamics.rs`：CSP 式控制源曲线（6 通道 × 笔压/倾斜/速度/随机），控制源设置对话框。
  - `skbrushes.rs`（round-16 重写）：Sketchbook `.skbrushes` 参数完整导入——动态分组、Rotation（角度 / 随笔画 / 随倾斜）、tiltFactor、Flow/Opacity 双范围、opacity/radius/rotation jitter、squish、hardness/profile、涂抹/橡皮/Blur/Sharpen 近似标记、continuous 与自动收笔。
  - `brush.rs`：新增 `rotation_motion`、`tilt_factor` 与倾斜旋转落点逻辑；`preset_groups_with` 动态分组。

## round-17：真实模糊 / 锐化滤镜笔刷（Sketchbook Blur / Sharpen 不再近似）

### 引擎（`brush.rs`）
- `DabBlend` 新增 `Blur`、`Sharpen`；`BrushParams` 新增 `filter_strength`（0..4，默认 1.0，`brushes.json` 向后兼容）。
- **`blur_single`**：对落点区域做可分离高斯模糊（`gaussian_window`，σ 随笔刷直径与滤镜强度变化，上限 16 px；核半径 2.5σ 上限 32 px；边界按画布边缘钳制；预乘 RGBA 计算），再按「笔尖覆盖度 × 流量/不透明度/压力」混回画布，多次落点可累积成真正的模糊笔触。
- **`sharpen_single`**：反锐化掩模 `dst + amount × (dst − blurred)`（amount = 0.45 + 0.55 × 强度），在**预乘 RGBA（含 alpha）**上计算后解预乘写回，所以：
  - 不透明彩稿上提高边缘对比；
  - 透明图层上柔边笔迹的 alpha 边缘也会变硬（纯黑笔迹 RGB 全 0 不会锐化无效）。
- 选区 `ctx.allowed`、旋转/椭圆笔尖、对称、颗粒与压力流量等管线同涂抹/绘制一致。

### 界面与预设
- 内置预设新增 **「滤镜」** 分组：**模糊**（50 px / 间距 0.3 / 强度 2.0）、**锐化**（40 px / 间距 0.25 / 强度 1.8）；画笔库/左栏缩略图对滤镜笔刷以浅色棋盘格为底显示模糊/锐化效果。
- 画笔调制 ▸ 基本页 ▸「笔触」在 Blur / Sharpen 时显示 **滤镜强度** 滑条（0.2..4.0）。
- 画笔库选择 Blur / Sharpen 预设时工具切到画笔（由落点模式过滤像素，不改动当前颜色）。

### Sketchbook 导入（`skbrushes.rs`）
- `mediaType=blur` → `DabBlend::Blur`、`mediaType=sharpen` → `DabBlend::Sharpen`（不再是涂抹/硬画笔近似）。
- `brushParameters.strength` → `filter_strength`：Blur 14.3 → 4.0（夹取），Sharpen 2.5 → 2.5。
- `is_approximated_media` 恒为 `false`：导入 `基本.skbrushes` 的 toast 只提示 21 支 / 11 支带笔尖图案，不再提示「模糊/锐化为近似实现」。

### 验证
- 单测 **113 passed**（新增 5 项）：`blur_brush_gaussian_softens_hard_edges`、`blur_brush_respects_selection_and_strength`、`sharpen_brush_raises_edge_contrast`、`sharpen_brush_hardens_soft_alpha_edges`、`filter_brushes_are_builtin_and_preview_rendered`；`skbrushes` 映射测试更新 Blur/Sharpen 断言。
- 实机走查（`checks/round-17/` 12 张）：滤镜组与参数（模糊 2.00）、波浪底稿 → 模糊横扫（交叉处出现柔化带）→ 锐化横扫（沿笔画带 2,620 像素变化）、导入基本包（无近似提示、Blur 滤镜强度 4.00 / Sharpen 2.50）、导入 Blur 在画布上实画、重启后「基本」21 支仍在。
- 构建：Linux **16,012,856 B** / Windows **18,603,520 B**；契约 Linux 1280×860 / 2948 色，Wine 1280×860 / 2920 色。

## round-18：导入还原度修正（spacing 步长 · 随机量百分比 · 笔尖亮度 · 原版实测对照）

用户反馈「导入后还是无法完全复现原版调好的笔刷」。本轮把 21 支 `基本.skbrushes` 在 **原版 Sketchbook Pro 9.4.7（Wine 12）逐支实画测量**，定位到 4 个系统性映射错误并修正，剩余差异记录在案。

### 原版实测（同屏同鼠标脚本划线，像素级测量）

| 笔刷（原版参数） | 原版实测 | round-16 映射的问题 |
|---|---|---|
| 无压感硬圆 `spacingBias 1.6`、`maxRadius 14.512` | 线宽 27 px 连续；边缘扇贝周期 **8.15 px** = 0.28 × 直径 = `0.175 × spacingBias × 直径` | 把 `spacingBias` 当直径比例 → 步长 46 px（> 直径）→ 断成点线 |
| Custom 10011 `spacingBias 0.5`、`maxRadius 25`、斜方块笔尖 `designer 13.tif` | 线宽 **26 px** 密实、带纸纹 | 步长 25 px → 斜方块串成珠链（见 `checks/round-16/10`） |
| Hard Airbrush `flow 0.19..0.26`、`opacity 0.33..0.507`、`spacing 1.0` | 单 dab 中心 α = **0.136**（= flow × opacity）；整线中心 α = **0.38** | 单 dab 乘积正确，但步长错误改变了重叠次数 |
| Wash `radiusJitter 3.203125`、Custom 10011 `opacityJitter 2.5` | 半径随机 ±3.2 %、流量随机 2.5 % | 数值被当 0..1 比例并 clamp 到 1.0 → 半径随机缩 85 %、流量抖 80 %，笔触破碎 |
| Heavy Flat Brush 2.tif（峰值 111/255）、Scrathes.tif（199/255） | 笔尖覆盖率保留原值（43 % / 78 %） | `from_rgba_stamp` 对比度拉伸到 0..255 → 变浓 2.3 倍 |

### 修复

- **`skbrushes::params_from_meta`**
  - `spacing = spacing_bias × 0.175`（clamp 0.02..1）：原版 Spacing 以半径为单位且远小于直径——无压感硬圆 1.6 → 28 % 直径（8.13 px 步长），Custom 10011 0.5 → 8.75 %，Hard Airbrush 1.0 → 17.5 %。
  - `size_jitter = radius_jitter / 100`、`flow_jitter = opacity_jitter / 100`（原版 XML 是百分数）。
  - 纸纹启用时 `grain = 0.10`（原版 Custom 10011 单 dab 中心 α ≈ 0.2 的纸纹起伏，整线近实心）。
- **`brush.rs`**：新增 `StampTex::from_rgba_stamp_native`（同透明度/亮度判定，但**不做对比度拉伸**），`skbrushes::load_stamp` 改用它；`.abr / .sut / .gbr` 等其它导入仍用原函数（保持既有行为）。
- **`app.rs::import_brushes_path`**：重新导入同一笔刷包时，同名同组的非内置笔刷**原地更新**（不再追加「名称 (2)」副本）；toast 显示「导入 21 支画笔（更新 N 支，11 支带笔尖图案）」。用户已有旧导入记录时，重新导入 `基本.skbrushes` 即可拿到修正后的参数。
- **`tests.rs`**：更新 `skbrushes` 映射断言（spacing、jitter、grain），新增 `skbrushes_stamp_native_keeps_source_intensity`（111 保持 111、α 218 保持 218、对比函数仍拉伸到 255）。

### 验证

- `cargo test --release`：**114 passed / 0 failed**。
- 实机对照（`checks/round-18/`，原版 Xvfb :97 / Sketchcraft Xvfb :96，同鼠标脚本）：
  - `00-compare-original-vs-sketchcraft.png`：三行对比（Custom 10011 / Hard Airbrush / 无压感硬圆）；
  - `01`–`06` 原版与 Sketchcraft 各自裁剪；
  - `07` 导入后「基本」21 支（Hard Airbrush 30 px）；`08` 画布上的全部试画；`09` 导入 toast。
- 修复前后（Sketchcraft）：
  - Custom 10011 线宽 48 px 实心方块链 → **25 px 连续**（原版 26 px）；
  - 无压感硬圆 点线 → **26 px 连续**（原版 27 px）；
  - Hard Airbrush 线中心 α 0.40（原版 0.38）；
  - Design Pencil 笔触高 8 px（`squish 0.43 × 18.27`）。
- 构建：Linux **16,018,296 B** / Windows **18,524,160 B**；`app/src` 共 **24,197 行**；契约 Linux 1280×860 / 2948 色，Wine 1280×860 / 2950 色。

### 仍存在的差异（如实记录）

- **纸张纹理**：原版 `paperTexture`（`1ba7….tif`，每 dab + 偏移抖动）用程序 grain 0.10 近似，原版线中的细小白色空隙不会逐像素一致。
- **界面「大小」数值**：Sketchcraft 显示直径（=2 × maxRadius），原版「Size」显示 maxRadius 本身（如 Hard Airbrush 原版 14.8 / 我们 30 px）；画布下线宽一致，仅显示约定不同。
- 涂抹（Wash / Blending / Hair）为拖拽色素模型，与原版涂抹的 `strength/blending` 逐参数语义仍有差距；Blur/Sharpen 强度为 0..4 夹取映射。


## round-19：三平台构建（Linux / Windows / Android）· GitHub Actions CI

### 结构变化

- **`src/lib.rs`（新增）**：全部 22 个模块移入库 crate，导出桌面入口 `run_desktop()`（原 `main.rs` 逻辑：`--screenshot` 参数、1280×860 视口/最小尺寸）与 Android 入口 `android_main(app)`。
- **`src/main.rs`**：5 行桌面薄启动器（`sketchcraft::run_desktop()`）。
- **`Cargo.toml`**：
  - `[lib] crate-type = ["cdylib", "rlib"]`（Android 用 cdylib）+ `[[bin]] sketchcraft`（桌面）；
  - `eframe` 按目标选特性：桌面 `default_fonts + glow + x11`（原有），Android `default_fonts + glow + android-native-activity`；Android 额外直接依赖 `winit 0.30`（`default-features = false`，取 `AndroidApp` 类型）；
  - `[package.metadata.android]`：`package = "com.sketchcraft.app"`、`apk_name = "sketchcraft"`、`build_targets = [aarch64-linux-android, armv7-linux-androideabi, x86_64-linux-android]`、`min_sdk_version = 26`、`target_sdk_version = 34`、`label = "Sketchcraft"`（NativeActivity，`android:hasCode="false"`）。
- **`android_main`**：把 `app.internal_data_path()/data` 设为 `SKETCHCRAFT_DATA_DIR`，`brushes.json` / `settings.json` / 自动保存快照全部落在应用私有目录，无需存储权限。

### GitHub Actions（`.github/workflows/build.yml`）

| Job | Runner | 内容 | 产物 |
|---|---|---|---|
| `linux` | ubuntu-22.04 | `cargo test --release --locked`（114 tests）+ `cargo build --release --locked` | `sketchcraft-linux-x86_64` + SHA256 |
| `windows` | ubuntu-22.04 | `x86_64-pc-windows-gnu` + `gcc-mingw-w64-x86-64` 交叉编译 | `sketchcraft-windows-x86_64.exe` + SHA256 |
| `android` | ubuntu-22.04 | JDK 17；Android SDK platform 34 + build-tools 35；NDK r27c；`cargo install cargo-apk --locked`；CI 临时 keystore 签名；`cargo apk build --release --locked --lib` | `sketchcraft-android.apk` + SHA256 |
| `release` | ubuntu-22.04 | 下载全部 artifacts，刷新 GitHub Releases 的 `continuous` 预发布（`gh release upload --clobber`） | 免登录下载的公共 Release 资产 |

- 触发：`push main`、`push tag v*`、`pull_request`、`workflow_dispatch`。
- 两个踩坑记录（已在 workflow 中处理）：
  - cargo-apk 0.11 调用 `zipalign -P 16`，**build-tools 34 不支持 `-P`**，需要 ≥ 35（workflow 安装 `build-tools;35.0.0`）；
  - crate 同时有 bin 与 cdylib 时必须传 `--lib`，否则签名后 cargo-apk 在 artifact 选择处 panic（`Bin is not compatible with Cdylib`）；APK 输出在 `target/release/apk/sketchcraft.apk`。

### 本地实测（2026-01-01）

- **单测**：`cargo test --release` → **114 passed / 0 failed**；`app/src` 共 **24,248 行**。
- **Linux 桌面**：`16,023,072 B`；`--screenshot` 契约 1280×860 / **2948 色**（`checks/round-19/contract-linux.png`）。
- **Windows**：交叉编译 `18,520,576 B`；Wine 12 运行 `--screenshot` 1280×860 / **2950 色**（`contract-windows-wine.png`）。
- **Android**：`cargo apk build --release --lib` → **19,182,084 B** 签名 APK：
  - `aapt2 dump badging`：`package com.sketchcraft.app`、`minSdk 26`、`targetSdk 34`、`launchable-activity android.app.NativeActivity`、`native-code: 'arm64-v8a' 'armeabi-v7a' 'x86_64'`；
  - 内容：`lib/arm64-v8a/libsketchcraft.so` 13,294,720 B、`lib/armeabi-v7a` 11,487,328 B、`lib/x86_64` 14,217,808 B（未压缩大小），三个 .so 均导出 `ANativeActivity_onCreate` 与 `android_main`；
  - `apksigner verify` 通过（CI 测试证书 `CN=Sketchcraft CI, O=Sketchcraft, C=CN`）。
- 触摸输入：egui-winit 将单指触摸模拟为左键指针（`on_touch` → `PointerButton` 模拟），因此 Android 上可直接触屏绘画与点按界面。

### 仍存限制（Android）

- 沙箱中没有 Android 真机/KVM 模拟器，**仅验证了交叉编译、APK 打包、签名与导出符号**，尚未在设备上启动运行。
- 界面沿用 1280 宽的桌面浮动布局（工具栏、面板、Puck 坐标），手机竖屏下不会自动重排；`Ctrl+…` 快捷键与自绘文件对话框的键盘输入需要外接键盘/软键盘，触屏体验仍待专门适配。
- CI 产生的 APK 用临时自签名证书；后续版本要覆盖安装需同一证书（可在仓库 Secrets 中配置自己的 keystore 并注入 `CARGO_APK_RELEASE_KEYSTORE` / `_PASSWORD`）。

## round-20：「自定义画笔」与原版效果不同（同名笔刷重导入 + 散点形状笔尖软边）

### 现象与根因

- 用户反馈：`基本.skbrushes` 里的「自定义画笔」在原版 Sketchbook Pro 是深色浓实的软边粗线，在 Sketchcraft 里是带散点颗粒的浅色烟状笔触。
- **根因 1（重导入按显示名匹配）**：基本包里有**两支同名「自定义画笔」**——`Custom 10574`（smudge 涂抹，`8EF4…tif`）与 `Custom 10569`（airbrush 散点形状，`Paintbrush 2.tif`）。round-18 的「同名同组原地更新」按显示名定位：首次导入得到「自定义画笔」+「自定义画笔 (2)」；再次导入时 Custom 10569 也按名字命中第一支，把涂抹笔覆盖成散点喷枪参数。
- **根因 2（散点形状笔尖未抹平）**：`Custom 10569` 的 `textureImageType=shape` 笔尖（1024×1024 散点图，均值覆盖率 0.1025）在 Sketchcraft 逐纹素双线性采样，画到 ~72 px 直径时每个屏幕像素只读到几个纹素 → 颗粒状、边缘毛躁、中心饱和不足；原版是把图案在直径上抹平的平滑浓实软边圆盘。

### 代码改动

- **`src/skbrushes.rs`**：`Meta` 新增 `xml_name`（`<brush name>` 原始名）、`texture_image_type`、`hardness_edge`；`ImportedBrush.source_id` 写入 `xml_name`；`params_from_meta` 计算 `stamp_edge`：仅当 `profile=airbrush`、非 smudge/eraser、`textureImageType=shape`（或 `hardnessEdge=true`）且 `hardness<0.995` 时置 1（Hair 涂抹、`texture` 型 Custom 10011、hardness 1.0 保持 0，不回归 round-18）。
- **`src/brush.rs`**：`BrushParams.stamp_edge`；`StampTex` 记录 `mean_cov()`（保留 2× box-filter mip 链 / `sample_lod`）；`single_dab` 在 `stamp_edge==1` 时取 `cov = min(mean_cov × 2.5, 1) × f(d)`，`f(d) = 0.06 + 0.94·(1-d)^1.55·(1 + 0.85·(1-d)^4)`。原版实测：单 dab 中心 α≈0.64、整线径向 α 0.99/0.75@0.4/0.62@0.5/0.49@0.6/0.30@0.8/0.22@0.9/0.13@0.95、线宽 68 px。
- **`src/brushstore.rs`**：`StoredPreset.source_id`（`#[serde(default)]`，旧 `brushes.json` 兼容为空）。
- **`src/app.rs`**：`SketchApp::reimport_pos`（pub(crate)）按 `(group, source_id)` 定位重导入目标，仅旧数据（`source_id` 空）回退同名同组匹配；新导入笔刷写入 `source_id`。
- **`src/tests.rs`**：新增 5 项测试（shape airbrush 映射与排除条款、同名 zip 两个 `source_id`、`reimport_pos` 精确匹配、`source_id` 持久化与旧 JSON 兼容、`stamp_edge` 单 dab 软衰减曲线）。
- **`ci/build.yml`**：`cargo apk build --release --locked --lib` → `cargo apk build --release --lib`（cargo-apk 0.11 不接受 `--locked`）。

### 实测与构建（2026-01-02）

- `cargo test --release`：**119 passed / 0 failed**；`app/src` 共 **24,627 行**。
- Sketchcraft（Xvfb :96，基本包 dump 后「自定义画笔 (2)」size 71.88 / spacing 0.035 / hardness 0.1 / stamp_edge 1）：整线最大 α 0.87；径向 α（d：实测 vs 原版）：0.22→0.83 vs 0.88、0.33→0.79 vs 0.82、0.45→0.71 vs 0.75、0.56→0.60 vs 0.62、0.67→0.45 vs 0.49、0.78→0.30 vs 0.30、0.89→0.14 vs 0.22；线宽 ~68 px（原版 68 px），无散点颗粒。
- 对照图：`checks/round-20/00-compare-original-vs-sketchcraft.png`；库列表（两支「自定义画笔」并存）：`03-sketchcraft-library-two-custom-brushes.png`。
- Linux 桌面 `15,888,512 B`、契约 1280×860 / 2957 色（`contract-linux.png`）；Windows `18,631,680 B`、Wine 12 契约 1280×860 / 2949 色（`contract-windows-wine.png`）；Android APK `19,141,124 B`（三 ABI，签名证书 SHA-256 `451baf7b…55bd` 不变）。

### 旧笔刷库处理

- round-19 及以前保存的 `brushes.json` 中，两支「自定义画笔」已按名覆盖成同一散点参数且 `source_id` 为空。重新导入 `基本.skbrushes` 后：`自定义画笔` 恢复为 Custom 10574 涂抹版；旧「自定义画笔 (2)」无 `source_id` 且名字不匹配，会新增「自定义画笔 (3)」（散点喷枪版）——删除旧的「自定义画笔 (2)」即可（或直接删 `brushes.json` 后重新导入一次，最干净）。
- 仍存差异：中心 α 0.87 vs 原版 0.99、r=0.89 处 0.14 vs 0.22；其余逐点贴合。
