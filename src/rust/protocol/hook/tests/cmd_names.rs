use super::*;

// CMD-R0: cmd.exeは入力のCRをすべて取り除いてから読む。
#[test]
fn cmd_r0_carriage_returns_are_removed_before_reading() {
    for command in [
        "de\rl C:\\fixture\\file.txt",
        "d\re\rl x",
        "echo a & er\rase x",
        "r\rd /s /q x",
        "rmd\rir x",
        "del\r x",
        // CRを挟んだ`^`の退避と行継続。
        "d^\rel x",
        "del^\r\n x",
        // 引用の中のCRも取り除かれる。
        "\"de\rl\" x",
        "cmd /c \"de\rl x\"",
    ] {
        assert!(denied(command, "cmd.exe"), "cmd: {command:?}");
    }
    // 単独のCRが語を区切る形ではなくなる。末尾・文の間のCRは害にならない。
    for command in ["echo a\r", "echo a\r\necho b", "echo \r\r x"] {
        assert!(!denied(command, "cmd.exe"), "cmd: {command:?}");
    }
}

// CMD-R1: `^`の直後が空白・タブなら語を切る（`del^ x`は`del x`）。それ以外の`^X`は従来どおり。
#[test]
fn cmd_r1_escaped_whitespace_splits_the_word() {
    for command in [
        "del^ C:/x/y",
        "rd^ /s^ /q x",
        "erase^ x",
        "rmdir^\tx",
        "DEL^ x",
        "@del^ x",
        "echo a & del^ x",
        "call del^ x",
        "if 1==1 del^ x",
        "cmd /c \"del^ x\"",
        "cmd //d //c \"del^ C:/x/y\"",
    ] {
        assert!(denied(command, "cmd.exe"), "cmd: {command}");
    }
    // `^`の退避は従来どおり（`d^el`は`del`）。語を切らない`^`は拒否の根拠にしない。
    assert!(denied("d^el x", "cmd.exe"));
    for command in [
        "git show HEAD^",
        "git log HEAD^..main",
        "grep \"^foo\" a.txt",
        "echo a^&del y",
        "echo a^ b",
        "echo 100%",
    ] {
        assert!(!denied(command, "cmd.exe"), "cmd: {command}");
    }
}

// CMD-R2: 先頭の英字列が内部コマンドで、直後が区切り集合なら、その内部コマンドとして判定する。
#[test]
fn cmd_r2_internal_command_delimiters() {
    for name in ["del", "erase", "rd", "rmdir", "DEL", "Rd", "ErAsE", "RmDir"] {
        for delimiter in [
            " ", "\t", "/", ",", ";", "=/", ".", ":", "\\", "+", "[", "]", "(",
        ] {
            for command in [
                format!("{name}{delimiter}x"),
                format!("@{name}{delimiter}x"),
                format!("echo a & {name}{delimiter}x"),
                format!("cmd /c \"{name}{delimiter}x\""),
            ] {
                assert!(denied(&command, "cmd.exe"), "cmd: {command}");
            }
        }
        // D外の文字では切らない（別の名前の語）。
        for suffix in ["-x", "_x", "x", "1", "$", "!", "~", "@", "#", "%"] {
            let command = format!("{name}{suffix} y");
            assert!(!denied(&command, "cmd.exe"), "cmd: {command}");
        }
    }
    // exec_nameの結果は切った名前と直結した残りになる。
    for (text, name, glued) in [
        ("del.x", "del", ".x"),
        ("RD[", "rd", "["),
        ("rmdir\\x", "rmdir", "\\x"),
        ("call:label", "call", ":label"),
        ("@erase+x", "erase", "+x"),
    ] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert_eq!(found.name, name, "{text}");
        assert_eq!(found.glued, Some(glued), "{text}");
    }
    // shell不明の`=`はPOSIXの代入として扱い、`=`の直後が`/`のときだけ打ち切る（既存の規則を維持）。
    assert_eq!(exec_name_in("rd=1", Some(Mode::Cmd), false).glued, None);
    assert_eq!(
        exec_name_in("rd=/s", Some(Mode::Cmd), false).name,
        "rd".to_owned()
    );
    // if・forには適用しない。
    for text in ["if/i", "for/l", "echo.", "cmd.exe", "delete.x", "rdx:y"] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert!(
            !non_posix_delete_name(&found.name) && found.name != "call",
            "{text}"
        );
    }
}

// CMD-R1: U+180Eは語の区切り（`del<U+180E>x`は`del x`）。CMD規則だけで、他のshellでは空白にしない。
#[test]
fn cmd_r1_mongolian_vowel_separator_splits_the_word() {
    for command in [
        "del\u{180E}x",
        "rd\u{180E}/s\u{180E}x",
        "echo a & erase\u{180E}x",
        "del^\u{180E}x",
        "cmd /c \"del\u{180E}x\"",
    ] {
        assert!(denied(command, "cmd.exe"), "cmd: {command:?}");
    }
    assert!(!denied("echo a\u{180E}b", "cmd.exe"));
}

// CMD-R2: `if`・`for`は直結した`, ; =`で名前を切る。`/`・`.`では切らない。
#[test]
fn cmd_r2_control_words_are_cut_at_glued_delimiters() {
    for (text, name, glued) in [
        ("if,1==1", "if", ",1==1"),
        ("if;1==1", "if", ";1==1"),
        ("if=1==1", "if", "=1==1"),
        ("for;/f", "for", ";/f"),
        ("for,/f", "for", ",/f"),
        ("FOR=/f", "for", "=/f"),
        ("@if,x", "if", ",x"),
    ] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert_eq!(found.name, name, "{text}");
        assert_eq!(found.glued, Some(glued), "{text}");
    }
    for text in ["if/i", "for/l", "if.", "for.", "iff,x", "format,x"] {
        let found = exec_name(text, Some(Mode::Cmd));
        assert!(!matches!(found.name.as_str(), "if" | "for"), "{text}");
        assert_eq!(found.glued, None, "{text}");
    }
}

// CMD-R3: 語全体の`%名前:`の修飾（置換・部分文字列）を判定する。
#[test]
fn cmd_r3_percent_qualification_is_detected() {
    for text in ["%COMSPEC:\\=\\%", "%OS:~0,1%", "x%a_1:b=c%y", "\"%COMSPEC:a=b%\""] {
        assert!(cmd_percent_qualified(text), "{text}");
    }
    for text in ["", "%", "%%", "50%:", "%:x", "%COMSPEC%", "a:b", "100%"] {
        assert!(!cmd_percent_qualified(text), "{text}");
    }
}

// CMD-R2: start・callは区切り集合でも内部コマンドとして扱う。正規のCLI呼出しは通す。
#[test]
fn cmd_r2_start_and_call_delimiters_keep_canonical_calls_working() {
    for command in [
        "call.bat",
        "call.bat x",
        "call:label",
        "call C:/x/y.cmd",
        "call.exe x",
    ] {
        assert!(!denied(command, "cmd.exe"), "cmd: {command}");
    }
    for command in CANONICAL_CLI {
        assert!(!denied(command, "cmd.exe"), "cmd: {command}");
    }
    // `start.exe`・`start:`・`start\`も内部のstartとして許可リストへ回り、区切りの直結は拒否される。
    for command in [
        "start.exe del x",
        "start: del x",
        "start\\ del x",
        "start+ del x",
    ] {
        assert!(denied(command, "cmd.exe"), "cmd: {command}");
    }
    assert!(!denied("start /b notepad C:\\x\\a.txt", "cmd.exe"));
}

// 規則はshell未指定（Bash）でも、無害なコマンドを新しく拒否しない。
#[test]
fn cmd_names_rules_keep_ordinary_commands_allowed() {
    for command in [
        "git show HEAD^",
        "git log HEAD^..main",
        "grep '^foo' a.txt",
        "sed 's/^x//' a.txt",
        "echo 100%",
        "date +%Y",
        "printf '%s' a",
        "ls ./a.txt",
        "cd C:/x",
        "x=abc; echo ${x^^}",
        "echo $((a^b))",
        "fg %1",
        "for f in *; do date +%Y; done",
        "echo a^&b",
        "dir C:\\x /b",
    ] {
        assert_eq!(reason(command, "Bash", None), None, "Bash: {command}");
        assert!(!denied(command, "pwsh"), "pwsh: {command}");
    }
    for command in ["ls | % Name", "ls | %{ $_.Name }"] {
        assert!(!denied(command, "pwsh"), "pwsh: {command}");
    }
}
