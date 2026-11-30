[English](README.md) | **日本語** | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunletは、Windows・Apple Silicon Mac・Linux向けのツールです。AIエージェントによるファイル・フォルダーの削除を専用のCLIとMCPサーバーに集約し、清掃が`blocked by policy`で止まる場面を減らします。許可された削除は最初からPrunletへ任せる運用に統一します。

ファイルとフォルダーは通常OSのゴミ箱へ移ります。Prunletはファイル操作の記録を保存せず、復元はOSに任せます。単独のアプリとして導入し、MCPサーバー・CLI・フックは各AIツールへ任意で登録できます。リンク先は辿りません。提供元はKagayoiです。

## `blocked by policy`への対処

`Remove-Item`や`rm`ではなく、許可された削除を最初からCLIへ任せます。[詳細](docs/readme/blocked-by-policy.md)

## インストールと更新

Windows: PowerShell 7でインストーラーを実行します。署名付きマニフェストを検証し、自動更新します。[Windows](docs/readme/install-windows.md) · [MacとLinux](docs/readme/install-mac-linux.md) · [インストーラーの検証と自動更新](docs/readme/windows-update-verification.md) · [インストーラーの後片付け](docs/readme/windows-install-cleanup.md)

AIツールへの登録: [MCPホスト](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [初期設定](docs/readme/initial-configuration.md)

## 使い方

- [ファイルの削除と復元](docs/readme/file-deletion.md): `--paths-file`を使う`delete [--dry-run] [--recursive]`。[入力と上限](docs/readme/file-deletion-input.md) · [結果と復元](docs/readme/file-deletion-results.md)
- [使用中のファイルの待機](docs/readme/delete-queue.md): `delete-queue`とその状態確認。
- [レジストリの削除と復元](docs/readme/registry-deletion.md): Windows専用。[復元](docs/readme/registry-restoration.md) · [保護とアクセス](docs/readme/registry-protection-access.md)
- [復元データの保持](docs/readme/recovery-retention.md) · [旧データの移行](docs/readme/legacy-migration.md)
- [MCPサーバー](docs/readme/mcp-tools.md) · [Codex連携](docs/readme/codex-integration.md)
- [トラブルシューティングと開発文書](docs/readme/troubleshooting.md)
