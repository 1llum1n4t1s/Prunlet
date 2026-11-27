# Retention and automatic cleanup of recovery data

`retentionDays` (default 7 days) and `maxRecoveryBytes` (default 1 GiB) apply only to registry snapshots. Windows retains and cleans up the Recycle Bin, and Prunlet does not include it in capacity, retention or purge.

If an old configuration has no capacity-migration marker, or one below 1, the latest installation updates `maxRecoveryBytes` to 1 GiB once. A capacity changed by the user afterwards is kept.

`operations` lists registry operation IDs, and `purge <registry-operation-id> [--dry-run | --apply]` and `maintain [--dry-run | --apply] [--audit-records]` are also registry-only. Without options they only inspect. Before deletion, and in explicit and scheduled maintenance, protected records are inspected and the retention conditions applied. Ambiguous records and snapshots that cannot be verified are preserved.
