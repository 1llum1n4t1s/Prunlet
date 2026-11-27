**English** | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet is a tool for Windows, Apple Silicon Mac and Linux that routes AI agents' file and folder deletion through a dedicated CLI and MCP server, so that cleanup stops less often on `blocked by policy`. It standardizes on handing permitted deletions to Prunlet from the start.

Files and folders normally go to the OS trash; Prunlet keeps no file operation records, and restoring is left to the OS. It is installed as a standalone app, and you can optionally register its MCP server, CLI and hook with each AI tool. Link targets are never followed. Published by Kagayoi.

## Using it against `blocked by policy`

Hand permitted deletions to the CLI from the start instead of `Remove-Item` or `rm`. [Details](docs/readme/blocked-by-policy.md)

## Installation and updates

Windows: run the installer with PowerShell 7; it verifies a signed manifest and auto-updates. [Windows](docs/readme/install-windows.md) · [Mac and Linux](docs/readme/install-mac-linux.md) · [Installer verification and auto-update](docs/readme/windows-update-verification.md) · [Installer cleanup](docs/readme/windows-install-cleanup.md)

Register with AI tools: [MCP host](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [Initial configuration](docs/readme/initial-configuration.md)

## Usage

- [File deletion and restoration](docs/readme/file-deletion.md): `delete [--dry-run] [--recursive]` with `--paths-file`. [Input and limits](docs/readme/file-deletion-input.md) · [Results and restoration](docs/readme/file-deletion-results.md)
- [Waiting for files in use](docs/readme/delete-queue.md): `delete-queue` and its status.
- [Registry deletion and restoration](docs/readme/registry-deletion.md): Windows only. [Restoration](docs/readme/registry-restoration.md) · [Protection and access](docs/readme/registry-protection-access.md)
- [Recovery data retention](docs/readme/recovery-retention.md) · [Old data migration](docs/readme/legacy-migration.md)
- [MCP server](docs/readme/mcp-tools.md) · [Codex integration](docs/readme/codex-integration.md)
- [Troubleshooting and development documents](docs/readme/troubleshooting.md)
