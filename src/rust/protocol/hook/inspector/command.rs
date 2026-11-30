use super::*;
use std::ops::ControlFlow;

impl Inspector {
    pub(super) fn command(&mut self, w: &[Token], depth: usize, strict: bool) -> Result<bool> {
        self.command_from(w, depth, strict, false)
    }
    /// `command`の本体。`expanded`は、`w`の語の`$(…)`を同じ深さの呼出し元が`noncanonical`で検査済みか。
    ///
    /// 同じ深さで語列の後ろだけを検査し直す再帰（先頭のリダイレクト・空の`${…}`の読み飛ばし）は、呼出し元の
    /// `noncanonical`が全語の`$(…)`を検査し終えて検知しなかった後に行う。語ごとの`$(…)`の検査は語の位置に
    /// 依らないため、再帰先で同じ本文を検査し直さない。し直すと、入れ子の各段の先頭にリダイレクトを置いた入力
    /// （`>/dev/null echo "$(>/dev/null echo "$(…)")"`）で、段ごとに検査が倍になり深さに対して指数的に増える。
    fn command_from(
        &mut self,
        w: &[Token],
        depth: usize,
        strict: bool,
        expanded: bool,
    ) -> Result<bool> {
        if w.is_empty() {
            return Ok(false);
        }
        // contains()と同じく、深さ上限はshell規則を問わずfail-closedにする。
        if depth > 4 {
            return Ok(self.detected("inspection depth limit exceeded", &depth.to_string()));
        }
        if self.noncanonical(w, depth, expanded)? {
            return Ok(true);
        }
        // 先頭のリダイレクト（`2>/dev/null rm x`・`>out rm x`）は実行名ではない。対象語まで読み飛ばし、
        // 次の語を実行名として検査する（飛ばさないと、リダイレクトの語が実行名になり削除名が隠れる）。
        let redirects = leading_redirect_words(w, self.mode == Some(Mode::PowerShell));
        if redirects > 0 {
            return if redirects >= w.len() {
                Ok(false)
            } else {
                self.command_from(&w[redirects..], depth, strict, true)
            };
        }
        if self.mode == Some(Mode::Posix) {
            // bashはブレース展開の後で実行名を決める（`r{m,} x`は`rm r x`、`{unlink,x}`は`unlink x`）。
            // 実行名の位置の語にブレース展開があれば、展開後の名前を推測せず検査不能として拒否する。
            // 代入語（`a={x,y}`）はbashが展開しないため、posix_prefixで剥がしてから後続を同じく判定する。
            if w[0].brace && !compiled(&ASSIGNMENT)?.is_match(&w[0].text) {
                return Ok(self.detected(
                    "POSIX brace expansion in the command name cannot be inspected",
                    &w[0].text,
                ));
            }
            // 添字に空白を含む配列代入（`a[1 + 1]=5 unlink y`）は、bashは添字の中の空白ごと1語の代入として読むが、
            // 字句解析は空白で語を割る。実行名の位置で`名前[`が同じ語の中で閉じないまま終わる形は検査不能として拒否する。
            if posix_unclosed_subscript(&w[0]) {
                return Ok(self.detected(
                    "POSIX array subscript with blanks cannot be inspected",
                    &w[0].text,
                ));
            }
            // 実行名の位置の`${…}`（パラメーター展開）は、空に展開されると語の残りや後続の語が実行名になる
            // （`${X}rm -rf y`・`${X} rm -rf y`）。展開の後ろの残り（空なら後続の語）を実行名として検査する。
            if !compiled(&ASSIGNMENT)?.is_match(&w[0].text)
                && let Some(rest) = posix_parameter_rest(&w[0].text)
            {
                // 語全体が引用なしの展開だけ（`${X}`）なら、空に展開されて次の語が実行名になりうる。
                // 同じ形の語とリダイレクトが続く間は読み飛ばし、最初の残りの語から1回だけ検査する。
                // 語ごとに再帰すると、大量に並んだ入力（`${a} ${a} …`）で再帰の深さと計算量が語数に比例して増える。
                let found = if rest.is_empty() {
                    let empty = posix_empty_parameter_word(&w[0])?;
                    let mut next = 1;
                    if empty {
                        while next < w.len() {
                            let redirects = leading_redirect_words(&w[next..], false);
                            if redirects > 0 {
                                next += redirects;
                            } else if posix_empty_parameter_word(&w[next])? {
                                next += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    empty && next < w.len() && self.command_from(&w[next..], depth, strict, true)?
                } else {
                    let mut copy = Vec::with_capacity(w.len());
                    let mut head = Token::new(rest);
                    head.dynamic = rest.contains(['$', '`', '*', '?', '[']);
                    copy.push(head);
                    copy.extend_from_slice(&w[1..]);
                    // 先頭の残りの語は新しい語（`$(…)`の印なし）で、残りの語は呼出し元で検査済み。
                    self.command_from(&copy, depth, strict, true)?
                };
                if found {
                    return Ok(true);
                }
            }
            if let Some(result) = self.posix_prefix(w, depth, strict)? {
                return Ok(result);
            }
            if let Some(result) = self.posix_shell(w, depth, strict, Some(Mode::Posix))? {
                return Ok(result);
            }
        }
        let mut i = 0;
        // CMD規則では先頭の`, ; =`も落とし、`cmd`直結の`/c`等を分離する（exec_name参照）。
        let mut current = exec_name_in(&w[0].text, self.mode, self.explicit);
        if self.mode == Some(Mode::Cmd) {
            match self.cmd_exec_position(w, i, current, depth, strict)? {
                ControlFlow::Break(result) => return Ok(result),
                ControlFlow::Continue((next, name)) => {
                    i = next;
                    current = name;
                }
            }
            // CMD-R3: 実行名が`%`・`!…!`の展開で決まる語（`%COMSPEC% /c del x`・`for %i in (del) do %i x`）は、
            // 展開後の名前を静的に決められないため拒否する。直結した残りが次の実行名になる場合も同じ。
            let tail = current
                .glued
                .map(|tail| tail.trim_start_matches([',', ';', '=']));
            if self.cmd_dynamic_exec(&w[i], &w[i].text)
                || tail.is_some_and(|t| self.cmd_dynamic_exec(&w[i], t))
            {
                return Ok(
                    self.detected("CMD dynamic command name cannot be inspected", &w[i].text)
                );
            }
        }
        let ExecName {
            name: first_name,
            shown: first_shown,
            glued: first_glued,
        } = current;
        let mut name = first_name;
        let mut shown = first_shown;
        let mut glued = first_glued;
        // 引用で始まる文は文字列dataだが、`$h['k']=Remove-Item x`のように添字・メンバー名の引用を含む代入は右辺を検査する。
        if strict && w[i].quote_start == Some(0) {
            return Ok(self.assignment(w, i, depth, strict)?.unwrap_or(false));
        }
        // PowerShellのdot呼出し演算子（`. <command>`）は後続語をコマンドとして現在のscopeで実行する。
        // strictでは字句解析の段階で拒否済みなので、ここに来るのは非strictのPowerShell規則だけである。
        // `.\x.ps1`や`./x`は語全体が実行名なので対象外とし、語がちょうど`.`の場合だけ後続を実行名にする。
        if self.mode == Some(Mode::PowerShell) && w[i].text == "." && !w[i].quoted {
            i += 1;
            if i >= w.len() {
                return Ok(false);
            }
            let next = exec_name_in(&w[i].text, self.mode, self.explicit);
            name = next.name;
            shown = next.shown;
            glued = next.glued;
        }
        if matches!(name.as_str(), "call" | "command" | "exec") {
            i += 1;
            if i >= w.len() || w[i].text.starts_with('-') {
                return Ok(false);
            }
            let next = exec_name_in(&w[i].text, self.mode, self.explicit);
            name = next.name;
            shown = next.shown;
            glued = next.glued;
        }
        if self.mode == Some(Mode::Cmd) {
            // CMD-R3: `call`の後ろの語も実行名の位置にある。
            if self.cmd_dynamic_exec(&w[i], &w[i].text) {
                return Ok(
                    self.detected("CMD dynamic command name cannot be inspected", &w[i].text)
                );
            }
            // CMD-R3: CMD形の`set`定義（後続の語に`=`。`set -e`は非該当）を見た印。`;`で割れた後ろの語は実行名ではない。
            self.cmd_set_pending |=
                name == "set" && w[i + 1..].iter().any(|t| t.text.contains('='));
        }
        // 条件中のquoted dataをCMD/PowerShellのalias名だけでPOSIX削除と推定しない。
        let posix_delete =
            self.mode == Some(Mode::Posix) && matches!(name.as_str(), "rm" | "rmdir" | "unlink");
        if posix_delete || self.mode != Some(Mode::Posix) && non_posix_delete_name(&name) {
            // 報告する語も判定と同じ名前にする（`,del`は`del`、`rd/s/q`は`rd`）。
            return Ok(self.detected("deletion command", shown));
        }
        if name == "reg" {
            // CMD規則で`reg,delete x`・`reg/delete x`のように実行名へ直結した残りがある場合、
            // reg.exeが受け取る引数の区切りを確定できないため、残りの先頭が`delete`なら拒否側に倒す。
            let attached_delete = glued.is_some_and(|tail| {
                let tail = tail.trim_start_matches(['/', ',', ';', '=']);
                tail.get(..6)
                    .is_some_and(|head| head.eq_ignore_ascii_case("delete"))
            });
            let next_delete = w
                .get(i + 1)
                .is_some_and(|t| t.text.eq_ignore_ascii_case("delete"));
            return Ok((attached_delete || next_delete)
                && self.detected("registry deletion command", "reg delete"));
        }
        // 共通指示の管理者起動だけは、EncodedCommand内のStart-Processでも許可する。
        // 引数文字列を再びCMD規則で字句解析すると、cmd.exeが実際に解釈する形（引用剥がし・`&`等）との
        // ずれを検査器が抱えるため、固定形の許可リスト照合に限る（`admin_cmd_start_process`参照）。
        // CMD-R11: 非strictのPowerShell規則では、`Start-Process`が`cmd`・`.bat`・`.cmd`を起動する形を
        // （管理者起動の固定形を除いて）拒否する。起動した子がコマンド行をcmd.exeとして読み直すため。
        if self.mode == Some(Mode::PowerShell)
            && matches!(name.as_str(), "start-process" | "start" | "saps")
        {
            if admin_cmd_start_process(&w[i + 1..], &self.admin_cli, &self.admin_config) {
                if strict {
                    return Ok(false);
                }
            } else if !strict && start_process_launches_cmd(&w[i + 1..]) {
                return Ok(self.detected_cmd(
                    "CMD-R11",
                    "PowerShell Start-Process of cmd, .bat or .cmd cannot be inspected",
                    &name,
                ));
            }
        }
        if strict
            && matches!(
                name.as_str(),
                "iex" | "invoke-expression" | "start-process" | "start" | "saps"
            )
        {
            return Ok(self.detected(
                "dynamic invocation inside EncodedCommand cannot be inspected",
                &name,
            ));
        }
        // 静的な`.ps1`を`-File`で実行するpwshは、非strictの検査と同じくscriptファイル実行として扱う
        // （ファイル内容はどちらの経路でも検査しない）。`-Command`・EncodedCommand・標準入力（`-File -`）・
        // 動的なパス・未知の起動オプションは従来どおり入れ子shellとして拒否する。
        if strict
            && matches!(name.as_str(), "pwsh" | "powershell")
            && static_powershell_file(&w[i + 1..])
        {
            return Ok(false);
        }
        if strict && wrapper(&name) {
            return Ok(self.detected(
                "nested shell inside EncodedCommand cannot be inspected",
                &name,
            ));
        }
        // 代入右辺や`return`等の式はPowerShellではコマンドとして実行される。
        // EncodedCommand復号本文（strict）だけでなく、明示pwshや`pwsh -Command`本文などの
        // 非strictなPowerShell規則でも検査する。引用された右辺・ヒアストリングはdataとして扱う。
        if strict || self.mode == Some(Mode::PowerShell) {
            if matches!(name.as_str(), "return" | "throw" | "exit") {
                return self.expression(w, i + 1, depth, strict);
            }
            // 代入として読めても右辺に削除がなければ、入れ子shellなどの後続の検査へ進む。
            if self.assignment(w, i, depth, strict)? == Some(true) {
                return Ok(true);
            }
        }
        if name == "if" {
            // CMD-R9: `if,1==1 del x`・`if;`・`if=`は、`if`に直結した残りが条件の先頭の語になる。残りを字句解析し直して
            // `if`の後ろへ並べ、通常の`if`と同じく条件を読み飛ばして後続の実行名を検査する。
            let reread;
            let (w, i) = match glued.filter(|_| self.mode == Some(Mode::Cmd)) {
                Some(tail) => match cmd_reread_if(w, i, tail, strict)? {
                    Some(words) => {
                        reread = words;
                        (&reread[..], 0)
                    }
                    None => {
                        return Ok(self.detected_cmd(
                            "CMD-R9",
                            "CMD if with a delimiter attached to the keyword cannot be inspected",
                            &w[i].text,
                        ));
                    }
                },
                None => (w, i),
            };
            // CMD-R9: cmd.exeは`==`の右辺を`=`でも区切るため、`if 1==1=del x`の`del`が実行される。
            // 条件の語（`/i`・`not`・`exist`・`==`・`equ`等の形で数えた範囲）に、`==`を除いて`=`が残れば、
            // 引用の解釈に立ち入らず拒否する（`if 1 == 1=del x`・`if exist a=del x`）。
            if self.mode == Some(Mode::Cmd) && cmd_if_condition_has_equals(&w[i + 1..]) {
                return Ok(self.detected_cmd(
                    "CMD-R9",
                    "CMD if comparison with a delimiter after the right-hand side cannot be inspected",
                    &w[i].text,
                ));
            }
            // CMD規則では、条件の語に引用外の`,`が直結した形（`if exist x,del y`・
            // `if exist C:\x,del/q,C:\x`）もcmd.exeは`,`で区切って後続を実行する。
            // `if_command`は語単位で条件を数えるため、先に引用外の`,`で語を割り直してから判定する。
            // 割り直しは`,`を含む語がある場合だけ行い、それ以外は従来の語列をそのまま使う。
            let (words, mut c): (Cow<[Token]>, usize) = if self.mode == Some(Mode::Cmd)
                && w[i + 1..].iter().any(|t| !t.commas.is_empty())
            {
                (Cow::Owned(split_cmd_commas(&w[i + 1..])), 0)
            } else {
                (Cow::Borrowed(w), i + 1)
            };
            if words
                .get(c)
                .is_some_and(|t| t.text.eq_ignore_ascii_case("/i"))
            {
                c += 1;
            }
            if words
                .get(c)
                .is_some_and(|t| t.text.eq_ignore_ascii_case("not"))
            {
                c += 1;
            }
            return match if_command(&words, c) {
                Some(s) => self.command(&words[s..], depth + 1, strict),
                None => Ok(false),
            };
        }
        // CMD-R6: Git Bashの`start`（/usr/bin/start）は、cmd.exeの内部コマンド`start`へ引数を渡す。
        if cfg!(windows) && self.mode == Some(Mode::Posix) && name == "start" {
            return self.msys_start(&w[i + 1..], depth, strict);
        }
        // CMD-R11: `forfiles /c`の本文はcmd.exeが読む。`/c`・`-c`の語（`//c`・直結本文を含む）があれば拒否する。
        if name == "forfiles"
            && w[i + 1..].iter().any(|t| {
                let text = t.text.to_ascii_lowercase();
                let option = text.trim_start_matches(['/', '-']);
                text.len() > option.len() && option.starts_with('c') && (option.len() == 1 || text.starts_with('/'))
            })
        {
            return Ok(self.detected_cmd(
                "CMD-R11",
                "forfiles /c command line cannot be inspected",
                &name,
            ));
        }
        // CMD-R11: `.bat`・`.cmd`の直接実行は、外側がCMD以外だとCreateProcessが`cmd /c`で読み直す。
        // 引数が単純な値（`cmd_simple_value`）でなければ拒否する。外側がCMDのときは同じプロセスで解析済み。
        if cfg!(windows)
            && self.mode != Some(Mode::Cmd)
            && (name.ends_with(".bat") || name.ends_with(".cmd"))
        {
            let powershell = self.mode == Some(Mode::PowerShell);
            let args = without_redirect_words(&w[i + 1..], powershell);
            if let Some(word) = args.iter().find(|t| !cmd_simple_value(t, powershell)) {
                return Ok(self.detected_cmd(
                    "CMD-R11",
                    "arguments of a .bat or .cmd file cannot be inspected",
                    &word.text,
                ));
            }
        }
        if !wrapper(&name) {
            return Ok(false);
        }
        // cmd.exeはPowerShell・POSIX shellと異なるswitch規則を持つため専用に解析する。
        if name == "cmd" {
            return self.cmd_wrapper(w, i, glued, depth, strict);
        }
        // 外側の規則（PowerShell・CMD）が何であれ、`sh`・`bash`・`zsh`はPOSIXのoption規則で起動される。
        // 結合flag（`-ec`・`-xc`）や`-c`後の`--`・option（`-c -- "<本文>"`）を、完全一致だけの下の走査が
        // 見落とさないよう先に解析する。検知しなければ従来の走査へ進み、検知範囲は狭めない。
        if matches!(name.as_str(), "sh" | "bash" | "zsh")
            && self.mode != Some(Mode::Posix)
            && let Some(true) = self.posix_shell(&w[i..], depth, strict, shell(&name))?
        {
            return Ok(true);
        }
        // Windows PowerShell 5.1の`powershell`は、名前のない位置引数を`-Command`として実行する
        // （pwsh 7は`-File`扱い）。値を取る既知optionを読み飛ばした最初の位置引数以降を本文として検査する。
        if name == "powershell"
            && let Some(result) = self.powershell_positional(w, i, depth, strict)
        {
            return result;
        }
        let ps = shell(&name) == Some(Mode::PowerShell);
        for j in i + 1..w.len() {
            if ps && encoded(&w[j].text) {
                return Ok(self.detected("noncanonical EncodedCommand invocation", &w[j].text));
            }
            if ps && file_option(&w[j].text) {
                return Ok(false);
            }
            // `/c`・`/k`はcmd専用分岐へ移したが、cmd以外のwrapperでも従来どおり本文として検査し、
            // 検知範囲を狭めない。
            if !(ps && command_option(&w[j].text))
                && !matches!(
                    w[j].text.as_str(),
                    "-c" | "-lc" | "-Command" | "-command" | "/c" | "/C" | "/k" | "/K"
                )
            {
                continue;
            }
            if j + 1 >= w.len() {
                return Ok(false);
            }
            return self.wrapper_body(&w[j + 1..], depth, shell(&name), strict);
        }
        Ok(false)
    }
    /// wrapperの本文（`-Command`・`-c`・位置引数の後ろの語列）を組み立てて検査する。
    ///
    /// 本文の後ろのリダイレクト（`pwsh -Command "Remove-Item y" > out.txt`・`2>&1`）は外側のshellが処理し、
    /// wrapperへ渡らない。除かずに連結すると引用した本文が1つの実行名として引用し直され、中の削除名を見落とすため、
    /// リダイレクトを除いた語列で検査する。除いた場合は、従来どおり除かない語列でも検査する（検知範囲を狭めない）。
    pub(super) fn wrapper_body(
        &mut self,
        rest: &[Token],
        depth: usize,
        body_mode: Option<Mode>,
        strict: bool,
    ) -> Result<bool> {
        let build = |words: &[Token]| {
            if words.len() == 1 && words[0].quoted {
                words[0].text.clone()
            } else {
                words
                    .iter()
                    .map(|t| quote_token(t, false))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        };
        let stripped = without_redirect_words(rest, self.mode == Some(Mode::PowerShell));
        if self.contains(&build(&stripped), depth + 1, body_mode, strict)? {
            return Ok(true);
        }
        if stripped.len() != rest.len() {
            return self.contains(&build(rest), depth + 1, body_mode, strict);
        }
        Ok(false)
    }
    /// CMD規則の実行名の位置を、変化がなくなるまで1つのループで整理する。
    /// 戻り値の`Break`は検査の結果が確定した場合、`Continue`は整理後の語の位置と実行名。
    /// 整理の規則は以下のとおり。
    // CMDの実行名の位置を、変化がなくなるまで1つのループで整理する。
    // - リダイレクトと対象語（`call >out del x`・`do >nul del %i`）は実行名ではないので読み飛ばす。
    // - 接頭辞の記号だけの語（`@ del x`・`, del x`・`@>nul del x`の`@`）は実行名ではないので読み飛ばす。
    // - `for ... do <cmd>`・`... else <cmd>`の`do`/`else`と`call`を剥がし、後続を実行名として読む
    //   （字句解析で括弧は文の境界になるため、先頭に残った制御語を剥がす）。
    // `do,del %i`・`else=del x`・`call,del x`のように区切りで直結した残りも、cmd.exeは
    // 次の実行名として実行するため、同じ語の位置のまま残りを評価し直す（残りは`w`を借用するだけで複製しない）。
    // 再帰でなくループで剥がし、大量に並んだ入力でも深さや計算量を増やさない。語を進める処理は語数で、
    // 同じ語の中で直結した残りを評価し直す処理は`CMD_GLUED_PREFIX_LIMIT`で回数が抑えられる。
    // POSIXの制御語はposix_prefixが別に扱うため、ここではCMD規則に限定する。
    fn cmd_exec_position<'a>(
        &mut self,
        w: &'a [Token],
        mut i: usize,
        mut current: ExecName<'a>,
        depth: usize,
        strict: bool,
    ) -> Result<ControlFlow<bool, (usize, ExecName<'a>)>> {
        // いま実行名として評価している文字列（語全体か、制御語に直結した残り）。
        let mut text = w[0].text.as_str();
        // `text`が語全体か（制御語に直結した残りでないか）。リダイレクトは語単位でだけ読み飛ばす。
        let mut whole = true;
        // 同じ語の中で直結した残りを評価し直した回数。各評価は残りの長さに比例するため、
        // `do,do,do,…`のような1語の連鎖で計算量が二乗にならないよう上限を設け、超えたら拒否する。
        let mut glued_steps = 0usize;
        // 直前の語が`call`か（次の語の`^`を拒否するため）。
        let mut after_call = false;
        loop {
            // CMD-R9: shell未指定（Bash以外のツール）では`call=…`・`if=…`・`for=…`を、POSIXの代入として通さず拒否する
            // （cmd.exeでは`=`が区切りで、後続の`^^^del x`などを読み直して実行する）。
            if self.shell_unspecified && !self.explicit && cmd_keyword_assignment(text) {
                return Ok(ControlFlow::Break(self.detected_cmd(
                    "CMD-R9",
                    "CMD keyword followed by an equals sign cannot be inspected",
                    text,
                )));
            }
            // 次の語へ進む語数（0なら今の位置で制御語を判定する）。
            let skip = if whole && leading_redirect_words(&w[i..i + 1], false) > 0 {
                leading_redirect_words(&w[i..], false)
            } else if (!whole || !w[i].quoted)
                && text.trim_start_matches(CMD_NAME_PREFIX).is_empty()
            {
                1
            } else if cmd_start_word(&w[i], text, whole, self.explicit) {
                // `start`の評価し直しも、1文の中の回数を抑える（取り直しは文の長さに比例するため）。
                glued_steps += 1;
                if glued_steps > CMD_GLUED_PREFIX_LIMIT {
                    return Ok(ControlFlow::Break(self.detected(
                        "too many CMD control words joined by delimiters cannot be inspected",
                        &current.name,
                    )));
                }
                match self.cmd_start_skip(w, i, whole, depth, strict)? {
                    ControlFlow::Break(result) => return Ok(ControlFlow::Break(result)),
                    ControlFlow::Continue(skip) => skip,
                }
            } else {
                let control = match current.glued {
                    // 区切りで切れた名前（cmd_prefix_word）。語の引用の有無は問わない（`call,"del" x`）。
                    Some(_) => cmd_prefix_word(&current.name),
                    // 引用されていない語全体が`do`/`else`/`call`（先頭の`@ , ; =`は落として比べる）。
                    // 経路形式（`x/do`）や引用された`"do"`は従来どおり制御語とみなさない。
                    None => {
                        let bare = text.trim_start_matches(CMD_NAME_PREFIX);
                        !w[i].quoted
                            && (bare.eq_ignore_ascii_case("do")
                                || bare.eq_ignore_ascii_case("else")
                                || bare.eq_ignore_ascii_case("call"))
                    }
                };
                if !control {
                    break;
                }
                // 直結した形（`call,`）も含め、制御語が`call`なら次の語を調べる。
                after_call = current.name.eq_ignore_ascii_case("call");
                // `call`は後ろの文字列を読み直すため、`^`は2回目の読みで外れて別の名前になる
                // （`call ^^^del x`は1回目で`^del`、読み直しで`del`）。実行名に`^`があれば拒否する。
                let call_tail = current
                    .glued
                    .filter(|_| cmd_prefix_word(&current.name) && current.name.eq_ignore_ascii_case("call"));
                // 字句解析は`^X`のXだけを残して`escaped`を立てるため、語の印でも見る（`call,^x`）。
                if call_tail.is_some_and(|tail| w[i].escaped || tail.contains('^')) {
                    return Ok(ControlFlow::Break(self.detected_cmd(
                        "CMD-R9",
                        "CMD call with a caret in the command name cannot be inspected",
                        text,
                    )));
                }
                let rest = current
                    .glued
                    .map(|tail| tail.trim_start_matches([',', ';', '=']))
                    .filter(|tail| !tail.is_empty());
                if let Some(rest) = rest {
                    glued_steps += 1;
                    if glued_steps > CMD_GLUED_PREFIX_LIMIT {
                        return Ok(ControlFlow::Break(self.detected(
                            "too many CMD control words joined by delimiters cannot be inspected",
                            &current.name,
                        )));
                    }
                    text = rest;
                    whole = false;
                    current = exec_name_in(text, self.mode, self.explicit);
                    continue;
                }
                1
            };
            i += skip;
            if i >= w.len() {
                return Ok(ControlFlow::Break(false));
            }
            if after_call && (w[i].escaped || w[i].text.contains('^')) {
                return Ok(ControlFlow::Break(self.detected_cmd(
                    "CMD-R9",
                    "CMD call with a caret in the command name cannot be inspected",
                    &w[i].text,
                )));
            }
            // 区切りだけの語（`call , ^x`の`,`）は読み飛ばすので、`call`の後ろという状態を保つ。
            after_call = after_call && w[i].text.trim_start_matches(CMD_NAME_PREFIX).is_empty();
            text = &w[i].text;
            whole = true;
            current = exec_name_in(text, self.mode, self.explicit);
        }
        Ok(ControlFlow::Continue((i, current)))
    }
    /// CMD規則の`start`（`w[i]`）を、元の文字列から取り直した本当の文で許可リストに照らし、
    /// 実行名の語までの語数を返す。`Break`は検査が確定した場合（`false`は実行するコマンドがない）。
    ///
    /// cmd.exeの`start`は、内部コマンドを`cmd /K`で実行する（`start /?`）。フックの語列は`;` `(` `)` `{` `}`で
    /// 文を切るが、cmd.exeは切らず、`^`・`%`・`,`等は子の`cmd /K`が読み直すため、語列から後続の実行を再現できない。
    /// そのため単純な形（`cmd_start_statement`参照）だけを解析し、それ以外は検査不能として拒否する。
    ///
    /// 実行名の語が`"`で始まる場合、子の`cmd /K`は`cmd /c "…"`と同じく最初と最後の`"`を外して読むため、
    /// 外した後の`&`・`|`以降が実行される（`start "" "echo" a" & del "y`）。実行名の語の先頭から文末までを
    /// 外した形でも`cmd /c`の本文と同じ追加検査にかけ、検知すれば拒否する。文は閉じた引用で終わる
    /// （引用の偶奇が合わなければ`cmd_start_statement`が拒否する）ため、子が読む範囲は文末までに収まる。
    fn cmd_start_skip(
        &mut self,
        w: &[Token],
        i: usize,
        whole: bool,
        depth: usize,
        strict: bool,
    ) -> Result<ControlFlow<bool, usize>> {
        let reason = "CMD start outside the simple inspectable form cannot be inspected";
        // 制御語に直結した残りの`start`（`call,start x`）は、語の途中から始まるため取り直さず拒否する。
        let statement = if whole {
            cmd_start_statement(&self.source, w[i].pos)
        } else {
            Err(w[i].text.clone())
        };
        Ok(match statement {
            // フックの語列が本当の文と違う位置で終わっている場合も、安全側に拒否する。
            Ok(found) if found.words != w.len() - i => {
                ControlFlow::Break(self.detected(reason, &w[i].text))
            }
            Ok(CmdStartStatement { command: None, .. }) => ControlFlow::Break(false),
            Ok(CmdStartStatement {
                command: Some(skip),
                command_start,
                end,
                ..
            }) => {
                let quoted = command_start.filter(|&at| self.source.get(at) == Some(&'"'));
                if let Some(at) = quoted {
                    let text: String = self.source[at..end.max(at)].iter().collect();
                    let Some(unquoted) = cmd_strip_outer_quotes(&text) else {
                        return Ok(ControlFlow::Break(self.detected(reason, &text)));
                    };
                    if self.contains(&unquoted, depth + 1, Some(Mode::Cmd), strict)? {
                        return Ok(ControlFlow::Break(true));
                    }
                }
                ControlFlow::Continue(skip)
            }
            Err(token) => ControlFlow::Break(self.detected(reason, &token)),
        })
    }
    /// cmd.exeはPowerShell・POSIX shellと異なるswitch規則を持つため、専用に解析して本文を再検査する。
    /// `glued`は実行名に直結していた残り、`i`は実行名の語の位置。
    fn cmd_wrapper(
        &mut self,
        w: &[Token],
        i: usize,
        glued: Option<&str>,
        depth: usize,
        strict: bool,
    ) -> Result<bool> {
        // 差し替える前の語。元の文字列内の位置（`Token::pos`）の照合に使う。
        let original = w;
        // 実行名に直結した`/c`・`,/c`・`=/c`は、直結部分を先頭の語として差し替えた複製で解析する。
        // 先頭の`, ; =`を落として何も残らない（`cmd,`など）場合は、その語を読み飛ばして続きを解析する。
        let replaced;
        let (words, start): (&[Token], usize) = match glued {
            Some(tail) => {
                let head = tail.trim_start_matches([',', ';', '=']);
                let mut copy = w.to_vec();
                copy[i].text = head.to_owned();
                replaced = copy;
                (&replaced, if head.is_empty() { i + 1 } else { i })
            }
            None => (w, i + 1),
        };
        let w = words;
        let cmd = self.mode == Some(Mode::Cmd);
        match cmd_switches(w, start) {
            CmdSwitches::NoBody => {
                // cmd.exeでは`;`は引数の区切りなので、本文switchを持たない`cmd`の直後の`;`は
                // 後続を引数として受ける（`cmd /d;/c del x`）。字句解析で割れた後続を見落とさない。
                if self.cmd_semicolon && cmd {
                    return Ok(
                        self.detected("unsupported CMD wrapper switch cannot be inspected", ";")
                    );
                }
                // CMD-R10: 本文switchのない`cmd`（`echo ver | cmd`・`cmd < x.txt`）は標準入力から命令を読む。
                // `/?`だけは通す。外側がCMD以外のときは、cmd.exeが読み直すWindowsだけに当てる。
                let help = w[start.min(w.len())..].iter().any(|t| t.text.contains("/?"));
                if help || !(cmd || cfg!(windows)) {
                    Ok(false)
                } else {
                    Ok(self.detected_cmd(
                        "CMD-R10",
                        "CMD interpreter without a body switch reads commands from standard input and cannot be inspected",
                        &w[i].text,
                    ))
                }
            }
            CmdSwitches::Unknown(token) => {
                Ok(self.detected("unsupported CMD wrapper switch cannot be inspected", &token))
            }
            CmdSwitches::Body { token, attached } => {
                if cmd {
                    return self.cmd_nested_source(original, token, &attached, depth, strict);
                }
                if cfg!(windows) {
                    return self.cmd_nested_values(
                        &w[token],
                        &w[token + 1..],
                        &attached,
                        depth,
                        strict,
                    );
                }
                // Windows以外では、cmd.exeが読み直す本文を再現せず、語列から作った本文だけを検査する。
                let rest = &w[token + 1..];
                let body = if attached.is_empty() {
                    if rest.is_empty() {
                        return Ok(false);
                    }
                    if rest.len() == 1 && rest[0].quoted {
                        rest[0].text.clone()
                    } else {
                        rest.iter()
                            .map(|t| quote_token(t, true))
                            .collect::<Vec<_>>()
                            .join(" ")
                    }
                } else {
                    // 直結本文は引用し直さず生のまま使う。`/c"rd /s /q x"`を再引用すると
                    // 1つの実行名になり、本文中の削除を見逃すため。
                    std::iter::once(attached.clone())
                        .chain(rest.iter().map(|t| quote_token(t, true)))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                self.cmd_body(&body, depth, strict)
            }
        }
    }
    /// CMD-R3: 実行名の位置の語が動的な名前か。shell不明の候補解釈では、POSIXの代入語（`x=$(printf '%s')`）の
    /// `%`をcmd.exeの展開とみなさない（`cmd`と明示された場合は代入語の形でも判定する）。
    /// `set PATH=x;%PATH%`の`;`で割れた後ろの語は、`set`の値の続きで実行名ではない。
    /// 実行名の判定は、`,`・`;`・`=`で切った先頭部分（cmd.exeの区切り）だけで行い、`%`の直後が記号のもの
    /// （`${x%.*}`・`100%'`）や、引用された空白入りの語・波括弧に隣接した語（PowerShell・POSIXの構文）は通す。
    fn cmd_dynamic_exec(&self, word: &Token, text: &str) -> bool {
        let bare = text.trim_start_matches(CMD_NAME_PREFIX);
        let head = bare.split([',', ';', '=']).next().unwrap_or(bare);
        // 語全体の`%名前:`の修飾（`%COMSPEC:\=\%`）は、区切りで切る前の語で判定する。
        let dynamic =
            (cmd_dynamic_name(head) && cmd_expansion_like(head)) || cmd_percent_qualified(bare);
        if !dynamic || self.cmd_set_pending {
            return false;
        }
        // 引用された語のうち、空白入りの語は除外しない（`"%COMSPEC% "`）。
        if word.quoted && !self.explicit && !head.starts_with(['%', '!']) {
            return false;
        }
        let before = word.pos.checked_sub(1).and_then(|at| self.source.get(at));
        !matches!(before, Some('{' | '}'))
    }
    /// cmd.exeの本文`body`を検査する。cmd.exeは本文が`"`で始まると、`/s`なし・引用符がちょうど2つ・間に特殊文字なし・
    /// 空白あり・引用内が実行ファイル名の全てを満たす場合を除き、最初の`"`と最後の`"`を外して実行する
    /// （`cmd /c "del x" y`は`del x y`）。実行ファイルの有無は判定できないため、外した形も同じ深さで追加検査し、
    /// どちらかで検知すれば拒否する（空白入りパスの実行ファイルを引用する形は両方で通る）。
    fn cmd_body(&mut self, body: &str, depth: usize, strict: bool) -> Result<bool> {
        if self.contains(body, depth + 1, Some(Mode::Cmd), strict)? {
            return Ok(true);
        }
        match cmd_strip_outer_quotes(body) {
            Some(unquoted) => self.contains(&unquoted, depth + 1, Some(Mode::Cmd), strict),
            None => Ok(false),
        }
    }
    /// CMD-R8a: 外側がCMDのとき、子のcmdの本文Bを元の文字列から取り（`cmd_body_text`）、単純な形だけを検査する。
    /// 語列が空でも（`cmd /c (del x)`）元の文字列から取れる。開始位置を確定できなければ拒否する。
    /// `token`は本文switchの語、`attached`はswitchに直結した本文。
    fn cmd_nested_source(
        &mut self,
        original: &[Token],
        token: usize,
        attached: &str,
        depth: usize,
        strict: bool,
    ) -> Result<bool> {
        let switch = &original[token];
        let from = switch
            .text
            .strip_suffix(attached)
            .and_then(|head| cmd_source_offset(&self.source, switch, head.len()));
        let Some(from) = from else {
            return Ok(self.detected_cmd(
                "CMD-R8a",
                "CMD wrapper body position cannot be determined",
                &switch.text,
            ));
        };
        let body = cmd_body_text(&self.source, from);
        self.cmd_nested_readings(&body, true, false, depth, strict)
    }
    /// CMD-R8b: 外側がPOSIX・PowerShellのとき、本文switchの後ろの値（リダイレクトを除く）を子のcmd.exeへ渡すコマンド行に
    /// 組み立て（`msys_argument`。pwshは空の値を渡さない）、単純な形だけを検査する。値は静的で`"`を含まず、
    /// 禁止文字を引用の外として当てて通ること（`cmd_simple_value`）。通らない値があれば拒否する。
    fn cmd_nested_values(
        &mut self,
        switch: &Token,
        rest: &[Token],
        attached: &str,
        depth: usize,
        strict: bool,
    ) -> Result<bool> {
        let powershell = self.mode == Some(Mode::PowerShell);
        let words = without_redirect_words(rest, powershell);
        let mut attached_word = switch.clone();
        attached_word.text = attached.to_owned();
        let simple = (attached.is_empty() || cmd_simple_value(&attached_word, powershell))
            && words.iter().all(|t| cmd_simple_value(t, powershell));
        let values = (!attached.is_empty())
            .then_some(attached)
            .into_iter()
            .chain(words.iter().map(|t| t.text.as_str()))
            .filter(|v| !(powershell && v.is_empty()))
            .collect::<Vec<_>>();
        let line = values
            .iter()
            .map(|v| msys_argument(v))
            .collect::<Vec<_>>()
            .join(" ");
        self.cmd_nested_readings(&line, false, !simple, depth, strict)
    }
    /// CMD-R8a・R8b: 入れ子のcmdの本文`body`（B）と、`"`で始まるときに最初と最後の`"`を外した形（S）を検査する。
    /// 各読みは、粗い規則（`cmd_coarse_ok`: 引用の内外を問わない`&`・`|`と、奇数個の`"`を拒否）と単純な形
    /// （`cmd_simple_text`）の両方を満たすときだけ、既存のCMD規則で検査する。満たさなければ拒否する
    /// （配置済みのPrunlet CLIも照合せず、同じ規則で通る）。`reject_simple`は、R8bの値の検査に通らなかった場合
    /// （単純な形を認めず、常に拒否する）。検査回数は深さごとに最大2回（BとS）。
    fn cmd_nested_readings(
        &mut self,
        body: &str,
        outer_cmd: bool,
        reject_simple: bool,
        depth: usize,
        strict: bool,
    ) -> Result<bool> {
        let stripped = cmd_strip_outer_quotes(body);
        let simple = |text: &str| !reject_simple && cmd_coarse_ok(text) && cmd_simple_text(text, true);
        let body_simple = simple(body);
        let stripped_simple = stripped.as_deref().is_some_and(simple);
        if !body_simple || stripped.as_deref().is_some_and(|s| !simple(s)) {
            return Ok(self.detected_cmd(
                if outer_cmd { "CMD-R8a" } else { "CMD-R8b" },
                "CMD wrapper body outside the simple inspectable form cannot be inspected",
                body,
            ));
        }
        if body_simple
            && !body.is_empty()
            && self.contains(body, depth + 1, Some(Mode::Cmd), strict)?
        {
            return Ok(true);
        }
        match stripped {
            Some(text) if stripped_simple => {
                self.contains(&text, depth + 1, Some(Mode::Cmd), strict)
            }
            _ => Ok(false),
        }
    }
    /// CMD-R6: Git Bashの`start`（/usr/bin/start）を、`start`と引数をMSYSの組み立てで並べたCMD本文として検査する。
    /// 引数は`cmd_simple_value`（R8bの値の条件）で検査し、`//x`はパス変換を避ける書き方なので`/x`にする。
    /// 組み立てた`start <引数>`は、`start`の許可リストにかける。
    fn msys_start(&mut self, args: &[Token], depth: usize, strict: bool) -> Result<bool> {
        let args = without_redirect_words(args, false);
        if let Some(word) = args.iter().find(|t| !cmd_simple_value(t, false)) {
            return Ok(self.detected_cmd(
                "CMD-R6",
                "arguments of Git Bash start cannot be inspected",
                &word.text,
            ));
        }
        let mut line = String::from("start");
        for arg in &args {
            line.push(' ');
            line.push_str(&msys_argument(
                arg.text
                    .strip_prefix('/')
                    .filter(|t| t.starts_with('/'))
                    .unwrap_or(&arg.text),
            ));
        }
        self.contains(&line, depth + 1, Some(Mode::Cmd), strict)
    }
}
/// CMD-R9: 実行名の位置の語`text`（先頭の`@ , ; =`は除く）が、`if`・`for`・`call`の直後に`=`が続く形か。
fn cmd_keyword_assignment(text: &str) -> bool {
    let bare = text.trim_start_matches(CMD_NAME_PREFIX).as_bytes();
    ["if", "for", "call"].iter().any(|k| {
        bare.get(..k.len()).is_some_and(|head| head.eq_ignore_ascii_case(k.as_bytes()))
            && bare.get(k.len()) == Some(&b'=')
    })
}
/// CMD-R9: `if`の後ろの語列`words`の条件部分（`/i`・`not`を除き、`exist`・`defined`・`errorlevel`は2語、
/// `==`は直結形か前後に分かれた形、`equ`等の比較演算子は3語）に、`==`を除いて`=`が残るか。
/// cmd.exeは条件の後ろの`=`も区切りとして後続を実行するため、残れば検査不能として拒否する。
fn cmd_if_condition_has_equals(words: &[Token]) -> bool {
    let is = |t: &Token, names: &[&str]| names.iter().any(|n| t.text.eq_ignore_ascii_case(n));
    let start = words.iter().take_while(|t| is(t, &["/i", "not"])).count();
    let Some(first) = words.get(start) else {
        return false;
    };
    let count = if is(first, &["exist", "defined", "errorlevel", "cmdextversion"]) {
        2
    } else if first.text.contains("==") {
        if first.text.ends_with("==") { 2 } else { 1 }
    } else {
        match words.get(start + 1) {
            Some(op) if op.text.starts_with("==") => if op.text == "==" { 3 } else { 2 },
            Some(op) if is(op, &["equ", "neq", "lss", "leq", "gtr", "geq"]) => 3,
            _ => 1,
        }
    };
    words[start..]
        .iter()
        .take(count)
        .any(|t| equals_remains_after_double(&t.text))
}
/// `text`から`==`（左から重ならずに）を除いたとき、`=`が残るか。文字列は複製しない。
fn equals_remains_after_double(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'=' {
            at += 1;
        } else if bytes.get(at + 1) == Some(&b'=') {
            at += 2;
        } else {
            return true;
        }
    }
    false
}
/// CMD-R9: `if,1==1 del x`のように`if`へ直結した残り`tail`を字句解析し直し、`if`の後ろへ並べた語列を返す。
/// 残りが文境界（`(`など）や検査不能な構文を含めば`None`（呼出し側が拒否する）。
fn cmd_reread_if(w: &[Token], i: usize, tail: &str, strict: bool) -> Result<Option<Vec<Token>>> {
    let tail = tail.trim_start_matches([',', ';', '=', '\u{180E}']);
    let mut found = LexFound::default();
    let tokens = tokens_with(tail, Mode::Cmd, strict, LexOptions::default(), &mut found)?;
    if found.uninspectable.is_some() || tokens.iter().any(|t| t.boundary) {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(1 + tokens.len() + w.len() - i);
    let mut keyword = w[i].clone();
    keyword.text = "if".to_owned();
    out.push(keyword);
    out.extend(tokens);
    out.extend(w[i + 1..].iter().cloned());
    Ok(Some(out))
}
/// `"`で始まる文字列から、cmd.exe（`cmd /c "…"`・`start`の子の`cmd /K`）が外す最初と最後の`"`を除いた形。
/// `"`で始まらなければ`None`。
fn cmd_strip_outer_quotes(body: &str) -> Option<String> {
    let inner = body.strip_prefix('"')?;
    Some(match inner.rfind('"') {
        Some(last) => format!("{}{}", &inner[..last], &inner[last + 1..]),
        None => inner.to_owned(),
    })
}
