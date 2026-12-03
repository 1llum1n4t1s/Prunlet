using namespace System.Management.Automation.Language
using namespace System.IO.Pipes
# Prunlet フックの PowerShell 解析器（常駐）。公式の Parser で AST を取り、判定表へ渡すコマンド・メソッドの事象を1行 JSON で返す。
# 規則の判定は Rust 側にある。ここは「何が実行されうるか」の事実（静的な値・動的な部分・入れ子・定数伝播）だけを出す。
# 規約版: v1（この文字列がパイプ名の hash に入るため、出力の形を変えたら版を上げる）
$ErrorActionPreference = 'Stop'
$Sentinel = [string][char]0xE000
$Esc = @{ '0' = [char]0; 'a' = [char]7; 'b' = [char]8; 'f' = [char]12; 'n' = [char]10; 'r' = [char]13; 't' = [char]9; 'v' = [char]11 }
$Nest = @([IfStatementAst], [WhileStatementAst], [DoWhileStatementAst], [DoUntilStatementAst], [ForStatementAst], [ForEachStatementAst],
  [SwitchStatementAst], [TryStatementAst], [TrapStatementAst], [FunctionDefinitionAst], [ScriptBlockExpressionAst], [PipelineChainAst], [TernaryExpressionAst])
# 変数を書き換えうる構文・コマンドが1つでもあれば、定数伝播をすべて諦める
# 短い別名（set など）は単語として独立したときだけ数える。Set-Location・set-color-scheme のようなハイフン続きは別の語
$TaintWords = '(?i)variable|\[ref\]|sessionstate|(?<![-\w])(sv|nv|set|rv|clv)(?![-\w])'
$BadMethods = '^(delete.*|invokescript|addscript|invokecommand|newscriptblock|getmethod|getmethods|invokemember|invokeverb|addcommand|addstatement|addargument|addparameter|addparameters|createpipeline|createnestedpipeline)$'
# 共通パラメーター（別名と前方一致を含む）。値の変数名を書き換えるので、代入と同じく定数伝播から外す
$VarParams = @('outvariable', 'pipelinevariable', 'errorvariable', 'warningvariable', 'informationvariable')
$VarParamAliases = @('ov', 'pv', 'ev', 'wv', 'iv')
# 名前（メソッド名・メンバー名）を文字列で受け取るコマンド。値を実在のメソッドの検査（S5）へ通す
$MemberCmds = @('foreach-object', 'foreach', '%')
$MethodCmds = @('invoke-cimmethod', 'icim', 'invoke-wmimethod', 'iwmi')

function Dyn([string]$why) { @{ t = $Sentinel; s = $false; w = $why } }
function Lit([string]$v) { @{ t = $v; s = $true; w = $null } }

# 二重引用の文字列の退避（`n など）と "" を解く
function Unesc([string]$x, [bool]$quoted) {
  $sb = [Text.StringBuilder]::new()
  for ($i = 0; $i -lt $x.Length; $i++) {
    $c = $x[$i]
    if ($c -eq '`') {
      $i++
      if ($i -lt $x.Length) { $n = [string]$x[$i]; if ($Esc.ContainsKey($n)) { [void]$sb.Append($Esc[$n]) } else { [void]$sb.Append($n) } }
    } elseif ($quoted -and $c -eq '"' -and $i + 1 -lt $x.Length -and $x[$i + 1] -eq '"') {
      [void]$sb.Append('"'); $i++
    } else { [void]$sb.Append($c) }
  }
  $sb.ToString()
}

function VarName($v) {
  $n = $v.VariablePath.UserPath
  if ($n -match '^(?i:script|global|local|private|using):(.*)$') { $n = $Matches[1] }
  $n.ToLowerInvariant()
}

function Nested($ast) {
  for ($p = $ast.Parent; $p; $p = $p.Parent) {
    foreach ($t in $Nest) { if ($t.IsInstanceOfType($p)) { return $true } }
    if ($p -is [NamedBlockAst] -and -not $p.Unnamed) { return $true }
    if ($p -is [BinaryExpressionAst] -and "$($p.Operator)" -in 'And', 'Or', 'QuestionQuestion') { return $true }
  }
  $false
}

function EvAssign($asg) {
  if ($script:Busy.Contains($asg)) { return (Dyn 'cycle') }
  [void]$script:Busy.Add($asg)
  try {
    $r = $asg.Right
    if ($r -is [PipelineAst] -and $r.PipelineElements.Count -eq 1) { $r = $r.PipelineElements[0] }
    if ($r -is [CommandExpressionAst]) { return (Ev $r.Expression) }
    Dyn 'assignment value'
  } finally { [void]$script:Busy.Remove($asg) }
}

function EvVar($v) {
  if ($v.Splatted) { return (Dyn 'splat') }
  $n = VarName $v
  if ($n -eq 'null') { return (Lit '') }
  if ($script:AllTaint -or $n.Contains(':') -or $script:Taint.Contains($n) -or -not $script:Assigns.ContainsKey($n)) { return (Dyn "variable `$$n") }
  $list = $script:Assigns[$n]
  $at = $v.Extent.StartOffset
  if (-not ($list | Where-Object { $_.Nested }) -and -not (Nested $v)) {
    $last = $list | Where-Object { $_.End -le $at } | Select-Object -Last 1
    if (-not $last) { return (Dyn "variable `$$n") }
    return (EvAssign $last.Ast)
  }
  # 入れ子・ループ・関数が絡む変数は、すべての代入が同じ静的値のときだけ使う
  $vals = @($list | ForEach-Object { EvAssign $_.Ast })
  if ($vals.Count -gt 0 -and -not ($vals | Where-Object { -not $_.s }) -and @($vals | ForEach-Object { $_.t } | Select-Object -Unique).Count -eq 1) { return $vals[0] }
  Dyn "variable `$$n"
}

function EvExpandable($a) {
  $text = $a.Extent.Text; $base = $a.Extent.StartOffset
  $quoted = "$($a.StringConstantType)" -eq 'DoubleQuoted'
  if ($quoted) { $pre = 1; $end = $text.Length - 1 } else {
    $pre = $text.IndexOf("`n") + 1; $end = $text.Length - 2
    if ($end -gt 0 -and $text[$end - 1] -eq "`n") { $end--; if ($end -gt 0 -and $text[$end - 1] -eq "`r") { $end-- } }
  }
  $out = [Text.StringBuilder]::new(); $stat = $true; $why = $null; $cur = $pre
  foreach ($n in ($a.NestedExpressions | Sort-Object { $_.Extent.StartOffset })) {
    $s = $n.Extent.StartOffset - $base
    if ($s -lt $cur) { continue }
    [void]$out.Append((Unesc $text.Substring($cur, $s - $cur) $quoted))
    $piece = if ($n -is [VariableExpressionAst]) { Ev $n } else { Dyn 'subexpression' }
    [void]$out.Append($piece.t); if (-not $piece.s) { $stat = $false; $why = $piece.w }
    $cur = $n.Extent.EndOffset - $base
  }
  if ($end -gt $cur) { [void]$out.Append((Unesc $text.Substring($cur, $end - $cur) $quoted)) }
  @{ t = $out.ToString(); s = $stat; w = $why }
}

# 式 → @{t=テンプレート（動的な部分は番兵）; s=全体が静的か; w=動的な理由}
function Ev($a) {
  if ($a -is [StringConstantExpressionAst]) { return (Lit $a.Value) }
  if ($a -is [ConstantExpressionAst]) { return (Lit $a.Extent.Text) }
  if ($a -is [ExpandableStringExpressionAst]) { return (EvExpandable $a) }
  if ($a -is [VariableExpressionAst]) { return (EvVar $a) }
  if ($a -is [ParenExpressionAst]) {
    $p = $a.Pipeline
    if ($p -is [PipelineAst] -and $p.PipelineElements.Count -eq 1 -and $p.PipelineElements[0] -is [CommandExpressionAst]) { return (Ev $p.PipelineElements[0].Expression) }
    return (Dyn 'parenthesized command')
  }
  if ($a -is [BinaryExpressionAst] -and "$($a.Operator)" -eq 'Plus') {
    $l = Ev $a.Left; $r = Ev $a.Right
    $w = if (-not $l.s) { $l.w } else { $r.w }
    return @{ t = $l.t + $r.t; s = ($l.s -and $r.s); w = $w }
  }
  if ($a -is [ScriptBlockExpressionAst]) { return (Dyn 'scriptblock') }
  Dyn $a.GetType().Name
}

function Quote($el) {
  if ($el -isnot [StringConstantExpressionAst]) { return 'o' }
  switch ("$($el.StringConstantType)") {
    'BareWord' { if ($el.Extent.Text -ceq $el.Value) { 'b' } else { 'o' } }
    'SingleQuoted' { 's' }
    default { 'o' }
  }
}

function ArgOf($el, [int]$group) {
  $e = Ev $el
  $raw = $el.Extent.Text; if ($raw.Length -gt 200) { $raw = $raw.Substring(0, 200) }
  $o = @{ t = $e.t; r = $raw; q = (Quote $el) }
  if ($e.s) { $o.s = 1 } else { $o.w = $e.w }
  if ($group -gt 0) { $o.g = $group }
  $o
}

function ArgsOf($elements) {
  $out = [Collections.Generic.List[object]]::new(); $group = 0
  foreach ($el in $elements) {
    if ($el -is [CommandParameterAst]) {
      $p = @{ t = '-' + $el.ParameterName; s = 1; r = $el.Extent.Text; p = 1; q = 'b' }
      if ($el.Argument) { $p.c = 1 }
      $out.Add($p)
      if ($el.Argument) { $out.Add((ArgOf $el.Argument 0)) }
    } elseif ($el -is [ArrayLiteralAst]) {
      $group++
      foreach ($x in $el.Elements) { $out.Add((ArgOf $x $group)) }
    } else { $out.Add((ArgOf $el 0)) }
  }
  , $out.ToArray()
}

# パイプの前段が流す本文。静的に分かれば文字列、分からなければ $null
function PrevText($el) {
  if ($el -is [CommandExpressionAst]) { $e = Ev $el.Expression; if ($e.s) { return $e.t }; return $null }
  if ($el -is [CommandAst] -and $el.CommandElements[0] -is [StringConstantExpressionAst] -and $el.CommandElements[0].Value -in 'echo', 'Write-Output') {
    $texts = @()
    foreach ($x in ($el.CommandElements | Select-Object -Skip 1)) {
      if ($x -is [CommandParameterAst]) { return $null }
      $e = Ev $x; if (-not $e.s) { return $null }; $texts += $e.t
    }
    return ($texts -join "`n")
  }
  $null
}

function CommandEvent($c) {
  $first = $c.CommandElements[0]
  if ($first -is [ScriptBlockExpressionAst]) { return $null }
  $name = ArgOf $first 0
  # `?` は Where-Object の別名で、完全一致の別名が先に解決される。ワイルドカードの名前としては扱わない
  if ($name.s -and ($name.t -match '[*?\[]') -and $name.t -ne '?') { $name.gl = 1 }
  $ev = @{ k = 'c'; n = $name; a = (ArgsOf ($c.CommandElements | Select-Object -Skip 1)); pi = 0 }
  $pl = $c.Parent
  if ($pl -is [PipelineAst]) {
    $idx = $pl.PipelineElements.IndexOf($c); $ev.pi = $idx
    if ($idx -gt 0) { $ev.so = PrevText $pl.PipelineElements[$idx - 1] }
  }
  $ev
}

function IsVarParam([string]$p) {
  $p = $p.ToLowerInvariant()
  if ($p -in $VarParamAliases) { return $true }
  $p.Length -ge 2 -and [bool]($VarParams | Where-Object { $_.StartsWith($p) })
}

# -OutVariable などが書き換える変数を、代入と同じく Taint に入れる。名前が文字列定数でなければ定数伝播をすべて諦める
function TaintVarParams($c) {
  $els = @($c.CommandElements)
  for ($i = 1; $i -lt $els.Count; $i++) {
    if ($els[$i] -isnot [CommandParameterAst] -or -not (IsVarParam $els[$i].ParameterName)) { continue }
    $val = if ($els[$i].Argument) { $els[$i].Argument } elseif ($i + 1 -lt $els.Count) { $els[$i + 1] } else { $null }
    if ($val -isnot [StringConstantExpressionAst]) { $script:AllTaint = $true; continue }
    $v = ($val.Value -replace '^\+', '').ToLowerInvariant()
    if ($v -match '^(?:script|global|local|private):(.*)$') { $v = $Matches[1] }
    [void]$script:Taint.Add($v)
  }
}

# コマンドの値の並び。@{Ast; P = 属する名前付きパラメーター（位置引数は $null）; M = 動的なら拒否する枠か}
function ValueSlots($c) {
  $slots = [Collections.Generic.List[object]]::new(); $pend = $null
  foreach ($el in ($c.CommandElements | Select-Object -Skip 1)) {
    if ($el -isnot [CommandParameterAst]) { $slots.Add(@{ Ast = $el; P = $pend; M = $false }); $pend = $null }
    elseif ($el.Argument) { $slots.Add(@{ Ast = $el.Argument; P = $el.ParameterName; M = $false }); $pend = $null }
    else { $pend = $el.ParameterName }
  }
  , $slots.ToArray()
}

function BadName([string]$s, [bool]$wild) {
  $s = $s.Trim()
  $s -match $BadMethods -or ($wild -and $s -match '[*?\[]')
}

# 名前を値に取る枠を、メソッド呼び出しと同じ S5 の検査へ通す。静的な名前は危険な名前なら、動的な名前は M の枠なら拒否する
function SlotEvents($slots, [bool]$wild) {
  $out = [Collections.Generic.List[object]]::new()
  foreach ($s in $slots) {
    if ($s.Ast -is [ScriptBlockExpressionAst] -or $s.Ast -is [TypeExpressionAst]) { continue }
    $e = Ev $s.Ast
    if ($e.s) { if (BadName $e.t $wild) { $out.Add(@{ k = 'm'; name = $e.t }) } }
    elseif ($s.M) { $out.Add(@{ k = 'm'; name = $s.Ast.Extent.Text; dyn = 1 }) }
  }
  $out.ToArray()
}

function CmdKey($c) {
  $f = $c.CommandElements[0]
  if ($f -isnot [StringConstantExpressionAst]) { return '' }
  $v = $f.Value.ToLowerInvariant(); $v.Substring($v.LastIndexOf('\') + 1)
}

# `% Delete`・ForEach-Object -MemberName・Invoke-CimMethod -MethodName など、名前を文字列で渡してメソッドを呼ぶコマンド
function MemberCommandEvents($c) {
  $key = CmdKey $c
  if ($key -in $MemberCmds) {
    $slots = ValueSlots $c
    $hasSb = [bool]($slots | Where-Object { $_.Ast -is [ScriptBlockExpressionAst] })
    foreach ($s in $slots) { $s.M = -not $hasSb }
    return (SlotEvents $slots $true)
  }
  if ($key -in $MethodCmds) {
    $slots = ValueSlots $c
    foreach ($s in $slots) { $p = "$($s.P)".ToLowerInvariant(); $s.M = -not $s.P -or 'methodname'.StartsWith($p) -or 'name'.StartsWith($p) }
    return (SlotEvents $slots $false)
  }
  @()
}

# `.ForEach('Delete')`・`.Where(...)` の文字列の引数
function CollectionMethodEvents($n) {
  if ($n.Member.Value -notin 'foreach', 'where') { return @() }
  $ar = if ($n.Arguments) { @($n.Arguments) } else { @() }
  if ($ar.Count -eq 0) { return @() }
  $hasSb = [bool]($ar | Where-Object { $_ -is [ScriptBlockExpressionAst] })
  $slots = for ($i = 0; $i -lt $ar.Count; $i++) { @{ Ast = $ar[$i]; P = $null; M = ($i -eq 0 -and -not $hasSb) } }
  SlotEvents @($slots) $true
}

# alias:・function: ドライブへの代入は、以後の名前の意味を書き換える
function DriveAssignEvents($asg) {
  foreach ($v in $asg.Left.FindAll({ $args[0] -is [VariableExpressionAst] }, $true)) {
    if ($v.VariablePath.UserPath -match '(?i)(^|:)(alias|function):') { @{ k = 'm'; name = "assignment to $($v.VariablePath.UserPath)" } }
  }
}

function Analyze([string]$code, [bool]$wantSent) {
  if ($code.Contains($Sentinel)) { return @{ err = 1 } }
  $tk = $null; $er = $null
  $root = [Parser]::ParseInput($code, [ref]$tk, [ref]$er)
  if ($er.Count -gt 0) { return @{ err = 1 } }
  $script:Busy = [Collections.Generic.HashSet[object]]::new()
  $script:Assigns = @{}; $script:Taint = [Collections.Generic.HashSet[string]]::new()
  $script:AllTaint = $code -match $TaintWords
  $all = $root.FindAll({ $true }, $true)
  $events = [Collections.Generic.List[object]]::new()
  foreach ($n in $all) {
    if ($n -is [CommandAst] -and $n.InvocationOperator -eq 'Dot') { $script:AllTaint = $true }
    if ($n -is [CommandAst]) { TaintVarParams $n }
    if ($n -is [AssignmentStatementAst]) { foreach ($d in (DriveAssignEvents $n)) { $events.Add($d) } }
    if ($n -is [ForEachStatementAst]) { [void]$script:Taint.Add((VarName $n.Variable)) }
    if ($n -is [ParameterAst]) { [void]$script:Taint.Add((VarName $n.Name)) }
    if ($n -is [UnaryExpressionAst] -and "$($n.TokenKind)" -match 'PlusPlus|MinusMinus') { foreach ($v in $n.FindAll({ $args[0] -is [VariableExpressionAst] }, $true)) { [void]$script:Taint.Add((VarName $v)) } }
    if ($n -isnot [AssignmentStatementAst]) { continue }
    if ($n.Left -is [VariableExpressionAst] -and "$($n.Operator)" -eq 'Equals') {
      $vn = VarName $n.Left
      if (-not $script:Assigns.ContainsKey($vn)) { $script:Assigns[$vn] = [Collections.Generic.List[object]]::new() }
      $script:Assigns[$vn].Add(@{ Ast = $n; End = $n.Extent.EndOffset; Nested = (Nested $n) })
    } else {
      foreach ($v in $n.Left.FindAll({ $args[0] -is [VariableExpressionAst] }, $true)) { [void]$script:Taint.Add((VarName $v)) }
    }
  }
  foreach ($n in $all) {
    if ($n -is [CommandAst]) {
      $e = CommandEvent $n; if ($e) { $events.Add($e) }
      foreach ($x in (MemberCommandEvents $n)) { $events.Add($x) }
    }
    elseif ($n -is [InvokeMemberExpressionAst]) {
      if ($n.Member -is [StringConstantExpressionAst]) {
        $m = $n.Member.Value
        foreach ($x in (CollectionMethodEvents $n)) { $events.Add($x) }
        $isCreate = $m -ieq 'create' -and $n.Expression -is [TypeExpressionAst] -and $n.Expression.TypeName.Name -ieq 'scriptblock'
        if ($m -match $BadMethods -or $isCreate) { $events.Add(@{ k = 'm'; name = $m }) }
      } else { $events.Add(@{ k = 'm'; name = $n.Member.Extent.Text; dyn = 1 }) }
    } elseif ($n -is [VariableExpressionAst] -and (VarName $n) -eq 'psdefaultparametervalues') { $events.Add(@{ k = 'd' }) }
  }
  # W4: 番兵（QQDYNQQ）が単引用の文字列定数の中だけにあるか
  $sentOk = $true
  if ($wantSent) {
    $total = [regex]::Matches($code, 'QQDYNQQ').Count; $inside = 0
    foreach ($n in $all) {
      if ($n -is [StringConstantExpressionAst] -and "$($n.StringConstantType)" -in 'SingleQuoted', 'SingleQuotedHereString') { $inside += [regex]::Matches($n.Extent.Text, 'QQDYNQQ').Count }
    }
    $sentOk = $total -eq $inside
  }
  @{ ok = 1; ev = $events.ToArray(); sent = $sentOk }
}

function Respond([string]$line) {
  try {
    $doc = [Text.Json.JsonDocument]::Parse($line)
    $r = Analyze $doc.RootElement.GetProperty('code').GetString() $doc.RootElement.GetProperty('sent').GetBoolean()
  } catch { $r = @{ err = 2 } }
  ConvertTo-Json -InputObject $r -Compress -Depth 8
}
# ===== server =====
$name = $env:PRUNLET_PSAST_PIPE
$idle = [int]$env:PRUNLET_PSAST_IDLE
$utf8 = [Text.UTF8Encoding]::new($false)
$srv = [NamedPipeServerStream]::new($name, [PipeDirection]::InOut, 1, [PipeTransmissionMode]::Byte, [PipeOptions]::CurrentUserOnly)
$deadline = [DateTime]::UtcNow.AddSeconds($idle)
while ($true) {
  $left = [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds
  if ($left -le 0 -or -not $srv.WaitForConnectionAsync().Wait($left)) { break }
  try {
    $rd = [IO.StreamReader]::new($srv, $utf8, $false, 65536, $true)
    $task = $rd.ReadLineAsync()
    $reply = if ($task.Wait(5000) -and $null -ne $task.Result) { Respond $task.Result } else { '{"err":2}' }
    $wr = [IO.StreamWriter]::new($srv, $utf8, 65536, $true)
    $wr.Write($reply + "`n"); $wr.Flush()
    try { $srv.WaitForPipeDrain() } catch { }
  } catch { }
  try { $srv.Disconnect() } catch { break }
  $deadline = [DateTime]::UtcNow.AddSeconds($idle)
}
exit 0
