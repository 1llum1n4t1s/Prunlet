use super::*;

#[test]
fn cmd_wrapper_switch_forms_inspect_the_body() {
    for command in [
        r"cmd.exe //c del C:\fixture\file.txt",
        r"cmd.exe //d //c del C:\fixture\file.txt",
        r"cmd /R del C:\fixture\file.txt",
        r"cmd /r del C:\fixture\file.txt",
        r"cmd /K del C:\fixture\file.txt",
        r"cmd /cdel C:\fixture\file.txt",
        r"cmd /d/c del C:\fixture\file.txt",
        r"cmd //d//c del C:\fixture\file.txt",
        r#"cmd /D/Q/C "del C:\fixture\file.txt""#,
        r#"cmd /c"rd /s /q C:\fixture\dir""#,
        r"cmd /e:on /v:off /f:ON /t:0a /s /a /u /c del C:\fixture\file.txt",
        r"cmd /d /c reg delete HKCU\Software\PrunletHookProbe /f",
        r#"cmd /c "echo ok & del C:\fixture\file.txt""#,
        r"cmd -c del C:\fixture\file.txt",
        // 本文が`"`で始まると、cmd.exeは最初と最後の`"`を外して実行する（`del x y`）。
        r#"cmd /c "del C:\fixture\file.txt" y"#,
        r#"cmd /d /c "del" C:\fixture\file.txt"#,
    ] {
        for shell in ["cmd.exe", "pwsh"] {
            assert!(denied(command, shell), "{shell}: {command}");
        }
    }
    // 退避した`^"`もCMD規則では外側の引用として剥がされる。
    assert!(denied(r#"cmd /c ^"del C:\fixture\file.txt^""#, "cmd.exe"));
    if cfg!(windows) {
        assert!(reason(r#"cmd //c "del C:\fixture\file.txt" y"#, "Bash", None).is_some());
    }
    // 空白を含む実行ファイルのパスを引用して引数を続ける形は通す。
    for command in [
        r#"cmd /c "C:\Program Files\Tool\tool.exe" --flag value"#,
        r#"cmd /d /c "C:\Program Files\Tool\tool.exe" "C:\work\a b.txt""#,
    ] {
        for shell in ["cmd.exe", "pwsh"] {
            assert!(!denied(command, shell), "{shell}: {command}");
        }
        if cfg!(windows) {
            assert_eq!(reason(command, "Bash", None), None, "Bash: {command}");
        }
    }
    // 未知switch・本文前の未知引数は本文を確定できないためfail-closedにする。
    for command in [
        "cmd /z /c echo ok",
        "cmd /dq /c echo ok",
        "cmd /t:zz /c echo ok",
        "cmd / /c echo ok",
        "cmd stray /c echo ok",
    ] {
        let reason = reason(command, "exec_command", Some("cmd.exe")).expect(command);
        assert!(
            reason.contains("unsupported CMD wrapper switch"),
            "{command}: {reason}"
        );
    }
    // 本文switchのない`cmd`（`cmd`・`cmd /d`）は、標準入力から命令を読むためCMD-R10で拒否する（`/?`は通す）。
    // pwshからの本文switchなしの`cmd`は、cmd.exeが読み直すWindowsだけに当てる。
    for command in ["cmd", "cmd /d", "cmd /d /q", "cmd.exe"] {
        let shells: &[&str] = if cfg!(windows) { &["cmd.exe", "pwsh"] } else { &["cmd.exe"] };
        for &shell in shells {
            let reason = reason(command, "exec_command", Some(shell)).expect(command);
            assert!(reason.contains("CMD-R10"), "{shell}: {command}: {reason}");
        }
    }
    for command in CANONICAL_CLI.into_iter().chain([
        "cmd /?",
        "cmd /d /?",
        "cmd /c",
        r"cmd /c reg query HKCU\Software\PrunletHookProbe",
        r"cmd /c echo del C:\fixture\file.txt",
        r"cmd //c echo rd /s /q",
    ]) {
        for shell in ["cmd.exe", "pwsh"] {
            assert!(!denied(command, shell), "{shell}: {command}");
        }
    }
    if cfg!(windows) {
        for command in CANONICAL_CLI {
            assert_eq!(reason(command, "Bash", None), None, "{command}");
        }
        assert!(reason(r"cmd.exe //d //c del C:\fixture\file.txt", "Bash", None).is_some());
    }
}
#[test]
fn cmd_switch_parser_separates_switches_and_attached_body() {
    let words = |s: &str| tokens(s, Mode::Cmd, false).unwrap();
    assert_eq!(
        cmd_switches(&words("cmd /d/cdel x"), 1),
        CmdSwitches::Body {
            token: 1,
            attached: "del".into()
        }
    );
    assert_eq!(
        cmd_switches(&words("cmd //D //Q //E:OFF //K"), 1),
        CmdSwitches::Body {
            token: 4,
            attached: String::new()
        }
    );
    assert_eq!(cmd_switches(&words("cmd /d /q"), 1), CmdSwitches::NoBody);
    assert_eq!(
        cmd_switches(&words("cmd /w /c x"), 1),
        CmdSwitches::Unknown("/w".into())
    );
    assert_eq!(
        cmd_switches(&words("cmd x /c y"), 1),
        CmdSwitches::Unknown("x".into())
    );
    // 語の途中にある本文switchもcmd.exeは解釈するため、解析せず拒否側へ倒す。
    for command in ["cmd x/c y", "cmd ,/c y", "cmd /d x/c y"] {
        assert!(
            matches!(cmd_switches(&words(command), 1), CmdSwitches::Unknown(_)),
            "{command}"
        );
    }
}
#[test]
fn cmd_executable_name_is_cut_at_the_first_delimiter() {
    // 実行名が`cmd`/`cmd.exe`で直後に区切りが直結した形だけを分解し、区切り以降を返す。
    for (text, tail) in [
        ("cmd/c", "/c"),
        ("cmd.exe/c", "/c"),
        ("CMD.EXE/C", "/C"),
        ("cmd,/c", ",/c"),
        ("cmd=/c", "=/c"),
        ("cmd;/c", ";/c"),
        ("cmd/cdel", "/cdel"),
        (r"C:\Windows\System32\cmd.exe/c", "/c"),
        ("C:/Windows/System32/cmd.exe/c", "/c"),
    ] {
        assert_eq!(cmd_glued_tail(text, true), Some(tail), "{text}");
    }
    // 直結のない通常の実行名・経路・他のコマンド名は分解しない。
    for text in [
        "cmd",
        "cmd.exe",
        r"C:\Windows\System32\cmd.exe",
        "C:/Windows/System32/cmd.exe",
        "/c/Windows/System32/cmd.exe",
        "echo",
        "echo/c",
        "x/cmd",
        "cmdx/c",
        "C:/Windows",
        "",
    ] {
        assert_eq!(cmd_glued_tail(text, true), None, "{text}");
    }
    // 先頭の`@ , ; =`はCMD規則だけで落とす。POSIX・PowerShell規則の判定は変えない。
    assert_eq!(exec_name(",del", Some(Mode::Cmd)).name, "del");
    assert_eq!(exec_name("@=,del", Some(Mode::Cmd)).name, "del");
    assert_eq!(exec_name("cmd/c", Some(Mode::Cmd)).name, "cmd");
    assert_eq!(exec_name("cmd.exe/c", Some(Mode::Cmd)).glued, Some("/c"));
    assert_eq!(exec_name(",del", Some(Mode::Posix)).name, ",del");
    assert_eq!(exec_name("=del", Some(Mode::PowerShell)).name, "=del");
    assert_eq!(exec_name("@del", Some(Mode::Posix)).name, "del");
    assert_eq!(exec_name("cmd/c", Some(Mode::Posix)).glued, None);
    // 単純名の削除命令・regは最初の`/ , ; =`で切る。表示名も切った名前にする。
    for (text, name, shown, glued) in [
        ("rd/s/q", "rd", "rd", "/s/q"),
        ("RD/S/Q", "rd", "RD", "/S/Q"),
        ("del,x", "del", "del", ",x"),
        ("rd=/s", "rd", "rd", "=/s"),
        ("erase/f", "erase", "erase", "/f"),
        ("rmdir/s", "rmdir", "rmdir", "/s"),
        ("@,del/q", "del", "del", "/q"),
        ("reg,delete", "reg", "reg", ",delete"),
    ] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert_eq!(
            (found.name.as_str(), found.shown, found.glued),
            (name, shown, Some(glued)),
            "{text}"
        );
    }
    // 経路形式と、削除命令以外の単純名は従来の`leaf()`判定のまま（`x/del`の既存拒否も保つ）。
    for (text, name) in [
        ("C:/tools/del/x", "x"),
        (r"C:\tools\del/x", "x"),
        ("./del", "del"),
        ("/c/bin/rd/x", "x"),
        ("tools/del/x", "x"),
        ("x/del", "del"),
        ("dir/b", "b"),
    ] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert_eq!((found.name.as_str(), found.glued), (name, None), "{text}");
    }
    // 制御語（call・do・else）も切った名前と直結した残りを返す。
    for (text, name, glued) in [
        ("call,del", "call", ",del"),
        ("call=del", "call", "=del"),
        ("DO,del", "do", ",del"),
        ("else=del", "else", "=del"),
    ] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert_eq!(
            (found.name.as_str(), found.glued),
            (name, Some(glued)),
            "{text}"
        );
    }
    // shell不明の候補判定では、`=`は直後（`, ; =`を除く）が`/`の場合だけ打ち切る。
    for (text, name, glued) in [
        ("rm=1", "rm=1", None),
        ("rd=foo", "rd=foo", None),
        ("call=del", "call=del", None),
        ("rd=/s", "rd", Some("=/s")),
        ("rd=,/s", "rd", Some("=,/s")),
        ("del,x", "del", Some(",x")),
    ] {
        let found = exec_name_in(text, Some(Mode::Cmd), false);
        assert_eq!((found.name.as_str(), found.glued), (name, glued), "{text}");
    }
    assert_eq!(cmd_glued_tail("cmd=1", false), None);
    assert_eq!(cmd_glued_tail("cmd=/c", false), Some("=/c"));
    assert_eq!(cmd_glued_tail("cmd=1", true), Some("=1"));
    // POSIX・PowerShell規則では切らない。
    assert_eq!(exec_name("rd/s/q", Some(Mode::Posix)).name, "q");
    assert_eq!(exec_name("del,x", Some(Mode::PowerShell)).name, "del,x");
}
#[test]
fn cmd_semicolon_boundary_is_marked_only_in_cmd_rules() {
    let marks = |mode: Mode, s: &str| -> Vec<String> {
        tokens(s, mode, false)
            .unwrap()
            .into_iter()
            .filter(|t| t.boundary)
            .map(|t| t.text)
            .collect()
    };
    assert_eq!(marks(Mode::Cmd, "cmd;/c x & y"), [";", ""]);
    assert_eq!(marks(Mode::Posix, "cmd;/c x"), [""]);
    assert_eq!(marks(Mode::PowerShell, "cmd;/c x"), [""]);
    // 引用された`;`は境界ではない。
    assert!(marks(Mode::Cmd, r#"cmd "a;b""#).is_empty());
}
#[test]
fn cmd_wrapper_split_by_semicolon_is_rejected_only_without_a_body() {
    // 本文switchを持たない`cmd`の直後の`;`は拒否する。理由はswitch解析不能と同じ。
    for command in [
        "cmd;/c del x",
        "cmd /d;/c del x",
        "cmd ;/c echo ok",
        "cmd;",
        "cmd /?;",
    ] {
        let reason = reason(command, "exec_command", Some("cmd.exe")).expect(command);
        assert!(
            reason.contains("unsupported CMD wrapper switch"),
            "{command}: {reason}"
        );
    }
    // 本文switchが`;`より前にあれば本文を検査し、無害な単純な本文は通す。
    for command in ["echo a;cmd /c echo b", "cmd /c echo a & echo b"] {
        assert!(!denied(command, "cmd.exe"), "{command}");
    }
    // CMD-R8a: 本文の引用外の`;`は、フック独自の文境界を本文が越えるため単純な形ではなく拒否する
    // （以前は通っていた。設計の許容誤拒否）。`echo a; cmd`の最後の`cmd`はCMD-R10で拒否する。
    for command in ["cmd /c echo a;b", "cmd /d /c echo a;b", "echo a; cmd"] {
        let reason = reason(command, "exec_command", Some("cmd.exe")).expect(command);
        assert!(
            reason.contains("CMD-R8a") || reason.contains("CMD-R10"),
            "{command}: {reason}"
        );
    }
    // 先頭の`,`や`=`を付けた削除命令は、記号を落とした名前で報告する。
    for command in [",del x", "=del x", "cmd /c,del x", "cmd /c=del x"] {
        let reason = reason(command, "exec_command", Some("cmd.exe")).expect(command);
        assert!(
            reason.contains(r#"detected token "del""#),
            "{command}: {reason}"
        );
    }
    for (command, token) in [
        ("rd/s/q x", "rd"),
        ("RD/S/Q x", "RD"),
        ("erase/f x", "erase"),
        ("del,x", "del"),
    ] {
        let reason = reason(command, "exec_command", Some("cmd.exe")).expect(command);
        assert!(
            reason.contains(&format!(r#"detected token "{token}""#)),
            "{command}: {reason}"
        );
    }
    let reason_reg =
        reason(r"reg/delete HKCU\x /f", "exec_command", Some("cmd.exe")).expect("reg/delete");
    assert!(
        reason_reg.contains("registry deletion command"),
        "{reason_reg}"
    );
    // CMD以外のshell規則では`;`は通常の文境界で、判定を変えない。
    // 本文switchの無い`cmd`は非CMDの外側でもCMD-R10で拒否する（以前は通っていた）ため、本文付きの形で確かめる。
    assert!(!denied("echo a;cmd /c echo ok", "pwsh"));
    if cfg!(windows) {
        let r = reason("cmd;/c echo ok", "exec_command", Some("pwsh")).expect("cmd;/c");
        assert!(r.contains("CMD-R10"), "{r}");
    }
    if cfg!(windows) {
        // shell不明（Bash）ではCMD規則でも検査するため拒否される。
        assert!(reason("cmd;/c echo ok", "Bash", None).is_some());
    }
}
#[test]
fn cmd_do_and_else_bodies_are_inspected() {
    for command in [
        r"for %i in (a b) do del %i",
        r"for /f %i in ('dir /b') do del %i",
        r"for %i in (a) do if exist %i del %i",
        r"for %i in (a) do DO call del %i",
        r"if exist x (echo a) else del x",
        r"if exist x (echo a) ELSE reg delete HKCU\Software\PrunletHookProbe /f",
        r#"cmd /c "for %i in (a) do del %i""#,
        // `, =`で直結した形と、`do,`のように残りが空の形（次の語が実行名）。
        r"for %i in (a) do,del %i",
        r"for %i in (a) do=del %i",
        r"for %i in (a) do, del %i",
        r"for %i in (a) do,do,call,del %i",
        r"if exist x (echo a) else,del x",
        r"if exist x (echo a) ELSE=reg delete HKCU\Software\PrunletHookProbe /f",
        r"if exist x,del x",
        r"if /i not exist x,del x",
        r"call,cmd/c del x",
        // 制御語・`call`を外した後や接頭辞だけの語の後にも、リダイレクトと接頭辞の読み飛ばしを繰り返す。
        r"call >out del x",
        r"for %i in (a) do >nul del %i",
        r"if exist x (echo a) else >nul del x",
        r"@>nul del x",
        r"@ del x",
        r", del x",
        r"call call del x",
        r"for %i in (a) do,@ del %i",
        // `for /f`のコマンド集合（`'…'`・usebackqの`` `…` ``）の先頭語は実行名。
        r"for /f %i in ('del x') do rem",
        r"for /f %i in ('>nul del x') do rem",
        r"for /f %i in (' del x') do rem",
        r#"for /f "usebackq" %i in (`del x`) do rem"#,
    ] {
        assert!(denied(command, "cmd.exe"), "{command}");
        if cfg!(windows) {
            let wrapped = format!(r#"cmd /c "{command}""#);
            assert!(reason(&wrapped, "Bash", None).is_some(), "{wrapped}");
        }
    }
    for command in [
        r"for %i in (a) do echo del %i",
        r"if 1==1 (echo a) else echo del",
        "do",
        "else",
        "do,",
        "call,echo ok",
        "@echo off",
        "call x.bat",
        "call -x",
        "do echo del",
        "2>nul echo hi",
        "@ echo hi",
        // `in`の後ろの`(`が引用符で始まらない集合（ファイル名・文字列の集合）はコマンド集合ではない。
        r#"for /f %i in ("a b") do echo %i"#,
        r"for /f %i in (a.txt) do echo %i",
    ] {
        assert!(!denied(command, "cmd.exe"), "{command}");
    }
    // CMD-R9: `for /f`のコマンド集合（`'…'`・`` `…` ``）は本文を読まずに拒否する。以前は無害な本文を通していた
    // （設計の許容誤拒否）。直結形（`in(`・`for,/f`）と、`(`の後ろの区切り（`, =`・`;`）を飛ばした形も拒否する。
    for command in [
        r"for /f %i in ('dir /b') do echo %i",
        r#"for /f "usebackq" %i in (`dir /b`) do echo %i"#,
        r"for /f %i in('dir /b') do echo %i",
        r"for,/f %i in ('dir /b') do echo %i",
        r"for /f %i in (,'dir /b') do echo %i",
        r"for /f %i in (=`dir /b`) do echo %i",
        r"for /f %i in (;'dir /b') do echo %i",
        r"for /f %i in ( 'dir /b' ) do echo %i",
        r"for /f %i in ('echo A^&del y') do echo %i",
        r#"cmd /c "for /f %i in ('dir /b') do echo %i""#,
    ] {
        let reason = reason(command, "exec_command", Some("cmd.exe")).expect(command);
        assert!(
            reason.contains("CMD-R9") || reason.contains("CMD-R8a"),
            "{command}: {reason}"
        );
    }
    // 語が分かれた制御語とリダイレクトの大量の反復も、再帰せず線形時間で終わる。
    let spaced = format!("{}echo x", "do >a ".repeat(100_000));
    assert!(!denied(&spaced, "cmd.exe"));
    let spaced = format!("{}del x", "do >a ".repeat(100_000));
    assert!(denied(&spaced, "cmd.exe"));
    // 上限以内の直結連鎖は削除命令として報告し、上限を超える連鎖は検査不能として拒否する。
    let within = format!("{}del x", "do,".repeat(CMD_GLUED_PREFIX_LIMIT));
    let found = reason(&within, "exec_command", Some("cmd.exe")).expect("within");
    assert!(found.contains(r#"detected token "del""#), "{found}");
    // 入力上限に近い1語の連鎖でも、評価し直す回数を抑えて線形時間で終わる。
    let long = format!("{}echo x", "do,".repeat(300_000));
    let found = reason(&long, "exec_command", Some("cmd.exe")).expect("long");
    assert!(
        found.contains("too many CMD control words joined by delimiters"),
        "{found}"
    );
    // shell不明時の`=`判定も、`x=,=,=,…`のような語で`=`ごとに前方走査しない。
    let equals = format!("x{}", "=,".repeat(400_000));
    assert!(cmd_glued_tail(&equals, false).is_none());
    assert_eq!(exec_name_in(&equals, Some(Mode::Cmd), false).glued, None);
    let equals_cmd = format!("cmd{}", "=,".repeat(400_000));
    assert!(cmd_glued_tail(&equals_cmd, false).is_none());
}
/// HK-4: cmd.exeの`start`は内部コマンドを`cmd /K`で実行するため、switchとタイトルの後ろの実行名を検査する。
#[test]
fn cmd_start_inspects_the_started_command() {
    for command in [
        r"start del C:\fixture\file.txt",
        r#"start "" del C:\fixture\file.txt"#,
        r#"start "title" /b /wait /min del C:\fixture\file.txt"#,
        r#"start /D C:\work /HIGH "" rd /s /q C:\fixture\dir"#,
        r"start /DC:\work /node 1 /affinity 3 erase C:\fixture\file.txt",
        r"start /b cmd /c del C:\fixture\file.txt",
        r"@start /B call del C:\fixture\file.txt",
        r"start/b del C:\fixture\file.txt",
        r"start,del C:\fixture\file.txt",
        r"start >nul del C:\fixture\file.txt",
        r"start start del C:\fixture\file.txt",
        r"if exist C:\x start /b del C:\fixture\file.txt",
        // 未知のswitchは読み飛ばし方を確定できないため検査不能として拒否する。
        r"start /unknown notepad.exe",
        r"start /d",
    ] {
        assert!(denied(command, "cmd.exe"), "{command}");
        if cfg!(windows) {
            assert!(reason(command, "Bash", None).is_some(), "{command}");
        }
    }
    // `start`の文に`^`があれば位置・種類を問わず検査不能として拒否する（子の`cmd /K`が退避した空白・`&`・`|`・`"`を読み直す）。
    // `start`に区切りで直結した残りが引用を含む形も、読みを再現せず拒否する。
    for command in [
        "start ^\"t^\" del C:/x/y",
        "start del^ C:/x/y",
        "start^ del x",
        "@start^ del x",
        "start,start^ del x",
        "start,^\"t^\" del x",
        "start /b ^\"t^\" notepad.exe",
        "start \"\" /b del^ x",
        "start /D ^\"C:\\a b^\" notepad.exe",
        "start/dC:/w^ del C:/x/y",
        "start,/dC:/w^ del C:/x/y",
        "start/dC:/w^\tdel C:/x/y",
        "start,\"t\" del x",
        "start,\"\" del x",
        "start,\"t\" /b del x",
        "start/D\"C:/a b\" del x",
        "start echo A^&del y",
        "start \"\" echo A^&del y",
        "start /b echo A^&del y",
        "start echo a^ ^&^ del y",
        "start echo A^|del y",
        "start x.bat ^& del y",
        "start echo ^\"x\" & del y",
        "start not^epad.exe",
        "start /b not^epad.exe",
        "start ^notepad.exe",
        "start notepad.exe ^\ndel y",
        "if exist x start echo A^&del y",
        // `, ; =`は引数の区切りとして読まれ、後続が実行される（許可リスト外の文字・直結）。
        "start , /b del x",
        "start = /b del x",
        "start /b , /wait del x",
        "start \"t\" , /b del x",
        "start /D , C:/x del y",
        "start ,, \"\" del x",
        "start /b ,/wait del x",
        "start ,\"t\" del x",
        "start /b =\"\" del x",
        // フックは`; ( ) { }`で文を切るが、cmd.exeは切らないため、後続が検査から外れない。
        "start ; /b del x",
        "start;/b del x",
        "start /b ; /wait del x",
        "start ; \"\" del x",
        "start /b ; \"t\" del x",
        "start /D C:/x ; /b del y",
        "start echo a ; A^&del y",
        "start echo a;A^&del y",
        "start echo a ( A^&del y",
        "start echo a ) A^&del y",
        "start echo a } A^&del y",
        "start /b echo ( ^& del y",
        "start x.bat ; ^& del y",
        "cmd /c \"start echo a ; A^&del y\"",
        "for /f %i in ('start echo a ; A^&del y') do @echo %i",
        "start x.bat > nul",
        "start x.bat %PATH%",
        "start x.bat !PATH!",
        "start \"My ^ App\" x.bat",
        "start https://example.com/?a=1",
        // タイトル・実行名・switchの途中にある引用は、語の切れ目を確定できない。
        "start \"t\"cmd /c echo ok",
        "start a\"b\" x",
        "start /D\"C:/a b\" notepad.exe",
        "start /D C:/a\"b\" notepad.exe",
        "start \"unclosed notepad.exe",
        // 引用した実行名は、子の`cmd /K`が最初と最後の`"`を外すため、外した後の`&`以降が実行される。
        "start \"\" \"echo\" a\" & del \"y",
        "start \"\" /b /wait \"dir\" a\" & del \"y",
        "start /b \"t\" \"echo\" a\" & rd /s /q \"y",
        "if 1==1 start \"\" \"echo\" a\" & del \"y",
        "cmd /c start \"\" \"echo\" a\" & del \"y",
        // cmd.exeはswitchの読みで語の途中の`/`でも区切る（引用の中は区切らない）。
        "start /dX/d Y del z",
        "start /d X/d Y del z",
        "start /node 0/d Y del z",
        "start /min/d Y del z",
        "start \"t\"/d Y del z",
        "start /D C:/w notepad.exe",
        "cmd /c start /d X/d Y del z",
        "cmd /c \"start /d X/d Y del z\"",
        // 値を取るswitchの値が`/`で始まる形は、cmd.exeが値を空として次のswitchに読む。
        "start /D /D . del x",
        "start /b /D /D . del x",
        "start /node /D . del x",
        "start /node 0 /D /D . del x",
        "cmd /c \"start /D /D . del x\"",
        "start /D /x del z",
        // startの文の単独のCR（直後がLFでない）はcmd.exeが取り除くため拒否する（引用の内外とも）。
        "start \"\" \"echo\" \r a\" & del \"y",
        "start x\rdel y",
        "start /b \r notepad.exe",
        "start \"t\r\" notepad.exe",
        "start x\r",
    ] {
        assert!(denied(command, "cmd.exe"), "{command}");
        if cfg!(windows) {
            assert!(reason(command, "Bash", None).is_some(), "{command}");
        }
    }
    // Bash（shell指定なし）から`cmd //c`で渡す形も、本文の`start`を同じ規則で読む。
    if cfg!(windows) {
        for command in [
            "cmd //d //c \"start ; /b del x\"",
            "cmd //c \"start echo a ; A^&del y\"",
        ] {
            assert!(reason(command, "Bash", None).is_some(), "{command}");
        }
    }
    // 単純な形（引用の外に`^ % ! , ; = ( ) { } < >`がなく、switchが既知）だけを通す。
    // `start"t" x`・`start.exe`・`"start"`は`start`として読まない。
    for command in [
        "start",
        r#"start "title""#,
        "start notepad.exe",
        "start /b notepad.exe",
        r#"start "t" notepad.exe"#,
        r"start /D C:\w notepad.exe",
        r#"start /D "C:/w" notepad.exe"#,
        r#"start "" "C:\Program Files\a.exe" "file name.txt""#,
        r#"start "" "C:\Program Files\a.exe""#,
        r#"start "" "C:\Program Files (x86)\a.exe""#,
        r#"start "My App (x86)" "C:\Program Files (x86)\a.exe""#,
        "start https://example.com/",
        r#"start "" "https://example.com/?a=1""#,
        r#"start"t" notepad.exe"#,
        r#""start" notepad.exe"#,
        r#"start "" "C:\Program Files\Tool\tool.exe" --flag"#,
        r#"start "" "C:\work\report.pdf""#,
        r"start /b /wait /min /max /i /low /normal /realtime /abovenormal /belownormal /separate /shared /machine amd64 notepad.exe",
        r"start /D C:\work cmd /c echo ok",
        "start .",
        "start notepad.exe & echo ok",
    ] {
        assert!(!denied(command, "cmd.exe"), "{command}");
    }
}
/// CMD-R3・CMD-R6・CMD-R8a・CMD-R9:外側のcmd.exeが読み直す文字列を、元の文字列から作り直して検査する（policy.mdの拒否側の入力）。
#[test]
fn cmd_reanalysis_rules_reject_hidden_deletions() {
    // shell指定なし（Bash）とcmd.exeの両方で拒否する。
    for command in [
        // R8a: 外側の引用の外から本文が始まり、`start`のタイトルの引用が本文の引用と入れ子になる形。
        r#"cmd /c "start "t" del x""#,
        r#"cmd /c "start /b "t" cmd /c del x""#,
        r#"cmd /c "start "t" /b del x""#,
        r#"cmd /d /s /c "start "t" del x""#,
        r#"cmd /k "start "t" del x""#,
        r#"cmd /c "start "t" del x" y"#,
        r#"if 1==1 cmd /c "start "t" del x""#,
        r#"cmd /c "echo a & start "t" del x""#,
        r#"cmd /c "if 1==1 start "t" del x""#,
        // R8a: 外側の`^"`は引用を切り替えず、`^`を除いた本文を子が読む。
        r#"cmd /c echo ^"x" & del y"#,
        // R8a: 本文switchの綴りが元の文字列と一致しない直結本文は位置を確定できない。
        r#"cmd /^c"del x""#,
        // R9: `for /f`のコマンド集合は本文を読まずに拒否する。
        "for /f %i in ('echo A^&del y') do echo %i",
        "for /f \"usebackq\" %i in (`echo A^&del y`) do echo %i",
        // R8a: 入れ子の本文の`%`は、`for`変数・環境変数の値で本文が変わるため拒否する。
        "for %i in (a^&del y) do cmd /c echo %i",
        // R3: 実行名の動的な展開。
        "%COMSPEC% /c del x",
        "for %i in (del) do %i x",
        "call %COMSPEC% /c del x",
        // `set`定義の後の変数参照のうち、入れ子の本文・`start`の本文の`%`はR8a・startの許可リストで拒否する。
        r#"set "X=a&del y" & cmd /c echo %X%"#,
        "set X=a^&echo P& start /b /wait echo %X%",
    ] {
        assert!(denied(command, "cmd.exe"), "cmd.exe: {command}");
        if cfg!(windows) {
            assert!(reason(command, "Bash", None).is_some(), "Bash: {command}");
        }
    }
    // R6・R8b: 外側がGit Bash（MSYS）。引数はMSYSがコマンド行へ組み立てて渡す。
    if cfg!(windows) {
        for command in [
            r#"cmd //c 'echo ^"x" & del y'"#,
            r#"cmd //d //c "del^ C:/x/y""#,
            "start '' del C:/x/y",
            "start '' cmd /c del x",
            "start //b '' del x",
            "start \"$x\" notepad",
            // 引数の`"`は`\"`になり、cmd.exeは`\"`の`"`で引用を閉じる。
            r#"cmd //c 'echo "a" & del y'"#,
        ] {
            assert!(reason(command, "Bash", None).is_some(), "Bash: {command}");
        }
    }
}

/// 上のRの規則が、正規のPrunlet CLI呼出しと無害な入力を新しく拒否しない（policy.mdの許容一覧に入らない入力）。
#[test]
fn cmd_reanalysis_rules_keep_ordinary_commands_allowed() {
    for command in [
        r#"cmd /c "echo a b""#,
        r#"cmd /c "dir "C:\a b"""#,
        "cmd /c echo hi",
        "set X=1",
        r"set PATH=C:\x;%PATH%",
        "set /a n=1+2",
        "set -e",
        "echo %X%",
        "call C:/x/y.cmd",
        "start /b notepad.exe",
        r#"start "" "C:\Program Files\a.exe""#,
    ] {
        assert!(!denied(command, "cmd.exe"), "cmd.exe: {command}");
        assert_eq!(reason(command, "Bash", None), None, "Bash: {command}");
    }
    // `for`はCMD構文なので、shellを明示した場合だけ確かめる（shell未指定のPOSIX規則は`for /f`を読めず拒否する）。
    // 同じ行の`set`と参照（旧方式は拒否していた）は、遅延展開が語の切り分けの後に行われ、call・入れ子の読み直しが`&`・`|`を
    // 実行しないため、実行名の位置（R3）以外は通す（設計4節。`for /f`のコマンド集合はR9で拒否する）。
    for command in [
        "for %i in (a b) do echo %i",
        "set X=a & echo !X!",
        "set X=1 & echo %X%",
    ] {
        assert!(!denied(command, "cmd.exe"), "cmd.exe: {command}");
    }
    for command in CANONICAL_CLI {
        assert!(!denied(command, "cmd.exe"), "cmd.exe: {command}");
        assert_eq!(reason(command, "Bash", None), None, "Bash: {command}");
    }
    // Git Bash・pwshからの正規の呼出し（`call`付きを含む）。
    let cli = r"C:\Users\IMT\AppData\Local\PrunletApp\current\prunlet.exe";
    let config = r"C:\Users\IMT\.local\Prunlet\config.json";
    for command in [
        format!(
            r#"cmd.exe //d //c "{cli} --config {config} delete --recursive --paths-file C:\x\y.json""#
        ),
        format!(
            r#"cmd.exe //d //c call "{cli}" --config "{config}" delete --paths-file "C:\x\y.json""#
        ),
        "cmd //c 'echo hi'".to_owned(),
        "start '' notepad.exe".to_owned(),
    ] {
        assert_eq!(reason(&command, "Bash", None), None, "Bash: {command}");
    }
    for command in [
        "cmd /c 'echo hi'",
        format!(r#"cmd.exe /d /c "{cli} --config {config} delete --paths-file C:\x\y.json""#)
            .as_str(),
    ] {
        assert!(!denied(command, "pwsh"), "pwsh: {command}");
    }
    // CMD-R8b: pwshの値に`"`を含む形は、cmd.exeへ渡る引用の位置を確定できないため常に拒否する
    // （旧規則では現在のpwsh 7.xで通っていた。設計4節）。
    // cmd.exeが読み直すWindowsだけに当てる。
    if cfg!(windows) {
        assert!(denied(r#"cmd /c 'dir "C:\a b"'"#, "pwsh"));
    }
}

/// CMD-R8b: MSYS・pwshがcmd.exeへ渡すコマンド行の引数の組み立て（`"`を含まない値だけ。`"`を含む値はR8bが拒否する）。
#[test]
fn cmd_command_line_argument_assembly_follows_msys() {
    for (arg, expected) in [
        ("plain", "plain"),
        ("", "\"\""),
        ("a b", "\"a b\""),
        ("a\tb", "\"a\tb\""),
        (r"a b\", r#""a b\\""#),
        (r"C:\x\y", r"C:\x\y"),
    ] {
        assert_eq!(msys_argument(arg), expected, "msys: {arg:?}");
    }
}

/// CMD-R8a: 外側のcmd.exeが子のcmdへ渡す本文Bの取り方。`^`は読まず（`cmd_simple_text`が拒否する）、
/// 引用の外の`&`・`|`・LFで終わる。
#[test]
fn cmd_body_text_ends_at_the_outer_statement() {
    let text = |source: &str, from: usize| {
        let chars: Vec<char> = source.chars().collect();
        cmd_body_text(&chars, from)
    };
    for (source, expected) in [
        // 引用の外の`&`・`|`・改行で外側の文が終わる。先頭の空白は読み飛ばす。
        ("  echo a & del x", "echo a "),
        ("echo a | more", "echo a "),
        ("echo a\ndel x", "echo a"),
        // 引用の中は終わらない。
        (r#"echo "a & b" & x"#, r#"echo "a & b" "#),
        // `^`は退避として読まず、そのまま残す（後段が拒否する）。
        ("echo a^&del y", "echo a^"),
        // `>&`・`<&`の`&`は文の終わりではない。
        ("echo a 2>&1 & x", "echo a 2>&1 "),
        // 語列が空になる`(`始まりも、元の文字列から取れる。
        ("(del x)", "(del x)"),
    ] {
        assert_eq!(text(source, 0), expected, "{source:?}");
    }
    assert_eq!(text("cmd /c echo a", 7), "echo a");
    assert_eq!(text("cmd /c", 6), "");
}
/// CMD規則では、`>&`の後に数字でも`-`でもない語が続く形（`>&del x`）は、従来どおり`&`で文を割って`del x`を検査する。
#[test]
fn cmd_redirect_ampersand_followed_by_a_name_is_still_inspected() {
    if !cfg!(windows) {
        return;
    }
    for command in [
        "echo a >&del x",
        ">&del x",
        "echo a 2>&del x",
        "echo a >& del x",
        "echo a 2>& del x",
        "echo a >&\"del\" x",
        ">&\"del\" x",
        "echo a 2>&\"del\" x",
    ] {
        assert!(
            reason(command, "exec_command", Some("cmd.exe")).is_some(),
            "{command:?}"
        );
        assert!(reason(command, "Bash", None).is_some(), "{command:?}");
    }
}

/// 本番の配置（`--cli-executable`と`--config`）のままフックへ渡して、拒否理由を返す。
fn production_reason(command: &str, tool: &str, shell: Option<&str>) -> Option<String> {
    production_reason_with(
        command,
        tool,
        shell,
        r"C:\Users\IMT\AppData\Local\PrunletApp\current\prunlet.exe",
        r"C:\Users\IMT\.local\Prunlet\config.json",
    )
}
fn production_reason_with(
    command: &str,
    tool: &str,
    shell: Option<&str>,
    cli: &str,
    config: &str,
) -> Option<String> {
    let mut tool_input = json!({ "command": command });
    if let Some(shell) = shell {
        tool_input["shell"] = json!(shell);
    }
    let input = json!({ "tool_name": tool, "tool_input": tool_input });
    match inspect(&input, Path::new(config), Path::new(cli)) {
        Ok(value) if value == json!({}) => None,
        Ok(value) => Some(
            value["hookSpecificOutput"]["permissionDecisionReason"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        ),
        Err(error) => Some(super::uninspectable_reason(&error)),
    }
}
const PROD_CLI: &str = r"C:\Users\IMT\AppData\Local\PrunletApp\current\prunlet.exe";
const PROD_CFG: &str = r"C:\Users\IMT\.local\Prunlet\config.json";

/// policy2.md の必ず通す入力A〜E: PRUNLET.mdの各形が、本番の配置のままで拒否されない。
#[test]
fn cmd_rules_pass_the_prunlet_md_forms_with_production_paths() {
    if !cfg!(windows) {
        return;
    }
    let body = format!(r"{PROD_CLI} --config {PROD_CFG} delete --paths-file D:\w\p.json");
    let quoted = format!(r#""{PROD_CLI}" --config "{PROD_CFG}" delete --paths-file "D:\w\p.json""#);
    // A: Bashの`cmd.exe //d //c "<本文>"`と、`/d /c`
    for command in [
        format!(r#"cmd.exe //d //c "{body}""#),
        format!(r#"cmd.exe /d /c "{body}""#),
        format!(r"cmd.exe //d //c call {quoted}"),
    ] {
        assert!(
            production_reason(&command, "Bash", None).is_none(),
            "{command}"
        );
    }
    // B: shell=cmdの直接実行と入れ子
    for command in [
        body.clone(),
        format!(r#"cmd.exe /d /c "{body}""#),
        // C: 各引数を引用する形と先頭のcall
        quoted.clone(),
        format!("call {quoted}"),
        format!(r"cmd.exe /d /c call {quoted}"),
    ] {
        assert!(
            production_reason(&command, "exec_command", Some("cmd.exe")).is_none(),
            "{command}"
        );
    }
    // D: shell=pwshのStart-Process管理者形（固定の形だけが通る）
    let admin = format!(
        r#"Start-Process -FilePath cmd.exe -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '/d /c ""{PROD_CLI}" --config "{PROD_CFG}" delete --paths-file D:\tmp\x\list.json"'"#
    );
    assert!(production_reason(&admin, "exec_command", Some("pwsh")).is_none());
    assert!(production_reason(&encoded_command(&admin), "exec_command", Some("pwsh")).is_none());
    // E: EncodedCommand（復号本文はPowerShellとして検査され、CMDの読み直しに当たらない）
    let encoded = encoded_command("Write-Output hi");
    assert!(production_reason(&encoded, "exec_command", Some("pwsh")).is_none());
    assert!(production_reason(&encoded, "Bash", None).is_none());
    let commented = encoded_command("# harmless\nGet-ChildItem C:\\work");
    assert!(production_reason(&commented, "exec_command", Some("pwsh")).is_none());
    assert!(production_reason(&commented, "Bash", None).is_none());
}

/// CMD-R8a: 正規のPrunlet CLIの照合は置かず、粗い規則（引用の内外を問わない`&`・`|`と奇数個の`"`）で拒否する。
#[test]
fn cmd_r8a_coarse_rule_rejects_ampersand_pipe_and_odd_quotes_even_for_the_cli() {
    if !cfg!(windows) {
        return;
    }
    // 正規CLIの照合はなく、単純な形の規則だけで通す。`( ) ; { } , =`・空白・`&`を含む導入先のパスは、
    // 禁止文字が引用の中でも拒否される（許容誤拒否）。
    for path in [
        r"C:\Users\A (B);x",
        r"C:\Users\A(B)x",
        r"C:\Users\A;x",
        r"C:\Users\A{x}",
    ] {
        let (cli, cfg) = (format!(r"{path}\prunlet.exe"), format!(r"{path}\config.json"));
        let nested =
            format!(r#"cmd.exe /d /c ""{cli}" --config "{cfg}" delete --paths-file "D:\w\p.json"""#);
        let found = production_reason_with(&nested, "exec_command", Some("cmd.exe"), &cli, &cfg);
        assert!(found.is_some_and(|f| f.contains("CMD-R8a")), "{nested}");
        let single =
            format!(r#"cmd.exe //d //c "{cli} --config {cfg} delete --paths-file D:\w\p.json""#);
        assert!(
            production_reason_with(&single, "Bash", None, &cli, &cfg).is_some(),
            "{single}"
        );
    }
    // `&`を含む配置は、1値形（引用の中の`&`）を拒否する。引用の外の`&`は外側の文の区切りで、別の文として検査される。
    let amp = r"C:\Users\A&B";
    let single = format!(
        r#"cmd.exe //d //c "{amp}\prunlet.exe --config {amp}\config.json delete --paths-file D:\w\p.json""#
    );
    let found = production_reason_with(
        &single,
        "Bash",
        None,
        &format!(r"{amp}\prunlet.exe"),
        &format!(r"{amp}\config.json"),
    );
    assert!(found.is_some(), "{single}");
    // `,`・`=`は引用の中ではcmd.exeも文字として読むため、引用した配置は通る（誤拒否にならない）。
    for path in [r"C:\Users\A,x", r"C:\Users\A=x"] {
        let (cli, cfg) = (format!(r"{path}\prunlet.exe"), format!(r"{path}\config.json"));
        let nested =
            format!(r#"cmd.exe /d /c ""{cli}" --config "{cfg}" delete --paths-file "D:\w\p.json"""#);
        assert!(
            production_reason_with(&nested, "exec_command", Some("cmd.exe"), &cli, &cfg).is_none(),
            "{nested}"
        );
    }
    // 単位Cの差分比較（cmp-c5）で見つかった、引用の中の`&`と奇数個の`"`（CMD-R8a）。
    let (cli, cfg) = (PROD_CLI, PROD_CFG);
    for command in [
        format!(r#"cmd /c "{cli}" --config "{cfg}" delete a"&del y"#),
        format!(r#"cmd /c "{cli}" --config "{cfg}" delete x\"&del y&rem"#),
        format!(r#"cmd /c "{cli}" --config "{cfg}" delete "a&b""#),
        format!(r#"cmd /c "{cli}" --config "{cfg}" delete "a|b""#),
    ] {
        let found = production_reason(&command, "exec_command", Some("cmd.exe")).expect(&command);
        assert!(found.contains("CMD-R8a"), "{command}: {found}");
    }
    // 大文字小文字の違いは問わない（正規CLIの照合ではなく単純な形として通る）。`2>&1`は通る。
    let upper = format!(
        r#"cmd.exe /d /c ""{}" --config "{}" delete --paths-file D:\w\p.json > D:\o.json 2>&1""#,
        PROD_CLI.to_ascii_uppercase(),
        PROD_CFG.to_ascii_uppercase()
    );
    assert!(production_reason(&upper, "exec_command", Some("cmd.exe")).is_none());
    let other = format!(r#"cmd.exe /d /c "C:\evil\prunlet.exe --config {PROD_CFG} delete & echo x""#);
    assert!(production_reason(&other, "exec_command", Some("cmd.exe")).is_some());
}

/// 第7回レビュー1〜10と設計の新しい漏れ: 以前は通っていた、cmd.exeが読み直す文字列に隠れた削除を拒否する。
#[test]
fn cmd_rules_reject_the_seventh_review_findings_and_new_leaks() {
    if !cfg!(windows) {
        return;
    }
    // 第7回レビューの指摘1〜10（architect-design.md 3節の対応表）のうち、入力で表せる1〜8を1件以上ずつ並べる。
    // 9（検査回数）は inspection.rs、10（文書）は単位Cが扱う。入力は表の「新方式での扱い」から作った例で、
    // 第7回レビューの原文の入力そのものではない（原文はこの担当に渡されていない）。
    let cases: [(&str, &str, Option<&str>); 18] = [
        // 1: R8a。語列が空でも元の文字列から本文を取り、`(`・`^`で拒否
        ("cmd /c (del x)", "exec_command", Some("cmd.exe")),
        ("cmd /c de^l x", "exec_command", Some("cmd.exe")),
        // 2: R9。`for /f`の`in (`の後ろの`'`（直結形を含む）
        ("for/f %i in ('del x') do echo %i", "exec_command", Some("cmd.exe")),
        // 3: R3。`%名前:`で修飾した語を実行名にする
        ("%COMSPEC:~0% /c del x", "exec_command", Some("cmd.exe")),
        // 4: R7a・R7b
        ("echo %X:\"=%del x", "exec_command", Some("cmd.exe")),
        ("cmd /c echo %CMDCMDLINE%", "exec_command", Some("cmd.exe")),
        // 5: R8b。pwsh値の`&`
        ("cmd /c 'echo a&b'", "exec_command", Some("pwsh")),
        // 6: 入れ子の中の`;`（R8a）
        ("cmd /c echo a;b", "exec_command", Some("cmd.exe")),
        // 7・8: 入れ子の本文の`%`・`^`
        ("cmd /c echo %PROMPT%", "exec_command", Some("cmd.exe")),
        ("cmd.exe //c \"de^l x\"", "Bash", None),
        // 設計1の新しい漏れ
        ("if,1==1 del x", "exec_command", Some("cmd.exe")),
        ("printf 'del x\\n' | cmd", "Bash", None),
        ("cmd < x.txt", "exec_command", Some("cmd.exe")),
        ("forfiles /c \"cmd /c del @file\"", "exec_command", Some("cmd.exe")),
        ("Start-Process cmd -ArgumentList '/c del x'", "exec_command", Some("pwsh")),
        ("del\u{180e}x", "exec_command", Some("cmd.exe")),
        ("for /f %i in ('dir /b') do echo %i", "exec_command", Some("cmd.exe")),
        ("x.bat 'a&b'", "exec_command", Some("pwsh")),
    ];
    for (command, tool, shell) in cases {
        assert!(
            production_reason(command, tool, shell).is_some(),
            "{command:?} ({shell:?})"
        );
    }
}

/// 規則ごとの拒否と許可の例。許可側は、同じ規則が普通の入力を誤拒否しないことを固定する。
#[test]
fn cmd_rules_reject_and_allow_examples_per_rule() {
    if !cfg!(windows) {
        return;
    }
    let tag = |command: &str, shell: &str| {
        reason(command, "exec_command", Some(shell)).unwrap_or_default()
    };
    // (規則ID, 拒否例, shell)
    for (rule, command, shell) in [
        ("CMD-R7a", r#"echo %X:"=%"#, "cmd.exe"),
        ("CMD-R7b", "echo %CMDCMDLINE%", "cmd.exe"),
        ("CMD-R8a", "cmd /c echo a^&b", "cmd.exe"),
        ("CMD-R8a", "cmd /c echo %X%", "cmd.exe"),
        ("CMD-R8b", "cmd /c 'echo a&b'", "pwsh"),
        ("CMD-R9", "for /f %i in ('dir /b') do echo %i", "cmd.exe"),
        ("CMD-R9", "for /f %i in (`dir /b`) do echo %i", "cmd.exe"),
        ("CMD-R9", "for /f %i in ('dir') do echo %i", "cmd.exe"),
        ("CMD-R10", "cmd /d", "cmd.exe"),
        ("CMD-R11", "forfiles /c \"cmd /c echo @file\"", "cmd.exe"),
        ("CMD-R11", "x.bat 'a&b'", "pwsh"),
        ("CMD-R11", "Start-Process cmd.exe", "pwsh"),
    ] {
        let found = tag(command, shell);
        assert!(found.contains(rule), "{rule}: {command}: {found}");
    }
    for (command, shell) in [
        ("cmd /c echo hi", "cmd.exe"),
        ("cmd /d /c dir", "cmd.exe"),
        ("cmd /?", "cmd.exe"),
        ("cmd /c 'echo hi'", "pwsh"),
        ("for /f %i in (a.txt) do echo %i", "cmd.exe"),
        ("for /f %i in (\"a b\") do echo %i", "cmd.exe"),
        ("echo 50%", "cmd.exe"),
        ("set PATH=C:\\x;%PATH%", "cmd.exe"),
    ] {
        assert!(!denied(command, shell), "{command} ({shell})");
    }
}

/// 単位Cの差分比較で見つかった漏れ: `if`・`for`に区切りが直結した形と、引用が混じるコマンド集合（CMD-R9）。
/// `;`はcmd.exeでは空白と同じで、`if;`・`for;`の後ろは同じ文の続きになる。
#[test]
fn cmd_r9_keyword_glued_forms_and_quoted_command_sets_are_rejected() {
    for command in [
        "for;/f %i in ('del x') do @echo %i",
        "for,/f %i in ('del x') do @echo %i",
        "for=/f %i in ('del x') do @echo %i",
        "for/f %i in ('del x') do @echo %i",
        "for ; /f %i in ('del x') do @echo %i",
        "if;1==1 del x",
        "if,1==1 del x",
        r#"for /f %i in ('"echo A&del y"') do @echo %i"#,
        r#"for /f %i in ('"start "t" del y"') do @echo %i"#,
        r#"for /f %i in (;'"start "t" del y"') do @echo %i"#,
    ] {
        assert!(denied(command, "cmd.exe"), "cmd.exe: {command}");
        if cfg!(windows) {
            // shell不明（Bash）ではCMDの読みも走るため、同じ入力を拒否する。
            assert!(reason(command, "Bash", None).is_some(), "Bash: {command}");
        }
    }
    // `if=`はshellを明示したCMDだけで拒否する。shell不明では`=`をPOSIXの代入として扱う既存の規則（`cmd_cut_at`、
    // `rd=1`と同じ）があり、この担当の所有外のため変えていない。
    assert!(denied("if=1==1 del x", "cmd.exe"));
    // 引用符で囲んだ文字列の集合（コマンドではない）と、`;`を挟んだ普通の文は拒否しない。
    for command in [
        r#"for /f %i in ("a b") do @echo %i"#,
        r#"for;/f %i in ("a b") do @echo %i"#,
        "echo a;echo b",
        "if;1==1 echo ok",
    ] {
        assert!(!denied(command, "cmd.exe"), "{command}");
    }
}

/// PowerShellの値で動的とみなす`@`は、語頭のsplat・`@(`・`@{`だけ。`a@b`は通常の文字（CMD-R8b）。
#[test]
fn cmd_r8b_at_sign_is_dynamic_only_at_the_word_start() {
    if !cfg!(windows) {
        return;
    }
    assert!(!denied("cmd /c echo a@b", "pwsh"));
    assert!(reason("cmd /c echo a@b", "Bash", None).is_none());
    for command in ["cmd /c echo @args", "cmd /c echo @args2"] {
        let found = reason(command, "exec_command", Some("pwsh")).expect(command);
        assert!(found.contains("CMD-R8b"), "{command}: {found}");
    }
    // `$`と`"`は設計どおり拒否のまま（許容誤拒否）。
    assert!(denied("cmd /c echo $HOME", "pwsh"));
    assert!(denied(r#"cmd /c 'dir "C:\a b"'"#, "pwsh"));
}

/// CMD-R8b: 外側がPOSIX・pwshのとき、`"`を含む値を複数並べた形は拒否する。MSYS・pwshが`"`を含む値を組み立てる規則
/// （`x"&ver"`の`&`が引用の外へ出る）が、フックの読みとずれるため。1値形（PRUNLET.mdの正規形）は通る。
#[test]
fn cmd_r8b_multi_value_forms_with_quotes_are_rejected_outside_cmd() {
    if !cfg!(windows) {
        return;
    }
    let (cli, cfg) = (PROD_CLI, PROD_CFG);
    for (command, tool, shell) in [
        (format!(r#"cmd //c '{cli}' --config '{cfg}' 'x"&del,y&rem"'"#), "Bash", None),
        (format!(r#"cmd.exe //d //c '{cli}' --config '{cfg}' delete 'x"&del,y&rem"'"#), "Bash", None),
        (format!(r#"cmd /c '{cli}' --config '{cfg}' 'x"a b"&del,y'"#), "exec_command", Some("pwsh")),
        (format!(r#"cmd /c '{cli}' --config '{cfg}' delete 'a"b'"#), "exec_command", Some("pwsh")),
    ] {
        let found = production_reason(&command, tool, shell).expect(&command);
        assert!(found.contains("CMD-R8"), "{command}: {found}");
    }
    // 1値形は、フックの読み（外側の`"`を除いた形）が単純または正規なら通り、`&`が引用の外に出れば通らない。
    let one = format!(r#"cmd.exe //d //c "{cli} --config {cfg} delete --paths-file D:\w\p.json""#);
    assert!(production_reason(&one, "Bash", None).is_none());
    let evil = format!(r#"cmd.exe //d //c "{cli} --config {cfg} delete x&ver""#);
    assert!(production_reason(&evil, "Bash", None).is_some());
}

/// CMD-R9: `(`の直後の`^`による退避と区切りを、字句解析（lexer.rs）と同じ規則で読み飛ばす。
#[test]
fn cmd_r9_escapes_and_delimiters_after_the_parenthesis_are_skipped() {
    for command in [
        "for /f %i in (^'del x^') do @echo %i",
        r#"for /f "delims=" %i in (^'del x^') do @echo %i"#,
        "for,/f %i in (^'del x^') do @echo %i",
        "if 1==1 for /f %i in (^'del x^') do @echo %i",
        "for /f \"usebackq\" %i in (^`del x^`) do @echo %i",
        "for /f %i in (^;'del x') do @echo %i",
        "for /f %i in (^='del x') do @echo %i",
        "for /f %i in (^,'del x') do @echo %i",
        "for /f %i in (^'echo a^&del x^') do @echo %i",
        "for /f %i in (\u{180e}'del x') do @echo %i",
        "for /f %i in (^\u{180e}'del x') do @echo %i",
        "for\u{180e}/f %i in ('del x') do @echo %i",
        "if\u{180e}1==1 del x",
        // 粗い規則（文の`^`をすべて除き、`for`で始まる語・`/f`・`in`より後ろの`'`・`` ` ``）
        "@^^^for /f %i in ('del x') do @echo %i",
        "for /f %i in^(^'del x') do @echo %i",
        "for /f %i in^(^'del x^') do @echo %i",
        "f^or /f %i in (^'del x^') do @echo %i",
        "for /F %i in ('del x') do @echo %i",
        "for /f \"tokens=*\" %i in (\"a\" 'del x') do @echo %i",
        "cmd /c \"for /f %i in ('dir') do @echo %i\"",
    ] {
        assert!(denied(command, "cmd.exe"), "cmd.exe: {command:?}");
    }
    // `for`でない文、`/f`の無い`for`は拒否しない。`in`・`do`は追跡しないため、`/f`の後ろの`'`は`do`の後ろでも拒否する。
    for command in [r#"for /f %i in (^"a b^") do @echo %i"#, "for %i in (a b) do echo it's"] {
        assert!(!denied(command, "cmd.exe"), "{command}");
    }
    assert!(denied("for /f %i in (a.txt) do echo it's", "cmd.exe"));
}

/// CMD-R11: `Start-Process`の起動先の別名（`-Path`・`-PSPath`とその省略形、`-名前:値`）と、動的な起動先。
#[test]
fn cmd_r11_start_process_path_aliases_and_dynamic_targets_are_rejected() {
    if !cfg!(windows) {
        return;
    }
    for command in [
        "Start-Process -Path:cmd -ArgumentList '/d /c ver'",
        "Start-Process -Path cmd -ArgumentList '/d /c ver'",
        "Start-Process -PSPath cmd.exe -ArgumentList '/d /c ver'",
        "Start-Process -PSPath:cmd.exe",
        "Start-Process -Pat cmd",
        "Start-Process -PS:cmd.exe",
        "Start-Process -FilePath:cmd.exe -ArgumentList '/c ver'",
        "saps -Path x.bat",
        "Start-Process $env:ComSpec -ArgumentList '/c ver'",
        "Start-Process -FilePath $c",
        "Start-Process -Path:$c",
        // 引用を外して比べる。引用付きの`-名前:値`・括弧の式・値の無い起動先も拒否する。
        "Start-Process (Get-Command cmd) -ArgumentList '/c ver'",
        "Start-Process -FilePath (Get-Command cmd)",
        "Start-Process -FilePath:'cmd' -ArgumentList '/c ver'",
        "Start-Process -Path:\"cmd.exe\"",
        "Start-Process -PSPath:'cmd'",
        "Start-Process 'cmd.exe'",
        "Start-Process -FilePath @{a=1}.x",
        "Start-Process -FilePath {cmd}",
        "Start-Process -Wait",
    ] {
        let found = reason(command, "exec_command", Some("pwsh")).expect(command);
        assert!(found.contains("CMD-R11"), "{command}: {found}");
    }
    // 起動先がcmdでも動的でもなければ通す。管理者起動の固定形は変わらず通る。
    for command in [
        "Start-Process notepad",
        "Start-Process -Path notepad -ArgumentList 'a.txt'",
        "Start-Process -FilePath code -Wait",
    ] {
        assert!(!denied(command, "pwsh"), "{command}");
    }
}

/// 括弧式のコロン形（`-FilePath:(Get-Command cmd)`）は値が空白で割れても、別名・修飾名・大文字小文字を問わず拒否する。
#[test]
fn cmd_r11_colon_parenthesised_values_are_rejected_for_every_alias() {
    if !cfg!(windows) {
        return;
    }
    for command in [
        "Start-Process -FilePath:(Get-Command cmd) -ArgumentList '/c ver'",
        "start-process -path:(Get-Command cmd) -ArgumentList '/c ver'",
        "START-PROCESS -PSPATH:(Get-Command cmd)",
        "Start -FilePath:(Get-Command cmd)",
        "start -Path:(gcm cmd)",
        "saps -PSPath:(Get-Command cmd) -Wait",
        "Microsoft.PowerShell.Management\\Start-Process -FilePath:(Get-Command cmd)",
        "Start-Process -WorkingDirectory $pwd notepad",
        "Start-Process notepad -WorkingDirectory:(Get-Location)",
    ] {
        let found = reason(command, "exec_command", Some("pwsh")).expect(command);
        assert!(found.contains("CMD-R11"), "{command}: {found}");
    }
    // `-ArgumentList`の値の動的な語は除く（起動先が`notepad`で、値は別に調べない）。
    assert!(!denied("Start-Process notepad -ArgumentList $x", "pwsh"));
}

/// `call`は後ろを読み直すため、`^`を含む実行名（`call ^^^del x`）は拒否し、`^`の無い`call`は通す。
#[test]
fn cmd_call_rejects_a_caret_in_the_command_name() {
    for &shell in cmd_rule_shells() {
        for command in [
            "call ^^^del x",
            "CALL ^^^del x",
            "@call ^^^del x",
            "call ^de^l x",
            "call, ^^^del x",
            "call;^^^del x",
            "call,^x",
            "call ,;^x",
            "call\t^x",
            "@call ;^x",
            "call , ^x",
            "call;;^x",
            "CALL,;= ^^^del x",
        ] {
            // 削除名として先に拒否される形（`^`を1回で外せる`call ^de^l x`）も拒否であればよい。
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command}");
        }
    }
    // `=`で打ち切るのはshellがcmdと明示された場合だけ（shell不明の`call=…`はPOSIXの代入として通る）。
    assert!(reason("call=^x", "exec_command", Some("cmd")).is_some());
    for command in ["call echo x", "call notepad a.txt", "echo a^b"] {
        assert!(!denied(command, "cmd"), "{command}");
    }
}

/// `for /f`は`in`・`do`を追跡しない。`delims=do`のような値があっても、`for /f`の後ろに`'`・`` ` ``があれば拒否する。
#[test]
fn cmd_r9_for_f_rejects_a_quote_after_it_even_when_in_and_do_are_hidden_in_values() {
    for &shell in cmd_rule_shells() {
        for command in [
            "for /f \"delims=do\" %i in ('del x') do @echo %i",
            "for /f delims^=do %i in ('del x') do @echo %i",
            "for /f \"tokens=* delims=in do\" %i in ('del x') do @echo %i",
            "for /f \"usebackq\" %i in (`del x`) do @echo %i",
            "if 1==1 for /f \"delims=do\" %i in ('del x') do @echo %i",
            "FOR /F \"delims=do\" %i IN ('del x') DO @echo %i",
        ] {
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command}");
        }
    }
    // `for /f`が無い文や、引用符の無い`for /f`は影響を受けない。
    for command in ["echo 'a' & echo b", "for /f %i in (a.txt) do @echo %i"] {
        assert!(!denied(command, "cmd"), "{command}");
    }
}

/// Start-Processの位置引数はすべて集め、どれかがcmd・.bat・.cmdなら拒否する（未知のパラメーターの値が先頭に来ても同じ）。
#[test]
fn cmd_r11_start_process_checks_every_positional_argument() {
    if !cfg!(windows) {
        return;
    }
    for command in [
        "Start-Process -ea 0 cmd '/c del x'",
        "Start-Process -ov o cmd '/c del x'",
        "saps -wa 0 cmd.exe '/c del x'",
        "Start-Process -Args '/c del x' cmd",
        "Start-Process -RunAs x cmd '/c del x'",
    ] {
        let found = reason(command, "exec_command", Some("pwsh")).expect(command);
        assert!(found.contains("CMD-R"), "{command}: {found}");
    }
    assert!(!denied("Start-Process notepad a.txt", "pwsh"));
}

/// 前の語に区切りで直結した`for /f`・`call`・`cmd /c`・`start`も、直結しない形と同じく拒否する。
#[test]
fn cmd_r9_keywords_glued_to_the_previous_word_are_rejected() {
    for &shell in cmd_rule_shells() {
        for command in [
            "if 1==1,for /f %i in ('del x') do echo %i",
            "if 1 == 1,for /f %i in ('del x') do echo %i",
            "if 1==1^,for /f %i in ('del x') do echo %i",
            "if exist x,for /f %i in ('del x') do echo %i",
            "for %a in (1) do,for /f %i in ('del x') do echo %i",
            "for %a in (1) do=for /f %i in ('del x') do echo %i",
            "if 1==2 (echo) else,for /f %i in ('del x') do echo %i",
            "if 1==1,call ^^^del x",
            "for %a in (1) do,call ^^^del x",
            "if 1==2 (echo) else,call ^^^del x",
            "if 1==1,cmd /c \"echo a & del x\"",
            "for %a in (1) do,cmd /c \"echo a & del x\"",
            "if 1==2 (echo) else,cmd /c \"echo a & del x\"",
            "if 1==1,start \"\" \"echo\" a\" & del \"y",
            "if 1==1,call;^^^del x",
            "for %a in (1) do,call ,;^x",
        ] {
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command}");
        }
    }
}

/// `if`の条件の後ろの`=`（`==`を除いて残る`=`）と、shell不明での`if=`・`for=`・`call=`を拒否する。
#[test]
fn cmd_r9_if_condition_forms_and_keyword_assignments_are_rejected() {
    for &shell in cmd_rule_shells() {
        for command in [
            "if 1 == 1=del x",
            "if 1== 1=del x",
            "if 1 equ 1=del x",
            "if exist a=del x",
            "if defined a=del x",
            "if errorlevel 0=del x",
            "if /i not 1 == 1=del x",
        ] {
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command}");
        }
    }
    // shell不明（候補の読み）では、`=`で続くキーワードをPOSIXの代入として通さない。
    if cfg!(windows) {
        for command in ["call=^^^del x", "if=1==1 del x", "for=/f %i in (a) do echo", "CALL=^x"] {
            assert!(reason(command, "exec_command", None).is_some(), "{command}");
        }
    }
    for command in ["call=^^^del x", "if=1==1 del x", "CALL=^x"] {
        assert!(reason(command, "exec_command", Some("cmd")).is_some(), "{command}");
    }
    // 条件の後ろの引数に`=`があるだけの`if`は影響を受けない。
    for command in ["if exist x set A=1", "if 1==1 echo a=b", "if not defined a set b=2"] {
        assert!(!denied(command, "cmd"), "{command}");
    }
}

/// Start-Processの起動先の末尾の`.`・空白は、Windowsが落として解決するため落として比べる。
#[test]
fn cmd_r11_start_process_ignores_trailing_dots_and_spaces() {
    if !cfg!(windows) {
        return;
    }
    for command in [
        "Start-Process cmd.exe. '/c del x'",
        "Start-Process 'cmd.exe ' '/c del x'",
        "Start-Process x.bat. a",
        "Start-Process -FilePath 'cmd. .' -ArgumentList '/c ver'",
        "Start-Process 'a.cmd . ' x",
    ] {
        let found = reason(command, "exec_command", Some("pwsh")).expect(command);
        assert!(found.contains("CMD-R"), "{command}: {found}");
    }
}

/// 粗い規則: 入力全体に`for`・`/f`・`'`（か`` ` ``）がそろえば、`;`などで文が割れても拒否する。
#[test]
fn cmd_r9_for_f_is_rejected_whenever_for_slash_f_and_a_quote_appear_anywhere() {
    let mut commands: Vec<String> = [
        "if 1==1 for ;/f %i in ('del x') do echo %i",
        "@ for ;/f %i in ('del x') do echo %i",
        ", for ;/f %i in ('del x') do echo %i",
        "for %a in (1) do for ;/f %i in ('del x') do echo %i",
        "echo a & @ for ;/f %i in ('del x') do echo %i",
        "if 1==1 for ^;/f %i in ('del x') do echo %i",
        "if 1==1 for ;;/f %i in ('del x') do echo %i",
        "if 1==1 FOR ;/F %i in ('del x') do echo %i",
        "for ;/f \"usebackq\" %i in (`del x`) do echo %i",
        "if 1==1 for ;/f \"usebackq\" %i in (`del x`) do echo %i",
        "for \"x\"/f %i in ('del x') do echo %i",
        "for (x)/f %i in ('del x') do echo %i",
        "for '/f %i in ('del x') do echo %i",
    ]
    .map(String::from)
    .to_vec();
    for prefix in ["", "@", ",", "if 1==1 ", "do ", "else ", "echo a & "] {
        for gap in [" ", ";", ",", "=", "^;", "^,", " ; ", "\t"] {
            commands.push(format!("{prefix}for{gap}/f %i in ('del x') do echo %i"));
            commands.push(format!("{prefix}for{gap}/f \"usebackq\" %i in (`del x`) do echo %i"));
        }
    }
    for &shell in cmd_rule_shells() {
        for command in &commands {
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command:?}");
        }
    }
    // `for`だけ、`/f`だけ、引用符だけでは拒否しない。
    for command in ["for %i in (a b) do echo %i", "dir /f x", "echo 'a'"] {
        assert!(!denied(command, "cmd"), "{command}");
    }
}

/// `;`で文が割れても、末尾が`if`の文に続く文は`if`を前置きして検査する。
#[test]
fn cmd_r9_if_followed_by_a_semicolon_prefixes_the_next_statement() {
    for &shell in cmd_rule_shells() {
        for command in [
            "@ if ;1==1 del x",
            "for %a in (1) do if ;1==1 del x",
            "if 1==1 if ;1==1 del x",
            "if ;1==1 del x",
            ", if ;;1==1 del x",
        ] {
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command:?}");
        }
    }
}

/// 起動先の末尾の`\`・`/`・`.`・空白は、変わらなくなるまで落としてから名前を取る。
#[test]
fn cmd_r11_start_process_trims_trailing_separators_repeatedly() {
    if !cfg!(windows) {
        return;
    }
    for command in [
        r"Start-Process 'C:\Windows\System32\cmd.exe\.' '/c del x'",
        r"Start-Process cmd.exe\. '/c del x'",
        r"Start-Process x.bat\. a",
        r"Start-Process -FilePath C:\Windows\System32\cmd.exe\",
        r"Start-Process 'cmd.exe\ . \' x",
    ] {
        let found = reason(command, "exec_command", Some("pwsh")).expect(command);
        assert!(found.contains("CMD-R"), "{command}: {found}");
    }
    let bash = r#"pwsh -c "Start-Process C:/Windows/System32/cmd.exe/. '/c del x'""#;
    assert!(reason(bash, "Bash", None).is_some());
}

/// `if`の条件で、`==`の右辺の後ろの`=`は区切りとして読まれるため、3シェルとも拒否する。
#[test]
fn cmd_r9_if_comparison_rejects_an_equals_after_the_right_hand_side() {
    for &shell in cmd_rule_shells() {
        for command in ["if 1==1=del x", "if 1==1=^del x", "IF 1==1=echo x"] {
            assert!(reason(command, "exec_command", shell).is_some(), "{shell:?} {command}");
        }
    }
    assert!(!denied("if 1==1 echo x", "cmd"));
}
