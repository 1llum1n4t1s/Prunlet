# Installing on Apple Silicon Mac and Linux

## Apple Silicon Mac

`scripts/Install-Prunlet.sh` gets the signed release manifest from `https://prunlet.kagayoi.com`, verifies it with the public key built into the script, and downloads `prunlet-update-osx-arm64.zip` from the location recorded in it. It performs the download, size and SHA-256 checks, signature and notarization verification, and a fresh installation into a dedicated folder in one run (see [macOS installation](../macos.md)). Register the MCP server with Codex or other hosts yourself, using the configuration lines it prints. A registered MCP server checks for updates at startup and postpones them to a later start while in use. To reinstall from an old GitHub Releases version, see [reinstalling on macOS](../macos.md#旧版からの再導入).

## Linux

Get `prunlet-linux-x64.tar.gz` or `prunlet-linux-arm64.tar.gz` for your CPU from `https://prunlet.kagayoi.com`. Its location and SHA-256 are recorded in the signed release manifest; the fixed names and `.sha256` files are also under `https://prunlet.kagayoi.com/download/latest/`.

See [Linux installation](../linux.md#初回インストール) for verifying the signed manifest and checksum, placing it in a dedicated directory and registering it with Codex. When placed as described, the official build checks for updates when the MCP server starts and postpones them while in use. To reinstall from an old version, see [reinstalling on Linux](../linux.md#旧版からの再導入).
