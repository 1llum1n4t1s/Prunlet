# Initial configuration

On macOS and Linux, the configuration is created by each OS's installation procedure. The following is for Windows; if you used the Windows installer, it is already initialized. Manually, specify where to store registry recovery data. `init` does not overwrite an existing configuration.

```powershell
$config = Join-Path $env:USERPROFILE '.local\Prunlet\config.json'
$backup = Join-Path $env:USERPROFILE '.local\Prunlet\recovery'
New-Item -ItemType Directory -Path (Split-Path $config), $backup -Force | Out-Null
$exe = Join-Path $env:USERPROFILE '.local\Prunlet\bin\prunlet.exe'
& $exe --config $config init --backup-directory $backup
& $exe --config $config migrate --dry-run
& $exe --config $config migrate --apply
```

`backupDirectory` is a protected area for registry snapshots and old data from before the migration. It stores no records or content of new file deletions. Registry records are stored under the dedicated `.registry-records-v1`. The configuration's `allowedRoots` and the old `--allowed-root` are compatibility inputs and are not an allowlist.

A manual `init` only creates the configuration. Before using the registry, check the targets with `migrate --dry-run` and run `migrate --apply`. If not migrated, normal registry operations stop with `migration_required` and do not search the old file area. File deletion does not depend on the registry migration status.

```json
{
  "schema": 1,
  "backupDirectory": "C:\\Users\\you\\.local\\Prunlet\\recovery",
  "retentionDays": 7,
  "maxRecoveryBytes": 1073741824
}
```
