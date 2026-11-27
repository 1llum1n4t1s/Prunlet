# File deletion and restoration

## Apple Silicon Mac

Use the absolute paths of the executable and configuration shown in the [macOS CLI example](../macos.md). Check the targets with `delete --dry-run -- <absolute path>`, and remove `--dry-run` to run it. Items with `recycled` can be restored from the Finder Trash. For `ambiguous`, check the original path and the Trash, and do not resend the same deletion automatically.

## Linux

Use the absolute paths of the executable and configuration in the [Linux CLI example](../linux.md#初回インストール). Check with `delete --dry-run -- <absolute path>`, and remove `--dry-run` to run it. Items on the same mount as the home Trash can be moved. Items with `recycled` can be restored with a file manager that supports the freedesktop Trash. For `ambiguous`, check the original path and the Trash, and do not resend automatically.

## Windows

On Codex hosts that support formal sandbox permission requests, where the effective configuration requires and allows one, run actual deletions with the request from the first attempt. A dry-run does not guarantee permission to access the Recycle Bin. If administrator rights are needed, the agent starts an administrator CMD within the permitted scope and runs the same installed CLI and configuration; if your UAC consent is needed, it guides you. Prunlet never elevates automatically and does not retry denials or unknown results another way. See the [integration guide](../integration.md#sandboxとゴミ箱へのアクセス).

```cmd
C:\Users\you\.local\Prunlet\bin\prunlet.exe --config C:\Users\you\.local\Prunlet\config.json delete --dry-run --paths-file C:\work\delete-paths.json
C:\Users\you\.local\Prunlet\bin\prunlet.exe --config C:\Users\you\.local\Prunlet\config.json delete --paths-file C:\work\delete-paths.json
```

Replace the executable and configuration with your absolute paths. In Codex, specify `cmd.exe` and `login: false`. Use a normal `delete` for empty folders and `delete --recursive` for folders with content. Input formats, limits, links and reserved names are in [Windows deletion input](file-deletion-input.md).

Each item in the result has a `status`; `failed` and `ambiguous` are not success. Restoring from the Recycle Bin, and what to check after a failure, are in [Windows deletion results](file-deletion-results.md).
