# Deleting files in use after waiting

To wait for a target in use on Windows, enqueue it in the explicit `delete-queue` before starting the deletion. A normal `delete` still returns its result synchronously. On macOS the queue waits for a cooperative `flock`: use `delete-queue -- <absolute path>`, `delete-queue-status <job-id>` and `delete-queue-cancel <job-id>` (cancel only while `pending`).

```cmd
C:\Users\you\.local\Prunlet\bin\prunlet.exe --config C:\Users\you\.local\Prunlet\config.json delete-queue --paths-file C:\work\delete-paths.json
C:\Users\you\.local\Prunlet\bin\prunlet.exe --config C:\Users\you\.local\Prunlet\config.json delete-queue-status <job-id>
C:\Users\you\.local\Prunlet\bin\prunlet.exe --config C:\Users\you\.local\Prunlet\config.json delete-queue-cancel <job-id>
```

Specify non-empty folders with `delete-queue --recursive --paths-file <absolute JSON path>` and simple paths with `delete-queue [--recursive] -- <absolute path> [...]`. The enqueue response does not mean the deletion is complete; check the final result with the returned job ID. In MCP, give `action: "enqueue"`, `"status"` or `"cancel"` to `delete_files`. See the [integration guide](../integration.md#明示的な削除待機キュー).

Before deleting, the queue pins the identity of the target, its parent and, for recursive targets, its children, and waits without a time limit only for sharing and lock violations. If an identity changes while waiting, it is cancelled; failures or unknown results after the deletion has started are not resent. Up to 8 jobs per user and Windows session (including those retained after completion). A job can be cancelled only while waiting, and the final result is kept for one hour. Jobs live only in the memory of a dedicated temporary worker and are neither operation records nor restore IDs. If the result cannot be confirmed because it expired or the OS or worker ended, check the original target and the Windows Recycle Bin, and do not resend.
