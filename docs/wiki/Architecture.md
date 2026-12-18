# 架构与视觉规范

ArkeRDP 严格借鉴 `Koimsurai/Arke` 的单向向下依赖拆分原则：高层次 Crate 负责业务编排与窗口状态，低层次 Crate 专注模型、系统适配与设计令牌，避免循环依赖与 UI 线程阻塞。

## 1. Crate 分层结构

```
rdp-app       (主窗口、侧栏、标签页、检查器、命令面板、设置页)
  ├── rdp-ui       (Arke 风格主题色板、标尺、字体角色、TextInput 控件)
  ├── rdp-platform (ActiveX RDP 宿主、mstsc 启动、DPAPI/凭据管理器、注册表导入、TCP 测速、WinHttp 更新器)
  └── rdp-core     (连接模型、分组/标签、过滤排序、去重合并、.rdp 解析导出、JSON 持久化)
```

- **`rdp-core`**：零窗口/OS API 依赖，所有单元测试可在纯 Rust 环境下毫秒级运行。
- **`rdp-platform`**：
  - `rdp_embed.rs`：由于 GPUI 在 Windows 上启用 `WS_EX_NOREDIRECTIONBITMAP` + `DirectComposition` 合成，普通 `WS_CHILD` ActiveX 子窗口会被合成层遮挡；因此采用**所属主窗体的无边框 `WS_POPUP` 容器窗口（`ArkeRdpViewportHost`）** 承载 `atl.dll`（`AtlAxWin`）与 `MsRdpClient`（`IDispatch` 晚绑定），通过 `ClientToScreen` 与 `observe_window_bounds` 实时对齐，并在切页、最小化或打开模态弹窗时自动隐藏。
  - `credential.rs`：使用 `CryptProtectData`（当前用户作用域）将密码加密写入 `%LOCALAPPDATA%\ArkeRDP\secrets.dpapi.json`，并在启用同步时写入 Windows 凭据管理器 `TERMSRV/<host>`。
  - `updater.rs`：直接调用 `winhttp.dll`（`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`），自动识别系统代理与 302 跳转。

## 2. Arke 风格视觉令牌（`rdp-ui`）

- **三套内置主题**：`Light`（`#f3f3f3` / `#fbfbfb`）、`Dark`（`#101012` / `#18191b`）、`Dark Gray`（`#1c1c1c` / `#272727`），切换时同步调用 `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)` 保证 Windows 11 Mica 底色与主题一致。
- **强调色自适应**：提供 Arke 橙（`#c2410c`）等 10 套预设，深浅主题下按 WCAG ≥ 4.6:1 对比度自动微调明度。
- **字体与圆角标尺**：界面字体 `Segoe UI Variable Text`（开启等宽数字 `tnum`），IP/端口/延迟使用 `Cascadia Mono`；圆角遵循 `r_4` / `r_8` / `r_12` 外减内距规则。
