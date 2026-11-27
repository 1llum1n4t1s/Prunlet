# Troubleshooting

## When the storage location check stops

With MSIX apps, new folders in AppData may be redirected to the package's own LocalCache. Redirection of ordinary directories is resolved to the actual location, but if an ancestor link or the actual location and attributes cannot be verified, it stops. Check the path and attributes in the error and, without disabling the verification, place the executable, configuration and recovery data in a dedicated directory such as `%USERPROFILE%\.local\Prunlet`. Using the Codex package's LocalCache as a permanent location for recovery data is not recommended.

## When registry transactions are unavailable

If transactions are unavailable for the target hive, for example with `ERROR_RM_NOT_ACTIVE` (6801), the deletion is not committed; the original data is preserved and it stops. Availability may differ by hive even on the same PC. Do not switch to non-transactional deletion or repair the OS without knowing the cause; check the error and the target hive and view.

## Development documents

See [AGENTS.md](../../AGENTS.md) for development builds and working rules, [DESIGN.md](../../DESIGN.md) for the structure and design decisions, and the [verification guide](../verification.md) for the E2E tests.
