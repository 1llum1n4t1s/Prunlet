# Windows deletion input and limits

Do not expand target paths with spaces, Unicode, many items or long paths in the shell; pass them as absolute paths in a UTF-8 JSON array with `--paths-file <absolute JSON path>`.

```json
["C:\\work\\project\\unused.txt", "C:\\work\\project\\other.txt"]
```

## Limits

`--paths-file` accepts 1 to 1024 entries and up to 4 MiB on Windows (256 entries and 1 MiB on macOS and Linux). MCP `delete_files` and `delete-queue` accept up to 256 paths per request. Over-limit requests are refused as a whole without changing anything, so split the list.

## Forms and targets

Use a normal `delete` for empty folders and `delete --recursive --paths-file <absolute JSON path>` for folders with content. Simple paths can also be passed as `delete [--dry-run] [--recursive] -- <absolute path> [...]`. Wildcards, network paths and unknown reparse tags are not handled. For a link, the link itself is deleted and its target is not traversed.

## Permanent deletion

An ordinary file with a Windows reserved name such as `NUL` or `NUL.txt` is permanently deleted after its identity is checked, without further confirmation; reserved-name ancestors, directories and links are not part of this exception. For ordinary names, permanent deletion is attempted after matching the original item and name only when Windows reports that the target is too large for the Recycle Bin, or when the Recycle Bin is unavailable and the target drive's immediate-delete setting has been confirmed. For a reserved-name file, a dry-run returns `would_permanently_delete`.

See [Windows deletion results](file-deletion-results.md) for the output.
