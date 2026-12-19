# 轻zip · qzip

用 Rust 编写的原生 macOS 压缩软件，当前版本 **仅面向 Apple Silicon（arm64）**。界面基于 **Tauri 2 + 系统 WKWebView**，不包含 Chromium / Electron。

- 中文名：**轻zip**
- 英文名：**qzip**
- 产物：`release/qzip.app`、`release/qzip-1.0.0-arm64.zip`

界面采用 **简约白色主题**（深色模式可用），不使用绿色/蓝色大面积配色；工具栏与文件图标使用彩色线性图标（琥珀、橙、红、蓝、靛、粉）。应用图标为白底圆角方块 + 珊瑚橙归档卡片 + 琥珀/天蓝衬卡 + 深灰拉链，与白色主题一致。主窗口只保留「设置」，每个压缩包在独立的小窗口中打开（一个压缩包一个窗口）。

![压缩包窗口](docs/screenshots/03-archive-light.png)

## GPUI 版本（Rust 原生前端，新）

`gpui-app/` 是使用 **GPUI（Zed 的 Rust GPU UI 框架，Metal 原生渲染）** 重写的新前端，不再使用 WKWebView / HTML / TypeScript；压缩、解压、列表、测试、删除、线程调度等直接复用同一套 Rust 核心模块（`src-tauri/src` 中的 reader / writer / formats / cpu 等）。

- 构建：`cd gpui-app && ./build_app.sh`，产物 `gpui-app/release/qzip-gpui.app`（arm64，约 20 MB，ad-hoc 签名）。
- 支持：打开 ZIP / 7Z / RAR / TAR / GZ / BZ2 / XZ / ZST、文件夹进入与 `..` 返回、点击选择、智能解压 / 解压到…、新建 ZIP / 7Z、测试、删除 ZIP 条目、压缩包信息、默认格式 / 级别 / 同名策略设置；压缩与 7Z 解压使用 CPU 占用自适应多线程。
- 当前 GPUI 版为原生界面 MVP：暂未接入密码输入、拖入/拖出、Finder Sync 右键扩展与多窗口（这些仍由根目录的 Tauri 版本提供）；后续继续在 GPUI 中补齐。

## 窗口结构

### 主窗口：仅设置

应用不带参数启动时，只显示一个简洁的设置窗口（560 × 760）：

- **压缩**：默认压缩格式、默认压缩级别
- **解压**：同名文件默认处理（自动重命名 / 覆盖 / 跳过）、解压完成后自动打开文件夹
- **外观与列表**：主题（跟随系统 / 浅色 / 深色）、在列表中显示隐藏文件
- **文件关联**：说明如何从访达右键打开，并提供「注册文件关联」按钮
- **关于**：轻zip · qzip 版本、架构信息

| 设置（浅色） | 设置（深色） |
| --- | --- |
| ![设置浅色](docs/screenshots/01-settings-light.png) | ![设置深色](docs/screenshots/02-settings-dark.png) |

### 压缩包小窗：独立小窗布局

直接打开压缩包（双击关联、访达右键「打开方式 → 轻zip」、`open -a qzip.app 文件`、拖到 Dock 图标）时，只会为该压缩包创建一个独立小窗（1080 × 700，最小 900 × 600），不会弹出设置窗口。实现上启动后延迟 900ms 才自动创建设置窗口，且自动创建的设置窗口在收到打开文件事件时会被关闭；只有通过「更多 → 设置…」手动打开，或正常启动/点击 Dock 图标且无压缩包窗口时，才显示设置窗口。

- **标题栏**：格式徽标、压缩包名称、加密/分卷标记；可拖动窗口；支持收藏星标
- **工具栏**：打开 / 解压（含下拉）/ 新建 / 添加 / 删除 / 测试 / 查看 / 更多；右侧为搜索、访达、关闭
- **左侧目录树**：可展开/折叠、点击跳转，当前目录高亮
- **右侧文件列表**：`..` 返回上一级、面包屑、列排序、搜索、隐藏文件开关、多选（⌘ / Shift 点击）
- **底部状态栏**：注释/选择信息；文件数、文件夹数、解压后大小、压缩后大小与节省比例
- **右键菜单**：文件/文件夹行、列表空白处、工具栏「更多」和解压下拉都有菜单

同时打开多个压缩包时，会各自拥有独立小窗；点击「关闭」只关闭当前压缩包窗口。

| 目录树导航 | 文本预览 |
| --- | --- |
| ![目录树](docs/screenshots/05-tree-navigation.png) | ![预览](docs/screenshots/06-preview-text.png) |

| 深色模式 | 新建压缩包 |
| --- | --- |
| ![深色](docs/screenshots/04-archive-dark.png) | ![新建](docs/screenshots/07-new-archive.png) |

## 从访达打开（右键「打开方式」）

应用声明了 ZIP、7Z、RAR、TAR、TAR.GZ、TAR.BZ2、TAR.XZ、TAR.ZST、GZ、BZ2、XZ、ZST 与 `.001` 分卷的文档类型。构建脚本在签名后会调用 `lsregister -f` 把 `qzip.app` 注册到 LaunchServices。

- 在访达中 **右键压缩包 → 打开方式 → 轻zip**，即可在独立小窗中打开。
- 若「打开方式」中没有出现轻zip：打开轻zip 的「设置」，点击左下角 **「注册文件关联」**；或把 `qzip.app` 拖入「应用程序」文件夹后启动一次。
- 访达中右键文件夹或文件：顶层直接出现 **用轻zip压缩为 ZIP / 用轻zip压缩为 7Z / 添加到压缩文件 (轻zip)**；压缩包还会出现 **用轻zip打开 / 用轻zip解压到当前文件夹**。若未出现，在 系统设置 → 通用 → 登录项与扩展 → 访达扩展 中启用「轻zip 访达扩展」，或在轻zip「设置」点击「启用访达右键菜单」。
- 如需设为默认打开程序：访达中选中压缩包 →「显示简介」→「打开方式」选择轻zip →「全部更改…」。
- 拖入压缩包到 qzip.app 图标 / Dock 图标也会创建对应的小窗；拖入其他文件到 Dock 图标暂不处理（拖入压缩包窗口可新建压缩包）。

## 功能一览

- **压缩**：ZIP、7Z、TAR、TAR.GZ、TAR.BZ2、TAR.XZ、TAR.ZST，以及单文件 GZ / BZ2 / XZ / ZST。
- **解压**：ZIP、7Z、RAR / RAR5、TAR 全家桶、GZ / BZ2 / XZ / ZST，以及 `.001` 原始分卷（如 `backup.zip.001`）。
- **智能解压**：⌘E 一键解压；单顶层目录自动“去壳”，单文件压缩流直接落在同级目录；多个顶层项目自动建文件夹。
- **选择解压**：选中文件/文件夹后只解压选中项，支持“解压到指定文件夹”对话框、全部/选中范围切换。
- **同名文件策略**：自动重命名、覆盖、跳过。
- **密码保护**：创建 ZIP（AES-256）与 7Z（AES-256，可选加密文件名）；解压加密的 ZIP / 7Z / RAR，支持密码重试。
- **分卷压缩**：10 MB / 50 MB / 100 MB / 500 MB / 1 GB 或自定义大小，生成 `.001`、`.002` … 分卷。
- **追加与编辑（ZIP）**：向已有 ZIP 追加文件/文件夹；从 ZIP 中删除选中条目（保留未删除条目的原始压缩数据）。
- **预览**：图片（PNG / JPEG / GIF / WebP / BMP / SVG 等）、文本/代码（前 256 KB）、二进制十六进制视图；支持复制文本。
- **完整性测试**：逐条解压校验 CRC / 结构，报告“测试通过”或损坏错误。
- **自适应多线程**：任务开始时用 `sysinfo` 采样当前全局 CPU 占用；线程上限取 `std::thread::available_parallelism()` 报告的本机逻辑核心数（无固定 8 线程上限），空闲用满全部核心、负载越高按比例减少（最低 1）。ZIP（多文件时按文件并行，每文件独立压缩后 raw_copy 合并）、7Z 压缩（LZMA2 MT）、TAR.ZST / ZST 压缩（zstdmt）、TAR.XZ / XZ 压缩（liblzma MT）与 7Z 解压（LZMA2 多线程解码）自动并行；结果面板会显示本次使用的线程数。
- **访达右键顶层菜单**：内置 Finder Sync 扩展 `QZipFinderSync.appex`（沙盒签名），在访达右键文件夹或文件时直接显示「用轻zip压缩为 ZIP」「用轻zip压缩为 7Z」「添加到压缩文件 (轻zip)」；选中压缩包时额外显示「用轻zip打开」「用轻zip解压到当前文件夹」。构建脚本自动注册并启用扩展；如未出现，在 系统设置 → 通用 → 登录项与扩展 → 访达扩展 中启用「轻zip 访达扩展」，或在设置页点击「启用访达右键菜单」。同时保留「以 qzip 压缩」快速操作作为备用入口。
- **压缩包信息**：文件数、文件夹数、原始/压缩后大小、压缩率、算法、加密、分卷、注释、安全提示。
- **深色模式**：跟随系统，或固定浅色/深色；压缩包窗口重新获得焦点时会同步最新设置。
- **拖放（拖入）**：从访达拖入压缩包到压缩包窗口直接打开；拖入文件/文件夹打开“新建压缩包”并自动带入；支持拖到 Dock 图标打开压缩包。
- **拖出到访达**：在压缩包窗口中按住文件/文件夹行拖动（移动超过 4px），系统拖拽预览立即跟随鼠标出现；拖到访达、桌面或其他应用松开后，才在后台解压并复制到目标位置（NSFilePromiseProvider，不提前写临时文件）。加密压缩包需先通过预览或解压输入一次密码，再拖出。
- **安全**：解压时自动规范化 `../`、绝对路径等危险条目；默认不覆盖已有文件；符号链接仅在指向目标目录内部时创建。

## 支持格式

| 格式 | 压缩 | 解压 | 加密 | 备注 |
| --- | :---: | :---: | :---: | --- |
| ZIP | ✅ | ✅ | ✅ AES-256 | 可选 Deflate / Zstandard / BZip2 / 仅存储；支持追加、删除、注释 |
| 7Z | ✅ | ✅ | ✅ AES-256 | LZMA2；可同时加密文件名 |
| RAR / RAR5 | ❌ | ✅ | ✅ | 仅解压（内置 unrar 源码，无外部命令依赖） |
| TAR / TAR.GZ / TAR.BZ2 / TAR.XZ / TAR.ZST | ✅ | ✅ | — | 保留权限与修改时间 |
| GZ / BZ2 / XZ / ZST | ✅ 单文件 | ✅ | — | 单文件压缩格式一次只能压缩一个文件 |
| `.001` 分卷 | 生成 | ✅ | 取决于内部格式 | 把分卷按顺序拼接后处理 |

压缩级别：存储（0）、最快（1）、较快（3）、标准（5）、较高（7）、极限（9）。

## 快捷键（压缩包窗口）

| 快捷键 | 作用 |
| --- | --- |
| ⌘O | 在当前窗口打开其他压缩包 |
| ⌘N | 新建压缩包 |
| ⌘E | 智能解压（有选中项时只解压选中项） |
| ⌘F | 搜索当前文件夹 |
| ⌘A | 全选当前列表 |
| 空格 / 回车 | 预览选中文件；选中文件夹时进入 |
| Backspace / Delete | 删除选中的 ZIP 条目（默认先确认，可在设置中关闭） |
| ↑ / ↓（Shift 连选） | 键盘移动选择 |
| ⌘↑ / ← / ⌘Backspace | 返回上一级目录 |
| Esc | 关闭弹窗 / 菜单 / 清除搜索 |

设置窗口：`Esc` 或点击「完成」关闭窗口。

## 技术栈与多窗口架构

- **后端**：Rust（`src-tauri/`），Tauri 2 命令、后台线程任务与事件推送。
  - 压缩/解压：`zip`、`sevenz-rust2`、`unrar`、`tar`、`flate2`、`bzip2`、`xz2`、`zstd`。
  - 窗口管理：tauri.conf 不预建窗口，由 Rust 在 `setup` / `RunEvent::Opened` / `RunEvent::Reopen` 中创建（无压缩包启动时延迟 900ms 创建设置窗口，打开文件时自动关闭自动创建的设置窗口）：
    - `settings` 窗口：主窗口，只加载设置页（`index.html?view=settings`）。
    - `archive-N` 窗口：通过 `index.html?view=archive&archive=<urlencoded path>` 传入压缩包路径，一个压缩包一个窗口；同一路径重复打开时聚焦已有窗口。
  - 同一进程内多窗口共享 `AppState` 任务表；每个窗口只处理属于自己 `jobId` 的进度事件。
  - `tauri-plugin-dragout`（NSDraggingSession + NSFilePromiseProvider）实现原生拖出：拖动开始时立即启动系统拖拽会话，落下时由后台闭包解压到 Finder 给出的精确路径；启动时清理旧的 `qzip-drag` 临时目录。
  - `cpu.rs`：用 `sysinfo` 两次采样全局 CPU 占用（间隔约 120ms），上限为本机逻辑核心数（`available_parallelism`，无固定上限），空闲用满全部核心、负载越高线程越少（最低 1）；各压缩写手按推荐值启用 LZMA2 MT / zstdmt / liblzma MT，7Z 解压调用 `set_thread_count`。
  - 访达右键：`finder-extension/FinderSync.swift` 编译为沙盒 `.appex` 嵌入 `qzip.app/Contents/PlugIns/QZipFinderSync.appex`，构建脚本 ad-hoc 签名并执行 `pluginkit -a / -e use`；扩展把所选路径写入自身沙盒容器的 requests 目录并用 `NSWorkspace.openApplication` 唤起 qzip，Rust 在启动/Reopen 时读取请求并打开带 `new=1&sources=…` 的新建压缩包窗口（或 `extract=1` 解压窗口）。备用 Automator 快速操作写入 `~/Library/Services/以 qzip 压缩.workflow`。
  - `safe_join` / `normalize_entry_path` 防止目录穿越；编辑操作先写临时文件再原子替换。
- **前端**：TypeScript + Vite + 原生 DOM（无前端框架、无 Chromium），手写 SVG 图标（工具栏使用多色图标）、简约白设计系统、浅色/深色主题。
  - 设置页：`renderSettingsPage()`；压缩包窗口：目录树、面包屑、文件列表、预览、对话框、进度与结果面板。
  - 窗口拖动：标题栏使用 `data-tauri-drag-region="deep"`，并在 capability 中启用 `core:window:allow-start-dragging`、`core:window:allow-close`。
  - 拖出：`pointerdown` + `pointermove` 检测拖动，调用 Rust 命令 `start_drag_out`。
- **打包**：Tauri 2 `.app`（仅链接系统 WebKit）；当前构建 arm64，`release/` 下为 ad-hoc 签名后的产物。

### 目录结构

```
.
├── index.html                  # 设置窗口 + 压缩包小窗 两套外壳
├── gpui-app/                   # GPUI 原生前端（Rust，Metal 渲染；新）
│   ├── src/main.rs             # GPUI 界面与操作
│   └── build_app.sh            # 构建 qzip-gpui.app
├── src/                        # Tauri 版前端 TypeScript 与样式（保留）
│   ├── main.ts                 # 设置页、目录树、交互、弹窗、任务流、窗口初始化
│   ├── api.ts                  # Tauri invoke / 事件封装与格式化工具
│   ├── icons.ts                # SVG 图标（含多色工具栏图标）与文件类型映射
│   └── styles.css              # 简约白设计系统与全部界面样式
├── src-tauri/
│   ├── src/
│   │   ├── lib.rs              # 多窗口创建、Tauri 命令、任务调度、菜单、文件打开与 LaunchServices 注册
│   │   ├── reader.rs           # 列表、解压、测试、预览、删除
│   │   ├── writer.rs           # 压缩、追加、分卷、源文件收集
│   │   ├── formats.rs          # 格式识别与能力目录
│   │   ├── progress.rs         # 取消标志、进度、速度/ETA
│   │   ├── model.rs / util.rs / error.rs
│   │   └── main.rs
│   ├── capabilities/default.json
│   ├── tests/fixtures/rar/     # RAR 解压测试夹具
│   ├── icons/                  # 应用图标（.icns / .png）
│   └── tauri.conf.json         # 无预建窗口；文件关联声明；identifier com.phanthy.qzip
├── assets/icon.svg             # 图标源文件（白底 + 珊瑚橙/琥珀/天蓝归档卡片 + 深灰拉链）
├── docs/screenshots/           # 界面截图
├── scripts/build_app.sh        # 一键构建（arm64）、签名、lsregister 注册、打包
├── scripts/mock.html + qa-v3-*.mjs # 浏览器内 UI 测试夹具（不进入安装包）
└── release/                    # 最终产物（qzip.app / qzip-1.0.0-arm64.zip）
```

## 从源码构建

环境要求：Apple Silicon Mac、Xcode Command Line Tools、Node.js ≥ 20.19、Rust stable ≥ 1.90（`aarch64-apple-darwin` 目标）。

```bash
npm install
./scripts/build_app.sh
```

脚本依次执行：前端构建 → `tauri build`（release + thin LTO）→ 复制到 `release/qzip.app` → 写入 `CFBundleDisplayName=轻zip`、`CFBundleName=qzip` → ad-hoc 签名与校验 → `lsregister -f` 注册到 LaunchServices → 生成 `release/qzip-1.0.0-arm64.zip`。

开发模式：

```bash
npm run tauri dev
```

> 本机若无法直连 crates.io，可在 `~/.cargo/config.toml` 配置镜像源（本项目开发时使用了 rsproxy 稀疏索引）。

## 测试

后端单元测试（`cargo test --lib`，5 项）覆盖：

- ZIP（Deflate / Zstd）、7Z、TAR、TAR.GZ、TAR.BZ2、TAR.XZ、TAR.ZST 的压缩 → 列表 → 解压 → 内容校验往返；
- 加密 ZIP（AES-256）与 7Z（AES-256，含文件名加密）的正确密码解压、7Z 头部加密缺密码报错；
- 分卷 ZIP 生成与读取、ZIP 追加、ZIP 删除、文本预览；
- 拖出文件承诺 `extract_entry_to_path`：单文件改名落点、嵌套文件、整个文件夹与缺失条目的错误；
- 路径规范化（`../`、绝对路径、`C:\`）与选择匹配。

此前版本还验证过 RAR 解压、与 `7zz` / `unzip` / `tar` 等工具的双向互操作；当前精简后的测试集不再包含这些用例。

多窗口与文件打开链路已用真实 `.app` 验证：带压缩包参数启动会创建归档小窗并解析归档；运行中通过 `open -a qzip.app 文件` 会由 `RunEvent::Opened` 创建新归档小窗；不带参数启动只创建设置窗口；全程同一进程（1 个进程多窗口）。LaunchServices 注册后 `lsregister -dump` 可见 `com.phanthy.qzip` 声明了 `public.zip-archive` 等类型。

前端 UI 通过 `scripts/mock.html` 在 Chromium 中注入 Tauri IPC 模拟层进行截图与交互回归：先运行 `npx vite --port 1420`，设置页访问 `/scripts/mock.html`，压缩包窗访问 `/scripts/mock.html?view=archive&archive=<urlencoded path>`，再执行 `node scripts/qa-v3-*.mjs`（需要本机安装 Google Chrome）。

## 后续适配计划

当前发布仅包含 **Apple Silicon（arm64）**。后续计划：

1. **多架构 macOS**：增加 `x86_64-apple-darwin` 目标并构建 Universal 2（arm64 + x86_64）通用二进制；前端与后端按架构无关方式编写，构建脚本保留扩展位。
2. **Windows**：压缩/解压核心为纯 Rust，已避免大部分平台专属逻辑；需要补齐平台层适配（资源管理器显示/打开、本地时间转换、权限/符号链接、窗口标题栏与菜单、文件关联注册表、安装包与签名、Windows 拖出（IDataObject）），并为 Windows 增加独立 Tauri 配置与打包流程。
3. **功能**：访达快捷操作、更多归档格式等。

## 已知限制

- RAR 仅支持解压，不支持创建或修改。
- “添加文件”和“从压缩包中删除”目前只支持普通（非分卷）ZIP；ZIP 分卷压缩包不支持直接追加/删除，7Z / TAR 等格式请解压后重新压缩。
- 分卷采用 `.001`、`.002`… 原始分卷格式；尚未生成 ZIP 规范中的 `.z01 + .zip` 分卷。
- 不支持 ALZ、ISO、CAB 等格式；固实 7Z 的选择性解压需要先顺序解码前面的数据（较慢但结果正确）。
- 预览仅覆盖图片、文本与十六进制视图，不解析 Office / PDF 内容。
- 访达顶层菜单依赖 Finder Sync 扩展；若系统未自动启用，需在 系统设置 → 通用 → 登录项与扩展 → 访达扩展 中手动打开「轻zip 访达扩展」。
- 拖入非压缩包文件到 Dock 图标暂不处理；请拖入压缩包窗口或使用工具栏「新建」。
- 拖出采用文件承诺：落下后才解压，因此超大文件/文件夹在松手后需要等待写入完成（Finder 会显示进度）；加密 ZIP 若尚未输入过密码，需先预览或解压一次。
- 多线程范围：GZ、BZ2、TAR、RAR 以及仅含单个文件的 ZIP 仍为单线程（ZIP 的并行以文件为单位，单文件 Deflate 流本身无法拆分）；7Z、ZST/ZST.TAR、XZ/XZ.TAR、多文件 ZIP 压缩与 7Z 解压为多线程。线程数在任务开始时采样一次，任务进行中不会动态增减。
- 当前版本仅支持 Apple Silicon（arm64），尚未提供 Intel / Universal 2 或 Windows 构建。
- 未做 Apple Developer ID 公证；发布给其他用户时建议使用自己的 Developer ID 重新签名与公证。

## 许可证

Apache License 2.0，见 [LICENSE](LICENSE)。
