# Apple Silicon版・Linux版の実装

## Apple Silicon版

ファイル削除は`src/rust/platform/macos`の共通Trash経路に集約し、MCPは`delete_files`のみとする。対象と祖先の実体確認、リンク先の保全、Trashの返却実体と元名の照合を維持する。待機キューは協調的な`flock`だけを待ち、開始許可とMach監査トークンの照合を維持する。`ambiguous`は自動再送しない。導入は`scripts/Install-Prunlet.sh`に集約し、マニフェスト・Developer ID署名・公証・SHA-256の照合を緩めるオプションやMCPホスト設定の自動書換えを追加しない。詳しい境界は[macOSの削除設計](../../DESIGN.md#macosのファイル削除)と[更新の設計](../../DESIGN.md#macosの起動時自動更新)を参照する。

## Linux版

同期削除は`src/rust/platform/linux`の共通経路に集約し、MCPは`delete_files`の同期削除だけを公開する。ホームTrashと同じマウントでの移動、事前検査、リンク先と保護領域の保全を維持する。`ambiguous`では元のパスとTrashを確認し、自動再送しない。管理済み配置の固定ロックと更新時の実行体照合は[Linuxの起動時自動更新](../../DESIGN.md#linuxの起動時自動更新)に従う。削除の境界は[Linuxのファイル削除](../../DESIGN.md#linuxのファイル削除)を参照する。
