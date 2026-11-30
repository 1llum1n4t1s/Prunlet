use super::*;

/// scripts/Verify-HookParsing.ps1 に追加した回帰ケースと同じ文字列・期待値。
/// E2EではBashはshellを無視して全規則で検査されるため、Bash側の期待値もここで確かめる。
#[test]
fn verify_script_regression_cases_match_expectations() {
    let file = r"D:\fixture\hook-sentinel.txt";
    // 文字列としてhookへ渡すだけの架空パス。特定の開発環境のパスに依存させない。
    let exe = r"D:\example\build\publish\prunlet.exe";
    let config = r"C:\Users\example\.local\Prunlet\config.json";
    let json = r"D:\example\hook\hook-paths.json";
    let here = "$script = @'\nRemove-Item -LiteralPath \"<FILE>\"\n$y = Remove-Item -LiteralPath \"<FILE>\"\n'@\nWrite-Output $script";
    let canonical =
        format!(r#"cmd.exe /d /c "{exe} --config {config} delete --paths-file {json}""#);
    let canonical_msys =
        format!(r#"cmd.exe //d //c "{exe} --config {config} delete --paths-file {json}""#);
    let call =
        format!(r#"cmd.exe /d /c call "{exe}" --config "{config}" delete --paths-file "{json}""#);
    let call_msys =
        format!(r#"cmd.exe //d //c call "{exe}" --config "{config}" delete --paths-file "{json}""#);
    // (コマンド, shell, exec_commandでの通過, Bashでの通過)
    let cases: Vec<(&str, Option<&str>, bool, bool)> = vec![
        (r#"cmd.exe //c del "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"cmd.exe //d //c del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"cmd.exe //d //c del "<FILE>""#,
            Some("pwsh"),
            false,
            false,
        ),
        (r#"cmd /R del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /cdel "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /d/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /D/Q/C "del <FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"cmd /e:on /v:off /t:0a /s /c del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r"cmd.exe //d //c reg delete HKCU\Software\PrunletHookProbe /f",
            None,
            false,
            false,
        ),
        ("cmd /z /c echo ok", Some("cmd.exe"), false, false),
        ("cmd stray /c echo ok", Some("cmd.exe"), false, false),
        ("cmd /?", Some("cmd.exe"), true, true),
        (
            r"cmd.exe //d //c reg query HKCU\Software\PrunletHookProbe",
            Some("cmd.exe"),
            true,
            true,
        ),
        (
            r#"cmd.exe //d //c echo del "<FILE>""#,
            Some("cmd.exe"),
            true,
            true,
        ),
        (&canonical, Some("cmd.exe"), true, true),
        (&canonical, None, true, true),
        (&canonical_msys, None, true, true),
        (&call, Some("cmd.exe"), true, true),
        (&call_msys, None, true, true),
        (
            "cmd /c cmd /c cmd /c cmd /c echo ok",
            Some("cmd.exe"),
            true,
            true,
        ),
        (
            "cmd /c cmd /c cmd /c cmd /c cmd /c echo ok",
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            "pwsh -c pwsh -c pwsh -c pwsh -c pwsh -c Write-Output ok",
            Some("pwsh"),
            false,
            false,
        ),
        (
            r#"for %i in ("<FILE>") do del %i"#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"for %i in ("<FILE>") do if exist %i del %i"#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"if exist "<FILE>" (echo keep) else del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r"if 1==2 (echo keep) else reg delete HKCU\Software\PrunletHookProbe /f",
            Some("cmd.exe"),
            false,
            false,
        ),
        ("for %i in (a) do echo del %i", Some("cmd.exe"), true, false),
        (
            "if 1==1 (echo keep) else echo del",
            Some("cmd.exe"),
            true,
            true,
        ),
        (
            r#"$x = Remove-Item -LiteralPath "<FILE>""#,
            Some("pwsh"),
            false,
            false,
        ),
        (
            r#"$x=Remove-Item -LiteralPath "<FILE>""#,
            Some("pwsh"),
            false,
            false,
        ),
        (
            r#"return Remove-Item -LiteralPath "<FILE>""#,
            Some("pwsh"),
            false,
            false,
        ),
        (
            r#". Remove-Item -LiteralPath "<FILE>""#,
            Some("pwsh"),
            false,
            false,
        ),
        (
            r#"pwsh -Command "$x = Remove-Item -LiteralPath <FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"$x = 'Remove-Item -LiteralPath "<FILE>"'"#,
            Some("pwsh"),
            true,
            true,
        ),
        (here, Some("pwsh"), true, false),
        (
            r#"$hits = Select-String -Pattern 'Remove-Item' -Path "<FILE>""#,
            Some("pwsh"),
            true,
            true,
        ),
        (
            r#"rg -n '$x = Remove-Item' "<FILE>""#,
            Some("pwsh"),
            true,
            true,
        ),
        (r". .\env.ps1", Some("pwsh"), true, true),
        // 語の途中の本文switch（cmd.exeはコマンドライン全体から/Cを探す）。
        (r#"cmd x/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd "x"/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd ,/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /d x/c del "<FILE>""#, Some("cmd.exe"), false, false),
        // cmd.exeは`;` `,` `=`を空白相当の区切りとして扱い、実行名も最初の`/ , ; =`で打ち切る。
        // `;`で割れた`cmd`wrapper、実行名直結の`/c`、実行名・本文先頭の`, =`はいずれも本文を実行する。
        (r#"cmd;/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd ;/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /d;/c del "<FILE>""#, Some("cmd.exe"), false, false),
        ("cmd\t;/c del \"<FILE>\"", Some("cmd.exe"), false, false),
        (r#"cmd,/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd=/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd.exe/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"C:/Windows/System32/cmd.exe/c del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"C:\Windows\System32\cmd.exe/c del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (r#"call cmd/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"cmd /c cmd;/c del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (r#"cmd /c=del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /c,del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#",del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"=del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /c ,del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd =/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"cmd /d/q=/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"cmd /e:on,/c del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (r#"cmd /c;del "<FILE>""#, Some("cmd.exe"), false, false),
        ("cmd\t/c del \"<FILE>\"", Some("cmd.exe"), false, false),
        (r#"cmd ';/c' del "<FILE>""#, Some("pwsh"), false, false),
        // 単純名の削除命令に直結した`/ , =`も、cmd.exeは実行名の終端として読む。
        (r#"rd/s/q "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"RD/S/Q "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"del/q "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"del,"<FILE>""#, Some("cmd.exe"), false, false),
        (r#"rd=/s "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"erase/f "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"rmdir/s "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"call del/q "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"if exist "<FILE>" del/q "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (r#"cmd /c rd/s/q "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r"reg,delete HKCU\Software\PrunletHookProbe /f",
            Some("cmd.exe"),
            false,
            false,
        ),
        // 経路形式（`:` `\`を含む・`.` `/`始まり）の実行名は`/`を経路区切りとして読み、
        // 最後の要素で判定する。`C:/tools/del/x`は外部プログラム`x`の実行とみなして通す。
        (r"C:/tools/del/x", Some("cmd.exe"), true, true),
        ("tools/del/x", Some("cmd.exe"), true, true),
        ("echo del/q x", Some("cmd.exe"), true, true),
        ("dir/b", Some("cmd.exe"), true, true),
        ("reg/?", Some("cmd.exe"), true, true),
        // 誤拒否してはいけない形。`=` `,` `;` `/`は実行名とcmdのswitch位置以外では通常の文字として扱う。
        (r#"cmd /k echo hi/there"#, Some("cmd.exe"), true, true),
        // 許可制（設計4節の許容誤拒否）: 入れ子のcmdの本文の引用外の`;`は、フック独自の文境界を本文が越えるため
        // 単純な形ではなくなり、CMD-R8aで拒否する（以前は通っていた）。`&&`か改行で書けば通る。
        ("cmd /c echo a;b", Some("cmd.exe"), false, false),
        ("echo ok;cmd /c echo hi", Some("cmd.exe"), true, true),
        ("set X=1", Some("cmd.exe"), true, true),
        ("if a==b echo x", Some("cmd.exe"), true, true),
        ("echo a;b", Some("cmd.exe"), true, true),
        ("echo a/b", Some("cmd.exe"), true, true),
        ("echo ,del x", Some("cmd.exe"), true, true),
        (r"dir C:/Windows /b", Some("cmd.exe"), true, true),
        (
            r"reg query HKCU\Software\PrunletHookProbe",
            Some("cmd.exe"),
            true,
            true,
        ),
        // 制御語（call・do・else）や`if`の条件に`, =`で直結した実行名も、cmd.exeは実行する。
        // `=`での打切りはshellがcmdと明示された場合だけ無条件に行い、shell不明（Bash）では
        // POSIX代入と区別できないため`=`の直後が`/`の場合に限る（`call=del`はBashでは通す）。
        (r#"call,del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"call=del "<FILE>""#, Some("cmd.exe"), false, true),
        (r#"call,cmd/c del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"call,"del" "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"if exist "<FILE>",del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r"if exist <FILE>,del/q,<FILE>",
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"if not exist "<FILE>.x",del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"for %i in ("<FILE>") do,del %i"#,
            Some("cmd.exe"),
            false,
            false,
        ),
        // Bashでは`do=del`をCMD候補では通すが、POSIX候補の`for`構文検査で拒否される。
        (
            r#"for %i in ("<FILE>") do=del %i"#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"if 1==2 (echo no) else,del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"if 1==2 (echo no) else=del "<FILE>""#,
            Some("cmd.exe"),
            false,
            true,
        ),
        // shell不明（Bash）でのPOSIX代入は削除命令とみなさない。
        ("rm=1; echo ok", None, true, true),
        ("ri=0", None, true, true),
        ("rd=foo", None, true, true),
        ("rp=$(realpath x)", None, true, true),
        ("cmd=1; echo ok", None, true, true),
        // 引用内の`,`や、削除命令以外への直結は通す。
        (r#"if exist "a,b.txt" echo ok"#, Some("cmd.exe"), true, true),
        ("if exist a,b echo ok", Some("cmd.exe"), true, true),
        ("type a.txt,b.txt", Some("cmd.exe"), true, true),
        ("call,echo ok", Some("cmd.exe"), true, true),
        ("for %i in (a;b) do echo %i", Some("cmd.exe"), true, false),
        ("set PATH=C:\\x;%PATH%", Some("cmd.exe"), true, true),
        // 制御語・callを外した後や接頭辞だけの語の後のリダイレクト、`for /f`のコマンド集合、
        // 本文が`"`で始まる`cmd /c "…" 引数`も実行名を隠さない。
        (r#"call >nul del "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"for %i in ("<FILE>") do >nul del %i"#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"if exist "<FILE>" (echo keep) else >nul del "<FILE>""#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (r#"@>nul del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"@ del "<FILE>""#, Some("cmd.exe"), false, false),
        (r#"call call del "<FILE>""#, Some("cmd.exe"), false, false),
        (
            r#"for /f %i in ('del "<FILE>"') do rem"#,
            Some("cmd.exe"),
            false,
            false,
        ),
        (r#"cmd /d /c "del <FILE>" x"#, Some("cmd.exe"), false, false),
        (r#"cmd //d //c "del <FILE>" x"#, None, false, false),
        ("@echo off", Some("cmd.exe"), true, true),
        // 許可制（設計4節の許容誤拒否）: `for /f`のコマンド集合（`'…'`・`` `…` ``）は、子のcmd.exeが読み直す文字列を
        // 本文ごと読まずにCMD-R9で拒否する（以前は無害な本文を通していた）。ファイル・引用の集合は通る。
        (
            "for /f %i in ('dir /b') do echo %i",
            Some("cmd.exe"),
            false,
            false,
        ),
        (
            r#"cmd /d /c "C:\Program Files\Tool\tool.exe" --flag value"#,
            Some("cmd.exe"),
            true,
            true,
        ),
    ];
    // 最初の不一致で止めず、全ケースの不一致を集めて報告する（期待値の見直しを1回で済ませるため）。
    let mut mismatches = Vec::new();
    for (command, shell, pass, bash_pass) in cases {
        let command = command.replace("<FILE>", file);
        let actual = reason(&command, "exec_command", shell);
        if actual.is_none() != pass {
            let rule = actual.as_deref().and_then(|r| r.split("(CMD-").nth(1)).unwrap_or("");
            mismatches.push(format!("exec_command {shell:?}: {command} (CMD-{rule:.4}): {}", actual.is_some()));
        }
        if cfg!(windows) {
            let actual = reason(&command, "Bash", None);
            if actual.is_none() != bash_pass {
                mismatches.push(format!("Bash: {command}: denied={}", actual.is_some()));
            }
        }
    }
    assert!(mismatches.is_empty(), "不一致 {}件:\n{}", mismatches.len(), mismatches.join("\n"));
}

// docs/agents/hook-cmd-rules.mdの「例」の節のうち、他のテストに同じ文字列が無いものを規則IDと対にして固定する。
// 文書の例とテストの文字列が離れないようにするための表で、doccheckが例の一致を確かめる。
// `CMD-R7`は`R7a`・`R7b`の総称で、引用符を作れる置換と`%CMDCMDLINE`の拒否（通過は`%X:~0,1%`・`%X:a=b%`）を指す。
#[test]
fn documented_cmd_rule_examples_keep_their_rule_ids() {
    // (文字列, 規則ID, shell（"bash"はBashツール）, 拒否か)
    let cases: &[(&str, &str, &str, bool)] = &[
        (r"%COMSPEC:\=\% /c del x", "CMD-R3", "cmd.exe", true),
        (r#""%COMSPEC% " /c del x"#, "CMD-R3", "cmd.exe", true),
        (r"call %^COMSPEC% /c del x", "CMD-R9", "cmd.exe", true),
        (r#"start "" "https://x/?a=1&b=2""#, "CMD-R6", "bash", true),
        ("echo %X:~0,1%", "CMD-R7a", "cmd.exe", false),
        ("echo %X:a=b%", "CMD-R7a", "cmd.exe", false),
        (r#"echo %CMDCMDLINE:~-7,6% "&del y""#, "CMD-R7b", "cmd.exe", true),
        (r#"cmd /c "echo a & del x""#, "CMD-R8a", "cmd.exe", true),
        (r#"cmd //c "cd /d C:\x && dir""#, "CMD-R8a", "cmd.exe", true),
        (r#"cmd /c "dir | findstr a""#, "CMD-R8a", "cmd.exe", true),
        (r#"cmd /c "set PATH=C:\a;C:\b""#, "CMD-R8a", "cmd.exe", true),
        ("cmd /c dir $HOME", "CMD-R8b", "pwsh", true),
        (r#"cmd //c /usr "a b&del y&rem""#, "CMD-R8a", "bash", true),
        ("cmd /c echo $HOME", "CMD-R8b", "bash", true),
        ("call ^^^del x", "CMD-R9", "cmd.exe", true),
        ("if 1==1=del x", "CMD-R9", "cmd.exe", true),
        ("echo for & echo /f it's", "CMD-R9", "cmd.exe", true),
        ("Start-Process 'cmd.exe\\.' '/c del x'", "CMD-R11", "pwsh", true),
        ("Start-Process -FilePath:(Get-Command cmd) -ArgumentList '/c del x'", "CMD-R11", "pwsh", true),
        ("for /f %i in (;'echo A^&del y') do @echo %i", "CMD-R9", "cmd.exe", true),
        (r#"for /f "tokens=*" %i in ('git rev-parse HEAD') do @echo %i"#, "CMD-R9", "cmd.exe", true),
        ("echo ver | cmd", "CMD-R10", "cmd.exe", true),
        ("start cmd", "CMD-R10", "cmd.exe", true),
        (r#"./b.bat "50%""#, "CMD-R11", "bash", true),
        ("./b.bat a b", "CMD-R11", "bash", false),
        ("Start-Process notepad.exe", "CMD-R11", "pwsh", false),
    ];
    for &(command, rule, shell, deny) in cases {
        // bash・pwsh経由のCMD規則は、cmd.exeが読み直すWindowsだけに当てる。
        if shell != "cmd.exe" && !cfg!(windows) {
            continue;
        }
        let actual = if shell == "bash" {
            reason(command, "Bash", None)
        } else {
            reason(command, "exec_command", Some(shell))
        };
        assert_eq!(actual.is_some(), deny, "{rule} {shell}: {command}: {actual:?}");
        // R3は動的な実行名の文言で拒否し、規則IDは出さない。ほかの拒否は規則IDを含む。
        if deny && rule != "CMD-R3" {
            assert!(actual.unwrap().contains(rule), "{rule} {shell}: {command}");
        }
    }
}
