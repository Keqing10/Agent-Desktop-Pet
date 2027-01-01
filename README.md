# agent-desktop-pet

**简体中文** | [English](./README.en.md)

基于 **Rust + Win32 原生分层窗口** 的轻量 AI 桌面宠物，复用 [CrossPet](https://github.com/lokicorvus/crosspet) 的 60 种 Q 版动作立绘（共 229 张 WebP，按需加载 + 8 帧 LRU 缓存上限）。可同时联动 [Orca](https://github.com/stablyai/orca) 与原生 AI 编程客户端，实现状态动画切换、工作态发光旋转加载环、自然待机眨眼/微表情/休眠、贴边偷看、情绪链互动、节日问候与双击跳转。

> 本项目参考了 macOS 原生桌宠仓库 [**Rocky-Coding/orca-desktop-pet**](https://github.com/Rocky-Coding/orca-desktop-pet)，角色立绘来自 [**lokicorvus/crosspet**](https://github.com/lokicorvus/crosspet)。

## 特性

- **原生分层窗口 & 工作态指示环**：无边框透明置顶，支持多屏拖拽与显示器中线自动镜像（贴边姿态不镜像）；工作时右上角显示按活动着色的抗锯齿发光旋转加载环并伴随轻微节拍律动，系统托盘同步显示全局状态点。
- **丰富互动与情绪链**：悬停上浮并切为 `倾听`（贴边时切为偷看）；单击触发 `摸头` 等随机台词；连戳递进触发 `惊讶 → 转晕 → 烦躁 → 气鼓鼓 → 红温 → 闹别扭`，间隔轻点可 `被哄 → 原谅`；双击跳转当前活动窗口并清除未读绿点；支持启动时段/节日问候、托盘“全体点名”及退出告别。
- **待机生命感 & 极致轻量**：空闲时轻柔呼吸、自然眨眼与随机微表情，久置后依次进入 `困倦` 与 `睡觉`；每个可见宠物最多缓存 8 帧位图（`Idle` 常驻），隐藏后立刻释放内存；悬停按 **`Ctrl + 滚轮`** 可实时无损缩放（64–300 逻辑像素）。
- **跨平台解耦**：核心逻辑（`pet-core`）与系统接口（`pet-platform`）同 Windows 实现（`pet-platform-win`）分离。
- **低开销状态同步**：无全盘扫描，仅通过本地 Hook 推送、`mtime`/`size` 门控的只读 SQLite 及增量尾读获取状态。

## 客户端支持

| 客户端 | 默认角色 | 是否需要插件 / Hook | 同步方式与双击跳转 |
| --- | --- | --- | --- |
| **Orca** | 按 Bot 名匹配 | **不需要** | 只读 SQLite（WAL 门控）；双击 `orca bot chats open --focus` 并前置 |
| **Codex** | GPT | **不需要**（Hook 可选） | 只读 `state_5.sqlite` + JSONL 偏移量增量尾读；双击 `codex://threads/<id>` |
| **DeepSeek Harness** | DeepSeek | **基础状态不需要** | 默认按顶层会话目录 `mtime` 判断工作/完成；配 `dsh-hooks` 可获细分动作 |
| **Antigravity** | Gemini（Claude 模型路由到 Claude） | **需要安装随附 Hook 插件** | `hooks.json` 推送思考/工具/出错/完成（不装仍可双击前置窗口） |
| **Claude Code** | Claude | 按需配置 Hook | 参考 `integrations/claude-code-hooks/` |

多源同时运行时，按优先级展示状态：`出错 > 等你确认 > 工作中 > 未读完成 > 空闲`。Hook 推送的 `工作中` 状态超过 10 分钟无更新会自动回落为空闲，所有状态切换均至少保持 1.5 秒以便看清。

## 目录结构

- `crates/pet-platform`：跨平台接口抽象
- `crates/pet-core`：模型、状态机、配置、资源加载、Hook 服务（`127.0.0.1:17420`）与适配器
- `crates/pet-platform-win`：Win32 窗口、托盘、Tooltip、进程发现、前置窗口与开机自启
- `crates/pet-app`：程序入口与消息循环
- `assets/`：229 张 CrossPet 立绘（4 角色 × 55 通用动作 + 9 专属动作）、透明托盘图标与原始许可声明
- `integrations/`：Antigravity 插件与 Codex / DSH / Claude Code Hook 配置说明
- `scripts/`：插件安装与打包脚本

## 快速开始（Windows）

### 直接下载使用

前往 GitHub Releases 下载 `agent-desktop-pet-*-windows-x64.zip`，解压后直接双击 `agent-desktop-pet.exe` 启动（压缩包已包含 `assets/`、`config.default.toml` 及可选插件脚本，无需安装运行时）。

### 从源码构建

环境要求：Windows 10/11（x64）、Rust（`x86_64-pc-windows-msvc`）及 Visual Studio Build Tools（C++ 工作负载）。

```powershell
# 测试与构建
cargo test --workspace
cargo build --release

# 自检（资源、Hook 服务与客户端探测）
.\target\release\agent-desktop-pet.exe --smoke-test

# 启动（无控制台窗口，常驻系统托盘）
Start-Process .\target\release\agent-desktop-pet.exe
```

- **打包与自动发布**：本地运行 `.\scripts\package-release.ps1` 会生成 `dist\agent-desktop-pet-<version>-windows-x64.zip` 与 `SHA256SUMS.txt`；推送 `v*` 标签（如 `git tag v0.1.0 && git push origin v0.1.0`）会自动触发 `.github/workflows/release.yml` 完成测试、打包并发布 GitHub Release。
- **Antigravity 实时联动（仅使用原生 Antigravity 时需要）**：运行 `.\scripts\install-antigravity-plugin.ps1` 安装 Hook 插件（桥接脚本 `hook-push.mjs` 超时 150ms、失败静默放行）。
- **自定义配置（纯便携）**：首次启动会自动将同目录的 `config.default.toml` 复制为 `config.user.toml`（不写入 `%APPDATA%`）。升级时解压覆盖不会丢失个人配置，卸载直接删除整个文件夹即可。位置、大小、显隐与 Orca Bot 名称会自动保存到 `config.user.toml`。

## 许可、参考与素材来源

本仓库采用**双许可范围**（详见 [`LICENSE`](./LICENSE)）：

- **源代码**（`crates/`、`integrations/`、`scripts/`）：**MIT License**。
  - 设计参考：[Rocky-Coding/orca-desktop-pet](https://github.com/Rocky-Coding/orca-desktop-pet)（Orca 联动规范、交互方式与只读 SQLite 会话状态查询思路）。
- **角色立绘与托盘图标**（`assets/characters/`、`assets/tray-icon.webp`）：**[CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/deed.zh-hans)**（**仅限非商业使用，相同方式共享，不适用 MIT**）。
  - 素材来源：[lokicorvus/crosspet](https://github.com/lokicorvus/crosspet)（未重绘，仅将 Claude 的 `happy-2.webp` / `reading-2.webp` / `pat-2.webp` / `sleeping-2.webp` 统一重命名为 `happy.webp` / `reading.webp` / `pat.webp` / `sleeping.webp`）。
  - 原设署名：GPT 阿巴龙（ZipZipPipe）、DeepSeek 大肥鱼（原型「溟月」上善无形，女仆设定 ZipZipPipe）、Gemini 极其猫与 Claude 大小姐（社区二创）。分享或改编请保留 [`assets/LICENSE.md`](./assets/LICENSE.md) 与 [`assets/ARTWORK.md`](./assets/ARTWORK.md)。

`GPT`、`ChatGPT`、`Codex`、`Gemini`、`Antigravity`、`DeepSeek`、`Claude`、`Orca` 等名称均为各自权利人的商标。本项目为非官方开源工具。
