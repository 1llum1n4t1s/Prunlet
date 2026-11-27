# Registry protection and access

Backup data and records are protected with permissions that only the current user and SYSTEM can access, and records whose permissions have been tampered with are preserved without being restored or cleaned up.

Saving key data and full access rights requires `SeSecurityPrivilege`. Where permissions are insufficient or transactions are unavailable, it stops before deleting and never elevates automatically.

For protected targets in 64-bit Windows, a 64-bit process and view 64, `--access-mode backupRestore` can be given explicitly for each deletion, dry-run and restoration. It requires `SeBackupPrivilege` and `SeRestorePrivilege` in the current effective token and does not change ACLs or ownership. The default is `normal`, with no automatic switching.

See the [selection conditions and limits](../integration.md#保護されたレジストリへの明示アクセス) and [DESIGN.md](../../DESIGN.md#レジストリの削除と復元).

Back to [registry deletion](registry-deletion.md).
