# 常见问题排查

## 1. 为什么在“外观与设置”无法立即开关 Mica 透明特效？
GPUI 窗口的 `WindowBackgroundAppearance::MicaBackdrop` 在窗口创建时向 DWM 注册，因此**启用或关闭系统 Mica 材质需重启应用生效**；而主题色（浅色 / 深色 / 深灰）和 DWM 深浅底色会即时切换。

## 2. 为什么内嵌多个 RDP 会话时内存比空载时高？
- 空载主程序仅占用约 90~115 MB 内存。
- 使用**内嵌多标签模式**时，Windows 的 `mstscax.dll` ActiveX 会在 `ArkeRDP` 同一进程内分配高分辨率离屏帧缓冲与安全通道内存（而外置 `mstsc.exe` 时这部分内存计入独立的 `mstsc.exe` 进程）。
- ArkeRDP 已默认关闭 `mstscax` 大体积持久化位图缓存，并在关闭标签页时主动回收工作集内存。如需同时连接多台 2K/4K 主机且关注主程序常驻内存，建议采用 **mstsc 窗口** 模式。

## 3. 为什么双击 `arkerdp.exe` 不会再打开第二个窗口？
为避免多开浪费 GPU/内存资源并防止配置文件写冲突，ArkeRDP 使用 Windows 命名互斥锁 `Local\ArkeRDP_SingleInstance` 实现单实例保护：重复运行会自动唤醒并前置已有窗口后退出。

## 4. 在线更新提示网络连接失败怎么办？
ArkeRDP 内置更新器采用 `WinHttp` 的 `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY` 模式，会自动跟随 Windows “系统代理”设置。请确认本机系统代理可正常访问 `api.github.com` 与 `github.com` 下载节点，或直接点击“打开 GitHub Releases”手动下载最新 `.exe` 替换。
