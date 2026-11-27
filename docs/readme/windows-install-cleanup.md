# Windows installer cleanup and backups

The downloaded bootstrap files are temporary; clean up only that bootstrap directory, never the installation directory or recovery data.

Backups of pre-update products or Codex configuration are listed as `updateBackupDirectory` in the result (default `%LOCALAPPDATA%\Prunlet\Backups\install-<ID>`). Clean up only that installation's backup once you have confirmed everything works.

In an MSIX environment where AppData is redirected, set the parent with `-UpdateBackupRoot <absolute path>`; a destination overlapping a repository, the Codex home, the installation directory, the work area or recovery data is refused.

An old PowerShell hook, if present, is moved to the Recycle Bin and recorded in `retired-products.json` in the same backup.

Back to [installing on Windows](install-windows.md).
