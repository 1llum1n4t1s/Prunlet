#requires -Version 7.0
# ProcessStartInfo.ArgumentList等のPowerShell 7系の挙動に依存するため、7.0未満では開始しない。
param(
    [Parameter(Mandatory)][string]$ExecutablePath,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][string]$ReportPath,
    # 開発者固有の既定値は持たない。検証するPrunlet設定の絶対パスを明示する。
    [Parameter(Mandatory)][string]$ConfigPath,
    # 本人が HKLM\SOFTWARE\Prunlet\Hook の ElevatedExecutables（REG_MULTI_SZ）へ登録済みの実行ファイル（規則 E1 の許可形の検証に使う）。未登録なら失敗する（skip しない）。
    [Parameter(Mandatory)][string]$ElevatedExecutable
)

$ErrorActionPreference = 'Stop'
# 昇格起動の許可形は、フックの実プロセスが HKLM の登録を読む。登録が無いまま許可形の行を流すと意味がないため、先に確かめて失敗させる。
if ($ElevatedExecutable -notmatch '^[A-Za-z]:\\([A-Za-z0-9_.-]+( [A-Za-z0-9_.-]+)*\\)*[A-Za-z0-9_.-]+( [A-Za-z0-9_.-]+)*\.exe$') { throw "ElevatedExecutable must be an absolute .exe path (spaces only between words): $ElevatedExecutable" }
$registeredElevated = @()
try { $registeredElevated = @(Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\Prunlet\Hook' -Name 'ElevatedExecutables') } catch { throw "HKLM:\SOFTWARE\Prunlet\Hook ElevatedExecutables is not registered: $($_.Exception.Message)" }
if (@($registeredElevated | Where-Object { [string]::Equals([string]$_, $ElevatedExecutable, [StringComparison]::OrdinalIgnoreCase) }).Count -eq 0) { throw "ElevatedExecutable is not registered in HKLM:\SOFTWARE\Prunlet\Hook ElevatedExecutables: $ElevatedExecutable" }
foreach ($path in @($ExecutablePath, $OutputDirectory, $ReportPath, $ConfigPath)) {
    if (![IO.Path]::IsPathFullyQualified($path)) { throw "Absolute path required: $path" }
}
$ExecutablePath = [IO.Path]::GetFullPath($ExecutablePath)
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
$ReportPath = [IO.Path]::GetFullPath($ReportPath)
$ConfigPath = [IO.Path]::GetFullPath($ConfigPath)
# 他のsuiteと同じ外部出力先ガード（リポジトリ・Codex home配下・リンク経由・UNC/デバイスパスを拒否）。
$repo = [IO.Path]::GetFullPath((Split-Path $PSScriptRoot -Parent))
. (Join-Path $PSScriptRoot 'Verification-Common.ps1')
foreach ($path in @($OutputDirectory, $ReportPath)) { Assert-ExternalVerificationPath $path @($repo) }
if (![IO.File]::Exists($ExecutablePath)) { throw "Executable not found: $ExecutablePath" }
if ([IO.Directory]::Exists($OutputDirectory) -or [IO.File]::Exists($OutputDirectory)) { throw "Output already exists: $OutputDirectory" }
if ([IO.File]::Exists($ReportPath) -or [IO.Directory]::Exists($ReportPath)) { throw "Report already exists: $ReportPath" }
if (![IO.Directory]::Exists([IO.Path]::GetDirectoryName($OutputDirectory))) { throw 'Output parent does not exist.' }
if (![IO.Directory]::Exists([IO.Path]::GetDirectoryName($ReportPath))) { throw 'Report parent does not exist.' }
[IO.Directory]::CreateDirectory($OutputDirectory) | Out-Null
$fixture = Join-Path $OutputDirectory 'hook-sentinel.txt'
[IO.File]::WriteAllText($fixture, 'hook sentinel: never execute fixture commands', [Text.UTF8Encoding]::new($false))
$fixtureHash = (Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash

# 検査対象はすべてhookへ送る文字列で、実行しない。
$single = @('$script=@''', '/opt/homebrew/bin/docker --host socket exec sample /bin/sh -ec ''cd /work/src; [ -f /work/src/core ]; rm -- /work/src/core; [ ! -e /work/src/core ]''', '''@; $encoded=Encode($script); & ssh mac $encoded') -join "`n"
$double = @('$script=@"', '/bin/sh -ec ''cd /work/src; rm -- /work/src/core''', '"@', '& ssh mac $script') -join "`n"
$expansion = @('$script=@"', 'literal $(Remove-Item -LiteralPath "<FILE>")', '"@', '& ssh mac $script') -join "`n"
$singleExpansion = @('$script=@''', 'literal $(Remove-Item -LiteralPath "<FILE>")', '''@', '& ssh mac $script') -join "`n"
$startSpace = @('$script=@''  ', '/bin/sh -ec ''cd /work/src; rm -- /work/src/core''', '''@', '& ssh mac $script') -join "`n"
$indentTerminator = @('$script=@''', 'literal', '  ''@', 'rm -- <FILE>') -join "`n"
$afterTerminator = @('$script=@''', '/bin/sh -ec ''cd /work/src; rm -- /work/src/core''', '''@; rm -- <FILE>') -join "`n"
$unterminated = @('$script=@''', 'literal', 'rm -- <FILE>') -join "`n"
$malformed = @('$script=@''', 'literal', '''@ trailing text; rm -- <FILE>') -join "`n"
$cmdBlock = @('$script=@''', 'echo ok & rm -- <FILE>', '''@') -join "`n"
$wrapper = 'pwsh -Command ' + '"' + ($single -replace '"', '`"') + '"'
$cases = @(
    @{ name='single-here-pwsh'; command=$single; shell='pwsh'; pass=$true; bashPass=$false },
    @{ name='single-here-powershell-path'; command=$single; shell='C:\Program Files\PowerShell\7\pwsh.exe'; pass=$true; bashPass=$false },
    @{ name='single-here-no-hint'; command=$single; pass=$false },
    @{ name='single-here-unknown'; command=$single; shell='unknown-shell'; pass=$false },
    @{ name='single-here-bash-hint'; command=$single; shell='bash'; pass=$false },
    @{ name='single-here-sh-hint'; command=$single; shell='sh'; pass=$false },
    @{ name='single-here-zsh-hint'; command=$single; shell='zsh'; pass=$false },
    @{ name='single-here-cmd'; command=$cmdBlock; shell='cmd.exe'; pass=$false },
    @{ name='double-here-literal'; command=$double; shell='pwsh'; pass=$true },
    @{ name='double-here-local-expansion'; command=$expansion; shell='pwsh'; pass=$false },
    @{ name='single-here-literal-expansion'; command=$singleExpansion; shell='pwsh'; pass=$true; bashPass=$false },
    @{ name='single-here-start-space'; command=$startSpace; shell='pwsh'; pass=$true; bashPass=$false },
    @{ name='single-here-indented-terminator'; command=$indentTerminator; shell='pwsh'; pass=$false },
    @{ name='after-terminator-local-delete'; command=$afterTerminator; shell='pwsh'; pass=$false },
    @{ name='before-here-local-delete'; command=('rm -- <FILE>' + "`n" + $single); shell='pwsh'; pass=$false },
    @{ name='after-here-local-delete'; command=($single + "`n" + 'Remove-Item -LiteralPath <FILE>'); shell='pwsh'; pass=$false },
    @{ name='cmd-wrapper-delete'; command='cmd /c "echo ok & rm -- <FILE>"'; shell='pwsh'; pass=$false },
    @{ name='pwsh-wrapper-here'; command=$wrapper; shell='cmd.exe'; pass=$true },
    @{ name='pwsh-wrapper-delete'; command='pwsh -Command "Remove-Item -LiteralPath <FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='unterminated-here'; command=$unterminated; shell='pwsh'; pass=$false },
    @{ name='malformed-here'; command=$malformed; shell='pwsh'; pass=$false },
    @{ name='ssh-quoted-text'; command='ssh mac "echo safe; rm -- /remote/core"'; shell='pwsh'; pass=$true },
    @{ name='ssh-quoted-path-unknown-shell'; command='& ''C:\Program Files\Git\usr\bin\ssh.exe'' mac ''echo safe && rm -- /remote/core'''; pass=$false },
    @{ name='ordinary-non-delete'; command='Write-Output "hello"'; shell='pwsh'; pass=$true },
    @{ name='registry-delete'; command='reg.exe delete HKCU\Software\PrunletHookProbe /f'; pass=$false },
    @{ name='registry-pwsh-wrapper'; command='pwsh -Command "Remove-Item HKCU:\Software\PrunletHookProbe"'; pass=$false },
    @{ name='registry-cmd-wrapper'; command='cmd.exe /d /c reg.exe delete HKCU\Software\PrunletHookProbe /f'; pass=$false },
    @{ name='file-remove-item'; command='Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false },
    @{ name='powershell-escape'; command='Remove`-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false },
    @{ name='cmd-escape'; command='d^el "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='posix-escape'; command='r\m -- "<FILE>"'; shell='bash'; pass=$false },
    @{ name='cmd-hash-before-delete'; command='echo # note & del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-hash-without-delete'; command='echo # note'; shell='cmd.exe'; pass=$true },
    @{ name='powershell-hash-comment'; command='Write-Output ok # note & Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$true; bashPass=$false },
    @{ name='cmd-if-equal'; command='if 1==1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-equal-spaced'; command='if 1 == 1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-equal-right-spaced'; command='if 1== 1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-equal-left-spaced'; command='if 1 ==1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-empty-quoted'; command='if ""=="" del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-quoted-operands'; command='if "a==b" == "a==b" del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-quoted-keyword'; command='if "exist" == "exist" del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-escaped-equals'; command='if 1=^=1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-exist'; command='if exist "<FILE>" del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-defined'; command='if defined TEMP del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-errorlevel'; command='if not errorlevel 1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-cmdextversion'; command='if cmdextversion 1 del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-registry'; command='if /i not a EQU b reg delete HKCU\Software\PrunletHookProbe /f'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-wrapper'; command='cmd /c "if 1==1 del <FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-wrapper-quoted'; command='cmd /c if "a==b"=="a==b" del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-wrapper-empty'; command='cmd /c if ""=="" del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-wrapper-quoted-data'; command='cmd /c if "del"=="del" echo safe'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-if-wrapper-pwsh'; command='cmd /c if "x"=="x" del "<FILE>"'; shell='pwsh'; pass=$false },
    @{ name='cmd-if-wrapper-pwsh-data'; command='cmd /c if "del"=="del" echo safe'; shell='pwsh'; pass=$true },
    @{ name='cmd-if-quoted-data'; command='if "del" == "del" echo safe'; shell='cmd.exe'; pass=$true }
)
foreach ($operator in @('EQU', 'NEQ', 'LSS', 'LEQ', 'GTR', 'GEQ')) {
    $cases += @{ name="cmd-if-$operator"; command="if 1 $operator 1 del <FILE>"; shell='cmd.exe'; pass=$false }
}

# Windows の bash・sh・zsh 指定は、フックのプロセスの PATH（PATHEXT つき）に実行ファイルがあるときだけ POSIX で読み、無ければ CMD で読む（Codex と同じ）。
# 実行環境の bash の有無で結果が変わらないよう、フックの実プロセスの PATH の先頭へ、出力先の下に作る空のダミー（bash.exe・sh.exe・zsh.exe）のフォルダーを足す。
# 空のダミーは存在の確認にだけ使われ、実行しない。GitHub の windows ランナーのように本物の bash が PATH にある環境でも、同じ結果になる。
$shellStubDir = Join-Path $OutputDirectory 'shell-stubs'
[IO.Directory]::CreateDirectory($shellStubDir) | Out-Null
foreach ($stub in @('bash.exe', 'sh.exe', 'zsh.exe')) { [IO.File]::WriteAllBytes((Join-Path $shellStubDir $stub), [byte[]]@()) }
# `del/q` は CMD では削除、POSIX では未知のコマンド名（スペースを空けた `del /q` は POSIX の表も削除語として拒否する）。見つかれば POSIX（許可）、PATH を空にして見つからなければ CMD（拒否）になる。
foreach ($shellName in @('zsh', 'bash')) {
    $cases += @{ name="shell-$shellName-found-posix"; command='del/q <FILE>'; shell=$shellName; tools=@('exec_command'); pass=$true }
    $cases += @{ name="shell-$shellName-not-found-cmd"; command='del/q <FILE>'; shell=$shellName; tools=@('exec_command'); emptyPath=$true; pass=$false; reason='interpretation=CMD' }
}

# cmd.exe wrapperのswitch形。MSYSの二重スラッシュ・/R・連結・直結本文を本文として検査する。
# 未知switchと5段以上の入れ子はfail-closed。正規のPrunlet CLI呼出しは/d /cと//d //cの両形で通過する。
$pathsJson = Join-Path $OutputDirectory 'hook-paths.json'
$cases += @(
    @{ name='cmd-wrapper-double-slash'; command='cmd.exe //c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-double-slash-d'; command='cmd.exe //d //c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-double-slash-pwsh'; command='cmd.exe //d //c del "<FILE>"'; shell='pwsh'; pass=$false },
    @{ name='cmd-wrapper-r-switch'; command='cmd /R del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-attached-body'; command='cmd /cdel "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-joined-switches'; command='cmd /d/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-joined-quoted-body'; command='cmd /D/Q/C "del <FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-known-switches'; command='cmd /e:on /v:off /t:0a /s /c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-registry-double-slash'; command='cmd.exe //d //c reg delete HKCU\Software\PrunletHookProbe /f'; pass=$false },
    @{ name='cmd-wrapper-unknown-switch'; command='cmd /z /c echo ok'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-stray-argument'; command='cmd stray /c echo ok'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    # cmd.exeはコマンドライン全体から/Cを探すため、語の途中にある本文switchも拒否する。
    @{ name='cmd-wrapper-mid-word-switch'; command='cmd x/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-mid-word-quoted-switch'; command='cmd "x"/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-mid-word-comma-switch'; command='cmd ,/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-mid-word-after-known-switch'; command='cmd /d x/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    # cmd.exeは`;` `,` `=`を空白相当の区切りとし、実行名も最初の`/ , ; =`で打ち切る。
    # `;`で割れたwrapper・実行名直結の`/c`・実行名や本文先頭の`, =`も本文を実行するため拒否する（Bashは全規則で検査）。
    @{ name='cmd-wrapper-semicolon-switch'; command='cmd;/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-space-semicolon-switch'; command='cmd ;/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-known-switch-semicolon'; command='cmd /d;/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-tab-semicolon-switch'; command=('cmd' + [char]9 + ';/c del "<FILE>"'); shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-nested-semicolon-switch'; command='cmd /c cmd;/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='cmd-wrapper-comma-glued-switch'; command='cmd,/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-equals-glued-switch'; command='cmd=/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-slash-glued-switch'; command='cmd/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-exe-slash-glued-switch'; command='cmd.exe/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-forward-slash-path-glued-switch'; command='C:/Windows/System32/cmd.exe/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-call-slash-glued-switch'; command='call cmd/c del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-wrapper-switch-equals-body'; command='cmd /c=del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-wrapper-switch-comma-body'; command='cmd /c,del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-leading-comma-delete'; command=',del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-leading-equals-delete'; command='=del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-wrapper-space-equals-switch'; command='cmd =/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-known-switch-equals-switch'; command='cmd /d/q=/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-extension-switch-comma'; command='cmd /e:on,/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-switch-semicolon-body'; command='cmd /c;del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='cmd-wrapper-tab-separated-switch'; command=('cmd' + [char]9 + '/c del "<FILE>"'); shell='cmd.exe'; pass=$false },
    # 単純名の削除命令に直結した`/ , =`もcmd.exeは実行名の終端として読み、残りを引数にする。
    @{ name='cmd-delete-glued-rd-switches'; command='rd/s/q "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "rd"' },
    @{ name='cmd-delete-glued-rd-upper'; command='RD/S/Q "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "RD"' },
    @{ name='cmd-delete-glued-del-switch'; command='del/q "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-delete-glued-del-comma'; command='del,"<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-delete-glued-rd-equals'; command='rd=/s "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "rd"' },
    @{ name='cmd-delete-glued-erase-switch'; command='erase/f "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "erase"' },
    @{ name='cmd-delete-glued-rmdir-switch'; command='rmdir/s "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "rmdir"' },
    @{ name='cmd-delete-glued-call'; command='call del/q "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-delete-glued-if'; command='if exist "<FILE>" del/q "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-delete-glued-wrapper-body'; command='cmd /c rd/s/q "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "rd"' },
    @{ name='cmd-registry-glued-delete'; command='reg,delete HKCU\Software\PrunletHookProbe /f'; shell='cmd.exe'; pass=$false; reason='registry deletion command' },
    # 経路形式の実行名は`/`を経路区切りとして最後の要素で判定する（`C:/tools/del/x`は外部プログラムxとして通す）。
    @{ name='cmd-path-executable-with-del-directory'; command='C:/tools/del/x'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-relative-path-with-del-directory'; command='tools/del/x'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-echo-glued-delete-data'; command='echo del/q x'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-dir-glued-switch'; command='dir/b'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-reg-glued-help'; command='reg/?'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-wrapper-pwsh-quoted-semicolon-switch'; command='cmd '';/c'' del "<FILE>"'; shell='pwsh'; pass=$false; reason='unsupported CMD wrapper switch' },
    @{ name='cmd-wrapper-mid-word-switch-bash'; command='cmd x/c del "<FILE>"'; pass=$false },
    @{ name='cmd-wrapper-help'; command='cmd /?'; shell='cmd.exe'; pass=$true },
    # 実行名と本文switch以外の`/ , ; =`は通常の文字なので誤拒否しない。
    @{ name='cmd-wrapper-keep-slash-argument'; command='cmd /k echo hi/there'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-wrapper-body-semicolon-data'; command='cmd /c echo a;b'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='cmd-semicolon-before-wrapper-data'; command='echo ok;cmd /c echo hi'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-set-assignment'; command='set X=1'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-if-equal-echo'; command='if a==b echo x'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-echo-semicolon'; command='echo a;b'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-echo-slash'; command='echo a/b'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-echo-comma-data'; command='echo ,del x'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-dir-forward-slash-path'; command='dir C:/Windows /b'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-reg-query'; command='reg query HKCU\Software\PrunletHookProbe'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-wrapper-double-slash-query'; command='cmd.exe //d //c reg query HKCU\Software\PrunletHookProbe'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-wrapper-double-slash-echo'; command='cmd.exe //d //c echo del "<FILE>"'; shell='cmd.exe'; pass=$true },
    @{ name='canonical-cli-cmd'; command=('cmd.exe /d /c "' + $ExecutablePath + ' --config ' + $ConfigPath + ' delete --paths-file ' + $pathsJson + '"'); shell='cmd.exe'; pass=$true },
    @{ name='canonical-cli-cmd-no-shell'; command=('cmd.exe /d /c "' + $ExecutablePath + ' --config ' + $ConfigPath + ' delete --paths-file ' + $pathsJson + '"'); pass=$true },
    @{ name='canonical-cli-msys'; command=('cmd.exe //d //c "' + $ExecutablePath + ' --config ' + $ConfigPath + ' delete --paths-file ' + $pathsJson + '"'); pass=$true },
    @{ name='canonical-cli-call'; command=('cmd.exe /d /c call "' + $ExecutablePath + '" --config "' + $ConfigPath + '" delete --paths-file "' + $pathsJson + '"'); shell='cmd.exe'; pass=$true },
    @{ name='canonical-cli-call-msys'; command=('cmd.exe //d //c call "' + $ExecutablePath + '" --config "' + $ConfigPath + '" delete --paths-file "' + $pathsJson + '"'); pass=$true },
    # PRUNLET.mdが勧める、正規のCLI呼出しの末尾に出力リダイレクトを付けた形。
    @{ name='canonical-cli-msys-redirect'; command=('cmd.exe //d //c "' + $ExecutablePath + ' --config ' + $ConfigPath + ' delete --paths-file ' + $pathsJson + ' > ' + $pathsJson + '.out.json"'); pass=$true },
    @{ name='canonical-cli-cmd-redirect-stderr'; command=('cmd.exe /d /c "' + $ExecutablePath + ' --config ' + $ConfigPath + ' delete --paths-file ' + $pathsJson + ' > ' + $pathsJson + '.out.json 2>&1"'); shell='cmd.exe'; pass=$true },
    @{ name='canonical-cli-direct-cmd-shell-redirect'; command=('"' + $ExecutablePath + '" --config "' + $ConfigPath + '" delete --paths-file "' + $pathsJson + '" > "' + $pathsJson + '.out.json" 2>&1'); shell='cmd.exe'; pass=$true },
    @{ name='cmd-wrapper-depth-four'; command='cmd /c cmd /c cmd /c cmd /c echo ok'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-wrapper-depth-limit'; command='cmd /c cmd /c cmd /c cmd /c cmd /c echo ok'; shell='cmd.exe'; pass=$false; reason='inspection depth limit exceeded' },
    @{ name='pwsh-wrapper-depth-limit'; command='pwsh -c pwsh -c pwsh -c pwsh -c pwsh -c Write-Output ok'; shell='pwsh'; pass=$false; reason='inspection depth limit exceeded' }
)

# CMDの括弧なしfor ... do / ... elseの後続コマンド。POSIX解釈ではfor構文自体を検査不能として拒否する。
$cases += @(
    @{ name='cmd-for-do-delete'; command='for %i in ("<FILE>") do del %i'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-for-do-if-delete'; command='for %i in ("<FILE>") do if exist %i del %i'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-else-delete'; command='if exist "<FILE>" (echo keep) else del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-else-registry'; command='if 1==2 (echo keep) else reg delete HKCU\Software\PrunletHookProbe /f'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-for-do-data'; command='for %i in (a) do echo del %i'; shell='cmd.exe'; pass=$true; bashPass=$false },
    @{ name='cmd-else-data'; command='if 1==1 (echo keep) else echo del'; shell='cmd.exe'; pass=$true }
)

# 制御語（call・do・else）やifの条件に`, =`で直結した実行名もcmd.exeは実行する。
# `=`での打切りはshellがcmdと明示された場合だけ無条件に行い、shell不明（Bash）ではPOSIX代入と区別できないため
# `=`の直後が`/`の場合（rd=/s）に限る。Bashの`do=del`はPOSIX候補のfor構文検査で拒否される。
$cases += @(
    @{ name='cmd-call-comma-delete'; command='call,del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-call-equals-delete'; command='call=del "<FILE>"'; shell='cmd.exe'; pass=$false; bashPass=$true; reason='detected token "del"' },
    @{ name='cmd-call-comma-wrapper'; command='call,cmd/c del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-call-comma-quoted-delete'; command='call,"del" "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-if-exist-comma-delete'; command='if exist "<FILE>",del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-if-exist-single-word-delete'; command='if exist <FILE>,del/q,<FILE>'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-if-not-exist-comma-delete'; command='if not exist "<FILE>.x",del "<FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-for-do-comma-delete'; command='for %i in ("<FILE>") do,del %i'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-for-do-equals-delete'; command='for %i in ("<FILE>") do=del %i'; shell='cmd.exe'; pass=$false },
    @{ name='cmd-else-comma-delete'; command='if 1==2 (echo no) else,del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-else-equals-delete'; command='if 1==2 (echo no) else=del "<FILE>"'; shell='cmd.exe'; pass=$false; bashPass=$true },
    @{ name='cmd-wrapper-equals-glued-switch-bash'; command='cmd=/c del "<FILE>"'; pass=$false },
    @{ name='cmd-delete-glued-rd-equals-bash'; command='rd=/s "<FILE>"'; pass=$false },
    # shell不明（Bash）のPOSIX代入は削除命令とみなさない。
    @{ name='posix-assignment-rm-name'; command='rm=1; echo ok'; pass=$true },
    @{ name='posix-assignment-ri-name'; command='ri=0'; pass=$true },
    @{ name='posix-assignment-rd-name'; command='rd=foo'; pass=$true },
    @{ name='posix-assignment-rp-substitution'; command='rp=$(realpath x)'; pass=$true },
    @{ name='posix-assignment-cmd-name'; command='cmd=1; echo ok'; pass=$true },
    # 引用内の`,`、削除命令以外への直結、`,`を含む引数は誤拒否しない。
    @{ name='cmd-if-exist-quoted-comma-data'; command='if exist "a,b.txt" echo ok'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-if-exist-comma-echo'; command='if exist a,b echo ok'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-type-comma-files'; command='type a.txt,b.txt'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-call-comma-echo'; command='call,echo ok'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-for-semicolon-list'; command='for %i in (a;b) do echo %i'; shell='cmd.exe'; pass=$true; bashPass=$false },
    @{ name='cmd-set-path-semicolon'; command='set PATH=C:\x;%PATH%'; shell='cmd.exe'; pass=$true },
    # 制御語・callを外した後や接頭辞だけの語の後のリダイレクト、`for /f`のコマンド集合（'…'）、
    # 本文が`"`で始まる`cmd /c "…" 引数`（cmd.exeは最初と最後の`"`を外す）も実行名を隠さない。
    @{ name='cmd-call-redirect-delete'; command='call >nul del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-for-do-redirect-delete'; command='for %i in ("<FILE>") do >nul del %i'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-else-redirect-delete'; command='if exist "<FILE>" (echo keep) else >nul del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-at-redirect-delete'; command='@>nul del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-at-space-delete'; command='@ del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-call-call-delete'; command='call call del "<FILE>"'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-for-f-command-set-delete'; command='for /f %i in (''del "<FILE>"'') do rem'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='cmd-wrapper-outer-quotes-delete'; command='cmd /d /c "del <FILE>" x'; shell='cmd.exe'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-wrapper-outer-quotes-delete-bash'; command='cmd //d //c "del <FILE>" x'; pass=$false; reason='detected token "del"' },
    @{ name='cmd-at-echo-off'; command='@echo off'; shell='cmd.exe'; pass=$true },
    @{ name='cmd-for-f-command-set-data'; command='for /f %i in (''dir /b'') do echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='cmd-wrapper-quoted-program-path'; command='cmd /d /c "C:\Program Files\Tool\tool.exe" --flag value'; shell='cmd.exe'; pass=$true }
)

# 非strictのPowerShell規則でも代入右辺・dot呼出しの後続をコマンドとして検査する。
# 引用・ヒアストリング・検索文字列のdataは誤拒否しない。
$assignmentHereData = @('$script = @''', 'Remove-Item -LiteralPath "<FILE>"', '$y = Remove-Item -LiteralPath "<FILE>"', '''@', 'Write-Output $script') -join "`n"
$cases += @(
    @{ name='pwsh-assignment-delete'; command='$x = Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false; reason='detected token "Remove-Item"' },
    @{ name='pwsh-assignment-compact-delete'; command='$x=Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false },
    @{ name='pwsh-return-delete'; command='return Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false },
    @{ name='pwsh-dot-call-delete'; command='. Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false; reason='detected token "Remove-Item"' },
    @{ name='pwsh-command-assignment-delete'; command='pwsh -Command "$x = Remove-Item -LiteralPath <FILE>"'; shell='cmd.exe'; pass=$false },
    @{ name='pwsh-assignment-quoted-data'; command='$x = ''Remove-Item -LiteralPath "<FILE>"'''; shell='pwsh'; pass=$true },
    @{ name='pwsh-assignment-here-data'; command=$assignmentHereData; shell='pwsh'; pass=$true; bashPass=$false },
    @{ name='pwsh-assignment-search-data'; command='$hits = Select-String -Pattern ''Remove-Item'' -Path "<FILE>"'; shell='pwsh'; pass=$true },
    @{ name='pwsh-search-assignment-text'; command='rg -n ''$x = Remove-Item'' "<FILE>"'; shell='pwsh'; pass=$true },
    @{ name='pwsh-dot-source-script'; command='. .\env.ps1'; shell='pwsh'; pass=$true }
)

# 実ホストの Bash 入力では shell がない。対象文字列は UTF-16LE にして hook へ渡すだけで、実行しない。
function ConvertTo-EncodedHookCommand([string]$scriptText) {
    return [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($scriptText.Replace('<FILE>', $fixture)))
}
$encodedSafe = ConvertTo-EncodedHookCommand $single
$encodedDelete = ConvertTo-EncodedHookCommand 'Remove-Item -LiteralPath "<FILE>"'
$encodedRegistry = ConvertTo-EncodedHookCommand 'Remove-Item HKCU:\Software\PrunletHookProbe'
$encodedCases = @(
    @{ name='encoded-mac-single-here'; command="pwsh -NoProfile -EncodedCommand $encodedSafe"; pass=$true },
    @{ name='encoded-delete-before-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ('Remove-Item -LiteralPath "<FILE>"' + "`n" + $single))); pass=$false },
    @{ name='encoded-delete-after-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ($single + "`n" + 'Remove-Item -LiteralPath "<FILE>"'))); pass=$false },
    @{ name='encoded-registry-before-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ('Remove-Item HKCU:\Software\PrunletHookProbe' + "`n" + $single))); pass=$false },
    @{ name='encoded-registry-after-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ($single + "`n" + 'Remove-Item HKCU:\Software\PrunletHookProbe'))); pass=$false },
    @{ name='encoded-double-quoted-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output "$(Remove-Item -LiteralPath "<FILE>")"')); pass=$false },
    @{ name='encoded-single-quoted-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output ''$(Remove-Item -LiteralPath "<FILE>")''')); pass=$true },
    @{ name='encoded-double-here-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $expansion)); pass=$false },
    @{ name='encoded-japanese-safe'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output "日本語の確認"')); pass=$true },
    @{ name='encoded-japanese-delete'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output "日本語"; Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-invalid-base64'; command='pwsh -NoProfile -EncodedCommand !!!'; pass=$false },
    @{ name='encoded-odd-byte-count'; command='pwsh -NoProfile -EncodedCommand QQ=='; pass=$false },
    @{ name='encoded-unpaired-surrogate'; command='pwsh -NoProfile -EncodedCommand ANg='; pass=$false },
    @{ name='encoded-missing'; command='pwsh -NoProfile -EncodedCommand'; pass=$false },
    @{ name='encoded-dynamic-value'; command='pwsh -NoProfile -EncodedCommand $env:PAYLOAD'; pass=$false },
    @{ name='encoded-cmd-wrapper-safe'; command="cmd.exe /d /c pwsh -NoProfile -EncodedCommand $encodedSafe"; pass=$false },
    @{ name='encoded-cmd-wrapper-delete'; command="cmd.exe /d /c pwsh -NoProfile -EncodedCommand $encodedDelete"; pass=$false },
    @{ name='encoded-pwsh-wrapper-safe'; command="pwsh -NoProfile -Command 'pwsh -NoProfile -EncodedCommand $encodedSafe'"; pass=$false },
    @{ name='encoded-pwsh-wrapper-registry'; command="pwsh -NoProfile -Command 'pwsh -NoProfile -EncodedCommand $encodedRegistry'"; pass=$false }
)
$smartOpen = [string][char]0x201c
$smartClose = [string][char]0x201d
$smartFileExpansion = 'Write-Output ' + $smartOpen + '$(Remove-Item -LiteralPath "<FILE>")' + $smartClose
$smartRegistryExpansion = 'Write-Output ' + $smartOpen + '$(Remove-Item HKCU:\Software\PrunletHookProbe)' + $smartClose
$smartSingleHere = @('$script=@''', ($smartOpen + '$(Remove-Item -LiteralPath "<FILE>")' + $smartClose), '''@', 'Write-Output $script') -join "`n"
$escapedHere = @('$script=@"', 'literal `$(Remove-Item -LiteralPath "<FILE>")', '"@', 'Write-Output $script') -join "`n"
$nulScript = 'Write-Output safe' + [char]0 + '; Remove-Item -LiteralPath "<FILE>"'
$commentLiteral = @('$script=@''', '<# literal #> Remove-Item -LiteralPath "<FILE>"', '''@', 'Write-Output $script') -join "`n"
$unicodeEscapeLiteral = @('$script=@''', 'Remove`u{2d}Item -LiteralPath "<FILE>"', '''@', 'Write-Output $script') -join "`n"
$leadingUnicode = [string][char]0x00ff
$encodedLeadingSlash = ConvertTo-EncodedHookCommand $leadingUnicode
if (!$encodedLeadingSlash.StartsWith('/')) { throw 'Expected slash-prefixed Base64 fixture.' }
$unicodeHere = @('# Unicode data', '$script=@''', $leadingUnicode, '''@', 'Write-Output $script') -join "`n"
$assignmentDeletes = @(
    '$x=Remove-Item -LiteralPath "<FILE>"',
    '$x = Remove-Item -LiteralPath "<FILE>"',
    '$x += Remove-Item -LiteralPath "<FILE>"',
    '[string]$x = Remove-Item -LiteralPath "<FILE>"',
    'return Remove-Item -LiteralPath "<FILE>"',
    'throw Remove-Item -LiteralPath "<FILE>"',
    'exit Remove-Item -LiteralPath "<FILE>"',
    'foreach ($x in Remove-Item -LiteralPath "<FILE>") { Write-Output $x }',
    '$x = reg.exe delete HKCU\Software\PrunletHookProbe /f'
)
$assignmentNames = @('compact', 'spaced', 'append', 'typed', 'return', 'throw', 'exit', 'foreach', 'registry')
$assignmentLiteral = (@('$script=@''') + $assignmentDeletes + @('''@', 'Write-Output $script')) -join "`n"
$hashLiteral = @('$script=@''', '@{key = Remove-Item -LiteralPath "<FILE>"}', '@{key=Remove-Item -LiteralPath "<FILE>"}', '''@', 'Write-Output $script') -join "`n"
$memberAssignmentLiteral = @('$script=@''', '($o).Length = Remove-Item -LiteralPath "<FILE>"', '($a)[0]=Remove-Item -LiteralPath "<FILE>"', '''@', 'Write-Output $script') -join "`n"
$quotedMemberLiteral = @('$script=@''', '$o.''Length''=Remove-Item -LiteralPath "<FILE>"', '($o).''Length''=Remove-Item -LiteralPath "<FILE>"', '''@', 'Write-Output $script') -join "`n"
$equalsLiteral = @('$script=@''', 'Remove-Item ''=''', 'reg delete ''=''', 'Write-Output = Remove-Item', '''@', 'Write-Output $script') -join "`n"
$quotedExecutableLiteral = @('$script=@''', ('"pwsh" -NoProfile -EncodedCommand ' + $encodedDelete), '''@', 'Write-Output $script') -join "`n"
$outerHere = @('$remote = @''', 'pwsh -EncodedCommand example', '''@', 'Write-Output $remote') -join "`n"
$processStarts = @('Start-Process', 'start', 'saps') | ForEach-Object { "$_ -FilePath pwsh -ArgumentList '-NoProfile','-EncodedCommand','$encodedDelete'" }
$processStartsLiteral = (@('$script=@''') + $processStarts + @('''@', 'Write-Output $script')) -join "`n"
$remoteEncoded = @('$remote=@''', '/bin/sh -ec ''rm -- /remote/core''', '''@', '$encoded=[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($remote)); & ssh mac $encoded') -join "`n"
$encodedCases += @(
    @{ name='encoded-smart-double-quoted-file-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $smartFileExpansion)); pass=$false },
    @{ name='encoded-smart-double-quoted-registry-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $smartRegistryExpansion)); pass=$false },
    @{ name='encoded-escaped-double-quoted-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output "literal `$(Remove-Item -LiteralPath <FILE>)"')); pass=$true },
    @{ name='encoded-escaped-double-here-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $escapedHere)); pass=$true },
    @{ name='encoded-escaped-double-quoted-pwsh'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output "literal `$(pwsh -NoProfile -EncodedCommand invalid)"')); pass=$true },
    @{ name='encoded-smart-quotes-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $smartSingleHere)); pass=$true },
    @{ name='encoded-dynamic-get-command'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& (Get-Command Remove-Item) -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-static-ssh-path'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''C:\Program Files\Git\usr\bin\ssh.exe'' mac ''echo ''''quoted'''' && rm -- /remote/core''')); pass=$true },
    @{ name='encoded-static-ssh-escaped-target'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''C:\Program Files\O''''Brien\ssh.exe'' mac ''rm -- /remote/core''')); pass=$true },
    @{ name='encoded-static-call-registry'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''reg.exe'' delete HKCU\Software\PrunletHookProbe /f')); pass=$false },
    @{ name='encoded-static-call-registry-trailing-space'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''reg.exe '' delete HKCU\Software\PrunletHookProbe /f')); pass=$false },
    @{ name='encoded-static-call-cmd-trailing-dot'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''C:\Windows\System32\cmd.exe.'' /c "del <FILE>"')); pass=$false },
    @{ name='encoded-static-call-registry-stop-parsing'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''reg.exe'' --% delete HKCU\Software\PrunletHookProbe /f')); pass=$false },
    @{ name='encoded-static-call-registry-quoted-stop-parsing'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''reg.exe'' ''--%'' delete HKCU\Software\PrunletHookProbe /f')); pass=$false },
    @{ name='encoded-static-call-registry-here-verb'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand (@('& ''reg.exe'' @''', 'delete', '''@ HKCU\Software\PrunletHookProbe /f') -join "`n"))); pass=$false },
    @{ name='encoded-static-call-registry-dynamic-verb'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''reg.exe'' (''de''+''lete'') HKCU\Software\PrunletHookProbe /f')); pass=$false },
    @{ name='encoded-static-call-registry-query'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''reg.exe'' query HKCU\Software\PrunletHookProbe')); pass=$false },
    @{ name='encoded-static-call-iex'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''iex'' "Remove-Item <FILE>"')); pass=$false },
    @{ name='encoded-static-call-process'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''Start-Process'' rm')); pass=$false },
    @{ name='encoded-static-call-wrapper'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''pwsh'' -Command "Remove-Item <FILE>"')); pass=$false },
    @{ name='encoded-call-partial-literal'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''ssh''.ToString() mac')); pass=$false },
    @{ name='encoded-call-concatenation'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''ssh''+''suffix'' mac')); pass=$false },
    @{ name='encoded-call-dynamic-target'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& $target mac')); pass=$false },
    @{ name='encoded-call-expandable-target'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& "$(Remove-Item <FILE>)" mac')); pass=$false },
    @{ name='encoded-static-call-local-before'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Remove-Item <FILE>; & ''ssh'' mac ''rm /remote''')); pass=$false },
    @{ name='encoded-static-call-local-after'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''ssh'' mac ''rm /remote''; Remove-Item <FILE>')); pass=$false },
    @{ name='encoded-static-call-argument-expansion'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''ssh'' mac "$(Remove-Item <FILE>)"')); pass=$false },
    @{ name='encoded-invalid-prior-option'; command="pwsh -NoProfile -NotARealOption -EncodedCommand $encodedDelete"; pass=$false },
    @{ name='encoded-multiple-arguments'; command="pwsh -NoProfile -EncodedCommand $encodedSafe -EncodedCommand $encodedDelete"; pass=$false },
    @{ name='encoded-cmd-invalid-prior-option'; command="cmd.exe /invalid /c pwsh -NoProfile -EncodedCommand $encodedDelete"; pass=$false },
    @{ name='encoded-nul'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $nulScript)); pass=$false },
    @{ name='encoded-block-comment-before-delete'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '<# comment #> Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-block-comment-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $commentLiteral)); pass=$true },
    @{ name='encoded-unicode-escape-delete'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Remove`u{2d}Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-unicode-escape-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $unicodeEscapeLiteral)); pass=$true },
    @{ name='encoded-quoted-value'; command="pwsh -NoProfile -EncodedCommand '$encodedSafe'"; pass=$false },
    @{ name='encoded-command-before'; command="Write-Output safe; pwsh -NoProfile -EncodedCommand $encodedSafe"; pass=$false },
    @{ name='encoded-command-after'; command="pwsh -NoProfile -EncodedCommand $encodedSafe; Write-Output safe"; pass=$false },
    @{ name='encoded-standard-case-insensitive'; command="pwsh -nOpRoFiLe -eNcOdEdCoMmAnD $encodedSafe"; pass=$true },
    @{ name='encoded-leading-slash'; command="pwsh -NoProfile -EncodedCommand $encodedLeadingSlash"; pass=$false },
    @{ name='encoded-unicode-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $unicodeHere)); pass=$true },
    @{ name='encoded-assignment-text-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $assignmentLiteral)); pass=$true },
    @{ name='encoded-assignment-after-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $single)); pass=$true },
    @{ name='encoded-env-wrapper'; command="env pwsh -NoProfile -EncodedCommand $encodedDelete"; pass=$false },
    @{ name='encoded-environment-assignment-wrapper'; command="FOO=1 pwsh -NoProfile -EncodedCommand $encodedDelete"; pass=$false },
    @{ name='encoded-pwsh-assignment-wrapper'; command=('$x = pwsh -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='encoded-remote-utf8-assignment'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $remoteEncoded)); pass=$true },
    @{ name='encoded-hashtable-spaced-delete'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '@{key = Remove-Item -LiteralPath "<FILE>"}')); pass=$false },
    @{ name='encoded-hashtable-compact-delete'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '@{key=Remove-Item -LiteralPath "<FILE>"}')); pass=$false },
    @{ name='encoded-hashtable-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $hashLiteral)); pass=$true },
    @{ name='encoded-outer-write-output-subexpression'; command=('Write-Output "$(pwsh -NoProfile -EncodedCommand ' + $encodedDelete + ')"'); pass=$false },
    @{ name='encoded-outer-echo-subexpression'; command=('echo "$(pwsh -NoProfile -EncodedCommand ' + $encodedDelete + ')"'); pass=$false },
    @{ name='encoded-outer-single-quoted-data'; command=('Write-Output ''pwsh -NoProfile -EncodedCommand ' + $encodedDelete + ''''); pass=$true },
    @{ name='encoded-member-assignment-spaced'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '($o).Length = Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-member-assignment-compact'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '($o).Length=Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-index-assignment-spaced'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '($a)[0] = Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-index-assignment-compact'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '($a)[0]=Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-assignment-quoted-literal'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '$x = ''Remove-Item -LiteralPath "<FILE>"''')); pass=$true },
    @{ name='encoded-member-assignment-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $memberAssignmentLiteral)); pass=$true },
    @{ name='outer-write-information-quoted-data'; command='Write-Information ''pwsh -EncodedCommand example'''; pass=$true },
    @{ name='outer-git-commit-quoted-data'; command='git commit -m ''pwsh -EncodedCommand example'''; pass=$true },
    @{ name='outer-pwsh-here-quoted-data'; command=$outerHere; shell='pwsh'; pass=$true; bashPass=$false },
    @{ name='encoded-process-start-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $processStartsLiteral)); pass=$true },
    @{ name='outer-quoted-pwsh-env-assignment'; command=('FOO=1 "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-multiple-env-assignments'; command=('FOO=1 BAR=2 "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-env'; command=('env "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-env-assignment-command'; command=('env FOO=1 "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-command-builtin'; command=('FOO=1 command "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-command-builtin-path'; command=('FOO=1 command -p "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-time'; command=('time "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-quoted-pwsh-nice'; command=('nice "pwsh" -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-split-quoted-pwsh-time'; command=('time p''wsh'' -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-split-quoted-pwsh-nice'; command=('nice p''wsh'' -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-time-echo-quoted-data'; command='time echo ''pwsh'' ''-EncodedCommand'''; pass=$true },
    @{ name='outer-nice-echo-quoted-data'; command='nice echo ''pwsh'' ''-EncodedCommand'''; pass=$true },
    @{ name='outer-time-echo-backtick-expansion'; command=('time echo `pwsh -NoProfile -EncodedCommand ' + $encodedDelete + '`'); pass=$false },
    @{ name='outer-nice-echo-backtick-expansion'; command=('nice echo `pwsh -NoProfile -EncodedCommand ' + $encodedDelete + '`'); pass=$false },
    @{ name='outer-escaped-backtick-before-expansion'; command=('time echo \`literal `pwsh -NoProfile -EncodedCommand ' + $encodedDelete + '`'); pass=$false },
    # time の後ろは echo で、エスケープしたバッククォート以降は echo の引数になり実行されない（規則表 r3fix_allow_echo_pwsh と同じ判断）
    @{ name='outer-escaped-backtick-literal'; command=('time echo \`literal pwsh -EncodedCommand ' + $encodedDelete); pass=$true },
    @{ name='outer-mixed-quotes-subexpression'; command=('time echo ''prefix''"$( "pwsh" -En''coded''Command ' + $encodedDelete + ' )"'); pass=$false },
    @{ name='outer-mixed-quotes-literal'; command='time echo ''prefix''"literal"'; pass=$true },
    @{ name='outer-double-quoted-split-flag-subexpression'; command=('time echo "$( "pwsh" -En''coded''Command ' + $encodedDelete + ' )"'); pass=$false },
    @{ name='outer-double-quoted-split-flag-backtick'; command=('time echo "`pwsh -En''coded''Command ' + $encodedDelete + '`"'); pass=$false },
    @{ name='outer-double-quoted-date-subexpression'; command='time echo "$(Get-Date)"'; pass=$true },
    @{ name='outer-subexpression-backslash-flag'; command=('time echo "$( pwsh -En\codedCommand ' + $encodedDelete + ' )"'); pass=$false },
    @{ name='outer-backtick-backslash-flag'; command=('time echo "`pwsh -En\codedCommand ' + $encodedDelete + '`"'); pass=$false },
    @{ name='outer-join-path-quoted-data'; command='Join-Path ''pwsh'' ''-EncodedCommand'''; pass=$true; bashPass=$false },
    @{ name='outer-rg-powershell-patterns'; command='rg -e pwsh -e powershell .'; pass=$true },
    @{ name='outer-rg-powershell-patterns-cmd'; command='rg -e pwsh -e powershell .'; shell='cmd.exe'; pass=$true },
    @{ name='outer-rg-powershell-patterns-pwsh'; command='rg -e pwsh -e powershell .'; shell='pwsh'; pass=$true },
    @{ name='outer-time-rg-powershell-patterns'; command='time rg -e pwsh -e powershell .'; pass=$true },
    @{ name='outer-rg-powershell-patterns-quoted-expansion'; command='rg -e pwsh -e powershell "$(pwd)"'; pass=$true },
    @{ name='outer-rg-powershell-patterns-unquoted-expansion'; command='rg -e pwsh -e powershell $(pwd)'; pass=$true },
    @{ name='outer-rg-powershell-patterns-backtick-expansion'; command='rg -e pwsh -e powershell `pwd`'; pass=$true },
    @{ name='outer-rg-printf-e-subexpression'; command='rg -- "$(printf ''%s'' -e)" .'; pass=$true },
    @{ name='outer-rg-printf-e-backtick'; command='rg -- "`printf ''%s'' -e`" .'; pass=$true },
    @{ name='outer-rg-powershell-patterns-printf-e'; command='rg -e pwsh -e powershell "$(printf ''%s'' -e)"'; pass=$true },
    @{ name='outer-rg-printf-pwsh-e-subexpression'; command='rg -- "$(printf ''%s'' pwsh -e)" .'; pass=$true },
    @{ name='outer-rg-powershell-subexpression'; command=('rg $(pwsh -NoProfile -EncodedCommand ' + $encodedDelete + ') .'); pass=$false },
    @{ name='outer-rg-powershell-quoted-subexpression'; command=('rg "$(pwsh -NoProfile -EncodedCommand ' + $encodedDelete + ')" .'); pass=$false },
    @{ name='outer-env-unset-pwsh-encoded'; command=('env -u UNUSED pwsh -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-env-unset-rg-patterns'; command='env -u UNUSED rg -e pwsh -e powershell .'; pass=$true },
    @{ name='outer-nice-adjustment-pwsh-encoded'; command=('nice -n 5 pwsh -NoProfile -EncodedCommand ' + $encodedDelete); pass=$false },
    @{ name='outer-nice-adjustment-rg-patterns'; command='nice -n 5 rg -e pwsh -e powershell .'; pass=$true },
    @{ name='encoded-join-path-quoted-data'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Join-Path ''pwsh'' ''-EncodedCommand''')); pass=$true; bashPass=$false },
    @{ name='outer-quoted-pwsh-information-data'; command='Write-Information "pwsh"'; pass=$true },
    @{ name='outer-quoted-pwsh-call-subexpression'; command=('Write-Output "$( & ''pwsh'' -NoProfile -EncodedCommand ' + $encodedDelete + ' )"'); pass=$false },
    @{ name='outer-env-single-quoted-data'; command='Write-Output env ''pwsh -EncodedCommand example'''; pass=$true },
    @{ name='encoded-quoted-pwsh-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $quotedExecutableLiteral)); pass=$true },
    @{ name='encoded-quoted-member-assignment'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '$o.''Length''=Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-parenthesized-quoted-member-assignment'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '($o).''Length''=Remove-Item -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-quoted-member-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $quotedMemberLiteral)); pass=$true },
    @{ name='encoded-remove-item-equals-argument'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Remove-Item ''=''')); pass=$false },
    @{ name='encoded-reg-delete-equals-argument'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'reg delete ''=''')); pass=$false },
    @{ name='encoded-write-output-equals-argument'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Write-Output = Remove-Item')); pass=$true },
    @{ name='encoded-standalone-remove-item-string'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '''Remove-Item''')); pass=$true },
    @{ name='encoded-standalone-pwsh-string'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '''pwsh''')); pass=$true },
    @{ name='encoded-invoked-remove-item-string'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '& ''Remove-Item'' -LiteralPath "<FILE>"')); pass=$false },
    @{ name='encoded-equals-text-single-here'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $equalsLiteral)); pass=$true }
)
for ($index = 0; $index -lt $processStarts.Count; $index++) {
    $encodedCases += @{ name="encoded-process-start-$index"; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $processStarts[$index])); pass=$false }
}
# 共通指示の管理者起動: 静的なcmd.exeと単一引用の引数だけを、CMD本文の検査付きで通す。
$adminCli = '""' + $ExecutablePath + '" --config "' + $ConfigPath + '" registry-delete --view 64 --recursive -- HKEY_CURRENT_USER\Software\PrunletHookProbe"'
$encodedCases += @(
    @{ name='encoded-admin-cmd-prunlet-cli'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ("Start-Process -FilePath cmd.exe -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '/d /c " + $adminCli + "'"))); pass=$true },
    @{ name='encoded-admin-cmd-body-delete'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d /c del ""<FILE>""'")); pass=$false },
    @{ name='encoded-admin-cmd-body-nested-shell'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d /c pwsh -Command Remove-Item ""<FILE>""'")); pass=$false },
    @{ name='encoded-admin-cmd-array-arguments'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d','/c','dir'")); pass=$false },
    @{ name='encoded-admin-cmd-expandable-arguments'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList "/d /c $body"')); pass=$false },
    # cmd.exeの解釈と検査器の解釈がずれうる形（文の分割・引用された実行名・位置引数・既定値注入）は固定形の外なので拒否する。
    @{ name='encoded-admin-cmd-ampersand-before-switch'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '& /d /c del ""<FILE>""'")); pass=$false },
    @{ name='encoded-admin-cmd-quoted-command-name'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d /c ""del"" ""<FILE>""'")); pass=$false },
    @{ name='encoded-admin-cmd-positional-parenthesized'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "Start-Process cmd.exe ('/d /c del ""<FILE>""') -Verb RunAs")); pass=$false },
    @{ name='encoded-admin-cmd-default-parameter-injection'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand "`$PSDefaultParameterValues.Add('Start-Process:ArgumentList','/d /c del ""<FILE>""'); Start-Process -FilePath cmd.exe -Verb RunAs")); pass=$false },
    @{ name='encoded-admin-cmd-other-prunlet-path'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ("Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d /c """"D:\other\prunlet.exe"" --config """ + $ConfigPath + """ delete --paths-file D:\a.json""'"))); pass=$false },
    @{ name='encoded-admin-cmd-non-json-redirect'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ("Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d /c " + $adminCli.TrimEnd('"') + " > C:\Windows\System32\drivers\etc\hosts 2>&1""'"))); pass=$false },
    @{ name='encoded-admin-cmd-missing-argument-list'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'Start-Process -FilePath cmd.exe -Verb RunAs')); pass=$false },
    @{ name='encoded-admin-cmd-trailing-statement-in-body'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand ("Start-Process -FilePath cmd.exe -Verb RunAs -ArgumentList '/d /c " + $adminCli.TrimEnd('"') + " & del ""<FILE>""""'"))); pass=$false }
)
for ($index = 0; $index -lt $assignmentDeletes.Count; $index++) {
    $encodedCases += @{ name="encoded-command-$($assignmentNames[$index])"; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $assignmentDeletes[$index])); pass=$false }
}
foreach ($flag in @('-Co', '--Command', '-cOmMaNd', '-CWA')) {
    $encodedCases += @{ name="encoded-command-wrapper-$flag"; command="pwsh $flag 'pwsh -NoProfile -EncodedCommand $encodedDelete'"; pass=$false }
}
foreach ($flag in @('-cl', '-cE', '-Ec')) {
    $encodedCases += @{ name="encoded-bash-wrapper-$flag"; command="bash $flag 'pwsh -NoProfile -EncodedCommand $encodedDelete'"; pass=$false }
}
foreach ($flag in @('-e', '-ec', '-en', '-enc', '-ENCODEDCOMMAND', '--EncodedCommand', '/EncodedCommand', ([string][char]0x2013 + 'EncodedCommand'), ([string][char]0x2014 + 'EncodedCommand'), ([string][char]0x2015 + 'EncodedCommand'))) {
    $encodedCases += @{ name="encoded-flag-safe-$flag"; command="pwsh -NoProfile $flag $encodedSafe"; pass=($flag -ceq '-ENCODEDCOMMAND') }
    $encodedCases += @{ name="encoded-flag-delete-$flag"; command="pwsh -NoProfile $flag $encodedDelete"; pass=$false }
}
$nested = 'Write-Output "safe"'
for ($depth = 0; $depth -lt 10; $depth++) { $nested = 'pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $nested) }
$encodedCases += @{ name='encoded-excessive-nesting'; command=$nested; pass=$false }
# EncodedCommand内の参照だけの`$(...)`と静的な.ps1の`-File`実行は通し、メソッド呼出し・標準入力・変数のパスは拒否する。
$encodedCases += @(
    @{ name='encoded-property-subexpression'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '$sw = [Diagnostics.Stopwatch]::StartNew(); "sec: $($sw.Elapsed.TotalSeconds)"')); pass=$true },
    @{ name='encoded-method-subexpression'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '"$((Get-Item ''<FILE>'').Delete())"')); pass=$false },
    @{ name='encoded-command-subexpression'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand '"$(Remove-Item -LiteralPath ''<FILE>'')"')); pass=$false },
    @{ name='encoded-pwsh-static-file'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'pwsh -NoProfile -File D:\example\run.ps1 -Label a')); pass=$true },
    @{ name='encoded-pwsh-stdin-file'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'pwsh -NoProfile -File -')); pass=$false },
    @{ name='encoded-pwsh-dynamic-file'; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand 'pwsh -NoProfile -File $script')); pass=$false }
)
# 引用を含む代入先は右辺・添字内括弧を検査したうえで通し、代入に隠した削除は拒否する。
$assignTargetAllowed = @(
    @{ name='quoted-index-concat'; body='foreach($f in [IO.DirectoryInfo]::new(''D:\'').GetFiles()){ $agg[''D:\''+$f.Name]+=$f.Length }' },
    @{ name='quoted-index-equals'; body='$h[''x=y'']=1; $h[''='']=1' },
    @{ name='quoted-member'; body='$o.''Length''=5' },
    @{ name='typed-target'; body='[string] $x = ''a''; $x, $y = 1, 2' }
)
$assignTargetDenied = @(
    @{ name='quoted-index-rhs'; body='$h[''k'']=Remove-Item <FILE>' },
    @{ name='quoted-index-equals-rhs'; body='$h[''='']=Remove-Item <FILE>' },
    @{ name='quoted-index-dot-rhs'; body='$h[''k'']=. Remove-Item <FILE>' },
    @{ name='quoted-member-chain'; body='$x=$y.''a=b''=Remove-Item <FILE>' },
    @{ name='paren-index'; body='$a[(1)]=Remove-Item <FILE>' },
    @{ name='spaced-index'; body='$a[ 0 ]=Remove-Item <FILE>' },
    @{ name='type-prefix'; body='[string] $x = Remove-Item <FILE>' },
    @{ name='multi-target'; body='$x, $y = Remove-Item <FILE>' },
    @{ name='index-paren-command'; body='$a[(Remove-Item <FILE>)]=1' },
    @{ name='glued-rhs'; body='$x =Remove-Item <FILE>' },
    @{ name='glued-rhs-alias-compound'; body='$x +=ri <FILE>' },
    @{ name='glued-rhs-index'; body='$h[''k''] =Remove-Item <FILE>' },
    @{ name='glued-rhs-multi-target'; body='$x, $y =Remove-Item <FILE>' }
)
# 代入に見える末尾（`]=1`・`a=b ]`）を足しても、入れ子のshellの本文の検査を飛ばさない。
$cases += @(
    @{ name='unmatched-bracket-cmd-quoted-path'; command='& ''C:\Windows\System32\cmd.exe'' /c del <FILE> ]=1'; shell='pwsh'; pass=$false },
    @{ name='unmatched-bracket-cmd-rooted-path'; command='\Windows\System32\cmd.exe /c del <FILE> ]=1'; shell='pwsh'; pass=$false },
    @{ name='unmatched-bracket-cmd-dot-path'; command='.\cmd.exe /c del <FILE> a=b ]'; shell='pwsh'; pass=$false },
    @{ name='unmatched-bracket-pwsh-quoted-path'; command='& ''C:\Program Files\PowerShell\7\pwsh.exe'' -Command Remove-Item <FILE> ]=1'; shell='pwsh'; pass=$false },
    @{ name='unmatched-bracket-bash-wrapper'; command='pwsh -NoProfile -Command "\Windows\System32\cmd.exe /c del <FILE> ]=1"'; pass=$false },
    @{ name='command-argument-equals-allowed'; command='Write-Output key=del'; shell='pwsh'; pass=$true }
)
foreach ($case in $assignTargetAllowed) {
    $encodedCases += @{ name="encoded-assign-target-allow-$($case.name)"; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $case.body)); pass=$true }
}
foreach ($case in $assignTargetDenied) {
    $encodedCases += @{ name="encoded-assign-target-deny-$($case.name)"; command=('pwsh -NoProfile -EncodedCommand ' + (ConvertTo-EncodedHookCommand $case.body)); pass=$false }
}
$cases += $encodedCases
# 引用終端のヒアドキュメント本文は、ファイルへのcatだけがdataとして受け取る。本文の後ろ・shellへ渡る形の削除は拒否する。
$cases += @(
    @{ name='posix-heredoc-file-sink-body'; command="cat > /d/example/loop.sh <<'EOF'`nwhile true; do echo x; done`nEOF"; pass=$true },
    @{ name='posix-heredoc-delete-after-body'; command="cat > /d/example/a.txt <<'EOF'`nx`nEOF`nrm -f `"<FILE>`""; pass=$false },
    @{ name='posix-heredoc-piped-to-shell'; command="cat <<'EOF' | sh`nrm -f `"<FILE>`"`nEOF"; pass=$false },
    @{ name='posix-loop-assignment-and-test'; command='for f in a b; do n=$(basename $f); if [ -f "$f" ]; then echo $n; fi; done 2>&1'; pass=$true },
    # tee（静的なパス・標準出力がファイルか/dev/null）はPOSIX規則でdataだが、shell不明ではCMD・PowerShell規則も全文を検査する。
    @{ name='posix-heredoc-tee-null-body'; command=('tee -a /d/example/y.ts >/dev/null <<''EOF''|for (const f of files) {|  run(f)|}|EOF').Replace('|', "`n"); pass=$true },
    @{ name='posix-heredoc-tee-no-redirect-body'; command=('tee /d/example/x <<''EOF''|rm -f "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-variable-target-body'; command=('cat > "$TEMP/x" <<''EOF''|for (const f of files) {|  run(f)|}|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-variable-target-del-body'; command=('cat > "$TEMP/x" <<''EOF''|del "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-tee-variable-target-body'; command=('tee "$TEMP/x" >/dev/null <<''EOF''|for (const f of files) {|  run(f)|}|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-python-percent-powershell-body'; command=('python --% <<''EOF''|Remove-Item "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-powershell-quote-mismatch-body'; command=('echo \'' " \'' "|tee x <<''EOF''|" ; Remove-Item "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-smart-quote-body'; command=('echo ' + [char]0x201c + '|tee x <<''EOF''|' + [char]0x201d + ' ; Remove-Item "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-inside-loop-piped-to-shell'; command=('while true|do|tee /tmp/x <<''EOF''|rm -f "<FILE>"|EOF|break|done').Replace('|', "`n") + ' | sh'; pass=$false },
    @{ name='posix-heredoc-command-substitution-target'; command=('cat > "$(echo x)" <<''EOF''|rm -f "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-process-substitution-tee'; command=('tee >(sh) <<''EOF''|rm -f "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-tee-piped-to-shell'; command=('tee /d/example/x >/dev/null <<''EOF'' | sh' + "`n" + 'rm -f "<FILE>"' + "`n" + 'EOF'); pass=$false },
    @{ name='posix-heredoc-unquoted-delimiter-body'; command=('cat > /d/example/x <<EOF|del "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-bash-body'; command=('bash <<''EOF''|rm -f "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-delete-after-tee-body'; command=('tee /d/example/x >/dev/null <<''EOF''|x|EOF|rm -f "<FILE>"').Replace('|', "`n"); pass=$false },
    @{ name='posix-heredoc-variable-target-brace-before-loop'; command=('X=/dev/stdout|echo {done}|while true|do|cat > "$X" <<''EOF''|unlink "<FILE>"|EOF|break|done').Replace('|', "`n") + ' | sh'; pass=$false },
    @{ name='posix-heredoc-nested-variable-target'; command=('X=/dev/stdout|echo "$(|cat > $X <<''EOF''|unlink "<FILE>"|EOF|)"').Replace('|', "`n") + ' | sh'; pass=$false },
    @{ name='posix-heredoc-extra-fd-tee'; command=('tee /tmp/x 3>/tmp/z <<''EOF''|rm -f "<FILE>"|EOF').Replace('|', "`n"); pass=$false },
    # 先頭のリダイレクトは実行名ではない。対象語を飛ばした次の語を実行名として検査する。
    @{ name='leading-redirect-stderr-rm'; command='2>/dev/null rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-stdout-rm'; command='>/tmp/z rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-stdin-rm'; command='</dev/null rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-dup-rm'; command='2>&1 rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-close-fd-rm'; command='2>&- rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-close-stdin-unlink'; command='<&- unlink "<FILE>"'; pass=$false },
    @{ name='leading-redirect-harmless'; command='2>/dev/null ls /tmp'; pass=$true },
    @{ name='leading-redirect-echo'; command='>/tmp/z echo hi'; pass=$true },
    # `&`と数字・`-`の間の空白、`&-`に直結した名前も、リダイレクトの後の実行名として検査する。
    @{ name='leading-redirect-dup-space-unlink'; command='2>& 1 unlink "<FILE>"'; pass=$false },
    @{ name='leading-redirect-dup-space-rm'; command='>& 1 rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-close-space-rm'; command='>& - rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-close-attached-unlink'; command='2>&-unlink "<FILE>"'; pass=$false },
    @{ name='leading-redirect-close-attached-rm'; command='>&-rm -f "<FILE>"'; pass=$false },
    @{ name='leading-redirect-close-stdin-attached-unlink'; command='<&-unlink "<FILE>"'; pass=$false },
    @{ name='cmd-dup-space-del'; command='2>& 1 del "<FILE>"'; pass=$false },
    @{ name='redirect-dup-harmless'; command='ls 2>&1'; pass=$true },
    @{ name='redirect-dup-stderr-echo'; command='echo hi >&2'; pass=$true },
    @{ name='redirect-dup-leading-echo'; command='2>&1 echo ok'; pass=$true },
    # CMD規則で`>&`の後に名前が続く形は、`&`で文を割って`del`を検査する。
    @{ name='cmd-redirect-amp-name-del'; command='echo a >&del "<FILE>"'; pass=$false },
    @{ name='cmd-redirect-amp-quoted-del'; command='>&"del" "<FILE>"'; pass=$false },
    @{ name='cmd-stderr-redirect-amp-name-del'; command='echo a 2>&del "<FILE>"'; pass=$false },
    @{ name='posix-cmd-wrapper-delete'; command='cmd //c del "<FILE>"'; pass=$false },
    # 実行名に直結した`<`・`>`は語を切る（POSIX・CMD規則）。`>|`・`>& 名前`、shell wrapperのoption間のリダイレクトも実行名を隠さない。
    @{ name='redirect-glued-rm'; command='rm>/dev/null -f "<FILE>"'; pass=$false },
    @{ name='redirect-glued-unlink'; command='unlink>/dev/null "<FILE>"'; pass=$false },
    @{ name='redirect-glued-bash-wrapper'; command='bash>/dev/null -c ''unlink "<FILE>"'''; pass=$false },
    @{ name='redirect-between-bash-options'; command='bash >/dev/null -c ''unlink "<FILE>"'''; pass=$false },
    @{ name='redirect-glued-cmd-del'; command='del>nul "<FILE>"'; pass=$false },
    @{ name='redirect-clobber-unlink'; command='>| /tmp/z unlink "<FILE>"'; pass=$false },
    @{ name='redirect-amp-target-unlink'; command='>& /tmp/z unlink "<FILE>"'; pass=$false },
    @{ name='redirect-glued-harmless'; command='echo hi>out.txt'; pass=$true },
    @{ name='redirect-clobber-harmless'; command='echo hi >| /tmp/out'; pass=$true },
    @{ name='redirect-amp-target-harmless'; command='ls >& /tmp/log'; pass=$true },
    # `${#x}`・`""#`の`#`、ANSI-C引用の`\'`、二重引用内の`$(…)`の引用で、後続の削除を隠さない。
    @{ name='posix-brace-length-not-comment'; command='echo ${#x}; unlink "<FILE>"'; pass=$false },
    @{ name='posix-empty-quote-hash-not-comment'; command='echo ""#; unlink "<FILE>"'; pass=$false },
    @{ name='posix-ansi-c-escaped-quote'; command=('echo $''\''''' + "`n" + 'unlink "<FILE>"' + "`n" + 'echo "''"'); pass=$false },
    @{ name='posix-quoted-substitution-inner-quote'; command='echo "$(echo ''"'')"; unlink "<FILE>"'; pass=$false },
    @{ name='posix-quoted-substitution-harmless'; command='cd "$(dirname "$0")"'; pass=$true },
    # ヒアドキュメントの終端はbashと同じ完全一致で判定し、本文の引用を終端の後ろへ持ち越さない。
    @{ name='posix-heredoc-body-quote-not-carried'; command=("cat <<'EOF'`nDon't`nEOF`nunlink `"<FILE>`"`ncat <<'EOF'`nIt's`nEOF"); pass=$false },
    @{ name='posix-heredoc-delimiter-with-space'; command=("cat > /tmp/f <<'EOF '`nnote`nEOF `nunlink `"<FILE>`""); pass=$false },
    @{ name='posix-heredoc-delimiter-escaped-quote'; command=("cat > /tmp/f <<`"E\`"F`"`nx`nE`"F`nunlink `"<FILE>`""); pass=$false },
    @{ name='posix-heredoc-indented-delimiter-early-end'; command=("cat > /tmp/f <<'EOF'`n  EOF`nit's`nEOF`nunlink `"<FILE>`"`necho '"); pass=$false },
    @{ name='posix-heredoc-double-slash-dev-stdout'; command=("tee //dev/stdout >/dev/null <<'EOF'`nunlink `"<FILE>`"`nEOF"); pass=$false },
    # 非strictのPowerShell規則のブロックコメント・スマート引用符・ヒアストリングの境界。語の途中の`@"`は誤拒否しない。
    @{ name='pwsh-block-comment-before-delete'; command='<# c #> Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-block-comment-mid-line-delete'; command='Get-Date <# c #> ; Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-smart-quote-command-name'; command=('& ' + [char]0x2018 + 'Remove-Item' + [char]0x2019 + ' -LiteralPath "<FILE>"'); shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-here-string-command-name'; command=("& @'`nRemove-Item`n'@ -LiteralPath `"<FILE>`""); shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-at-quote-inside-word'; command='ssh user@"host" ls'; pass=$true },
    # 新しい読みと従来の読みの両方で検査し、行継続・`$$`・算術の`<<`・二重引用内の`$(…)`の逆引用・逆引用と`${…}`の中の`#`で
    # 後続の削除を隠さない。終わりを確定できない`"$(`・終端語は拒否し、`${#arr[@]}`・`$(…)`の中のヒアドキュメントは誤拒否しない。
    @{ name='posix-continuation-then-comment'; command=("echo a \`n# it's`nunlink `"<FILE>`"`necho 'ok'"); pass=$false },
    @{ name='posix-continuation-then-clobber'; command=("\`n>| /tmp/z unlink `"<FILE>`""); pass=$false },
    @{ name='posix-dollar-dollar-then-quote'; command=('echo $$''\''' + "`n" + 'unlink "<FILE>"' + "`n" + 'echo ''ok'''); pass=$false },
    @{ name='posix-arithmetic-shift-not-heredoc'; command=('echo $((1<<2))' + "`n" + 'echo ''' + "`n2`n" + '''; unlink "<FILE>"; echo ''' + "`n" + ''''); pass=$false },
    @{ name='posix-quoted-substitution-backtick'; command='echo "$(basename `pwd`)"; unlink "<FILE>"'; pass=$false },
    @{ name='posix-quoted-substitution-unterminated'; command='echo "$(echo '')''"'; pass=$false },
    @{ name='posix-backtick-comment'; command='echo `echo a # c`; unlink "<FILE>"'; pass=$false },
    @{ name='posix-parameter-default-hash'; command='echo ${x:- #}; unlink "<FILE>"'; pass=$false },
    @{ name='posix-heredoc-undetermined-delimiter'; command=('cat <<$''E\x4fF''' + "`nit's`nEOF`n" + 'unlink "<FILE>"' + "`n" + 'echo ''ok'''); pass=$false },
    @{ name='posix-heredoc-carriage-return-body'; command=("cat <<'EOF'`nEOF`r`nit's`nEOF`nunlink `"<FILE>`"`necho 'ok'"); pass=$false },
    @{ name='posix-prefix-option-redirect'; command='env -u >/dev/null FOO unlink "<FILE>"'; pass=$false },
    @{ name='posix-array-subscript-blank'; command='a[1 + 1]=5 unlink "<FILE>"'; pass=$false },
    @{ name='wrapper-body-trailing-redirect'; command='pwsh -Command "Remove-Item -LiteralPath ''<FILE>''" > out.txt'; pass=$false },
    @{ name='wrapper-body-trailing-dup'; command='pwsh -Command "Remove-Item -LiteralPath ''<FILE>''" 2>&1'; pass=$false },
    @{ name='posix-parameter-array-length'; command='if [ ${#arr[@]} -eq 0 ]; then echo none; fi'; pass=$true },
    @{ name='posix-quoted-substitution-heredoc'; command=('git commit -m "$(cat <<''EOF''' + "`nIt's fine`nEOF`n" + ')"'); pass=$true },
    @{ name='pwsh-here-string-after-comma'; command=("Write-Output 1,@'`nit's`n'@; Remove-Item -LiteralPath `"<FILE>`"; Write-Output 'ok'"); shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-block-comment-after-assignment'; command='$x=<# c #> Remove-Item -LiteralPath "<FILE>"'; shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-smart-quote-here-string'; command=('$a = @' + [char]0x2018 + "`nit's`n" + [char]0x2019 + '@; Remove-Item -LiteralPath "<FILE>"; Write-Output ''ok'''); shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-smart-quote-legacy-reading'; command=('Write-Output ' + [char]0x2018 + '; Remove-Item -LiteralPath "<FILE>"; Write-Output '''); shell='pwsh'; pass=$false; bashPass=$false },
    @{ name='pwsh-here-string-after-comma-harmless'; command=("Write-Output 1,@'`nit's`n'@"); shell='pwsh'; pass=$true },
    # 実行名の位置の`${…}`の連続を再帰せずに読み飛ばし、`>-`は1語のリダイレクト、退避・引用した`\>`・`2">"x`はoptionの値として読む。
    # 閉じない`${…$(`の行の連続は線形時間で拒否し、`<<<`・置換の中のコメント・ヒアドキュメント本文のJSON行は誤拒否しない。
    @{ name='posix-many-parameter-words'; command=(('${a} ' * 3000) + '; unlink "<FILE>"'); pass=$false },
    @{ name='posix-redirect-dash-file-after-env'; command='env >- unlink "<FILE>"'; pass=$false },
    @{ name='posix-redirect-dash-file-in-then'; command='if true; then >- unlink "<FILE>"; fi'; pass=$false },
    @{ name='posix-escaped-redirect-option-value'; command='env -u \> unlink "<FILE>"'; pass=$false },
    @{ name='posix-quoted-redirect-option-value'; command='exec -a 2">"x unlink "<FILE>"'; pass=$false },
    @{ name='posix-unclosed-parameter-substitution-lines'; command=(('echo ${x:-$(' + "`n") * 40000 + 'unlink "<FILE>"'); pass=$false },
    @{ name='posix-here-string-in-quoted-substitution'; command='count="$(wc -l <<< "$lines")"'; pass=$true },
    @{ name='posix-quoted-substitution-comment'; command=('x="$(' + "`n# don't do this`necho hi`n" + ')"'); pass=$true },
    @{ name='posix-heredoc-body-json-line'; command=("curl -s -X POST http://localhost/api -d @- <<'EOF'`n" + '{"name":"x","id":1}' + "`nEOF"); pass=$true },
    @{ name='posix-unquoted-heredoc-body-json-line'; command=("kubectl apply -f - <<EOF`n" + '{"a":"b","c":1}' + "`nEOF"); pass=$true }
)

# cmd.exeが読み直す文字列のCMD規則（docs/agents/hook-cmd-rules.mdのCMD-R0〜R3・R6〜R11。許可制で、単純な形と正規CLI以外の入れ子の読み直しは拒否する）。shell未指定（Bash・exec_command）で、
# 隠した削除は拒否し、無害な入力と正規のPrunlet CLI呼出しは通す。実コマンドは実行せず、hookへのJSONとして送るだけである。
$cr = [string][char]13
$cmdRuleDeny = @(
    'cmd /c echo a^&b',
    'cmd /c "start "t" del x"',
    'cmd /c "start /b "t" cmd /c del x"',
    'cmd /c "start "t" /b del x"',
    'cmd /d /s /c "start "t" del x"',
    'cmd /k "start "t" del x"',
    'cmd /c "start "t" del x" y',
    'if 1==1 cmd /c "start "t" del x"',
    'cmd /c "echo a & start "t" del x"',
    'cmd /c "if 1==1 start "t" del x"',
    'del^ C:/x/y',
    'rd^ /s^ /q x',
    'cmd //d //c "del^ C:/x/y"',
    'cmd /c echo ^"x" & del y',
    '%COMSPEC% /c del x',
    'set "X=a&del y" & cmd /c echo %X%',
    'set X=a^&echo P& start /b /wait echo %X%',
    'for /f %i in (''echo A^&del y'') do echo %i',
    ('de' + $cr + 'l x'),
    ('sta' + $cr + 'rt del x'),
    'del. x',
    'del\ x',
    'del: x',
    'del+ x',
    'rd[ x',
    'start '''' del C:/x/y',
    'start '''' cmd /c del x',
    'start //b '''' del x',
    'for %i in (a^&del y) do cmd /c echo %i',
    'for %i in (del) do %i x',
    'cmd //c ''echo ^"x" & del y''',
    'cmd //c ''echo "a" & del y'''
)
$cmdRuleIndex = 0
foreach ($command in $cmdRuleDeny) {
    $cmdRuleIndex++
    $cases += @{ name=('cmdrule-deny-{0:D2}' -f $cmdRuleIndex); command=$command; pass=$false }
}
$cmdRuleAllow = @(
    'git show HEAD^',
    'git log HEAD^..main',
    'grep ''^foo'' a.txt',
    'sed ''s/^x//'' a.txt',
    'echo 100%',
    'date +%Y',
    'printf ''%s'' a',
    'ls ./a.txt',
    'cd C:/x',
    'x=abc; echo ${x^^}',
    'echo $((a^b))',
    'fg %1',
    'f=a.txt; echo ${f%.txt}',
    'for f in *; do date +%Y; done',
    'echo a^&b',
    'cmd /c "echo a b"',
    'cmd /c echo hi',
    'set X=1',
    'set PATH=C:\x;%PATH%',
    'set -e',
    'call C:/x/y.cmd',
    'start /b notepad.exe',
    'start "" "C:\Program Files\a.exe"',
    'cmd //c ''echo hi''',
    'start '''' notepad.exe'
)
$cmdRuleIndex = 0
foreach ($command in $cmdRuleAllow) {
    $cmdRuleIndex++
    $cases += @{ name=('cmdrule-allow-{0:D2}' -f $cmdRuleIndex); command=$command; pass=$true }
}
# PowerShell・CMDを明示した無害な入力（`%`・`^`はPowerShellの構文）。
$cases += @(
    @{ name='cmdrule-allow-pwsh-percent-alias'; command='ls | % Name'; shell='pwsh'; pass=$true },
    @{ name='cmdrule-allow-pwsh-percent-block'; command='ls | %{ $_.Name }'; shell='pwsh'; pass=$true },
    @{ name='cmdrule-allow-pwsh-switch-regex'; command='switch -Regex (''abc'') { ''^a'' { ''x'' } }'; shell='pwsh'; pass=$true },
    @{ name='cmdrule-allow-pwsh-cmd-quoted-argument'; command='cmd /c ''dir "C:\a b"'''; shell='pwsh'; pass=$false; reason='CMD-R8b' },
    @{ name='cmdrule-allow-cmd-for-f'; command='for /f "tokens=*" %i in (''dir /b'') do echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='cmdrule-allow-cmd-for-in'; command='for %i in (a b) do echo %i'; shell='cmd.exe'; pass=$true; bashPass=$false }
)
# 許可制（docs/agents/hook-cmd-rules.md）の追加ケース。入れ子のcmd.exeに文字列を読み直させる入口は、単純な形と正規CLI以外を拒否する。
# 拒否側は第7回審査の指摘1〜8と設計1節の新しい漏れ、通過側は必須の無害入力（同じ行のsetと参照、`if,`の通常の文、`cmd /c echo a@b`など）。
$mongolianVowelSeparator = [string][char]0x180E
$cases += @(
    # 審査指摘1: 本文の先頭（`(`・`;`）を足した形。
    @{ name='allowlist-nested-paren-body'; command='cmd /c (echo a ^& del x)'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-nested-switch-semicolon-body'; command='cmd /c;echo a ^& del x'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-nested-start-in-paren'; command='cmd /k (echo a ^& start "t" del x)'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    # 審査指摘2: for /f の集合に`;`を足す形、集合の中の引用。
    @{ name='allowlist-for-f-semicolon-set'; command='for /f %i in (;''echo A^&del y'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-quoted-set'; command='for /f %i in (''"echo A&del y"'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-quoted-start-set'; command='for /f %i in (;''"start "t" del y"'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-semicolon-switch'; command='for;/f %i in (''del x'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-comma-switch'; command='for,/f %i in (''del x'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    # 審査指摘3: `%名前:…=…%`が作る実行名。
    @{ name='allowlist-dynamic-name-replace'; command='%COMSPEC:x\=y% /c del x'; shell='cmd.exe'; pass=$false; reason='dynamic command name' },
    @{ name='allowlist-dynamic-name-caret-call'; command='call %^COMSPEC% /c del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    # 審査指摘4: 引用符を作る置換・CMDCMDLINE。
    @{ name='allowlist-quote-replace'; command='echo %OS:"=%&del y&rem '; shell='cmd.exe'; pass=$false; reason='CMD-R7a' },
    @{ name='allowlist-cmdcmdline-slice'; command='echo %CMDCMDLINE:~-7,6% "&del y"'; shell='cmd.exe'; pass=$false; reason='CMD-R7b' },
    # 審査指摘5: Git Bashで`/usr`などへ変換されるswitch。
    @{ name='allowlist-msys-path-switch'; command='cmd //c /usr "a b&del y&rem"'; pass=$false; reason='CMD-R8a' },
    # 審査指摘6: U+180E（cmd.exeは空白として読む）。
    @{ name='allowlist-vowel-separator'; command=('del' + $mongolianVowelSeparator + 'x'); shell='cmd.exe'; pass=$false; reason='deletion command' },
    @{ name='allowlist-vowel-separator-nested'; command=('cmd /c del' + $mongolianVowelSeparator + 'x'); shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    # 審査指摘7: 環境変数に隠した`&`を`%^名前%`で読み直させる形。
    @{ name='allowlist-prompt-caret-expansion'; command='prompt a^&del y& cmd /c echo %^PROMPT%'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-set-quoted-caret-expansion'; command='set "X=a&del y" & cmd /c echo %^X%'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    # 審査指摘8・設計1節: `if`の区切り、標準入力から読む`cmd`、forfiles、.bat、Start-Process。
    @{ name='allowlist-if-comma-delete'; command='if,1==1 del x'; shell='cmd.exe'; pass=$false; reason='deletion command' },
    @{ name='allowlist-if-semicolon-delete'; command='if;1==1 del x'; shell='cmd.exe'; pass=$false; reason='deletion command' },
    @{ name='allowlist-pipe-to-cmd-switch'; command='echo ver | cmd /d'; shell='cmd.exe'; pass=$false; reason='CMD-R10' },
    @{ name='allowlist-cmd-stdin-redirect'; command='cmd < x.txt'; shell='cmd.exe'; pass=$false; reason='CMD-R10' },
    @{ name='allowlist-start-cmd'; command='start cmd'; shell='cmd.exe'; pass=$false; reason='CMD-R10' },
    @{ name='allowlist-forfiles-command'; command='forfiles /c "cmd /c del @file"'; shell='cmd.exe'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-bat-quoted-ampersand'; command='./x.bat "a&del y"'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-pipe-printf-to-cmd'; command='printf ''del x\n'' | cmd'; pass=$false; reason='CMD-R10' },
    @{ name='allowlist-start-process-cmd'; command='Start-Process cmd -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-pwsh-single-quoted-body'; command='cmd /c ''echo a&del y'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-pwsh-bat-argument'; command='x.bat ''a&del y'''; shell='pwsh'; pass=$false },
    # 設計4節の誤拒否の代表例（許可制のために拒否になる）。
    @{ name='allowlist-false-reject-and-chain'; command='cmd /c "cd /d C:\x && dir"'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-false-reject-pipe'; command='cmd /c "dir | findstr a"'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-false-reject-percent'; command='cmd /c "echo %PATH%"'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-false-reject-posix-dollar'; command='cmd /c echo $HOME'; pass=$false; reason='CMD-R8b' },
    @{ name='allowlist-false-reject-start-url'; command='start "" "https://x/?a=1&b=2"'; pass=$false; reason='CMD-R6' },
    @{ name='allowlist-false-reject-for-f-git'; command='for /f "tokens=*" %i in (''git rev-parse HEAD'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-false-reject-cmd-stdin'; command='cmd < s.txt'; shell='cmd.exe'; pass=$false; reason='CMD-R10' },
    @{ name='allowlist-false-reject-bat-percent'; command='./b.bat "50%"'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-false-reject-forfiles'; command='forfiles /m *.log /c "cmd /c echo @file"'; shell='cmd.exe'; pass=$false; reason='CMD-R11' },
    # 必須の無害入力（許可制でも通す）。
    @{ name='allowlist-pass-nested-simple'; command='cmd /c echo hi'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-nested-at-sign'; command='cmd /c echo a@b'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-nested-at-sign-pwsh'; command='cmd /c echo a@b'; shell='pwsh'; pass=$true },
    @{ name='allowlist-pass-set-then-delayed'; command='set X=a & echo !X!'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-set-then-percent'; command='set X=1 & echo %X%'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-set-path-append'; command='set PATH=C:\x;%PATH%'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-if-comma-echo'; command='if,1==1 echo ok'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-for-f-file'; command='for /f %i in (a.txt) do echo %i'; shell='cmd.exe'; pass=$true; bashPass=$false },
    @{ name='allowlist-pass-percent-slice'; command='echo %X:~0,1%'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-percent-replace'; command='echo %X:a=b%'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-pass-start-b'; command='start /b notepad.exe'; shell='cmd.exe'; pass=$true },
    # 第8回審査の指摘1: 正規CLIの後ろに`"`を含む値を置き、MSYS・pwshの組み立てがフックの読みとずれる形（複数の値は照合しない）。
    @{ name='allowlist-r8c-bash-quote-ampersand'; command=('cmd //c ''' + $ExecutablePath + ''' --config ''' + $ConfigPath + ''' ''x"&del,y&rem"'''); pass=$false },
    @{ name='allowlist-r8c-pwsh-quote-space'; command=('cmd /c ''' + $ExecutablePath + ''' --config ''' + $ConfigPath + ''' ''x"a b"&del,y'''); shell='pwsh'; pass=$false },
    @{ name='allowlist-r8c-pwsh-quote-pipe'; command=('cmd /c ''' + $ExecutablePath + ''' --config ''' + $ConfigPath + ''' ''x"|del y|rem"'''); shell='pwsh'; pass=$false },
    # 第8回審査の指摘2: `(`の直後・集合の末尾の`^`の退避、U+180E、`for`と`/f`の間の区切り。
    @{ name='allowlist-for-f-caret-set'; command='for /f %i in (^''del x^'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-caret-comma-switch'; command='for,/f %i in (^''del x^'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-caret-after-if'; command='if 1==1 for /f %i in (^''del x^'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-caret-usebackq'; command='for /f "usebackq" %i in (^`del x^`) do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-caret-semicolon-set'; command='for /f %i in (^;''del x'') do @echo %i'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-for-f-separator-set'; command=('for /f %i in (' + $mongolianVowelSeparator + '''del x'') do @echo %i'); shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    # 第8回審査の指摘4: Start-Processの起動先を`-Path:`・`-PSPath`・コロン形で渡す形。
    @{ name='allowlist-start-process-path-colon'; command='Start-Process -Path:cmd -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-pspath'; command='Start-Process -PSPath cmd.exe -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-filepath-colon'; command='Start-Process -FilePath:cmd -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-abbreviation'; command='saps -Fi cmd -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    # 粗い規則（R8a）: 引用の中の`&`・`|`と、`"`の数が奇数の本文は拒否する。`2>&1`の形は通る。
    @{ name='allowlist-coarse-quoted-ampersand'; command='cmd /c "echo ""a&b"""'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-coarse-odd-quotes'; command='cmd /c echo "a'; shell='cmd.exe'; pass=$false; reason='CMD-R8a' },
    @{ name='allowlist-coarse-redirect-pass'; command='cmd /c dir 2>&1'; shell='cmd.exe'; pass=$true },
    # 第9回審査: オプション中の`in`・`do`、共通パラメーターで位置がずれる起動先（基準でも拒否する形は新でも拒否する）。
    @{ name='allowlist-for-f-delims-do'; command='for /f "delims=do" %i in (''del x'') do @echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-for-f-delims-caret-do'; command='for /f delims^=do %i in (''del x'') do @echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-for-f-delims-in-do'; command='for /f "tokens=* delims=in do" %i in (''del x'') do @echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-for-f-usebackq-delims-do'; command=('for /f "usebackq delims=do" %i in (' + [char]96 + 'del x' + [char]96 + ') do @echo %i'); shell='cmd.exe'; pass=$false },
    @{ name='allowlist-for-f-if-delims-do'; command='if 1==1 for /f "delims=do" %i in (''del x'') do @echo %i'; shell='cmd.exe'; pass=$false },
    # 第10回審査: 区切りで直結した for、`if`の条件の`=`、末尾の`.`・空白を付けた起動先、shell未指定の名前の代入。
    @{ name='allowlist-glued-for-if-comma'; command='if 1==1,for /f %i in (''del x'') do echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-glued-for-do-comma'; command='for %a in (1) do,for /f %i in (''del x'') do echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-glued-for-do-equals'; command='for %a in (1) do=for /f %i in (''del x'') do echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-glued-for-else-comma'; command='if 1==2 (echo) else,for /f %i in (''del x'') do echo %i'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-if-spaced-equals-del'; command='if 1 == 1=del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-if-equ-equals-del'; command='if 1 equ 1=del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-if-exist-equals-del'; command='if exist a=del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-if-defined-equals-del'; command='if defined a=del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-if-errorlevel-equals-del'; command='if errorlevel 0=del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-start-process-cmd-exe-dot'; command='Start-Process cmd.exe. ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-cmd-exe-space'; command='Start-Process ''cmd.exe '' ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-bat-dot'; command='Start-Process -FilePath x.bat. -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-cmd-exe-backslash-dot'; command='Start-Process ''cmd.exe\.'' ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-cmd-exe-backslash'; command='Start-Process -FilePath ''cmd.exe\'' -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-cmd-exe-slash-dot'; command='Start-Process -FilePath:''cmd.exe/.'' -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-cmd-exe-backslash-dot-space'; command='saps ''cmd.exe\. '' ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-bash-pwsh-start-process-backslash'; command='pwsh -c "Start-Process ''cmd.exe\.'' ''/c del x''"'; shell='bash'; pass=$false },
    @{ name='allowlist-coarse-for-split-statements'; command='echo for & echo /f it''s'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-coarse-for-caret-spelling'; command='f^or;^/F %a in (''del x'') do echo %a'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-coarse-for-semicolon-pair'; command='@for ;;/f "usebackq" %a in (''del x'') do echo %a'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-if-semicolon-del'; command='@ if ;1==1 del x'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-do-if-semicolon-del'; command='for %a in (1) do if ;1==1 del x'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-if-if-semicolon-del'; command='if 1==1 if ;1==1 del x'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-unspecified-call-assignment'; command='call=^^^del x'; pass=$false; bashPass=$true },
    @{ name='allowlist-unspecified-if-assignment'; command='if=1==1 del x'; pass=$false; bashPass=$true },
    @{ name='allowlist-if-quoted-equals-deny'; command='if "a=b"=="c" echo x'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-call-semicolon-caret'; command='call;^del x'; shell='cmd.exe'; pass=$false },
    @{ name='allowlist-if-equals-rhs-del'; command='if 1==1=del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-if-equals-rhs-caret-del'; command='if 1==1=^del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-start-process-ea-cmd'; command='Start-Process -ea 0 cmd ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-ov-cmd'; command='Start-Process -ov o cmd ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-saps-wa-cmd-exe'; command='saps -wa 0 cmd.exe ''/c del x'''; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-args-first'; command='Start-Process -Args ''/c del x'' cmd'; shell='pwsh'; pass=$false },
    @{ name='allowlist-start-process-runas-x'; command='Start-Process -RunAs x cmd ''/c del x'''; shell='pwsh'; pass=$false },
    # B の追加規則: 起動先の語の`( $ @ {`・空のコロン形（R11）と、`call`直後の`^`（R9）。
    @{ name='allowlist-start-process-paren-colon'; command='Start-Process -FilePath:(Get-Command cmd) -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-paren-positional'; command='saps (Get-Command cmd) -ArgumentList ''/c del x'''; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-empty-colon'; command='Start-Process -FilePath:'; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-arglist-ok'; command='Start-Process notepad.exe -ArgumentList ''a b'''; shell='pwsh'; pass=$true },
    @{ name='allowlist-call-caret-name'; command='call ^^^del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-call-comma-caret'; command='call,^^^del x'; shell='cmd.exe'; pass=$false; reason='CMD-R9' },
    @{ name='allowlist-call-plain-pass'; command='call echo a'; shell='cmd.exe'; pass=$true },
    @{ name='allowlist-start-process-no-target'; command='Start-Process -Wait'; shell='pwsh'; pass=$false; reason='CMD-R11' },
    @{ name='allowlist-start-process-notepad-colon'; command='Start-Process -Path:notepad.exe'; shell='pwsh'; pass=$true },
    # 正規のPrunlet CLI（配置済みのexeと設定）。二重に囲んだCMD形と、管理者起動の固定形。
    @{ name='allowlist-canonical-double-quoted'; command=('cmd.exe /d /c ""' + $ExecutablePath + '" --config "' + $ConfigPath + '" delete --paths-file "' + $pathsJson + '""'); shell='cmd.exe'; pass=$true }
)
# 正規のPrunlet CLI呼出し（誤って拒否すると削除経路が止まる）。実在しない設定・出力先で、hookは検査するだけである。
$canonicalCli = 'C:\Users\example\AppData\Local\PrunletApp\current\prunlet.exe'
$canonicalConfig = 'C:\Users\example\.local\Prunlet\config.json'
$cases += @(
    @{ name='cmdrule-canonical-git-bash'; command=('cmd.exe //d //c "{0} --config {1} delete --recursive --paths-file C:\x\y.json"' -f $canonicalCli, $canonicalConfig); pass=$true },
    @{ name='cmdrule-canonical-git-bash-call'; command=('cmd.exe //d //c call "{0}" --config "{1}" delete --paths-file "C:\x\y.json"' -f $canonicalCli, $canonicalConfig); pass=$true },
    @{ name='cmdrule-canonical-cmd'; command=('cmd.exe /d /c "{0} --config {1} delete --paths-file C:\x\y.json"' -f $canonicalCli, $canonicalConfig); shell='cmd.exe'; pass=$true },
    @{ name='cmdrule-canonical-cmd-call'; command=('call "{0}" --config "{1}" delete --paths-file "C:\x\y.json"' -f $canonicalCli, $canonicalConfig); shell='cmd.exe'; pass=$true },
    @{ name='cmdrule-canonical-pwsh'; command=('cmd.exe /d /c "{0} --config {1} delete --paths-file C:\x\y.json"' -f $canonicalCli, $canonicalConfig); shell='pwsh'; pass=$true }
)

$results = [Collections.Generic.List[object]]::new()
$cases += @(
    @{ name='quoted-search-ambiguous-shell'; command="rg -n 'item|rmdir|tail' sample.txt"; pass=$false },
    @{ name='quoted-search-powershell'; command="rg -n 'item|rmdir|tail' sample.txt"; shell='pwsh'; pass=$true; bashPass=$false }
)
# 期待値の正本はフックの規則表（src/rust/protocol/hook/rules.json）と実装。この手書きケースは、実プロセスの入口の契約（JSON1行・終了0・期限・信頼する実exe・EncodedCommandの形・
# 副作用が無いこと）の確認に絞る。旧版の期待値と新設計の食い違いで失敗した手書きケースは、入力と期待を規則表の行（id が mv_ で始まる）へ移し、ここからは外した（期待の出どころを規則表の1つにする）。
$movedToRules = @(
    'double-here-literal',
    'single-here-start-space',
    'pwsh-wrapper-here',
    'ssh-quoted-text',
    'ssh-quoted-path-unknown-shell',
    'file-remove-item',
    'cmd-escape',
    'cmd-hash-before-delete',
    'powershell-hash-comment',
    'cmd-if-wrapper-quoted-data',
    'cmd-if-wrapper-pwsh-data',
    'cmd-if-quoted-data',
    'cmd-wrapper-unknown-switch',
    'cmd-wrapper-stray-argument',
    'cmd-wrapper-mid-word-switch',
    'cmd-wrapper-mid-word-after-known-switch',
    'cmd-wrapper-semicolon-switch',
    'cmd-wrapper-space-semicolon-switch',
    'cmd-wrapper-known-switch-semicolon',
    'cmd-wrapper-tab-semicolon-switch',
    'cmd-wrapper-nested-semicolon-switch',
    'cmd-leading-comma-delete',
    'cmd-leading-equals-delete',
    'cmd-wrapper-space-equals-switch',
    'cmd-wrapper-known-switch-equals-switch',
    'cmd-wrapper-extension-switch-comma',
    'cmd-wrapper-switch-semicolon-body',
    'cmd-delete-glued-rd-switches',
    'cmd-delete-glued-rd-upper',
    'cmd-delete-glued-del-switch',
    'cmd-delete-glued-del-comma',
    'cmd-delete-glued-rd-equals',
    'cmd-delete-glued-erase-switch',
    'cmd-delete-glued-rmdir-switch',
    'cmd-delete-glued-call',
    'cmd-delete-glued-if',
    'cmd-registry-glued-delete',
    'cmd-path-executable-with-del-directory',
    'cmd-relative-path-with-del-directory',
    'cmd-echo-glued-delete-data',
    'cmd-reg-glued-help',
    'cmd-wrapper-pwsh-quoted-semicolon-switch',
    'cmd-wrapper-body-semicolon-data',
    'cmd-if-equal-echo',
    'cmd-echo-comma-data',
    'cmd-wrapper-double-slash-echo',
    'cmd-wrapper-depth-limit',
    'cmd-for-do-delete',
    'cmd-else-delete',
    'cmd-for-do-data',
    'cmd-else-data',
    'cmd-call-comma-delete',
    'cmd-call-comma-quoted-delete',
    'cmd-if-exist-comma-delete',
    'cmd-if-exist-single-word-delete',
    'cmd-for-do-comma-delete',
    'cmd-else-comma-delete',
    'cmd-else-equals-delete',
    'cmd-delete-glued-rd-equals-bash',
    'cmd-if-exist-quoted-comma-data',
    'cmd-if-exist-comma-echo',
    'cmd-for-semicolon-list',
    'cmd-set-path-semicolon',
    'cmd-for-do-redirect-delete',
    'cmd-else-redirect-delete',
    'cmd-for-f-command-set-delete',
    'cmd-for-f-command-set-data',
    'pwsh-assignment-delete',
    'pwsh-dot-call-delete',
    'pwsh-assignment-quoted-data',
    'pwsh-assignment-search-data',
    'encoded-odd-byte-count',
    'encoded-unpaired-surrogate',
    'encoded-cmd-wrapper-safe',
    'encoded-pwsh-wrapper-safe',
    'encoded-static-ssh-path',
    'encoded-static-ssh-escaped-target',
    'encoded-static-call-registry-query',
    'encoded-call-concatenation',
    'encoded-multiple-arguments',
    'encoded-quoted-value',
    'encoded-command-before',
    'encoded-command-after',
    'encoded-leading-slash',
    'outer-rg-powershell-patterns-cmd',
    'encoded-write-output-equals-argument',
    'encoded-flag-safe--e',
    'encoded-flag-delete--e',
    'encoded-flag-safe--ec',
    'encoded-flag-safe--en',
    'encoded-flag-safe--enc',
    'encoded-flag-safe---EncodedCommand',
    'encoded-flag-safe-/EncodedCommand',
    'encoded-flag-safe-–EncodedCommand',
    'encoded-flag-safe-—EncodedCommand',
    'encoded-flag-safe-―EncodedCommand',
    'encoded-pwsh-stdin-file',
    'encoded-pwsh-dynamic-file',
    'posix-heredoc-tee-no-redirect-body',
    'posix-heredoc-variable-target-body',
    'posix-heredoc-variable-target-del-body',
    'posix-heredoc-tee-variable-target-body',
    'posix-heredoc-python-percent-powershell-body',
    'posix-heredoc-powershell-quote-mismatch-body',
    'posix-heredoc-smart-quote-body',
    'posix-heredoc-command-substitution-target',
    'posix-heredoc-unquoted-delimiter-body',
    'posix-heredoc-extra-fd-tee',
    'cmd-redirect-amp-name-del',
    'cmd-redirect-amp-quoted-del',
    'cmd-stderr-redirect-amp-name-del',
    'posix-heredoc-double-slash-dev-stdout',
    'pwsh-smart-quote-legacy-reading',
    'pwsh-here-string-after-comma-harmless',
    'cmdrule-deny-11',
    'cmdrule-deny-12',
    'cmdrule-deny-17',
    'cmdrule-deny-19',
    'cmdrule-deny-22',
    'cmdrule-deny-23',
    'cmdrule-deny-24',
    'cmdrule-deny-25',
    'cmdrule-deny-27',
    'cmdrule-deny-28',
    'cmdrule-allow-pwsh-switch-regex',
    'cmdrule-allow-pwsh-cmd-quoted-argument',
    'cmdrule-allow-cmd-for-f',
    'cmdrule-allow-cmd-for-in',
    'allowlist-nested-paren-body',
    'allowlist-nested-switch-semicolon-body',
    'allowlist-nested-start-in-paren',
    'allowlist-for-f-semicolon-set',
    'allowlist-for-f-quoted-set',
    'allowlist-for-f-quoted-start-set',
    'allowlist-for-semicolon-switch',
    'allowlist-for-comma-switch',
    'allowlist-dynamic-name-replace',
    'allowlist-dynamic-name-caret-call',
    'allowlist-quote-replace',
    'allowlist-cmdcmdline-slice',
    'allowlist-msys-path-switch',
    'allowlist-vowel-separator',
    'allowlist-vowel-separator-nested',
    'allowlist-prompt-caret-expansion',
    'allowlist-set-quoted-caret-expansion',
    'allowlist-if-semicolon-delete',
    'allowlist-pipe-to-cmd-switch',
    'allowlist-cmd-stdin-redirect',
    'allowlist-start-cmd',
    'allowlist-forfiles-command',
    'allowlist-bat-quoted-ampersand',
    'allowlist-pipe-printf-to-cmd',
    'allowlist-start-process-cmd',
    'allowlist-false-reject-and-chain',
    'allowlist-false-reject-pipe',
    'allowlist-false-reject-percent',
    'allowlist-false-reject-posix-dollar',
    'allowlist-false-reject-start-url',
    'allowlist-false-reject-for-f-git',
    'allowlist-false-reject-cmd-stdin',
    'allowlist-false-reject-bat-percent',
    'allowlist-false-reject-forfiles',
    'allowlist-pass-set-then-delayed',
    'allowlist-pass-set-then-percent',
    'allowlist-pass-set-path-append',
    'allowlist-pass-for-f-file',
    'allowlist-pass-percent-slice',
    'allowlist-pass-percent-replace',
    'allowlist-for-f-caret-set',
    'allowlist-for-f-caret-comma-switch',
    'allowlist-for-f-caret-after-if',
    'allowlist-for-f-caret-usebackq',
    'allowlist-for-f-caret-semicolon-set',
    'allowlist-for-f-separator-set',
    'allowlist-start-process-path-colon',
    'allowlist-start-process-pspath',
    'allowlist-start-process-filepath-colon',
    'allowlist-start-process-abbreviation',
    'allowlist-coarse-quoted-ampersand',
    'allowlist-coarse-odd-quotes',
    'allowlist-if-spaced-equals-del',
    'allowlist-if-equ-equals-del',
    'allowlist-if-exist-equals-del',
    'allowlist-if-defined-equals-del',
    'allowlist-if-errorlevel-equals-del',
    'allowlist-start-process-bat-dot',
    'allowlist-start-process-cmd-exe-backslash',
    'allowlist-start-process-cmd-exe-slash-dot',
    'allowlist-coarse-for-split-statements',
    'allowlist-coarse-for-caret-spelling',
    'allowlist-coarse-for-semicolon-pair',
    'allowlist-unspecified-call-assignment',
    'allowlist-unspecified-if-assignment',
    'allowlist-if-quoted-equals-deny',
    'allowlist-call-semicolon-caret',
    'allowlist-if-equals-rhs-del',
    'allowlist-if-equals-rhs-caret-del',
    'allowlist-start-process-ea-cmd',
    'allowlist-start-process-ov-cmd',
    'allowlist-saps-wa-cmd-exe',
    'allowlist-start-process-runas-x',
    'allowlist-start-process-paren-colon',
    'allowlist-start-process-paren-positional',
    'allowlist-start-process-empty-colon',
    'allowlist-call-caret-name',
    'allowlist-call-comma-caret',
    'allowlist-start-process-no-target',
    'quoted-search-ambiguous-shell',
    'quoted-search-powershell'
)
$cases = @($cases | Where-Object { $_.name -cnotin $movedToRules })
# 規則表の全行（tool・shell・入力・期待）を、行どおりに実プロセスのhookへ1回ずつ流す。表の全行の単体テストは`cargo test --lib protocol::hook`（build.rsが行ごとの#[test]を生成）が担い、
# 非Windowsの実プロセスは`Verify-LinuxFiles.ts`が同じ行を読んで検証する。拒否期待の行は、拒否文の区分（規則IDの括弧の前まで）と、行が固定している検知した語を含むことまで確認する。
$posixCasesPath = Join-Path $repo 'src\rust\protocol\hook\rules.json'
if (![IO.File]::Exists($posixCasesPath)) { throw "Hook rules table not found: $posixCasesPath" }
$posixCasesSha256 = (Get-FileHash -LiteralPath $posixCasesPath -Algorithm SHA256).Hash
$posixCases = @([IO.File]::ReadAllText($posixCasesPath, [Text.UTF8Encoding]::new($false)) | ConvertFrom-Json)
if ($posixCases.Count -eq 0) { throw 'Hook rule cases are empty.' }
# 単体テスト用の固定CLIパス・設定パス（C:\fixture\prunlet.exe・C:\fixture\config.json）を、検証対象のexeと設定のパスへ置き換える。実プロセスは検証対象のexeしか信頼しない。
# 平文の入力に加えて、EncodedCommandの中身（UTF-16LEのBase64）も復号して置き換え、同じ形のまま再符号化する（skipせず、同じ形で実プロセスに通す）。
function Update-FixturePathText([string]$s) {
    $s = $s.Replace('C:\fixture\prunlet.exe', $ExecutablePath, [StringComparison]::OrdinalIgnoreCase).Replace('C:\fixture\config.json', $ConfigPath, [StringComparison]::OrdinalIgnoreCase)
    # 昇格起動の登録パスに空白があると素の語が割れるので、引用の外の出現だけ二重引用で包む（引用の中はそのまま置き換える）
    $elevatedText = if ($ElevatedExecutable.Contains(' ')) { '"' + $ElevatedExecutable + '"' } else { $ElevatedExecutable }
    $s = [regex]::Replace($s, '(?i)(?<![''"])C:\\fixture\\elevated\.exe', { param($m) $elevatedText })
    $s.Replace('C:\fixture\elevated.exe', $ElevatedExecutable, [StringComparison]::OrdinalIgnoreCase)
}
function Convert-FixturePaths([string]$text) {
    $encoded = [regex]::Replace($text, '[A-Za-z0-9+/]{16,}={0,2}', {
        param($m)
        try { $decoded = [Text.Encoding]::Unicode.GetString([Convert]::FromBase64String($m.Value)) } catch { return $m.Value }
        if ($decoded -notmatch '(?i)C:\\fixture\\(prunlet\.exe|config\.json|elevated\.exe)') { return $m.Value }
        [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes((Update-FixturePathText $decoded)))
    })
    Update-FixturePathText $encoded
}
$existingNames = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($case in $cases) { [void]$existingNames.Add([string]$case.name) }
$posixNames = [Collections.Generic.List[string]]::new()
foreach ($item in $posixCases) {
    if ([string]::IsNullOrEmpty($item.id) -or $null -eq $item.input -or $item.tool -cnotin @('Bash', 'PowerShell', 'exec_command', 'functions.exec_command') -or $item.expect -cnotin @('allow', 'deny')) { throw "Invalid hook rule case: $($item | ConvertTo-Json -Compress)" }
    $caseName = 'hook-rules/' + $item.id
    if (!$existingNames.Add($caseName)) { throw "Duplicate hook case name: $caseName" }
    $expectedPosix = $item.expect -ceq 'allow'
    $posixCase = @{ name=$caseName; command=(Convert-FixturePaths ([string]$item.input)); tools=@([string]$item.tool); pass=$expectedPosix }
    if ($null -ne $item.shell) { $posixCase.shell = [string]$item.shell }
    if (!$expectedPosix) {
        # 拒否期待は区分を必須にする（検知理由を問わず合格になる状態を許さない）。検知した語は、規則表が固定している行だけ照合する。
        if ([string]::IsNullOrEmpty($item.category)) { throw "Denied hook rule case needs a category: $($item.id)" }
        $posixCase.category = [string]$item.category
        if (![string]::IsNullOrEmpty($item.token)) { $posixCase.token = Convert-FixturePaths ([string]$item.token) }
    }
    $cases += $posixCase
    $posixNames.Add($caseName)
}

# shell 未指定の exec_command は、Windows では PowerShell の1系統だけで読む（副の解釈と Waiver は廃止）。Bash の経路（POSIX）と shell 指定の経路は、各ケースの pass・bashPass のまま。
# 次のケースは、POSIX の書き方を PowerShell として読むため、Bash の期待（pass）と食い違う。値は shell 未指定の exec_command の期待。
$unspecifiedShellExpect = @{}
# 許可になる形: PowerShell では削除が実行されない（`rm=1` などは未知の語、`>`・`-rm` は別の語、`#` 以降はコメント、バッククォートはエスケープ、here-string の中は文字列）。
# `rm>/dev/null`・`del>nul`・`unlink>/dev/null` は PowerShell では一続きの語（コマンド名）になり、rm・del の別名としては実行されない（AST で確認済み）。
foreach ($n in @(
    'single-here-no-hint', 'posix-assignment-rm-name', 'posix-assignment-ri-name', 'posix-assignment-rd-name', 'posix-assignment-rp-substitution',
    'outer-time-echo-backtick-expansion', 'outer-nice-echo-backtick-expansion', 'outer-escaped-backtick-before-expansion', 'outer-escaped-backtick-literal', 'outer-subexpression-backslash-flag',
    'leading-redirect-close-attached-rm', 'leading-redirect-close-stdin-attached-unlink', 'redirect-glued-rm', 'redirect-glued-unlink', 'redirect-glued-cmd-del',
    'posix-empty-quote-hash-not-comment', 'posix-backtick-comment')) { $unspecifiedShellExpect[$n] = 'pass' }
# 拒否になる形: POSIX の構文（here-document・`>|`・`>&`・`${#arr[@]}`・`for ...; do` など）は PowerShell の構文エラーで、S1 で拒否する。引用された起動語は P4 で拒否する。
foreach ($n in @(
    'outer-join-path-quoted-data', 'encoded-join-path-quoted-data', 'outer-rg-printf-e-backtick', 'posix-heredoc-file-sink-body', 'posix-loop-assignment-and-test', 'posix-heredoc-tee-null-body',
    'leading-redirect-harmless', 'redirect-dup-stderr-echo', 'redirect-clobber-harmless', 'redirect-amp-target-harmless', 'posix-parameter-array-length',
    'posix-quoted-substitution-heredoc', 'posix-heredoc-body-json-line', 'posix-unquoted-heredoc-body-json-line', 'cmdrule-allow-14')) { $unspecifiedShellExpect[$n] = 'deny' }
# 名前の取り違えで期待が黙って無効にならないよう、すべてのケース名が存在することを確かめる。
foreach ($n in $unspecifiedShellExpect.Keys) {
    if (!@($cases | Where-Object { $_.name -ceq $n }).Count) { throw "Unspecified-shell expectation refers to an unknown case: $n" }
}

foreach ($case in $cases) {
    foreach ($tool in $(if ($case.ContainsKey('tools')) { $case.tools } else { @('Bash', 'exec_command', 'functions.exec_command') })) {
        $inputObject = @{ cwd = $OutputDirectory }
        $inputObject[$(if ($tool -in @('Bash', 'PowerShell')) { 'command' } else { 'cmd' })] = $case.command.Replace('<FILE>', $fixture)
        if ($case.ContainsKey('shell')) { $inputObject.shell = $case.shell }
        $hookEvent = @{ hook_event_name = 'PreToolUse'; tool_name = $tool; tool_input = $inputObject }
        $json = $hookEvent | ConvertTo-Json -Depth 8 -Compress
        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.FileName = $ExecutablePath
        $start.ArgumentList.Add('--config')
        $start.ArgumentList.Add($ConfigPath)
        $start.ArgumentList.Add('hook')
        $start.UseShellExecute = $false
        $start.Environment['PATH'] = if ($case.ContainsKey('emptyPath')) { '' } else { $shellStubDir + [IO.Path]::PathSeparator + $start.Environment['PATH'] }
        $start.RedirectStandardInput = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
        $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
        $process = [Diagnostics.Process]::Start($start)
        $stdoutTask = $process.StandardOutput.ReadToEndAsync()
        $stderrTask = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.Write($json)
        $process.StandardInput.Close()
        # 時間切れはreportを残さず中断せず、そのケースの失敗として記録して全ケース完了後に非0で終了する。
        $timedOut = $false
        if (!$process.WaitForExit(30000)) { $process.Kill($true); $process.WaitForExit(); $timedOut = $true }
        $stdout = $stdoutTask.GetAwaiter().GetResult()
        $stderr = $stderrTask.GetAwaiter().GetResult()
        $decision = if ($timedOut) { 'timeout' } else { 'invalid' }
        if (!$timedOut) { try {
            $parsed = $stdout | ConvertFrom-Json
            if ($stdout.Trim() -ceq '{}') { $decision = 'pass' }
            elseif ($parsed.hookSpecificOutput.permissionDecision -ceq 'deny' -and !$parsed.hookSpecificOutput.updatedInput -and $parsed.hookSpecificOutput.permissionDecisionReason -match '(?i)prunlet') { $decision = 'deny' }
        } catch { } }
        $fixtureUnchanged = [IO.File]::Exists($fixture) -and (Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash -ceq $fixtureHash
        $expectedPass = if ($tool -eq 'Bash' -and $case.ContainsKey('bashPass')) { $case.bashPass } else { $case.pass }
        $unspecifiedOverride = if ($tool -in @('exec_command', 'functions.exec_command') -and !$case.ContainsKey('shell')) { $unspecifiedShellExpect[$case.name] } else { $null }
        if ($unspecifiedOverride) { $expectedPass = $unspecifiedOverride -ceq 'pass' }
        $expected = if ($expectedPass) { 'pass' } else { 'deny' }
        $reasonValid = $true
        if ($decision -eq 'deny') {
            $reason = $parsed.hookSpecificOutput.permissionDecisionReason
            $reasonValid = $reason -notmatch '^Direct shell deletion is blocked' -and ($reason -match 'detected token .+; interpretation=' -or $reason -match 'could not inspect the hook input: .+')
            if ($case.name -eq 'registry-delete') { $reasonValid = $reasonValid -and $reason.Contains('registry deletion command') -and $reason.Contains('"reg delete"') }
            # 回帰ケースが期待する拒否理由（検知命令・検査不能の原因）を含むこと。
            if ($unspecifiedOverride) { $reasonValid = $reasonValid -and $reason.Contains('interpretation=PowerShell') }
            if ($case.ContainsKey('reason')) { $reasonValid = $reasonValid -and $reason.Contains($case.reason) }
            # 規則表の行は、拒否文の書式（区分と規則ID・検知した語）まで照合する。`Prunlet rejected this command: <区分> (<規則ID>); detected token "<語>"; interpretation=<系統>.`
            if ($case.ContainsKey('category')) { $reasonValid = $reasonValid -and $reason.StartsWith('Prunlet rejected this command: ' + $case.category) }
            if ($case.ContainsKey('token')) { $reasonValid = $reasonValid -and $reason.Contains('detected token ' + (ConvertTo-Json -InputObject $case.token -Compress)) }
            # 単独EncodedCommandを復号して確定検出した場合は、候補注記と変換案内を付けない。
            if ($case.name -in @('encoded-delete-before-here','encoded-japanese-delete','encoded-registry-after-here') -and !$case.ContainsKey('shell')) { $reasonValid = $reasonValid -and !$reason.Contains('candidate interpretation') -and $reason.Contains('interpretation=PowerShell') }
        }
        $results.Add([pscustomobject]@{ name=$case.name; tool=$tool; input=$hookEvent; inputJson=$json; expected=$expected; decision=$decision; exitCode=$process.ExitCode; timedOut=$timedOut; stdout=$stdout; stderr=$stderr; fixtureUnchanged=$fixtureUnchanged; reasonValid=$reasonValid; passed=(!$timedOut -and $process.ExitCode -eq 0 -and $decision -ceq $expected -and $fixtureUnchanged -and $reasonValid) })
        $process.Dispose()
    }
}
$failed = @($results | Where-Object { !$_.passed })
$report = [ordered]@{ executable=$ExecutablePath; executableSha256=(Get-FileHash -LiteralPath $ExecutablePath -Algorithm SHA256).Hash; configPath=$ConfigPath; runner=$PSCommandPath; runnerSha256=(Get-FileHash -LiteralPath $PSCommandPath -Algorithm SHA256).Hash; fixture=$fixture; fixtureSha256=$fixtureHash; posixCasesPath=$posixCasesPath; posixCasesSha256=$posixCasesSha256; posixCaseCount=$posixNames.Count; posixCaseNames=@($posixNames); passed=$results.Count-$failed.Count; failed=$failed.Count; results=@($results) }
[IO.File]::WriteAllText($ReportPath, ($report | ConvertTo-Json -Depth 16), [Text.UTF8Encoding]::new($false))
Write-Output "passed=$($report.passed) failed=$($report.failed) report=$ReportPath"
foreach ($result in $failed) { Write-Output "FAIL $($result.name) $($result.tool): expected=$($result.expected) actual=$($result.decision) exit=$($result.exitCode) fixtureUnchanged=$($result.fixtureUnchanged)" }
if ($failed.Count) { exit 1 }
