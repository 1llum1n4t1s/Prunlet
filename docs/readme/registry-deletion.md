# Registry deletion and restoration (Windows)

Permitted local HKCU, HKLM and HKU keys or values can be backed up and deleted in an explicitly specified 32- or 64-bit view. Give the key path as an absolute path, and pass exactly one after `--`. Without `--value-name` the key is the target; with it, the literal value name is. The default value has an empty name, so use `--value-name=`, which PowerShell does not drop. Value deletion cannot be combined with `--recursive`; deleting a key with subkeys requires it. A colon in a key name can be given as is, and names containing `%5C` and the like are taken literally, with no URL decoding. A key path whose key names contain `/` is rejected, to avoid confusion with a path separator; such a key is deleted and restored together with its parent through `--recursive` on the parent. Value names may contain `/`.

```text
prunlet --config <absolute path> registry-delete --view 64 --dry-run -- HKCU:\Software\Example
prunlet --config <absolute path> registry-delete --view 64 --recursive -- HKCU:\Software\Example
prunlet --config <absolute path> registry-delete --view 32 --value-name= -- HKCU:\Software\Example
prunlet --config <absolute path> registry-restore <operation-id>
```

A registry `--dry-run` also checks the connection to the transaction with the same target, permissions and recursion as the actual deletion, and fails if it cannot connect. It writes nothing and does not guarantee that a later actual deletion will succeed.

## Protection and access

Backups are readable only by the current user and SYSTEM, and it never elevates automatically. For protected targets, `--access-mode backupRestore` can be given explicitly. See [registry protection and access](registry-protection-access.md).

## Restoration

Restoration goes to the original view and never overwrites or merges existing keys or values, and a successful restore consumes the snapshot. See [registry restoration and unknown results](registry-restoration.md), including MSIX virtual views and `registry-reconcile`.
