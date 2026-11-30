[English](README.md) | [日本語](README.ja.md) | **简体中文** | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet 是适用于 Windows、Apple Silicon Mac 和 Linux 的工具，它把 AI 代理的文件和文件夹删除统一交给专用的 CLI 和 MCP 服务器，以减少清理因 `blocked by policy` 而中断的情况。统一做法是：被允许的删除从一开始就交给 Prunlet。

文件和文件夹通常会移入操作系统的回收站。Prunlet 不保存文件操作记录，恢复交由操作系统处理。它作为独立应用安装，也可以按需把 MCP 服务器、CLI 和钩子注册到各个 AI 工具中。不会跟随链接目标。发布者为 Kagayoi。

## 应对 `blocked by policy`

被允许的删除从一开始就交给 CLI，而不是使用 `Remove-Item` 或 `rm`。[详情](docs/readme/blocked-by-policy.md)

## 安装与更新

Windows：用 PowerShell 7 运行安装程序，它会验证签名清单并自动更新。[Windows](docs/readme/install-windows.md) · [Mac 和 Linux](docs/readme/install-mac-linux.md) · [安装程序验证与自动更新](docs/readme/windows-update-verification.md) · [安装程序清理](docs/readme/windows-install-cleanup.md)

注册到 AI 工具：[MCP 主机](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [初始配置](docs/readme/initial-configuration.md)

## 使用

- [文件删除与恢复](docs/readme/file-deletion.md)：配合 `--paths-file` 使用 `delete [--dry-run] [--recursive]`。[输入与上限](docs/readme/file-deletion-input.md) · [结果与恢复](docs/readme/file-deletion-results.md)
- [等待占用中的文件](docs/readme/delete-queue.md)：`delete-queue` 及其状态查询。
- [注册表删除与恢复](docs/readme/registry-deletion.md)：仅限 Windows。[恢复](docs/readme/registry-restoration.md) · [保护与访问](docs/readme/registry-protection-access.md)
- [恢复数据的保留](docs/readme/recovery-retention.md) · [旧数据迁移](docs/readme/legacy-migration.md)
- [MCP 服务器](docs/readme/mcp-tools.md) · [Codex 集成](docs/readme/codex-integration.md)
- [故障排除与开发文档](docs/readme/troubleshooting.md)
