# ArkeRDP — 参考 Arke 架构与视觉风格的 Windows 远程桌面管理器

突破 Windows 自带 `mstsc.exe` 仅保存最近 10 条连接记录的限制，基于 **Rust + GPUI**（与 `Koimsurai/Arke` 同源 UI 框架与分层架构）实现。

## 架构分层

- `crates/core` (`rdp-core`)：纯领域模型（无限连接配置、分组、标签、分辨率模板）、模糊检索与排序、`.rdp` 文件解析/导出、JSON 持久化（`%LOCALAPPDATA%\ArkeRDP\`）。
- `crates/platform` (`rdp-platform`)：Windows 原生能力封装：
  - `credential.rs`：DPAPI (`CryptProtectData`/`CryptUnprotectData`) 本地加密存储密码 + 同步写入 Windows 凭据管理器 (`TERMSRV/<host>`)。
  - `registry.rs`：自动读取注册表 `HKCU\Software\Microsoft\Terminal Server Client\Default` (`MRU0`..`MRU9`) 与 `Servers` 迁移历史连接。
  - `probe.rs`：后台并发 TCP 端口连通性与延迟测速。
  - `rdp_embed.rs`：通过 `atl.dll` (`AtlAxWin`) 将原生 `MsRdpClient` ActiveX 控件以子 `HWND` 嵌入 GPUI 多标签页视口，弹窗或切页自动隐藏以防遮挡。
  - `mstsc.rs`：一键生成临时 `.rdp` 并拉起原生 `mstsc.exe` 独立窗口/全屏。
  - `picker.rs`：Windows 原生 `.rdp` 导入/导出文件对话框。
- `crates/ui` (`rdp-ui`)：复刻 `arke-ui` 的双层色板（`LIGHT` / `DARK` / `GRAY`）、语义令牌（`frame` / `paper` / `card` / `surface` / `overlay` / `signal`）、圆角与密度规范（`r_4` / `r_8` / `r_12`）、`Segoe UI Variable Text` + `Cascadia Mono` 等宽字体及 `TextInput` 控件。
- `crates/app` (`rdp-app`)：主工作区、可折叠侧边栏（`Ctrl+B`）、列表/卡片双视图、右侧属性检查器、内嵌多标签 RDP 会话视图、`Ctrl+K` 命令面板与设置页。

## 编译与运行

### 前置依赖
1. **Rust 工具链**（已安装 `rustc 1.100.1` / `cargo 1.100.1`）
2. **MSVC C++ 链接器与 Windows SDK**：在 Visual Studio Installer 中为 **Visual Studio Community** 勾选安装 **“使用 C++ 的桌面开发”**（安装时需先关闭正在运行的 `devenv.exe`）。

### 编译命令
```powershell
cargo build --release
cargo run -p rdp-app
```

## GitHub 自动发版与在线更新

- 工作流 [.github/workflows/release.yml](.github/workflows/release.yml)：向仓库推送 `v*` 版本标签（如 `git tag v0.1.0 && git push origin v0.1.0`）时，GitHub Actions 自动运行测试、编译 Windows x64 Release 可执行文件并发布到 GitHub Releases。
- 应用内置 `WinHttp` 更新器（自动遵循 Windows 系统代理）：启动时自动检测 `mrzhangpng/arkerdp` 最新 Release，也可在 **“外观与设置 → 版本与 GitHub 在线更新”** 中一键下载替换当前 `.exe` 并自动重启。

