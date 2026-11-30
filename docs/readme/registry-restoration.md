# Registry restoration and unknown results

## Restoration

Restoration goes to the original view and never overwrites or merges existing keys or values. If the rights to restore Owner or SACL are insufficient, it rolls back and preserves the backup. The root itself, HKCR/HKCC, remote or relative paths, arbitrary registry links, unknown schemas and unverifiable records are refused. The key class is saved, but the last write time is not restored, and volatile keys are restored as non-volatile. An operation interrupted after commit but before its record was finalized is preserved as unknown, and automatic cleanup and restoration are refused. A successful restore consumes the snapshot.

Entries under the effective user's `Software\Classes` alias are handled after verifying the destination; deletion and restoration need additional write permission on the alias, and its last write time may change. Classes itself and other links are not targets.

## MSIX virtual view and unknown results

If 6801 occurs in a virtual view from MSIX, use an [explicit session on normal Windows](../integration.md#通常windowsのレジストリを明示して操作する): a time-limited session on the normal desktop, connected from the CLI or MCP with a dedicated configuration. There is no automatic switching or elevation, and virtual-view keys are not treated as the same-named keys on normal Windows.

If the session's response is lost, keep the reported `operationId` and run `registry-reconcile <operation-id>` with the same configuration. Do not resend the deletion or guess the result from whether the key exists.

## Releasing a stop caused by an unknown result

One record whose result is unknown (`ambiguous`), or that is unreadable only because of a pending body with no ownership reservation, can stop registry deletion indefinitely, because the capacity cannot be determined. The record is never deleted automatically. If you have decided to keep it and let deletion continue, acknowledge it explicitly. This is a CLI-only command; MCP and the AI instructions do not offer it.

1. Run `operations` with the same configuration and confirm that the record is `ambiguous` (or `unreadable`). To see which key it concerns, use the `items` (`kind` and `path`) of the `registry-acknowledge <operation-id> --dry-run` in step 3. For a record in the old location (`backupDirectory/<id>`), `registry-reconcile` fails with a command error (exit code 1, no items) until `migrate`, both before and after acknowledgement. For a record in the normal location, `registry-reconcile <operation-id>` reports `ambiguous` for an unknown-result record, but for a record with a pending body that has no ownership reservation it fails with a command error (exit code 1) and returns no items, both before and after acknowledgement.
2. Check the registry key yourself. Prunlet does not read the current state to guess the result.
3. Inspect: `prunlet --config <absolute-json-path> registry-acknowledge <operation-id> --dry-run`. The default is also a dry run, and a record that can be acknowledged shows `would_acknowledge`.
4. Apply: `prunlet --config <absolute-json-path> registry-acknowledge <operation-id> --apply`. This writes `<operation-id>.registry-acknowledgement.json` next to the records. The record itself is not deleted or changed.

Afterwards the record is listed as `acknowledged`, deletion is no longer stopped, and the snapshot size still counts toward the capacity. Restoration, `purge` and retention cleanup stay refused, and the record is kept without a time limit. `registry-reconcile` still reports `ambiguous` for an unknown-result record; for a record with a pending body that has no ownership reservation it keeps failing with a command error (exit code 1): without a manifest with `Registry pending body has no reservation; retained.`, with a manifest because the ownership reservation cannot be opened. If the record is changed afterwards, the acknowledgement no longer matches, the original stop returns, and both are retained with the warning `acknowledgement differs; retained`. Running the command again on an acknowledged record reports `already_acknowledged`.

To recover from a mismatch, run `registry-acknowledge <operation-id>` again; the decision and the write happen under the exclusive lock, and an unreadable or damaged acknowledgement is handled the same way. Rebinding is acknowledging again explicitly, not rewriting the record.

- If the record is still stopped (`ambiguous` or a pending body without a reservation), the dry run shows `would_reacknowledge` and the reason it no longer matches, and `--apply` binds the acknowledgement to the current contents and reports `reacknowledged`.
- If the record directory has been removed from outside while its acknowledgement remains, deletion stays stopped with the warning `acknowledgement differs; retained`, and nothing is left to protect. The dry run shows `would_retire_acknowledgement`, and `--apply` removes only the acknowledgement file and reports `acknowledgement_retired`.
- If the recovery metadata directory (`backupDirectory`) itself is temporarily not visible (renamed, a detached volume, or an unreachable share), the old location cannot be judged, so the command reports `failed` and keeps the acknowledgement; run it again once the directory is back.
- If the record is no longer stopped (for example it has completed), the dry run shows `would_retire_acknowledgement`, and `--apply` removes only the acknowledgement file and reports `acknowledgement_retired`. Restoration and `purge` then work as usual.

It is refused for a record that is not stopped and has no acknowledgement (use `purge`), a record with a completion or migration control file, a record that exists in two places, a record that is missing and has no acknowledgement, and a record unreadable for any other reason (an existing acknowledgement is kept). A damaged or empty reservation file, or a record suspected of tampering, cannot be acknowledged. An old record is acknowledged the same way, appears in `operations` as `acknowledged` and counts toward the capacity while its acknowledgement matches, and is checked again before every deletion even when `migrate --apply --if-needed` does not scan the old location; see [migrating old recovery data](legacy-migration.md).

Back to [registry deletion](registry-deletion.md).
