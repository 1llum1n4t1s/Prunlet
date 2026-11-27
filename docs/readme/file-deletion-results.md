# Windows deletion results and restoration

## Result

The result has `dryRun`, `items` and `warnings`. Check each item's `path`, `kind`, `status` and optional `error`. Statuses are `recycled`, `permanently_deleted`, `would_recycle`, `would_permanently_delete`, `already_absent`, `failed` and `ambiguous`; no operation ID, backupPath, hash or size is returned. `permanently_deleted` means the specified original name was deleted without going to the Recycle Bin; other hard links are not erased. `failed` and `ambiguous` are not success. Except for a reserved-name file, `would_recycle` is only a pre-check of the input and cannot predict whether the run will become `permanently_deleted` or succeed.

## Restoration

Restore `recycled` items from the Windows Recycle Bin; a `permanently_deleted` name cannot be restored. Prunlet has no file restore command or MCP tool. If an item already exists at the restore location, check the conflict in the Windows UI and do not overwrite it. Access rights in the Recycle Bin and inheritance at the restore location follow Windows. Hard links share ACLs too, so permission changes made when moving to the Recycle Bin also apply to the surviving aliases.

## Failures

If an item cannot be moved because it is in use, lacks permissions or hits path limits, `error` includes the target and error code, and when in use, the PID, name and file path of the observed holders. In recursive permanent deletion, `path` and the `Target` in `error` refer to the specified folder; a `Failure entry`, if present, gives the failing entry, and holder diagnostics refer to it. See the [integration guide](../integration.md#使用中のファイルと同時実行).

If the target name is replaced during Shell processing, Prunlet checks the moved item and stops with `ambiguous` if it does not match; check the original target and the Recycle Bin, and do not resend.
