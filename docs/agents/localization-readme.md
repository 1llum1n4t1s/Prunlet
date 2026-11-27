# ローカライズとREADME

ローカライズは[DESIGN.md](../../DESIGN.md#ローカライズ)に従う。人が読む文言（CLIのヘルプ、インストーラーの案内・エラー・警告）を変えたら、英語の原文をキーにした9言語の辞書（`src/rust/locales/*.json`、`scripts/Install-Prunlet.ps1`・`.sh`の埋め込み表）と`tests/localization.rs`を同時に更新し、`cargo test --locked --test localization`を通す。AIが読む文言（MCPの説明・hookの拒否理由と案内）と機械可読の出力（CLIのJSON、hookの応答）は英語のまま変えない。共通指示（`integration/PRUNLET.md`と`install-agent-instructions.ps1`の参照行）は訳し分けず、言語の変更は登録済みの写しとの照合・起動時更新の保留に影響するため移行を含めて決める。英語の文言を照合する検証スクリプトはプロセス内で`PRUNLET_LANGUAGE=en`に固定する。

READMEは英語の`README.md`を正本とし、`README.ja.md`・`README.zh-CN.md`・`README.zh-TW.md`・`README.ko.md`・`README.es.md`・`README.fr.md`・`README.de.md`・`README.pt-BR.md`を置く。READMEを変えたら全言語版を同時に直し、先頭の9言語の切替行・見出しアンカー・コマンド・パス・設定キー・製品名・URLを揃える。日本語の`docs/`からREADMEの見出しへリンクする場合は`README.ja.md`のアンカーを使う。
