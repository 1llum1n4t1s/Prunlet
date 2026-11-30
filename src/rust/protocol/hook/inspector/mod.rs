use super::*;

/// 深さ0で全体がEncodedCommand呼び出しだけの本文を判定する（一度だけコンパイルする）。
static STANDALONE_ENCODED: LazyLock<std::result::Result<Regex, regex::Error>> =
    LazyLock::new(|| {
        Regex::new(
            r"(?i)\A[ \t]*(?:pwsh|powershell)(?:\.exe)?[ \t]+-NoProfile[ \t]+-EncodedCommand[ \t]+([A-Za-z0-9+/]+={0,2})[ \t]*\z",
        )
    });

mod command;
mod operands;
mod posix;

#[derive(Default)]
pub(super) struct Inspector {
    pub(super) mode: Option<Mode>,
    /// CMD規則で、いま検査している文の直後が`;`だったか。cmd.exeでは`;`は空白相当の区切りで、
    /// `cmd /d;/c del x`のように`cmd`の引数列を途中で割れない。字句解析は`;`を文境界にするため、
    /// 本文switchを持たない`cmd`の直後に`;`が続く形をwrapper側で拒否するのに使う。
    pub(super) cmd_semicolon: bool,
    /// いまのshell規則が明示されたものか（hookのshell指定・`cmd /c`等の本文）。
    /// shell不明で候補の規則を順に当てている間はfalse。CMD規則の`=`での実行名打切りに使う。
    pub(super) explicit: bool,
    /// shellを指定できるツール（Bash以外）でshellが未指定か。`call=…`等をPOSIXの代入として通さない判定に使う
    /// （Bashツールの入力は、従来どおり代入として通す）。
    pub(super) shell_unspecified: bool,
    /// いま字句解析している文字列（文字単位）。CMD規則の`start`の文を、語の位置（`Token::pos`）から
    /// 元の文字列で取り直すのに使う。入れ子の本文を検査している間は、その本文を指す。
    pub(super) source: Vec<char>,
    pub(super) detection: Option<String>,
    pub(super) posix_script: bool,
    /// 入力全体が単独の静的EncodedCommandで、復号本文をPowerShellとして確定検査したか。
    /// このときshell不明時の「候補の解釈」注記とEncodedCommand案内は事実に合わないため付けない。
    pub(super) standalone_encoded: bool,
    /// このhookを起動した配置済みCLIと設定の絶対パス。管理者起動の許可リスト照合だけに使う。
    /// 空のとき（単体の検査器テスト等）は管理者起動を一切許可しない。
    pub(super) admin_cli: String,
    pub(super) admin_config: String,
    /// 最初の検知が削除命令（ファイル・レジストリ）か。検査不能による拒否と区別し、
    /// 拒否理由に付ける案内の長さを変えるのに使う。
    pub(super) deletion: bool,
    /// 字句解析の読みの系統（`LexOptions::legacy`）。`None`は最上位で、新しい読みと従来の読みの両方で検査する。
    /// 入れ子の本文（`$(…)`・wrapperの本文）は外側の読みの系統を引き継ぎ、読みの数を深さごとに増やさない。
    pub(super) reading: Option<bool>,
    /// CMD-R3: 検査中の文でCMD形の`set`定義（`set X=…`）を見たか。`;`は文を区切らないため、`set PATH=x;%PATH%`の
    /// `;`で割れた後ろの語は`set`の値の続きで実行名ではない。`;`以外の文境界で戻す。
    pub(super) cmd_set_pending: bool,
    /// CMD-R7〜R11で拒否したか。拒否文にcmd.exeの読みに関する案内（削除はPrunlet CLI、ほかのWindows操作はPowerShell）を足す印。
    pub(super) cmd_rule: bool,
    /// テスト用: `contains`を呼んだ回数。時間ではなく回数で、同じ本文を検査し直していないかを確かめる（HK-5）。
    #[cfg(test)]
    pub(super) inspections: usize,
}
impl Inspector {
    fn detected(&mut self, reason: &str, token: &str) -> bool {
        if self.detection.is_none() {
            self.deletion = matches!(reason, "deletion command" | "registry deletion command");
            let label = match self.mode {
                Some(Mode::Cmd) => "CMD",
                Some(Mode::PowerShell) => "PowerShell",
                Some(Mode::Posix) => "POSIX",
                None => "undetermined",
            };
            self.detection = Some(format!(
                "Prunlet rejected this command: {reason}; detected token {}; interpretation={label}.",
                json!(token)
            ));
        }
        true
    }
    /// CMD-R6〜R11の拒否。規則IDを理由に添え、拒否文へcmd.exeの読みに関する案内を足す印（`cmd_rule`）を立てる。
    /// 長い本文を理由へ載せないよう、検知した語は先頭120文字までにする。
    fn detected_cmd(&mut self, rule: &str, reason: &str, token: &str) -> bool {
        if self.detection.is_none() {
            self.cmd_rule = true;
        }
        let shown: String = token.chars().take(120).collect();
        self.detected(&format!("{reason} ({rule})"), &shown)
    }
    pub(super) fn contains(
        &mut self,
        script: &str,
        depth: usize,
        mode: Option<Mode>,
        strict: bool,
    ) -> Result<bool> {
        #[cfg(test)]
        {
            self.inspections += 1;
        }
        // 深さ上限を超えた本文は検査していないため、shell規則を問わず安全側に拒否する。
        if depth > 4 {
            return Ok(self.detected("inspection depth limit exceeded", &depth.to_string()));
        }
        if depth == 0 {
            let re = compiled(&STANDALONE_ENCODED)?;
            if let Some(m) = re.captures(script) {
                let data = &m[1];
                if data.starts_with('/') {
                    bail!("EncodedCommand cannot begin with a slash.");
                }
                let bytes = STANDARD.decode(data)?;
                if bytes.is_empty() || bytes.len() % 2 != 0 || STANDARD.encode(&bytes) != data {
                    bail!("EncodedCommand requires canonical UTF-16LE Base64.");
                }
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let decoded = String::from_utf16(&units)?;
                if decoded.contains('\0') {
                    bail!("EncodedCommand contains a NUL character.");
                }
                self.standalone_encoded = true;
                return self.contains(&decoded, depth + 1, Some(Mode::PowerShell), true);
            }
        }
        let modes = if let Some(m) = mode {
            vec![m]
        } else if cfg!(windows) {
            vec![Mode::Cmd, Mode::PowerShell, Mode::Posix]
        } else {
            vec![Mode::Posix]
        };
        for m in modes {
            let previous = self.mode;
            let previous_semicolon = self.cmd_semicolon;
            let previous_explicit = self.explicit;
            self.mode = Some(m);
            self.explicit = mode.is_some();
            let previous_reading = self.reading;
            let result = (|| -> Result<bool> {
                // POSIX規則で解釈が分かれる箇所は、別の読みでも検査する（LexOptions参照）。
                // `>& 名前`があれば名前をリダイレクト対象としてつなぐ読み、引用しない終端語のヒアドキュメント
                // 本文があれば本文の`'`・`"`を引用としない読みでも検査し、どれかで検知すれば拒否する。
                // POSIX規則と非strictのPowerShell規則では、新しい読みに加えて従来の読み（`legacy`）でも検査する。
                // 新しい読みが置き換えた解釈の誤りで、従来の読みなら検知できた削除を見逃さないため。
                let legacy_applies = m == Mode::Posix || (m == Mode::PowerShell && !strict);
                let readings: &[bool] = match previous_reading {
                    _ if !legacy_applies => &[false],
                    None => &[false, true],
                    Some(false) => &[false],
                    Some(true) => &[true],
                };
                let mut found = LexFound::default();
                for &legacy in readings {
                    for (attach, literal) in
                        [(false, false), (true, false), (false, true), (true, true)]
                    {
                        if (attach && !found.ampersand_name)
                            || (literal && (legacy || !found.unquoted_heredoc_body))
                        {
                            continue;
                        }
                        let options = LexOptions {
                            attach_ampersand_name: attach,
                            literal_heredoc_body: literal,
                            legacy,
                        };
                        // 入れ子の本文はこの読みの系統で検査する。CMD規則など読みの区別のない規則では外側の系統を保つ。
                        self.reading = if legacy_applies {
                            Some(legacy)
                        } else {
                            previous_reading
                        };
                        if self.lexed(script, m, depth, strict, options, &mut found)? {
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            })();
            self.reading = previous_reading;
            self.mode = previous;
            self.cmd_semicolon = previous_semicolon;
            self.explicit = previous_explicit;
            if result? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// 1つの読み（`options`）で字句解析し、文ごとに検査する。CMD規則では、検査の間`source`を`script`にする。
    fn lexed(
        &mut self,
        script: &str,
        m: Mode,
        depth: usize,
        strict: bool,
        options: LexOptions,
        found: &mut LexFound,
    ) -> Result<bool> {
        if m != Mode::Cmd {
            return self.lexed_statements(script, m, depth, strict, options, found);
        }
        // CMD-R7: 引用符を作れる置換（R7a）と`%CMDCMDLINE`（R7b）は、展開後の文字列を静的に決められない。
        if let Some(rule) = cmd_forbidden_expansion(script) {
            return Ok(self.detected_cmd(
                rule,
                "CMD environment variable expansion cannot be inspected",
                script,
            ));
        }
        let saved = std::mem::replace(&mut self.source, script.chars().collect());
        let result = self.lexed_statements(script, m, depth, strict, options, found);
        self.source = saved;
        result
    }
    fn lexed_statements(
        &mut self,
        script: &str,
        m: Mode,
        depth: usize,
        strict: bool,
        options: LexOptions,
        found: &mut LexFound,
    ) -> Result<bool> {
        // 外側の文の終端（呼出し時点の値）。各読みの最後の文で引き継ぐ。
        let previous_semicolon = self.cmd_semicolon;
        found.uninspectable = None;
        let tokens = tokens_with(script, m, strict, options, found)?;
        // 新しい読みで終わりを確定できない構文（閉じない`"$(`・終端語を確定できないヒアドキュメント）は拒否する。
        if let Some((reason, token)) = found.uninspectable.take() {
            return Ok(self.detected(reason, &token));
        }
        let mut words = Vec::new();
        let mut control = self.posix_script;
        // CMD-R9: `for /f`のコマンド集合を、文をまたいで文字の有無だけで判定する状態（CMDの読みだけで使う）。
        let mut for_set = ForSet::default();
        // 直前の`;`の前の文が`call`で終わったか（境界の処理を参照）。
        let mut call_pending = false;
        // 直前の`;`の前の文が`if`で終わったときの、`if`の語（`call_pending`と同じ形）。
        let mut if_pending: Option<Token> = None;
        for token in tokens {
            if token.boundary {
                // CMD-R9: `if;1==1 del x`・`for;/f %i in ('del x')`の`;`は、cmd.exeでは空白と同じで`if`・`for`の
                // 文の続きになる。文を割ると後ろの語が離れるため、集めた語が`if`・`for`だけなら文を続ける。
                if self.mode == Some(Mode::Cmd) && token.text == ";" && cmd_keyword_only(&words) {
                    continue;
                }
                // CMD-R9: `1==1,call;^^^del x`のように、末尾が`call`の文に`;`で続く文は、cmd.exeでは`call`の
                // 引数になり読み直される。続く文の最初の実行語に`^`があれば拒否する（拒否を足すだけの規則）。
                if self.mode == Some(Mode::Cmd) {
                    if self.call_pending_rejects(call_pending, &words) {
                        return Ok(true);
                    }
                    let last_call = words
                        .iter()
                        .rev()
                        .find(|t| !cmd_blank_word(t))
                        .is_some_and(|t| cmd_keyword_part(&t.text, "call"));
                    call_pending = token.text == ";" && (last_call || (words.is_empty() && call_pending));
                }
                // CMD-R9: 末尾が`if`の文に`;`で続く文（`@ if ;1==1 del x`）は、cmd.exeでは`if`の続きになる。
                // 元の検査に加えて、`if`を前置きした語列も検査する（拒否を足すだけの規則）。
                let previous_if = if_pending.take();
                if self.mode == Some(Mode::Cmd) {
                    if_pending = words
                        .iter()
                        .rev()
                        .find(|t| !cmd_blank_word(t))
                        .filter(|t| token.text == ";" && cmd_keyword_part(&t.text, "if"))
                        .map(|t| Token {
                            text: "if".into(),
                            ..t.clone()
                        })
                        .or_else(|| {
                            previous_if
                                .clone()
                                .filter(|_| token.text == ";" && words.is_empty())
                        });
                }
                // CMD規則の字句解析だけが`;`・`(`の境界に";"・"("を載せる。直前の文の末尾が`;`かを伝える。
                self.cmd_semicolon = token.text == ";";
                if self.for_set_rejects(&mut for_set, &words) {
                    return Ok(true);
                }
                if self.statement(&words, depth, strict, &mut control)? {
                    return Ok(true);
                }
                if self.if_prefixed_statement(previous_if, &words, depth, strict, &mut control)? {
                    return Ok(true);
                }
                // CMD-R3: `;`はcmd.exeでは文の区切りではない（`set PATH=x;%PATH%`は1つの文）。`;`以外の境界で戻す。
                if token.text != ";" {
                    self.cmd_set_pending = false;
                }
                words.clear();
            } else {
                words.push(token);
            }
        }
        // 最後の文の後ろは、入れ子の本文ならそれを含む外側の文の終端を引き継ぐ。
        // cmd.exeは`cmd /c cmd;/c del x`の本文を`;`以降まで含めて渡すため、本文末尾の`cmd`も
        // `;`に続く引数を受ける。最上位（previous_semicolon=false）では終端なしになる。
        self.cmd_semicolon = previous_semicolon;
        if self.mode == Some(Mode::Cmd) && self.call_pending_rejects(call_pending, &words) {
            return Ok(true);
        }
        if self.for_set_rejects(&mut for_set, &words) {
            return Ok(true);
        }
        let found = self.statement(&words, depth, strict, &mut control)?;
        let found = found
            || self.if_prefixed_statement(if_pending, &words, depth, strict, &mut control)?;
        self.cmd_set_pending = false;
        Ok(found)
    }
    /// CMD-R9: 直前の`;`の前の文が`if`で終わっていた（`pending`は`if`の語）とき、この文`words`に`if`を前置きした
    /// 語列を追加で検査する。`pending`が無いか文が空なら何もしない。
    fn if_prefixed_statement(
        &mut self,
        pending: Option<Token>,
        words: &[Token],
        depth: usize,
        strict: bool,
        control: &mut bool,
    ) -> Result<bool> {
        let Some(keyword) = pending.filter(|_| !words.is_empty()) else {
            return Ok(false);
        };
        let mut prefixed = Vec::with_capacity(words.len() + 1);
        prefixed.push(keyword);
        prefixed.extend_from_slice(words);
        self.statement(&prefixed, depth, strict, control)
    }
    /// CMD-R9: 直前の`;`の前の文が`call`で終わっていたとき（`pending`）、この文の最初の実行語に`^`があれば拒否する。
    fn call_pending_rejects(&mut self, pending: bool, words: &[Token]) -> bool {
        let first = words.iter().find(|t| !cmd_blank_word(t));
        if !pending || !first.is_some_and(|t| t.escaped || t.text.contains('^')) {
            return false;
        }
        let shown = first.map_or("call", |t| t.text.as_str()).to_owned();
        self.detected_cmd(
            "CMD-R9",
            "CMD call with a caret in the command name cannot be inspected",
            &shown,
        )
    }
    /// CMD-R9: CMDの読みで、`for … /f … in`より後ろ（`do`の前）に`'`・`` ` ``があれば、`for /f`のコマンド集合
    /// （`'…'`・usebackqの`` `…` ``）として拒否する。cmd.exeは集合の文字列を子のcmd.exeへ渡すため、本文を読まずに
    /// 文字の有無だけで判定する（判定は`ForSet::rejects`）。
    fn for_set_rejects(&mut self, for_set: &mut ForSet, words: &[Token]) -> bool {
        if self.mode != Some(Mode::Cmd) || !for_set.rejects(words) {
            return false;
        }
        let shown = words.first().map_or("for", |t| t.text.as_str()).to_owned();
        self.detected_cmd(
            "CMD-R9",
            "CMD for /f command set cannot be inspected",
            &shown,
        )
    }
    fn statement(
        &mut self,
        words: &[Token],
        depth: usize,
        strict: bool,
        control: &mut bool,
    ) -> Result<bool> {
        if self.mode == Some(Mode::Posix) {
            if let Some(first) = words.first() {
                *control |= matches!(
                    first.text.as_str(),
                    "if" | "elif"
                        | "then"
                        | "else"
                        | "while"
                        | "until"
                        | "for"
                        | "select"
                        | "do"
                        | "case"
                        | "coproc"
                );
            }
            // 文頭のリダイレクトと対象語（`>out`・`2>&1`）は実行名ではないため、読み飛ばした先の語を判定する。
            // 飛ばした先が無ければ（`>out`だけの文）コマンドを実行しない。
            if let Some(head) = words.get(leading_redirect_words(words, false)) {
                // 代入（`b=$(basename $f)`）の右辺は実行名ではないため、制御構文の中でも
                // posix_prefixで代入を剥がした後の実行名だけを動的かどうか判定する。
                // `[`・`[[`はtest組込みで、`[`単独はglobとして展開されない。
                let static_head =
                    compiled(&ASSIGNMENT)?.is_match(&head.text) || posix_test_builtin(head);
                if *control
                    && ((head.dynamic && !static_head)
                        || compiled(&REDIRECTION)?.is_match(&head.text))
                {
                    return Ok(self.detected(
                        "dynamic or unsupported POSIX control body cannot be inspected",
                        &head.text,
                    ));
                }
            }
        }
        self.command(words, depth, strict)
    }
}
/// CMD規則で、先頭の`@ , ; =`を除くと空になる語（区切りだけの語）か。
fn cmd_blank_word(token: &Token) -> bool {
    token.text.trim_start_matches(CMD_NAME_PREFIX).is_empty()
}
