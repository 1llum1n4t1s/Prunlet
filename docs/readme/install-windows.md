# Installing and updating on Windows

Windows x64 and ARM64 are supported. The installer downloads the signed prebuilt package (`prunlet-update-<runtime>.zip`) of the latest release from `https://prunlet.kagayoi.com` and places it. Only PowerShell 7 is required; Rust, the MSVC build tools and the Windows SDK are not needed. No GitHub account, sign-in or token is needed.

| Target | Installer option |
| --- | --- |
| Windows x64 | `-Runtime win-x64` (default) |
| Windows ARM64 | `-Runtime win-arm64` |

On Windows ARM64, add `-Runtime` explicitly to the command below. To choose x64 emulation, specify `-Runtime win-x64`.

```powershell
$installerDirectory = Join-Path ([IO.Path]::GetTempPath()) ('Prunlet\bootstrap-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $installerDirectory | Out-Null
$installer = Join-Path $installerDirectory 'Install-Prunlet.ps1'
Invoke-WebRequest 'https://raw.githubusercontent.com/1llum1n4t1s/Prunlet/main/scripts/Install-Prunlet.ps1' -OutFile $installer
pwsh -NoProfile -File $installer
```

Versions released before distribution moved to the signed manifests (the versions distributed through GitHub Releases) cannot detect newer releases. They keep running but do not migrate automatically, so run the installer command again once.

## What it places

The default installation directory is `%USERPROFILE%\.local\Prunlet` (change it with `-InstallDirectory`). It places `bin\prunlet.exe`, the registration scripts and the shared instructions, and records the source, commit and package hash in `source-info.json`. By default it writes nothing to the configuration of Codex or other AI tools, and registers only the maintenance task and the update task. The existing `config.json` is kept, except for a one-time migration of the retention capacity. Folders to delete do not need to be registered in advance; the old `-AllowedRoot` is accepted but does not restrict anything.

## Verification and updates

The installer verifies the signed manifest, the package hashes and the Authenticode signatures before placing anything, and stops without writing if any check fails. The same checks apply at MCP server start and in the daily update task; failures leave the current version running. See [verification and auto-update](windows-update-verification.md), including how to update an installation inside a Git repository with `-UpdateManagedInstallation`.

## Cleanup

Clean up only the temporary bootstrap directory and, after confirming everything works, the install's own backup; never the installation directory or recovery data. See [installer cleanup and backups](windows-install-cleanup.md).
