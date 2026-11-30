[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | **繁體中文** | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet 是適用於 Windows、Apple Silicon Mac 和 Linux 的工具，它把 AI 代理的檔案和資料夾刪除統一交給專用的 CLI 和 MCP 伺服器，以減少清理因 `blocked by policy` 而中斷的情況。統一做法是：被允許的刪除從一開始就交給 Prunlet。

檔案和資料夾通常會移入作業系統的資源回收筒。Prunlet 不保存檔案操作記錄，還原交由作業系統處理。它以獨立應用程式安裝，也可以視需要把 MCP 伺服器、CLI 和 hook 註冊到各個 AI 工具中。不會跟隨連結目標。發行者為 Kagayoi。

## 因應 `blocked by policy`

被允許的刪除從一開始就交給 CLI，而不是使用 `Remove-Item` 或 `rm`。[詳情](docs/readme/blocked-by-policy.md)

## 安裝與更新

Windows：用 PowerShell 7 執行安裝程式，它會驗證簽章清單並自動更新。[Windows](docs/readme/install-windows.md) · [Mac 和 Linux](docs/readme/install-mac-linux.md) · [安裝程式驗證與自動更新](docs/readme/windows-update-verification.md) · [安裝程式清理](docs/readme/windows-install-cleanup.md)

註冊到 AI 工具：[MCP 主機](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [初始設定](docs/readme/initial-configuration.md)

## 使用

- [檔案刪除與還原](docs/readme/file-deletion.md)：搭配 `--paths-file` 使用 `delete [--dry-run] [--recursive]`。[輸入與上限](docs/readme/file-deletion-input.md) · [結果與還原](docs/readme/file-deletion-results.md)
- [等待使用中的檔案](docs/readme/delete-queue.md)：`delete-queue` 及其狀態查詢。
- [登錄刪除與還原](docs/readme/registry-deletion.md)：僅限 Windows。[還原](docs/readme/registry-restoration.md) · [保護與存取](docs/readme/registry-protection-access.md)
- [還原資料的保留](docs/readme/recovery-retention.md) · [舊資料遷移](docs/readme/legacy-migration.md)
- [MCP 伺服器](docs/readme/mcp-tools.md) · [Codex 整合](docs/readme/codex-integration.md)
- [疑難排解與開發文件](docs/readme/troubleshooting.md)
