# MCP server

`prunlet --config <absolute path> mcp` starts a local stdio server. Standard output is reserved for JSON-RPC. MCP protocol versions 2025-11-25, 2025-06-18 and 2024-11-05 are supported. Synchronous deletion with `delete_files` works on Windows, macOS and Linux; enqueue, status and cancel work on Windows and macOS. The other tools are Windows-only.

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `delete_files` | Synchronous: `paths`, optional `dryRun` and `recursive`. Enqueue: `action: "enqueue"` and `paths`, optional `recursive`. Status and cancel: `action: "status"` / `"cancel"` and `jobId` only | Synchronous deletion of files and folders, and enqueue, status and cancel. Enqueue does not support `dryRun` |
| `delete_registry` | `path` and `view` (`"32"`/`"64"`), optional `valueName`, `recursive`, `dryRun` and `accessMode` | Deletes a key or value after preserving it. An empty `valueName` is the default value. `accessMode` is `normal` or `backupRestore` |
| `restore_registry` | `operationId`, optional `accessMode` | Restores a registry operation without overwriting. Protected access is chosen explicitly at restore time too |
| `reconcile_registry` | `operationId` | Reads the saved result after a disconnect. Does not resend deletion or restoration |
| `list_operations` | None | Lists registry operation IDs (restorability is verified at restore time) |

The server announces the purpose of the deletion tools in `instructions`. On Windows the CLI is normally used, and MCP can be used when, for example, the installed executable or configuration cannot be expressed safely in CMD. Registry `purge` is an explicit CLI operation.
