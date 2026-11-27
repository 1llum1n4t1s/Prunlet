# Registering with an MCP host (Windows)

For MCP hosts such as Toolport or Claude Code, register the installed startup script as a stdio server. Specify PowerShell 7 as `pwsh` (for the Microsoft Store version, `%LOCALAPPDATA%\Microsoft\WindowsApps\pwsh.exe`), and do not use the absolute path of a PowerShell bundled with an AI tool.

```text
command: pwsh
args:    -NoProfile -NonInteractive -File %USERPROFILE%\.local\Prunlet\bin\start-prunlet-mcp.ps1 -ExecutablePath %USERPROFILE%\.local\Prunlet\bin\prunlet.exe -ConfigPath %USERPROFILE%\.local\Prunlet\config.json
```

Replace `%USERPROFILE%` with the actual absolute path. `-CodexHome` is not needed. Only when an earlier registration remains in Codex does the startup script check it, read-only, and protect it.

For the tools the server exposes, see [MCP server](mcp-tools.md).
