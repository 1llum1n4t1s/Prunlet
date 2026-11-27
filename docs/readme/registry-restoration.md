# Registry restoration and unknown results

## Restoration

Restoration goes to the original view and never overwrites or merges existing keys or values. If the rights to restore Owner or SACL are insufficient, it rolls back and preserves the backup. The root itself, HKCR/HKCC, remote or relative paths, arbitrary registry links, unknown schemas and unverifiable records are refused. The key class is saved, but the last write time is not restored, and volatile keys are restored as non-volatile. An operation interrupted after commit but before its record was finalized is preserved as unknown, and automatic cleanup and restoration are refused. A successful restore consumes the snapshot.

Entries under the effective user's `Software\Classes` alias are handled after verifying the destination; deletion and restoration need additional write permission on the alias, and its last write time may change. Classes itself and other links are not targets.

## MSIX virtual view and unknown results

If 6801 occurs in a virtual view from MSIX, use an [explicit session on normal Windows](../integration.md#通常windowsのレジストリを明示して操作する): a time-limited session on the normal desktop, connected from the CLI or MCP with a dedicated configuration. There is no automatic switching or elevation, and virtual-view keys are not treated as the same-named keys on normal Windows.

If the session's response is lost, keep the reported `operationId` and run `registry-reconcile <operation-id>` with the same configuration. Do not resend the deletion or guess the result from whether the key exists.

Back to [registry deletion](registry-deletion.md).
