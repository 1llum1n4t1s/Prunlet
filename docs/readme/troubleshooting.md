# Troubleshooting

## When the storage location check stops

With MSIX apps, new folders in AppData may be redirected to the package's own LocalCache. Redirection of ordinary directories is resolved to the actual location, but if an ancestor link or the actual location and attributes cannot be verified, it stops. Check the path and attributes in the error and, without disabling the verification, place the executable, configuration and recovery data in a dedicated directory such as `%USERPROFILE%\.local\Prunlet`. Using the Codex package's LocalCache as a permanent location for recovery data is not recommended.

## When registry transactions are unavailable

If transactions are unavailable for the target hive, for example with `ERROR_RM_NOT_ACTIVE` (6801), the deletion is not committed; the original data is preserved and it stops. Availability may differ by hive even on the same PC. Do not switch to non-transactional deletion or repair the OS without knowing the cause; check the error and the target hive and view.

## When the installer reports an unusable update state file

The installer checks `.prunlet-update-state.json` in the installation directory against the main conditions under which the Prunlet CLI start gate refuses the file (it does not reproduce every check), and stops in one of these ways. It never moves, changes or deletes the state file or the update stage; the move below is done by hand.

| Message | Meaning | What to do |
| --- | --- | --- |
| `A Prunlet update is in progress (phase: switching`, `migrating` or `cleanup)` | A normal update is running. | Wait for it to finish, then install again. |
| `The Prunlet update state file ... cannot be used (product: ..., schema: ..., phase: ...)` | The file is not valid JSON, has no phase, has a phase other than `idle`, `switching`, `migrating` and `cleanup`, or the CLI would otherwise refuse it (wrong product, schema or epoch, an unknown or duplicate key, a key whose capitalization differs, more than 64 KiB). Values that could not be read are shown as `unknown`. The update cannot finish by itself, and the installer and the Prunlet CLI both refuse to continue, so nothing was installed. | Move the files by hand (below). |
| `... could not be read (...)` | The file is locked or blocked by permissions, so it was not treated as unusable. | Close programs that use it or fix its permissions, then install again. |
| `... cannot be handled safely by this installer` | The file is a link or folder, or has several hard links or alternate data streams. | Inspect it yourself, then install again. |

To continue past an unusable state file:

1. Read the product, schema and phase in the message. If the product is `Prunlet` and the schema is not `1`, a newer Prunlet may have written the file. Do not move it; install with the newest installer instead.
2. Confirm that no Prunlet update, update task, MCP server or installer is running for this installation. Run `Get-Process prunlet*` and check that no `prunlet`, `prunlet-maintenance` or `prunlet-hook` process is running. In Task Scheduler, check that the `Prunlet-Update-...` and `Prunlet-Maintenance-...` tasks are not running (Status is not `Running`). An MCP server is started by an app that uses Prunlet (such as Claude) and runs a startup update, so close those apps.
3. Move (do not delete) the state file and every item the message lists to a folder outside the installation directory. An update stage (`.prunlet-update-stage`) left without its state file makes every later update stop with `An unowned update stage was preserved`, so moving only the state file is not enough. The message lists only the items that exist: the update stage, and the leftover candidates `source-info.candidate.json` and `bin\.prunlet-candidate-<name>` that an interrupted update can leave behind.
4. Run the installer again. Signature, SHA-256 and version checks are not relaxed. The next startup update or update task then starts from a new state.

Keep the moved items so you can inspect them later.

## Development documents

See [AGENTS.md](../../AGENTS.md) for development builds and working rules, [DESIGN.md](../../DESIGN.md) for the structure and design decisions, and the [verification guide](../verification.md) for the E2E tests.
