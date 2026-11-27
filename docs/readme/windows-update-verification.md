# Windows installer verification and auto-update

## Installer verification

The installer gets the signed manifest of the latest release (`latest/<runtime>.json`), verifies its signature with the public key built into the installer, and checks the product, repository, runtime, package name and download location.

It downloads the ZIP from that fixed location without following redirects. Before placing it, it verifies the length and SHA-256 in the manifest, the bundled files and their hashes, the commit and runtime, and the Authenticode signature of the executables. These are the same checks as the startup auto-update.

If the manifest cannot be retrieved or any check fails, it stops without writing anything. It never builds from source or switches to a local clone. Use `-ExpectedCommitSha <40-character SHA>` to require a match with a release you checked beforehand.

## Auto-update

The update checks the signed manifest when an MCP host starts the Prunlet MCP server and from the update task (daily at 12:30 and 10 minutes after logon, without a window). It switches over once the old MCP server and maintenance processes have exited, and applies only a release newer than the installed version. PCs that do not register the MCP server also follow the latest release.

Nothing is terminated while in use; it checks again at the next start. If communication, download or verification fails, nothing is applied and the current version keeps working. Only the signature made with the dedicated release key is trusted; see the [startup auto-update design](../../DESIGN.md#起動時自動更新).

Update data is managed within a dedicated 2 GiB budget. Verified areas are reused, and unknown data and interrupted output are preserved. When space runs short, the update is postponed; registry recovery data is never cleaned up for it.

## Updating an installation inside a Git repository

If an existing managed installation is inside a Git repository and the update stops at the normal destination check, add `-UpdateManagedInstallation -InstallDirectory <absolute path of the existing installation>`. It updates only an installation that matches the existing configuration, installation information and product hashes and has no Git-tracked files. An installation that cannot be verified is preserved and the installer stops. See the [integration guide](../integration.md#手動の設定準備).

Back to [installing on Windows](install-windows.md).
