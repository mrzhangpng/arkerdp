<p align="center">
  <img src="crates/app/assets/arkerdp.png" width="96" alt="ArkeRDP logo">
</p>

<h1 align="center">ArkeRDP</h1>

<p align="center">
  <b>参考 Arke 架构与视觉风格的 Windows 远程桌面（RDP）管理器</b><br>
  突破系统 <code>mstsc</code> 默认仅保留 10 条历史记录的限制，基于 Rust + GPUI 构建。
</p>

<p align="center">
  <a href="docs/wiki/Home.md">Wiki 文档首页</a> ·
  <a href="docs/wiki/User-Guide.md">使用指南与快捷键</a> ·
  <a href="docs/wiki/Architecture.md">架构与视觉规范</a> ·
  <a href="docs/wiki/Build-and-Release.md">编译与发版</a> ·
  <a href="https://github.com/mrzhangpng/arkerdp/releases">下载 Releases</a>
</p>

## 核心特性

- **无限连接存储**：本地 JSON 持久化（`%LOCALAPPDATA%\ArkeRDP\`），首次启动自动导入注册表 `HKCU\Software\Microsoft\Terminal Server Client` 历史记录与用户名提示。
- **双模 RDP 连接**：支持同窗**内嵌多标签页**（ActiveX `MsRdpClient` + 自有 `WS_POPUP` 宿主窗口，支持动态分辨率与全屏），也支持一键弹出原生 `mstsc.exe`（窗口自动最大化 / 全屏 `/f`）。
- **DPAPI 加密凭据**：使用 Windows `CryptProtectData` 本地加密保存密码，并自动同步至 Windows 凭据管理器（`TERMSRV/<host>`）实现免密直连。
- **高效运维工具**：并发 TCP 3389 延迟测速（`F5`）、状态筛选（全部 / 隐藏离线 / 仅在线 / 仅离线）、一键去重（自动合并标签与收藏）、分组管理、`.rdp` 批量导入/导出。
- **Arke 视觉设计**：Light / Dark / Dark Gray 三套主题、Windows 11 Mica 材质与 DWM 深色适配、10 套强调色、可折叠侧边栏（`Ctrl+B`）、`Ctrl+K` 命令面板。
- **单实例 & 在线升级**：命名互斥锁防多开并前置唤醒已有窗口；内置 `WinHttp` 更新器直连 GitHub Releases 一键下载替换重启。

## 编译与运行

```powershell
cargo test --workspace
cargo build --release -p rdp-app
# 输出位于 target\release\arkerdp.exe
```

更多说明请查阅完整文档：[docs/wiki/Home.md](docs/wiki/Home.md)。
