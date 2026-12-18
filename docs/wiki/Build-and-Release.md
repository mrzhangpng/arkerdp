# 编译、图标生成与自动发版

## 1. 本地开发环境要求

- **Rust 工具链**：`rustc >= 1.100`（Edition 2024，`x86_64-pc-windows-msvc`）
- **Visual Studio 桌面 C++ 工具链**：需要 MSVC `link.exe` 及 Windows 10/11 SDK（含 `rc.exe` 资源编译器）

### 编译命令

```powershell
# 运行核心单元测试（rdp-core + rdp-platform）
cargo test --workspace

# 编译开发版
cargo build -p rdp-app

# 编译正式版（启用 LTO 与调试符号裁剪，输出至 target\release\arkerdp.exe）
cargo build --release -p rdp-app
```

## 2. 图标资源重新生成

应用图标源文件位于 `crates/app/assets/`（`arkerdp.svg`、`arkerdp.png`、`arkerdp.ico`、`arkerdp.rc`），由 `crates/app/build.rs` 通过 `embed-resource` 自动嵌入可执行文件。若需修改图标并重新生成多分辨率 `.ico`（16~256px）：

```powershell
powershell -ExecutionPolicy Bypass -File tools\gen_icon.ps1
```

## 3. GitHub 自动发版流程

仓库已配置 [.github/workflows/release.yml](../../.github/workflows/release.yml)：

1. 更新需要发布的版本号（同步修改根 `Cargo.toml` 的 `[workspace.package].version`）。
2. 提交代码并推送 `v*` 标签：
   ```bash
   git tag v0.1.1
   git push origin v0.1.1
   ```
3. GitHub Actions 将自动执行测试、编译 `arkerdp-x86_64-windows.exe` 并发布到 GitHub Releases。
4. 用户端启动时或进入 **外观与设置 → 版本与 GitHub 在线更新** 点击“检查更新”，即可一键下载新版本、自动替换本地 `.exe` 并重启生效。
