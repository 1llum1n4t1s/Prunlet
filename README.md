**English** | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet is a tool for Windows, Apple Silicon Mac and Linux that routes AI agents' file and folder deletion through a dedicated CLI and MCP server, so cleanup stops less often on `blocked by policy`. Items go to the OS trash; Prunlet keeps no file operation records and links are never followed. Published by Kagayoi.

## Installation

**Windows** (x64/ARM64; PowerShell 7 only). The installer downloads the signed package from `https://prunlet.kagayoi.com`, verifies the manifest, SHA-256 and Authenticode signatures, and writes nothing if a check fails. On ARM64 add `-Runtime win-arm64`.

```powershell
$d = Join-Path ([IO.Path]::GetTempPath()) ('Prunlet\bootstrap-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $d | Out-Null
$i = Join-Path $d 'Install-Prunlet.ps1'
Invoke-WebRequest 'https://raw.githubusercontent.com/1llum1n4t1s/Prunlet/main/scripts/Install-Prunlet.ps1' -OutFile $i
pwsh -NoProfile -File $i
```

It installs to `%USERPROFILE%\.local\Prunlet` (`-InstallDirectory`) with `config.json` and daily update and maintenance tasks, and does not touch AI tool settings. Updates also run at MCP start; a failure keeps the current version. Afterwards remove only the bootstrap folder and, once everything works, the install backup (`updateBackupDirectory`), never the install directory or recovery data. If the installer reports an unusable update state file, stop any Prunlet process or task, move (do not delete) the listed items out of the install directory, and reinstall.

**Apple Silicon Mac**: `scripts/Install-Prunlet.sh` ([details](docs/macos.md)). **Linux**: [Linux installation](docs/linux.md#初回インストール). Register the MCP server with your host yourself.

## Registering with AI tools (Windows)

Register a stdio MCP server, with PowerShell 7 as `pwsh`:

```text
command: pwsh
args:    -NoProfile -NonInteractive -File %USERPROFILE%\.local\Prunlet\bin\start-prunlet-mcp.ps1 -ExecutablePath %USERPROFILE%\.local\Prunlet\bin\prunlet.exe -ConfigPath %USERPROFILE%\.local\Prunlet\config.json
```

Replace `%USERPROFILE%` with the absolute path. For Codex, add `-RegisterCodex -RegisterAgentInstructions` to the installer, then trust the hook in `/hooks`. See the [integration guide](docs/integration.md).

Hand permitted deletions to the CLI from the start instead of `Remove-Item` or `rm`. The hook only detects and denies direct deletions; host permissions still apply, and a denied Prunlet call must not be retried another way.

## File deletion

```cmd
prunlet.exe --config config.json delete --dry-run --paths-file C:\work\delete-paths.json
prunlet.exe --config config.json delete [--recursive] --paths-file C:\work\delete-paths.json
```

Use absolute paths. `--paths-file` is a UTF-8 JSON array (`["C:\\work\\a.txt"]`); limits are 1024 entries/4 MiB on Windows, 256/1 MiB on Mac and Linux, 256 for MCP, and larger requests are refused whole. Non-empty folders need `--recursive`; wildcards and network paths are unsupported.

Each result item has a `status` (`recycled`, `permanently_deleted`, `would_*`, `already_absent`, `failed`, `ambiguous`). `failed` and `ambiguous` are not success: check the original and the Trash, and do not resend. Restore `recycled` items from the OS trash; Prunlet has no file restore command. For files in use on Windows, `delete-queue`, `delete-queue-status <job-id>` and `delete-queue-cancel <job-id>` wait for them.

## Registry deletion (Windows)

```text
prunlet --config <path> registry-delete --view 64 --recursive -- HKCU:\Software\Example
prunlet --config <path> registry-delete --view 32 --value-name= -- HKCU:\Software\Example
prunlet --config <path> registry-restore <operation-id>
```

`--view` (32/64) is required, with one key path after `--`; `--value-name=` is the default value. Restoration never overwrites existing keys. Protected targets need an explicit `--access-mode backupRestore`; nothing elevates automatically. After an unknown result run `registry-reconcile <operation-id>` and check the key yourself. Snapshots are kept per `retentionDays` (7) and `maxRecoveryBytes` (1 GiB) in `config.json`.

## MCP server

`prunlet --config <path> mcp` starts a stdio server with `delete_files` (all OSes), and on Windows `delete_registry`, `restore_registry`, `reconcile_registry` and `list_operations`.

## Development

See [AGENTS.md](AGENTS.md), [DESIGN.md](DESIGN.md) and [docs/verification.md](docs/verification.md).
