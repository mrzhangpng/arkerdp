# ArkeRDP Wiki

欢迎来到 **ArkeRDP** 项目文档中心。ArkeRDP 是一款参考 [`Koimsurai/Arke`](https://github.com/Koimsurai/Arke) 分层架构与设计系统的 Windows 远程桌面管理器，使用 **Rust + GPUI** 编写，旨在彻底解决 Windows 原生 `mstsc.exe` 仅保存最近 10 条连接记录的痛点。

## 文档导航

- **[使用指南与快捷键](User-Guide.md)**：首次导入、内嵌多标签 vs 外置 `mstsc`、一键去重、状态筛选、分组维护与全套快捷键。
- **[架构与视觉规范](Architecture.md)**：4 个 Crate 的单向依赖拆分、GPUI DirectComposition 视口宿主原理、DPAPI 凭据存储与 Arke 设计令牌体系。
- **[编译与发版指南](Build-and-Release.md)**：本地 Windows 编译环境搭建、图标生成脚本、GitHub Actions 自动发版（`v*` 标签）与在线升级原理。
- **[常见问题排查](Troubleshooting.md)**：内嵌画面显隐机制、窗口缩放/全屏说明、内存占用与独立进程模式对比、系统代理更新说明。
