# Migrating old file recovery data

`migrate [--dry-run | --apply [--if-needed | --retry-legacy-discard]]` cleans up old file backup data and operation records, and moves old registry records into the dedicated namespace. **Restore compatibility for old files ends.** Old file areas whose ownership can be confirmed are sent to the Windows Recycle Bin as they are, without unpacking the format, checking content hashes, copying or bundling. Files already in the Recycle Bin stay under Windows management. No conversion of old data for restoration is created.

The installer runs `migrate --apply --if-needed` after registration and after retiring the old backend. Already evaluated central areas are not rescanned, and on update it also checks owned old data on drives connected later. Normal file deletion, listing and maintenance do not scan old operation directories. See [DESIGN.md](../../DESIGN.md#旧ファイル復元データの明示移行).

Registry preservation, full ACLs and non-overwriting restoration are kept. Areas with registry traces, areas whose ownership cannot be confirmed, and offline or insufficiently permitted areas are left with a warning, and an incomplete file cleanup alone does not stop normal registry operations.

An interrupted or unknown-result file cleanup is not resent automatically and stops at a fixed empty gate. Only after checking the original folder and the Recycle Bin, re-evaluate explicitly with `migrate --apply --retry-legacy-discard`. The installer never specifies this acknowledgement. If installation fails after the migration has started, the new executables, configuration and registrations are kept and it does not roll back to the old binary.
