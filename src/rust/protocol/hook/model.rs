//! フック判定の共通型。POSIX・CMD・PowerShell の解析結果は、すべてこの型で単純コマンドの判定表へ渡す。
use serde_json::json;

/// 動的な部分を示す番兵（私用領域の1文字）。入力にこの文字が含まれる場合は判定の前に拒否する。
pub const SENT: char = '\u{E000}';
/// 入れ子（ラッパー本文・コマンド置換）の深さの上限。超える入力は検査せずに拒否する。
pub const MAX_DEPTH: u32 = 4;
/// 構文の入れ子の上限。構文解析器のスタック溢れは捕まえられないため、解析の前に生の文字列で数える。
pub const MAX_NESTING: usize = 64;

/// 判定が読んだ shell の系統。拒否理由の `interpretation=` に出す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interp {
    Posix,
    PowerShell,
    Cmd,
}

impl Interp {
    pub fn label(self) -> &'static str {
        match self {
            Interp::Posix => "POSIX",
            Interp::PowerShell => "PowerShell",
            Interp::Cmd => "CMD",
        }
    }
}

/// 拒否の理由。区分（category）は旧実装の文字列（`deletion command` など）を保つ。
#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    pub category: &'static str,
    /// 規則ID（P2・C3 など。無いときは空）
    pub rule: &'static str,
    pub token: String,
    pub interp: Interp,
    /// 拒否を決めたコマンドの名前（開発用の集計だけが読む。拒否文には出さない）
    pub node: String,
}

impl Reason {
    /// 旧 `detected` と同じ形の拒否文。規則IDは区分に添え、長い語は先頭120文字までにする。
    pub fn message(&self) -> String {
        let shown: String = self.token.chars().take(120).collect();
        let category = if self.rule.is_empty() {
            self.category.to_string()
        } else {
            format!("{} ({})", self.category, self.rule)
        };
        format!(
            "Prunlet rejected this command: {category}; detected token {}; interpretation={}.",
            json!(shown),
            self.interp.label()
        )
    }
}

/// 別名・関数の定義（Set-Alias など）が削除コマンドへ向く拒否に付ける `node`（診断用）
pub const ALIAS_DEF_NODE: &str = "alias-definition";

pub type Verdict = Result<(), Reason>;

/// 区分の文字列（テストと拒否文で共有する）
pub mod cat {
    pub const DELETE: &str = "deletion command";
    pub const REGISTRY: &str = "registry deletion command";
    pub const DYN_NAME: &str = "dynamic command name";
    pub const DYN_BODY: &str = "dynamic wrapper body";
    pub const STDIN: &str = "undeterminable shell input";
    pub const SYNTAX: &str = "unparseable syntax";
    pub const DEPTH: &str = "inspection depth limit exceeded";
    pub const GLOB: &str = "glob command name";
    pub const G1: &str = "deletion command name used as an argument";
    pub const REINTERPRET: &str = "arguments re-read by cmd.exe";
    pub const CMD_META: &str = "cmd.exe metacharacter";
    pub const SSH: &str = "deletion word in remote command";
    pub const PS_UNAVAILABLE: &str = "PowerShell analyzer unavailable";
    pub const PS_METHOD: &str = "dangerous method call";
    pub const PS_DEFAULTS: &str = "default parameter values";
    pub const PS_ELEVATE: &str = "elevated Start-Process outside the fixed form";
}

/// 標準入力の内容の見積もり
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stdin {
    /// 何も流れない
    #[default]
    None,
    /// 静的に分かる本文
    Static(String),
    /// 内容を静的に決められない
    Dyn,
}

impl Stdin {
    pub fn text(&self) -> Option<&str> {
        match self {
            Stdin::Static(s) => Some(s),
            _ => None,
        }
    }
}

/// 評価後の語。POSIX の語も PowerShell の引数も、この形で判定表へ渡す。
#[derive(Clone, Debug, Default)]
pub struct Arg {
    /// 静的に決まった値。動的な部分があれば None
    pub value: Option<String>,
    /// 元の綴り（診断と ssh の語検査に使う）
    pub raw: String,
    /// 動的になった理由
    pub why: Option<String>,
    /// PowerShell のパラメーター名（`-Name`）として書かれた語
    pub is_parameter: bool,
    /// 動的な部分を SENT に置き換えた文字列
    pub template: String,
    /// 動的な部分がすべて二重引用の内側（PowerShell は文字列式の内側）にある
    pub dq_only: bool,
    /// 配列リテラル由来の要素の組の番号（0 は組なし）
    pub group: u32,
    /// プロセス置換 `<(…)` の出力の見積もり
    pub psub: Option<Stdin>,
    /// 引用なしでグロブ文字を含む POSIX の語
    pub glob: bool,
}

impl Arg {
    /// 静的な文字列から作る（cmd の分割結果・本文の語）
    pub fn literal(s: &str) -> Arg {
        Arg {
            value: Some(s.into()),
            raw: s.into(),
            template: s.into(),
            dq_only: true,
            ..Default::default()
        }
    }
    pub fn text(&self) -> &str {
        self.value.as_deref().unwrap_or(&self.raw)
    }
    pub fn lower(&self) -> String {
        self.value.as_deref().unwrap_or("").to_lowercase()
    }
}

/// PowerShell 本文の解析依頼（解析は H2 の常駐解析器が行う）
pub struct PsRequest<'a> {
    pub code: &'a str,
    /// 動的な部分を番兵の名前に置き換えた本文か（W4）。単引用の文字列定数の中だけなら許可する。
    pub sentinel: bool,
    /// 登録済み実行ファイルの昇格起動（E1）を使えるか。入口の本文は真、入れ子の pwsh は `-NoProfile` 付きのときだけ真
    pub elevation: bool,
}

/// PowerShell 解析器への口。H1 の既定は拒否（`Unavailable`）で、H2 が実装を差し込む。
pub trait PsAnalyzer: Send {
    fn analyze(&mut self, req: &PsRequest, depth: u32) -> Verdict;
}

/// 判定の文脈。CLI の絶対パス（prunlet の信頼）と PowerShell 解析器、今の解釈系統を持つ。
pub struct Ctx<'a> {
    /// フックを起動した配置済みCLIの絶対パス。空なら prunlet を信頼しない
    pub cli: &'a str,
    pub ps: &'a mut dyn PsAnalyzer,
    pub interp: Interp,
    /// いま検査している入れ子の pwsh が `-NoProfile` 付きか（プロファイルの `$PSDefaultParameterValues` で引数を足されないことの条件）
    pub noprofile: bool,
}

impl<'a> Ctx<'a> {
    pub fn new(cli: &'a str, ps: &'a mut dyn PsAnalyzer, interp: Interp) -> Ctx<'a> {
        Ctx {
            cli,
            ps,
            interp,
            noprofile: false,
        }
    }
}

impl Ctx<'_> {
    /// 拒否する（常に `Err`）
    pub fn deny<T>(
        &self,
        category: &'static str,
        rule: &'static str,
        token: impl Into<String>,
    ) -> Result<T, Reason> {
        Err(Reason {
            category,
            rule,
            token: token.into(),
            interp: self.interp,
            node: String::new(),
        })
    }
    /// `node` を付けた拒否（別名・関数の定義を作る・書き換える拒否など）。`deny` と同じく常に `Err`
    pub fn deny_counted(
        &self,
        category: &'static str,
        rule: &'static str,
        token: impl Into<String>,
        node: &str,
    ) -> Verdict {
        Err(Reason {
            category,
            rule,
            token: token.into(),
            interp: self.interp,
            node: node.into(),
        })
    }
    /// 解釈系統を切り替えて本文を検査し、終わったら戻す（拒否文の `interpretation=` を、実際に読んだ系統にするため）
    pub fn within<T>(&mut self, interp: Interp, f: impl FnOnce(&mut Self) -> T) -> T {
        let saved = std::mem::replace(&mut self.interp, interp);
        let out = f(self);
        self.interp = saved;
        out
    }
}
