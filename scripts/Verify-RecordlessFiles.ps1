[CmdletBinding()]
param([Parameter(Mandatory)][string]$ExecutablePath,[Parameter(Mandatory)][string]$OutputDirectory,[Parameter(Mandatory)][string]$ReportPath,[ValidateNotNullOrEmpty()][string[]]$CaseFilter=@('*'),[switch]$Large,[ValidateRange(32769,65535)][int]$LargeFileCount=32769,[string]$RustProbePath,[string]$BuildManifestPath,[string]$ExpectedBuildManifestSha256,[string]$FixtureRoot,[string]$CaseSensitiveSetupHelperPath,[ValidateRange(1,3600)][int]$ProcessTimeoutSeconds=240)
$ErrorActionPreference='Stop'
# 想定する失敗: private file journal/PIDL/stage生成、dry-runの変更、Shellと設定が照合できない永久削除、
# nativeID/ACL/全stream/link関係の欠落、衝突上書き、preflight一部削除、並列入力順の破損、
# サイズ超過後の誤った成功やBin残存、混合結果の取り違え、リンク先や別名の破損、
# 予算によるBin消費、古いfile restore入口/MCPtool残存、曖昧結果の自動再送、
# 独立sparseを含む複数巨大rootの共有別名で片方だけ削除・結果順の破損・外部別名の内容/ID/ACL破損・回収不能。
$repo=[IO.Path]::GetFullPath((Split-Path $PSScriptRoot -Parent))
. (Join-Path $PSScriptRoot 'Verification-Common.ps1')
. (Join-Path $PSScriptRoot 'Verification-Fixture.ps1')
. (Join-Path $PSScriptRoot 'FileFixtures.Common.ps1')
$null=Initialize-PrunletFixtureBinding -ExecutablePath $ExecutablePath -BuildManifestPath $BuildManifestPath -ExpectedBuildManifestSha256 $ExpectedBuildManifestSha256
foreach($path in @($ExecutablePath,$OutputDirectory,$ReportPath)){if(![IO.Path]::IsPathFullyQualified($path)){throw 'Absolute paths required'}}
foreach($path in @($OutputDirectory,$ReportPath)){Assert-ExternalVerificationPath $path @($repo);if(Test-Path -LiteralPath $path){throw 'Unused output/report required'};if(![IO.Directory]::Exists([IO.Path]::GetDirectoryName($path))){throw 'Output parent must exist'}}
if(![IO.File]::Exists($ExecutablePath)){throw 'Executable missing'}
if($CaseSensitiveSetupHelperPath){
 if(![IO.Path]::IsPathFullyQualified($CaseSensitiveSetupHelperPath)){throw 'Absolute case-sensitive setup helper required'}
 $CaseSensitiveSetupHelperPath=[IO.Path]::GetFullPath($CaseSensitiveSetupHelperPath)
 if(![IO.File]::Exists($CaseSensitiveSetupHelperPath)){throw 'Case-sensitive setup helper missing'}
 $helperAncestor=$CaseSensitiveSetupHelperPath
 while($helperAncestor){if((Get-Item -LiteralPath $helperAncestor -Force).Attributes-band[IO.FileAttributes]::ReparsePoint){throw 'Case-sensitive setup helper must not traverse links'};$helperAncestor=[IO.Path]::GetDirectoryName($helperAncestor)}
}
$probeArguments=@($RustProbePath,$BuildManifestPath,$ExpectedBuildManifestSha256)|Where-Object {![string]::IsNullOrEmpty($_)}
if($probeArguments.Count -notin @(0,3)){throw 'RustProbePath, BuildManifestPath and ExpectedBuildManifestSha256 must be supplied together'}
. (Join-Path $PSScriptRoot 'recordless-e2e/RustFileProbe.Common.ps1')
$buildBinding=$(if($RustProbePath){Assert-RustFileProbeBinding}else{$null})
$script:fixtureRun=$null;if($FixtureRoot){$script:fixtureRun=New-VerificationFixtureRun -FixtureRoot $FixtureRoot -ForbiddenRoots @($repo,(Join-Path $env:USERPROFILE '.codex')) -NamePrefix 'recordless'}
$null=[IO.Directory]::CreateDirectory($OutputDirectory);$script:temp=Join-Path $OutputDirectory 'temp';$null=[IO.Directory]::CreateDirectory($script:temp)
$oldTemp=$env:TEMP;$oldTmp=$env:TMP;$env:TEMP=$script:temp;$env:TMP=$script:temp
$helperFiles=@('FileFixtures.Common.ps1','SparseFixtures.Common.ps1','FixtureBridge.Common.ps1')|ForEach-Object {Join-Path $PSScriptRoot $_}
$common=Join-Path $PSScriptRoot 'recordless-e2e/Common.ps1';. $common
$initialSourceHash=(Get-FileHash $PSCommandPath).Hash;$initialSources=@(@($PSCommandPath,$common,(Join-Path $PSScriptRoot 'Verification-Fixture.ps1'),(Join-Path $PSScriptRoot 'SparseFixtures.Common.ps1'))+$helperFiles|ForEach-Object {@{path=$_;sha256=(Get-FileHash $_).Hash}});$initialSources+=@(Get-RustFileProbeSourceHashes);$results=[Collections.Generic.List[object]]::new();$script:commands=[Collections.Generic.List[object]]::new();$catalog=[Collections.Generic.List[string]]::new();$excluded=[Collections.Generic.List[string]]::new()
function Case-R([string]$Name,[scriptblock]$Body,[switch]$RequiresLarge,[switch]$RequiresProbe){$catalog.Add($Name);if(($RequiresLarge-and!$Large)-or($RequiresProbe-and!$RustProbePath)-or!@($CaseFilter|Where-Object {$Name-like$_}).Count){$excluded.Add($Name);return};$script:observed=@{};$script:skipReason=$null;$clock=[Diagnostics.Stopwatch]::StartNew();try{& $Body;$results.Add(@{name=$Name;passed=$(if($script:skipReason){$null}else{$true});skipped=[bool]$script:skipReason;note=$script:skipReason;observed=$script:observed;elapsedMs=$clock.ElapsedMilliseconds})}catch{$results.Add(@{name=$Name;passed=$false;error=$_.Exception.Message;stack=$_.ScriptStackTrace;observed=$script:observed;elapsedMs=$clock.ElapsedMilliseconds})}}
# sparse対象は今回専用fixtureか今回outputの配下に限定する。
function Resolve-SparseScopeR([string]$Path){
 $full=[IO.Path]::GetFullPath($Path)
 foreach($root in @($(if($script:fixtureRun){$script:fixtureRun.directory}),$OutputDirectory)){
  if(!$root){continue};$scope=[IO.Path]::GetFullPath($root).TrimEnd('\');if($full.StartsWith($scope+'\',[StringComparison]::OrdinalIgnoreCase)){return $scope}
 }
 throw 'Sparse fixture escaped the selected owned roots.'
}
function New-OversizeR([string]$Path){
 $prefix=$utf8.GetBytes('owned sparse prefix; allocated tails must stay zero');$logical=[long]1099511627776;$script:observed.sparsePath=$Path
 $stream=[IO.FileStream]::new($Path,[IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
 try{(Set-FileFixtureSparse -Handle ($stream.SafeFileHandle));$stream.Write($prefix,0,$prefix.Length);$stream.SetLength($logical);$stream.Flush($true)}finally{$stream.Dispose()}
 $proof=(Get-FileFixtureSparseProof -Path ($Path) -Scope (Resolve-SparseScopeR ($Path)));$item=@{path=$Path;prefix=$prefix;logical=$logical;proof=$proof;prior=[string[]]@((Find-FileFixtureBinIdentity -ExpectedId ($proof.Id))|ForEach-Object Pidl)}
 $script:observed.sparseCreation=$proof;return $item
}
function Assert-NoNewBinR([string]$Id,[string[]]$Prior){$new=@((Find-FileFixtureBinIdentity -ExpectedId ($Id))|Where-Object {$_.Pidl-notin$Prior});Assert-R ($new.Count-eq0) ('Unexpected new Bin item for native identity '+$Id)}
function Assert-SparseProofR($Expected,$Actual,[int]$Links){foreach($field in @('Id','SecurityBase64','Attributes','Length')){Assert-R ($Expected.$field-ceq$Actual.$field) ('Sparse '+$field+' changed')};Assert-R ($Actual.NumberOfLinks-eq$Links) 'Sparse link count changed';Assert-R ($Actual.AllocationSize-le1MB-and$Actual.CompressedSize-le1MB) 'Sparse allocation grew unexpectedly'}
function Finish-OversizeR($Scope,$Sparse,[string]$Root,[string]$RootId,[string[]]$RootPrior,[string]$Alias='',$Members=@()){
 # 誤ってゴミ箱に入った場合も、今回のnative IDと先行PIDLを照合してからだけ復元する。
 if(!(Test-Path -LiteralPath $Root)){$new=@((Find-FileFixtureBinIdentity -ExpectedId ($RootId))|Where-Object {$_.Pidl-notin$RootPrior});if($new.Count-eq1){$null=(Restore-FileFixtureOwned -Pidl ($new[0].Pidl) -PhysicalPath ($new[0].PhysicalPath) -ExpectedId ($RootId) -OriginalPath ($Root) -Scope ($Scope.files))}elseif($new.Count-gt1){throw 'Multiple unexpected owned Bin entries; fixtures retained'}}
 $issues=[Collections.Generic.List[string]]::new();$reconciled=[Collections.Generic.List[object]]::new();$script:observed.childReconciliation=$reconciled;$sparseIssue=$false
 if($Members.Count){
  $rootExists=[IO.Directory]::Exists($Root);if($rootExists){Assert-R ((Get-FileFixtureIdentity -Path ($Root))-ceq$RootId) 'Directory identity changed; children retained'}
  foreach($member in $Members){
   $state=@{path=$member.path;id=$member.id;kind=$member.kind};$reconciled.Add($state)
   try{
    $found=@((Find-FileFixtureBinIdentity -ExpectedId ($member.id))|Where-Object {$_.Pidl-notin$member.prior});$state.newBinItems=$found;$present=Test-Path -LiteralPath $member.path;$state.originalPresent=$present
    if($found.Count-gt1){throw 'Multiple new Bin items; retained'}
    if($found.Count-eq1){
     if($present){throw 'Original and new Bin item both exist; retained'}
     if(!$rootExists){throw 'Original parent is absent; Bin item retained'}
     $null=(Restore-FileFixtureOwned -Pidl ($found[0].Pidl) -PhysicalPath ($found[0].PhysicalPath) -ExpectedId ($member.id) -OriginalPath ($member.path) -Scope ($Scope.files));$state.restored=$true;$present=$true
    }
    if($present){Assert-R ((Get-FileFixtureIdentity -Path ($member.path))-ceq$member.id) 'Original native identity differs; retained';if($member.before){$null=Assert-SnapshotR $member.path $member.before -WindowsInheritance};$state.retainedAtOriginal=$member.path}
    elseif($rootExists){throw 'Child missing from original and Bin; inspect fixture'}
    else{$state.absentWithRoot=$true}
   }catch{$state.error=$_.Exception.ToString();$issues.Add(($member.path+': '+$state.error));if($member.kind-ceq'sparse'){$sparseIssue=$true}}
  }
 }
 $path=if([IO.File]::Exists($Sparse.path)){$Sparse.path}elseif($Alias-and[IO.File]::Exists($Alias)){$Alias}else{$null}
 if($path-and!$sparseIssue){
  $current=(Get-FileFixtureSparseProof -Path ($path) -Scope (Resolve-SparseScopeR ($path)));Assert-SparseProofR $Sparse.proof $current 1
  $tiny=(Restore-FileFixtureSparseTiny -Path ($path) -Scope (Resolve-SparseScopeR ($path)) -ExpectedId ($Sparse.proof.Id) -ExpectedSecurityBase64 ($Sparse.proof.SecurityBase64) -ExpectedAttributes ([int]$Sparse.proof.Attributes) -ExpectedLogicalLength ($Sparse.logical) -Prefix ($Sparse.prefix) -MaximumAllocation ([ulong]1048576));$script:observed.sparseFinalizer=$tiny;Assert-R $tiny.Success ('Sparse fixture retained: '+$tiny.Error)
  $priorTiny=[string[]]@((Find-FileFixtureBinIdentity -ExpectedId ($Sparse.proof.Id))|ForEach-Object Pidl);$cleanup=Delete-R $Scope @($path);$script:observed.sparseCleanup=$cleanup;Assert-WireR $cleanup @($path) @('recycled');Assert-R ($cleanup.exitCode-eq0) 'Tiny fixture cleanup failed';$script:observed.cleanupBin=(Find-FileFixtureBinNew -ExpectedId ($Sparse.proof.Id) -PriorPidls ($priorTiny))
 }
 if($issues.Count){throw ('Oversized fixture reconciliation failed: '+($issues-join'; '))}
}
function Test-OversizeR([string]$Mode){
 $s=New-ScopeR ('oversize-'+$Mode);$tree=$Mode-in@('tree','mcp-tree');$hardlink=$Mode-ceq'hardlink';$mcp=$Mode-in@('mcp','mcp-tree')
 $root=if($tree){Join-Path $s.files 'tree'}else{Join-Path $s.files 'huge-sparse'};if($tree){$null=[IO.Directory]::CreateDirectory($root)}
 $path=if($tree){Join-Path $root 'huge-sparse'}else{$root};$sparse=New-OversizeR $path;$alias='';$session=$null;$ordinary=$null;$normalBefore=$null;$normalPrior=@();$members=[Collections.Generic.List[object]]::new();if($tree){$members.Add(@{path=$path;id=$sparse.proof.Id;prior=$sparse.prior;kind='sparse';before=$null})};$rootId=if($tree){(Get-FileFixtureIdentity -Path ($root))}else{$sparse.proof.Id};$rootPrior=[string[]]@((Find-FileFixtureBinIdentity -ExpectedId ($rootId))|ForEach-Object Pidl)
 try{
  Assert-R ($sparse.proof.Length-eq$sparse.logical-and$sparse.proof.NumberOfLinks-eq1-and(Get-FileFixtureSparseAllocation -Path ($path))-le1MB) 'Sparse fixture shape or allocation invalid'
  if($hardlink){$alias=Join-Path $s.files 'surviving-alias';(New-FileFixtureHardlink -Link ($alias) -Source ($path) -Scope $s.files);$sparse.proof=(Get-FileFixtureSparseProof -Path ($path) -Scope (Resolve-SparseScopeR ($path)));Assert-R ($sparse.proof.NumberOfLinks-eq2) 'Hardlink fixture not established'}
  elseif($tree){$ordinary=File-R $s 'tree/ordinary';$normalBefore=Snapshot-R $ordinary;$normalPrior=Before-BinR $normalBefore;$members.Add(@{path=$ordinary;id=$normalBefore[0].Id;prior=$normalPrior;kind='ordinary';before=$normalBefore});$target=File-R $s 'outside/target';$targetRoot=Split-Path $target;$targetBefore=Snapshot-R $targetRoot;$link=Join-Path $root 'outside-link';$null=New-Item -ItemType Junction -Path $link -Target $targetRoot;$linkBefore=Snapshot-R $link;$linkPrior=Before-BinR $linkBefore;$members.Add(@{path=$link;id=$linkBefore[0].Id;prior=$linkPrior;kind='junction';before=$linkBefore})}
  else{$ordinary=File-R $s 'ordinary';$normalBefore=Snapshot-R $ordinary;$normalPrior=Before-BinR $normalBefore}
  $paths=if($ordinary-and!$tree){@($ordinary,$root)}else{@($root)};$statuses=if($ordinary-and!$tree){@('recycled','permanently_deleted')}else{@('permanently_deleted')};$dryStatuses=@($paths|ForEach-Object {'would_recycle'})
  if($mcp){$session=Open-McpR $s;Init-McpR $session;$dry=Call-McpR $session 2 'delete_files' @{paths=@($paths);dryRun=$true;recursive=[bool]$tree};$script:observed.dry=$dry;Assert-R (!$dry.failed) 'MCP dry-run failed'}else{$dry=Delete-R $s $paths -Recursive:$tree -DryRun;Assert-R ($dry.exitCode-eq0) 'CLI dry-run failed'}
  $script:observed.dry=$dry;Assert-WireR $dry $paths $dryStatuses $true;Assert-R (@($dry.json.warnings|Where-Object {$_-match'(?i)dry.run'-and$_-match'(?i)permanent'}).Count-gt0) 'Dry-run did not warn that permanent deletion cannot be determined';$after=(Get-FileFixtureSparseProof -Path ($path) -Scope (Resolve-SparseScopeR ($path)));Assert-SparseProofR $sparse.proof $after $(if($hardlink){2}else{1});Assert-NoNewBinR $sparse.proof.Id $sparse.prior;if($ordinary){$null=Assert-SnapshotR $ordinary $normalBefore;Assert-NoNewBinR $normalBefore[0].Id $normalPrior};if($tree){$null=Assert-SnapshotR $targetRoot $targetBefore;$null=Assert-SnapshotR $link $linkBefore;Assert-NoNewBinR $linkBefore[0].Id $linkPrior};if($hardlink){$afterAlias=(Get-FileFixtureSparseProof -Path ($alias) -Scope (Resolve-SparseScopeR ($alias)));Assert-SparseProofR $sparse.proof $afterAlias 2}
  if($mcp){$result=Call-McpR $session 3 'delete_files' @{paths=@($paths);recursive=[bool]$tree};$script:observed.delete=$result;Assert-R (!$result.failed) 'MCP delete failed'}else{$result=Delete-R $s $paths -Recursive:$tree;Assert-R ($result.exitCode-eq0) 'CLI delete failed'}
  $script:observed.delete=$result;Assert-WireR $result $paths $statuses;Assert-R (!(Test-Path -LiteralPath $root)) 'Oversized input remained';Assert-NoNewBinR $rootId $rootPrior;Assert-NoNewBinR $sparse.proof.Id $sparse.prior
  if($tree){Assert-NoNewBinR $normalBefore[0].Id $normalPrior;Assert-NoNewBinR $linkBefore[0].Id $linkPrior;$null=Assert-SnapshotR $targetRoot $targetBefore}
  elseif($hardlink){$survivor=(Get-FileFixtureSparseProof -Path ($alias) -Scope (Resolve-SparseScopeR ($alias)));Assert-SparseProofR $sparse.proof $survivor 1;$read=[IO.File]::OpenRead($alias);try{$bytes=[byte[]]::new($sparse.prefix.Length);$read.ReadExactly($bytes);Assert-R ([Convert]::ToBase64String($bytes)-ceq[Convert]::ToBase64String($sparse.prefix)) 'Surviving hardlink contents changed'}finally{$read.Dispose()};$script:observed.survivingAlias=$survivor}
  else{$null=Restore-BinR $s $ordinary $normalBefore $normalPrior}
  No-FileRecordsR $s
 }catch{$script:observed.bodyError=$_.Exception.ToString();throw}finally{
  if($session){Close-McpR $session}
  if($ordinary-and!$tree-and!(Test-Path -LiteralPath $ordinary)){$new=@((Find-FileFixtureBinIdentity -ExpectedId ($normalBefore[0].Id))|Where-Object {$_.Pidl-notin$normalPrior});if($new.Count-eq1){$null=Restore-BinR $s $ordinary $normalBefore $normalPrior}elseif($new.Count-gt1){throw 'Multiple ordinary Bin entries; fixture retained'}}
  Finish-OversizeR $s $sparse $root $rootId $rootPrior $alias $members
 }
}
function Test-OversizeAliasBatchR([switch]$Tree) {
 $s=New-ScopeR $(if($Tree){'oversize-alias-tree'}else{'oversize-alias-batch'});$root=if($Tree){Join-Path $s.files 'tree'}else{$s.files};if($Tree){$null=[IO.Directory]::CreateDirectory($root)};$first=Join-Path $root 'first';$second=Join-Path $root 'second';$survivor=Join-Path $root 'survivor';$sparse=New-OversizeR $first;$aliases=if($Tree){@($first,$second)}else{@($first,$second,$survivor)};$rootId=if($Tree){(Get-FileFixtureIdentity -Path ($root))}else{''};$rootPrior=if($Tree){[string[]]@((Find-FileFixtureBinIdentity -ExpectedId ($rootId))|ForEach-Object Pidl)}else{@()}
 try{
  (New-FileFixtureHardlink -Link ($second) -Source ($first) -Scope $s.files);if(!$Tree){(New-FileFixtureHardlink -Link ($survivor) -Source ($first) -Scope $s.files)};$sparse.proof=(Get-FileFixtureSparseProof -Path ($first) -Scope (Resolve-SparseScopeR ($first)));Assert-R ($sparse.proof.NumberOfLinks-eq$aliases.Count-and$sparse.proof.Length-eq$sparse.logical-and(Get-FileFixtureSparseAllocation -Path ($first))-le1MB) 'Hardlink sparse fixture invalid'
  $paths=if($Tree){@($root)}else{@($first,$second)};$expected=if($Tree){@('permanently_deleted')}else{@('permanently_deleted','permanently_deleted')};$dryStatuses=@($paths|ForEach-Object {'would_recycle'});$dry=Delete-R $s $paths -DryRun -Recursive:$Tree;$script:observed.dry=$dry;Assert-R ($dry.exitCode-eq0) 'Alias dry-run failed';Assert-WireR $dry $paths $dryStatuses $true;Assert-R (@($dry.json.warnings|Where-Object {$_-match'(?i)dry.run'-and$_-match'(?i)permanent'}).Count-gt0) 'Dry-run did not warn about permanent deletion'
  foreach($alias in $aliases){$proof=(Get-FileFixtureSparseProof -Path ($alias) -Scope (Resolve-SparseScopeR ($alias)));Assert-SparseProofR $sparse.proof $proof $aliases.Count};Assert-NoNewBinR $sparse.proof.Id $sparse.prior;if($Tree){Assert-NoNewBinR $rootId $rootPrior}
  $result=Delete-R $s $paths -Recursive:$Tree;$script:observed.delete=$result;Assert-R ($result.exitCode-eq0) 'Alias deletion failed';Assert-WireR $result $paths $expected;Assert-R (!(Test-Path -LiteralPath $first)-and!(Test-Path -LiteralPath $second)) 'Deleted aliases remain';Assert-NoNewBinR $sparse.proof.Id $sparse.prior
  if($Tree){Assert-R (!(Test-Path -LiteralPath $root)) 'Oversized alias directory remains';Assert-NoNewBinR $rootId $rootPrior}else{$proof=(Get-FileFixtureSparseProof -Path ($survivor) -Scope (Resolve-SparseScopeR ($survivor)));Assert-SparseProofR $sparse.proof $proof 1;$read=[IO.File]::OpenRead($survivor);try{$bytes=[byte[]]::new($sparse.prefix.Length);$read.ReadExactly($bytes);Assert-R ([Convert]::ToBase64String($bytes)-ceq[Convert]::ToBase64String($sparse.prefix)) 'Surviving alias contents changed'}finally{$read.Dispose()};$script:observed.survivingAlias=$proof};No-FileRecordsR $s
 }catch{$script:observed.bodyError=$_.Exception.ToString();throw}finally{
  # 同一IDのBin項目から元の別名は特定できないため、自動復元や再送は行わない。
  $states=[Collections.Generic.List[object]]::new();$script:observed.aliasReconciliation=$states;$issues=[Collections.Generic.List[string]]::new();$remaining=[Collections.Generic.List[string]]::new();if($Tree){$rootBin=@((Find-FileFixtureBinIdentity -ExpectedId ($rootId))|Where-Object {$_.Pidl-notin$rootPrior});$script:observed.aliasRootBin=$rootBin;if($rootBin.Count-eq1-and!(Test-Path -LiteralPath $root)){$null=(Restore-FileFixtureOwned -Pidl ($rootBin[0].Pidl) -PhysicalPath ($rootBin[0].PhysicalPath) -ExpectedId ($rootId) -OriginalPath ($root) -Scope ($s.files))}elseif($rootBin.Count){$issues.Add('Directory Bin identity is ambiguous; retained')};if((Test-Path -LiteralPath $root)-and(Get-FileFixtureIdentity -Path ($root))-cne$rootId){$issues.Add('Directory identity changed; retained')}};$newBin=@((Find-FileFixtureBinIdentity -ExpectedId ($sparse.proof.Id))|Where-Object {$_.Pidl-notin$sparse.prior});$script:observed.aliasNewBin=$newBin
  foreach($alias in $aliases){$state=@{path=$alias;present=[IO.File]::Exists($alias)};$states.Add($state);if(!$state.present){continue};$remaining.Add($alias);try{$proof=(Get-FileFixtureSparseProof -Path ($alias) -Scope (Resolve-SparseScopeR ($alias)));$state.proof=$proof;foreach($field in @('Id','SecurityBase64','Attributes','Length')){Assert-R ($proof.$field-ceq$sparse.proof.$field) ('Alias '+$field+' changed')};$read=[IO.File]::OpenRead($alias);try{$bytes=[byte[]]::new($sparse.prefix.Length);$read.ReadExactly($bytes);Assert-R ([Convert]::ToBase64String($bytes)-ceq[Convert]::ToBase64String($sparse.prefix)) 'Alias prefix changed'}finally{$read.Dispose()}}catch{$state.error=$_.Exception.ToString();$issues.Add(($alias+': '+$state.error))}}
  foreach($state in $states){if($state.present-and$state.proof-and$state.proof.NumberOfLinks-ne$remaining.Count){$issues.Add(($state.path+': link count differs from recorded aliases; retained'))}}
  if($newBin.Count){$issues.Add('New Bin entries share the alias ID; originals cannot be identified and are retained')}
  if($remaining.Count-gt1){$issues.Add('Multiple aliases remain; they are retained without resending deletion')}
  if(!$issues.Count-and$remaining.Count-eq1){Finish-OversizeR $s $sparse $remaining[0] $sparse.proof.Id $sparse.prior $remaining[0]}
  if($issues.Count){throw ('Alias batch reconciliation failed: '+($issues-join'; '))}
 }
}
function Test-OversizeCrossDirectoryAliasesR([switch]$Mcp,[ValidateSet('','rendezvous','child-race','locked-child','guard-probe','time-probe','external-change','external-attributes','external-masked-change')][string]$CoreMode=''){
 if($CoreMode){$s=New-ScopeR ('oversize-native-'+$CoreMode);$script:observed.native=Invoke-RustFileContract ('file-oversize-'+$CoreMode) $s.files;No-FileRecordsR $s;return}
 $s=New-ScopeR $(if($Mcp){'oversize-cross-directory-mcp'}elseif($CoreMode){'oversize-cross-directory-core-'+$CoreMode}else{'oversize-cross-directory-cli'});$roots=@((Join-Path $s.files 'second-root'),(Join-Path $s.files 'first-root'));$rootInfo=[Collections.Generic.List[object]]::new()
 foreach($root in $roots){$null=[IO.Directory]::CreateDirectory($root);$id=(Get-FileFixtureIdentity -Path ($root));$rootInfo.Add(@{path=$root;id=$id;attributes=[int](Get-Item -LiteralPath $root -Force).Attributes;security=[Convert]::ToBase64String((Get-Acl -LiteralPath $root).GetSecurityDescriptorBinaryForm());prior=[string[]]@((Find-FileFixtureBinIdentity -ExpectedId ($id))|ForEach-Object Pidl);sparsePath=(Join-Path $root 'huge-sparse');sparse=$null})}
 $survivor=File-R $s 'surviving-alias';$aliases=@($roots|ForEach-Object {$root=$_;0..31|ForEach-Object {Join-Path $root ('alias-'+$_.ToString('D2'))}})+@($survivor);$session=$null;$aliasBefore=$null;$aliasPrior=@()
 try{
  foreach($root in $rootInfo){$root.sparse=New-OversizeR $root.sparsePath;Assert-SparseProofR $root.sparse.proof ((Get-FileFixtureSparseProof -Path ($root.sparsePath) -Scope (Resolve-SparseScopeR ($root.sparsePath)))) 1;$read=[IO.File]::OpenRead($root.sparsePath);try{$bytes=[byte[]]::new($root.sparse.prefix.Length);$read.ReadExactly($bytes);Assert-R ([Convert]::ToBase64String($bytes)-ceq[Convert]::ToBase64String($root.sparse.prefix)) 'Sparse prefix changed'}finally{$read.Dispose()}}
  if($CoreMode-in@('external-change','external-masked-change')){[IO.File]::WriteAllText(($survivor+':prunlet-external-probe'),'owned probe stream')}
  $aliasBefore=Snapshot-R $survivor;$aliasPrior=Before-BinR $aliasBefore;foreach($alias in $aliases){if($alias-cne$survivor){(New-FileFixtureHardlink -Link ($alias) -Source ($survivor) -Scope $s.files)}};$aliasBefore=Snapshot-R $survivor;Assert-R ($aliases.Count-eq65-and$aliasBefore[0].NumberOfLinks-eq65) 'Cross-directory shared alias fixture invalid';foreach($alias in $aliases){$null=Assert-SnapshotR $alias $aliasBefore}
  $script:observed.fixture=@{roots=@($rootInfo);aliases=$aliases;alias=$aliasBefore;aliasPrior=$aliasPrior}
  if($Mcp){$session=Open-McpR $s;Init-McpR $session;$dry=Call-McpR $session 2 'delete_files' @{paths=@($roots);dryRun=$true;recursive=$true};Assert-R (!$dry.failed) 'MCP cross-directory dry-run failed'}else{$dry=Delete-R $s $roots -DryRun -Recursive;Assert-R ($dry.exitCode-eq0) 'CLI cross-directory dry-run failed'}
  $script:observed.dry=$dry;Assert-WireR $dry $roots @('would_recycle','would_recycle') $true
  foreach($root in $rootInfo){Assert-R ((Get-FileFixtureIdentity -Path ($root.path))-ceq$root.id-and[int](Get-Item -LiteralPath $root.path -Force).Attributes-eq$root.attributes-and[Convert]::ToBase64String((Get-Acl -LiteralPath $root.path).GetSecurityDescriptorBinaryForm())-ceq$root.security) 'Dry-run changed root identity or security';Assert-SparseProofR $root.sparse.proof ((Get-FileFixtureSparseProof -Path ($root.sparsePath) -Scope (Resolve-SparseScopeR ($root.sparsePath)))) 1;$read=[IO.File]::OpenRead($root.sparsePath);try{$bytes=[byte[]]::new($root.sparse.prefix.Length);$read.ReadExactly($bytes);Assert-R ([Convert]::ToBase64String($bytes)-ceq[Convert]::ToBase64String($root.sparse.prefix)) 'Dry-run changed sparse prefix'}finally{$read.Dispose()};Assert-NoNewBinR $root.id $root.prior;Assert-NoNewBinR $root.sparse.proof.Id $root.sparse.prior};foreach($alias in $aliases){$null=Assert-SnapshotR $alias $aliasBefore};Assert-NoNewBinR $aliasBefore[0].Id $aliasPrior
  if($Mcp){$result=Call-McpR $session 3 'delete_files' @{paths=@($roots);recursive=$true};$script:observed.delete=$result;Assert-R (!$result.failed) 'MCP cross-directory deletion failed';Assert-WireR $result $roots @('permanently_deleted','permanently_deleted')}else{$result=Delete-R $s $roots -Recursive;$script:observed.delete=$result;Assert-R ($result.exitCode-eq0) 'CLI cross-directory deletion failed';Assert-WireR $result $roots @('permanently_deleted','permanently_deleted')}
  foreach($root in $rootInfo){Assert-R (![IO.Directory]::Exists($root.path)-and![IO.File]::Exists($root.sparsePath)) 'Oversized root remains';Assert-NoNewBinR $root.id $root.prior;Assert-NoNewBinR $root.sparse.proof.Id $root.sparse.prior};Assert-NoNewBinR $aliasBefore[0].Id $aliasPrior
  $proof=Snapshot-R $survivor;Assert-R ($proof.Count-eq1-and$proof[0].NumberOfLinks-eq1) 'Surviving alias link count changed';foreach($field in @('Id','SecurityBase64','Attributes','Directory','ReparseTag','ReparseBase64')){Assert-R ($proof[0].$field-ceq$aliasBefore[0].$field) ('Surviving alias '+$field+' changed')};Assert-R (($proof[0].Streams|ConvertTo-Json -Depth 10 -Compress)-ceq($aliasBefore[0].Streams|ConvertTo-Json -Depth 10 -Compress)) 'Surviving alias content changed';$script:observed.survivingAlias=$proof;No-FileRecordsR $s
 }catch{$script:observed.bodyError=$_.Exception.ToString();throw}finally{
  if($session){Close-McpR $session}
  # rootは一意なIDでのみ復元し、各sparseは単独リンクを再確認して縮小する。削除要求は再送しない。
  $issues=[Collections.Generic.List[string]]::new();$states=[Collections.Generic.List[object]]::new();$script:observed.crossDirectoryReconciliation=$states
  foreach($root in $rootInfo){$state=@{root=$root.path;sparsePath=$root.sparsePath};$states.Add($state);try{
   $found=@((Find-FileFixtureBinIdentity -ExpectedId ($root.id))|Where-Object {$_.Pidl-notin$root.prior});$state.rootBin=$found;if($found.Count-eq1-and![IO.Directory]::Exists($root.path)){$null=(Restore-FileFixtureOwned -Pidl ($found[0].Pidl) -PhysicalPath ($found[0].PhysicalPath) -ExpectedId ($root.id) -OriginalPath ($root.path) -Scope ($s.files));$state.rootRestored=$true}elseif($found.Count){throw 'Directory Bin identity ambiguous; retained'}
   $present=[IO.Directory]::Exists($root.path);$state.rootPresent=$present;if($present){$state.rootIdentity=(Get-FileFixtureIdentity -Path ($root.path));$state.rootAttributes=[int](Get-Item -LiteralPath $root.path -Force).Attributes;$state.rootSecurity=[Convert]::ToBase64String((Get-Acl -LiteralPath $root.path).GetSecurityDescriptorBinaryForm());Assert-R ($state.rootIdentity-ceq$root.id-and$state.rootAttributes-eq$root.attributes-and$state.rootSecurity-ceq$root.security) 'Root identity or security changed; retained'}
   if(!$root.sparse){if([IO.File]::Exists($root.sparsePath)){throw 'Sparse creation lacked complete proof; retained'};continue}
   $found=@((Find-FileFixtureBinIdentity -ExpectedId ($root.sparse.proof.Id))|Where-Object {$_.Pidl-notin$root.sparse.prior});$state.sparseBin=$found;if($found.Count-eq1-and$present-and![IO.File]::Exists($root.sparsePath)){$null=(Restore-FileFixtureOwned -Pidl ($found[0].Pidl) -PhysicalPath ($found[0].PhysicalPath) -ExpectedId ($root.sparse.proof.Id) -OriginalPath ($root.sparsePath) -Scope ($s.files));$state.sparseRestored=$true}elseif($found.Count){throw 'Sparse Bin identity or original parent ambiguous; retained'}
   if([IO.File]::Exists($root.sparsePath)){$state.sparseBefore=(Get-FileFixtureSparseProof -Path ($root.sparsePath) -Scope (Resolve-SparseScopeR ($root.sparsePath)));Assert-SparseProofR $root.sparse.proof $state.sparseBefore 1;$state.sparseFinalizer=(Restore-FileFixtureSparseTiny -Path ($root.sparsePath) -Scope (Resolve-SparseScopeR ($root.sparsePath)) -ExpectedId ($root.sparse.proof.Id) -ExpectedSecurityBase64 ($root.sparse.proof.SecurityBase64) -ExpectedAttributes ([int]$root.sparse.proof.Attributes) -ExpectedLogicalLength ($root.sparse.logical) -Prefix ($root.sparse.prefix) -MaximumAllocation ([ulong]1048576));Assert-R $state.sparseFinalizer.Success ('Sparse fixture retained: '+$state.sparseFinalizer.Error)}else{$state.sparseAbsent=$true}
  }catch{$state.error=$_.Exception.ToString();$issues.Add(($root.path+': '+$state.error))}}
  if($aliasBefore){$script:observed.aliasNewBin=@((Find-FileFixtureBinIdentity -ExpectedId ($aliasBefore[0].Id))|Where-Object {$_.Pidl-notin$aliasPrior});$aliasStates=[Collections.Generic.List[object]]::new();$script:observed.aliasStates=$aliasStates;foreach($alias in $aliases){$state=@{path=$alias;present=[IO.File]::Exists($alias)};$aliasStates.Add($state);if(!$state.present){continue};try{$state.proof=Snapshot-R $alias;foreach($field in @('Id','SecurityBase64','Attributes','Directory','ReparseTag','ReparseBase64')){Assert-R ($state.proof[0].$field-ceq$aliasBefore[0].$field) ('Alias '+$field+' changed')};Assert-R (($state.proof[0].Streams|ConvertTo-Json -Depth 10 -Compress)-ceq($aliasBefore[0].Streams|ConvertTo-Json -Depth 10 -Compress)) 'Alias content changed'}catch{$state.error=$_.Exception.ToString();$issues.Add(($alias+': '+$state.error))}};$script:observed.aliasPresentCount=@($aliasStates|Where-Object {$_.present}).Count;foreach($state in $aliasStates){if($state.present-and$state.proof-and$state.proof[0].NumberOfLinks-ne$script:observed.aliasPresentCount){$issues.Add(($state.path+': link count differs from recorded aliases; retained'))}};if($script:observed.aliasNewBin.Count){$issues.Add('Shared alias Bin identity is ambiguous; retained')}}
  if($issues.Count){throw ('Cross-directory reconciliation failed: '+($issues-join'; '))}
 }
}
try{
 foreach($useMcp in @($false,$true)){
  $transport=if($useMcp){'mcp'}else{'cli'}
  Case-R ($transport+'-immediate-delete-configured-volume') -RequiresProbe {
   $s=New-ScopeR ($transport+'-immediate-delete') -HostVolume;$p=File-R $s 'small-file';$root=Join-Path $s.files 'tree';$null=[IO.Directory]::CreateDirectory($root);$child=Join-Path $root 'child';[IO.File]::WriteAllText($child,'immediate-delete child');$outside=File-R $s 'outside';$link=Join-Path $root 'outside-link';$null=New-Item -ItemType Junction -Path $link -Target $s.files;$crossLink=Join-Path $s.files 'cross-volume-link';$null=New-Item -ItemType Junction -Path $crossLink -Target $env:WINDIR;$windowsId=(Get-FileFixtureIdentity -Path ($env:WINDIR))
   $settingProbe=Invoke-RustFileContract 'file-immediate-delete-setting' $s.files;$setting=$settingProbe.result
   if(!$setting.confirmed){$script:skipReason='Volume has no supported explicit immediate-delete setting; settings were not changed';return}
   $script:observed.immediateDeleteSetting=$settingProbe;$before=Snapshot-R $p;$treeBefore=Snapshot-R $root;$outsideBefore=Snapshot-R $outside;$prior=Before-BinR $before;$treePrior=Before-BinR $treeBefore;$metadata=Metadata-R $s.metadata
   $dry=Delete-R $s @($p,$root,$crossLink) -Recursive -DryRun;$script:observed.dry=$dry;Assert-WireR $dry @($p,$root,$crossLink) @('would_recycle','would_recycle','would_recycle') $true;Assert-R ($dry.exitCode-eq0-and(Metadata-R $s.metadata)-ceq$metadata) 'Immediate-delete dry-run changed metadata';$null=Assert-SnapshotR $p $before;$null=Assert-SnapshotR $root $treeBefore
   if($useMcp){$session=Open-McpR $s;try{Init-McpR $session;$r=Call-McpR $session 2 'delete_files' @{paths=@($p,$root,$crossLink);recursive=$true};Assert-R (!$r.failed) 'Immediate-delete MCP failed'}finally{Close-McpR $session}}else{$r=Delete-R $s @($p,$root,$crossLink) -Recursive;Assert-R ($r.exitCode-eq0) 'Immediate-delete CLI failed'}
   $script:observed.delete=$r;Assert-WireR $r @($p,$root,$crossLink) @('permanently_deleted','permanently_deleted','permanently_deleted');Assert-R (![IO.File]::Exists($p)-and![IO.Directory]::Exists($root)) 'Immediate-delete source remained';Assert-R (!(Test-Path -LiteralPath $crossLink)-and((Get-FileFixtureIdentity -Path ($env:WINDIR))-ceq$windowsId)) 'Cross-volume junction or its target changed incorrectly';$null=Assert-SnapshotR $outside $outsideBefore;Assert-NoNewBinR $before[0].Id $prior;Assert-NoNewBinR $treeBefore[0].Id $treePrior;No-FileRecordsR $s
  }
  Case-R ($transport+'-case-sensitive-immediate-delete') -RequiresProbe {
   $s=New-ScopeR ($transport+'-cs-immediate-delete') -HostVolume
   $settingProbe=Invoke-RustFileContract 'file-immediate-delete-setting' $s.files;$setting=$settingProbe.result
   if(!$setting.confirmed){$script:skipReason='Volume has no supported explicit immediate-delete setting; settings were not changed';return}
   $script:observed.immediateDeleteSetting=$settingProbe
   # 属性は通常tokenのfsutilで、空のdirectoryへ明示的に付ける（継承に頼らない）。付けられなければ合格に数えない。
   $fsutil=Join-Path $env:SystemRoot 'System32/fsutil.exe'
   $enableCs={param($directory) $out=@(& $fsutil file SetCaseSensitiveInfo $directory enable 2>&1);$code=$LASTEXITCODE;if($code-ne0-or!(Get-FileFixtureCaseSensitive -Path $directory)){$script:observed.enableFailure=@{path=$directory;exitCode=$code;output=$out};return $false};return $true}
   $parent=Join-Path $s.files 'cs-parent';$null=[IO.Directory]::CreateDirectory($parent)
   if(!(& $enableCs $parent)){$script:skipReason='Case-sensitive attribute unverified: native fsutil refused this token/filesystem.';return}
   $root=Join-Path $parent 'Root';$null=[IO.Directory]::CreateDirectory($root);Assert-R (& $enableCs $root) 'Case-sensitive root attribute could not be set'
   [IO.File]::WriteAllText((Join-Path $root 'Case.txt'),'upper');[IO.File]::WriteAllText((Join-Path $root 'case.txt'),'lower')
   foreach($name in @('Sub','sub')){$sub=Join-Path $root $name;$null=[IO.Directory]::CreateDirectory($sub);Assert-R (& $enableCs $sub) ('Case-sensitive attribute could not be set on '+$name);[IO.File]::WriteAllText((Join-Path $sub 'inner.txt'),$name)}
   $sibling=Join-Path $parent 'Target';$null=[IO.Directory]::CreateDirectory($sibling);[IO.File]::WriteAllText((Join-Path $sibling 'keep.txt'),'keep')
   # 大小違いの兄弟`root`（Rootと別の実体）も置き、Rootの削除で取り違えないことを確かめる。
   $lowerSibling=Join-Path $parent 'root';$null=[IO.Directory]::CreateDirectory($lowerSibling);Assert-R (& $enableCs $lowerSibling) 'Case-sensitive attribute could not be set on the lower-case sibling';[IO.File]::WriteAllText((Join-Path $lowerSibling 'lower.txt'),'lower sibling')
   $before=Snapshot-R $root;Assert-R ($before.Count-eq7) 'Case-sensitive tree was not established';$siblingBefore=Snapshot-R $sibling;$lowerBefore=Snapshot-R $lowerSibling;Assert-R ($lowerBefore[0].Id-cne$before[0].Id) 'Case variant sibling must be a distinct object';$prior=Before-BinR $before
   if($useMcp){$session=Open-McpR $s;try{Init-McpR $session;$r=Call-McpR $session 2 'delete_files' @{paths=@($root);recursive=$true};Assert-R (!$r.failed) 'Case-sensitive immediate-delete MCP failed'}finally{Close-McpR $session}}else{$r=Delete-R $s @($root) -Recursive;Assert-R ($r.exitCode-eq0) 'Case-sensitive immediate-delete CLI failed'}
   $script:observed.delete=$r;Assert-WireR $r @($root) @('permanently_deleted')
   Assert-R (![IO.Directory]::Exists($root)-and![IO.File]::Exists((Join-Path $root 'Case.txt'))-and![IO.File]::Exists((Join-Path $root 'case.txt'))) 'Case-sensitive source remained'
   $null=Assert-SnapshotR $sibling $siblingBefore;$null=Assert-SnapshotR $lowerSibling $lowerBefore;Assert-NoNewBinR $before[0].Id $prior;No-FileRecordsR $s
  }
 }
 Case-R 'core-immediate-delete-replacement-retained' -RequiresProbe {
  $s=New-ScopeR 'immediate-delete-replacement' -HostVolume
  $setting=Invoke-RustFileContract 'file-immediate-delete-setting' $s.files
  if(!$setting.result.confirmed){$script:skipReason='Volume has no supported explicit immediate-delete setting; settings were not changed';return}
  $script:observed.native=Invoke-RustFileContract 'file-immediate-delete-replacement' $s.files
  No-FileRecordsR $s
 }
 Case-R 'cli-reserved-file-mixed-dry-and-permanent' {
  $s=New-ScopeR 'reserved-cli';$p=Join-Path $s.files 'NUL';$xp='\\?\'+$p;[IO.File]::WriteAllBytes($xp,[byte[]](1..144));$ordinary=File-R $s 'ordinary';$missing=Join-Path $s.files 'LPT2.txt'
  $before=Snapshot-R $xp;$prior=Before-BinR $before;$normalBefore=Snapshot-R $ordinary;$normalPrior=Before-BinR $normalBefore;$metadata=Metadata-R $s.metadata
  $dry=Delete-R $s @($p,$ordinary,$missing) -DryRun;$script:observed.dry=$dry;Assert-WireR $dry @($p,$ordinary,$missing) @('would_permanently_delete','would_recycle','already_absent') $true;Assert-R ($dry.exitCode-eq0-and(Metadata-R $s.metadata)-ceq$metadata) 'Reserved dry-run failed or changed metadata';$null=Assert-SnapshotR $xp $before;$null=Assert-SnapshotR $ordinary $normalBefore;Assert-NoNewBinR $before[0].Id $prior
  $r=Delete-R $s @($p,$ordinary,$missing);$script:observed.delete=$r;Assert-WireR $r @($p,$ordinary,$missing) @('permanently_deleted','recycled','already_absent');Assert-R ($r.exitCode-eq0-and![IO.File]::Exists($xp)) 'Reserved file was not permanently removed';Assert-NoNewBinR $before[0].Id $prior;$null=Restore-BinR $s $ordinary $normalBefore $normalPrior;No-FileRecordsR $s
 }
 Case-R 'mcp-reserved-file-hardlink-survivor' {
  $s=New-ScopeR 'reserved-mcp';$p=Join-Path $s.files 'COM¹.txt';$xp='\\?\'+$p;[IO.File]::WriteAllBytes($xp,[byte[]](1..120));$alias=Join-Path $s.files 'survivor';(New-FileFixtureHardlink -Link ($alias) -Source ($xp) -Scope $s.files);$before=Snapshot-R $xp;$aliasBefore=Snapshot-R $alias;$prior=Before-BinR $before;$session=Open-McpR $s
  try{Init-McpR $session;$dry=Call-McpR $session 2 'delete_files' @{paths=@($p);dryRun=$true};Assert-R (!$dry.failed) 'MCP reserved dry-run failed';Assert-WireR $dry @($p) @('would_permanently_delete') $true;$null=Assert-SnapshotR $xp $before;Assert-NoNewBinR $before[0].Id $prior;$r=Call-McpR $session 3 'delete_files' @{paths=@($p)};$script:observed.delete=$r;Assert-R (!$r.failed) 'MCP reserved deletion failed';Assert-WireR $r @($p) @('permanently_deleted')}finally{Close-McpR $session}
  Assert-R (![IO.File]::Exists($xp)) 'Reserved hardlink name remains';Assert-NoNewBinR $before[0].Id $prior;$after=Snapshot-R $alias;foreach($field in @('Id','Attributes','SecurityBase64','ReparseTag')){Assert-R ($after[0].$field-ceq$aliasBefore[0].$field) ('Survivor '+$field+' changed')};Assert-R ($after[0].NumberOfLinks-eq1-and(($after[0].Streams|ConvertTo-Json -Depth 10 -Compress)-ceq($aliasBefore[0].Streams|ConvertTo-Json -Depth 10 -Compress))) 'Survivor contents or links changed';No-FileRecordsR $s
 }
 Case-R 'cli-reserved-and-recycled-hardlinks-readonly' {
  $s=New-ScopeR 'reserved-mixed-hardlinks';$p=Join-Path $s.files 'NUL';$xp='\\?\'+$p;[IO.File]::WriteAllBytes($xp,[byte[]](1..128));[IO.File]::WriteAllText(($xp+':proof'),'ADS proof',$utf8);$ordinary=Join-Path $s.files 'ordinary';$survivor=Join-Path $s.files 'survivor';(New-FileFixtureHardlink -Link ($ordinary) -Source ($xp) -Scope $s.files);(New-FileFixtureHardlink -Link ($survivor) -Source ($xp) -Scope $s.files);[IO.File]::SetAttributes($xp,[IO.FileAttributes]::ReadOnly-bor[IO.FileAttributes]::Archive)
  $before=Snapshot-R $survivor;$prior=Before-BinR $before;Assert-R ($before[0].NumberOfLinks-eq3) 'Shared hardlink fixture invalid';$dry=Delete-R $s @($p,$ordinary) -DryRun;Assert-WireR $dry @($p,$ordinary) @('would_permanently_delete','would_recycle') $true;$null=Assert-SnapshotR $survivor $before
  $r=Delete-R $s @($p,$ordinary);$script:observed.delete=$r;Assert-WireR $r @($p,$ordinary) @('permanently_deleted','recycled');Assert-R ($r.exitCode-eq0-and![IO.File]::Exists($xp)) 'Mixed reserved hardlink deletion failed';$after=Snapshot-R $survivor;foreach($field in @('Id','Attributes','ReparseTag')){Assert-R ($after[0].$field-ceq$before[0].$field) ('Mixed survivor '+$field+' changed')};Assert-R ($after[0].NumberOfLinks-eq2-and(($after[0].Streams|ConvertTo-Json -Depth 10 -Compress)-ceq($before[0].Streams|ConvertTo-Json -Depth 10 -Compress))) 'Mixed survivor contents, ADS or links changed';$bin=(Find-FileFixtureBinNew -ExpectedId ($before[0].Id) -PriorPidls ($prior));$binProof=Snapshot-R $bin.PhysicalPath;Assert-R ($binProof[0].Id-ceq$before[0].Id) 'Recycled alias identity changed';$null=Restore-WindowsVerbR $bin $ordinary $s.files;No-FileRecordsR $s
 }
 Case-R 'cli-reserved-directory-link-and-syntax-rejected' {
  $s=New-ScopeR 'reserved-rejections';$directory=Join-Path $s.files 'NUL';$xdir='\\?\'+$directory;$null=[IO.Directory]::CreateDirectory($xdir);$ordinary=File-R $s 'ordinary';$before=Snapshot-R $ordinary;$dirBefore=Snapshot-R $xdir
  $normalized=Join-Path $s.files 'reserved-directory-fixture';$caseError=$null
  try{
  $dry=Delete-R $s @($directory) -DryRun -Recursive;Assert-R ($dry.exitCode-ne0-and$dry.json.items[0].status-ceq'failed') 'Reserved directory dry-run accepted';$r=Delete-R $s @($ordinary,$directory) -Recursive;Assert-R ($r.exitCode-ne0) 'Reserved directory accepted in batch';$null=Assert-SnapshotR $ordinary $before;$null=Assert-SnapshotR $xdir $dirBefore
  $link=Join-Path $s.files 'AUX';$xlink='\\?\'+$link;$null=New-Item -ItemType Junction -Path $xlink -Target $s.files;$linkBefore=Snapshot-R $xlink;$r=Delete-R $s @($ordinary,$link);Assert-R ($r.exitCode-ne0) 'Reserved junction accepted';$null=Assert-SnapshotR $ordinary $before;$null=Assert-SnapshotR $xlink $linkBefore
  foreach($bad in @('NUL','\\.\NUL',($ordinary+':stream'),(Join-Path $directory 'child'),($s.files+'\..\outside'))){$r=Delete-R $s @($bad) -DryRun;Assert-R ($r.exitCode-ne0) ('Invalid syntax accepted: '+$bad)};$null=Assert-SnapshotR $ordinary $before;No-FileRecordsR $s
   $rejected=$false;try{(Normalize-FileFixtureReservedDirectory -Source ($xdir) -Destination ($normalized) -ExpectedId ('wrong-id') -Scope ($s.files))}catch{$rejected=$true;$script:observed.normalizationWrongIdError=$_.Exception.Message};Assert-R $rejected 'Normalization accepted another ID';$null=Assert-SnapshotR $xdir $dirBefore;Assert-R (![IO.File]::Exists($normalized)-and![IO.Directory]::Exists($normalized)) 'Wrong-ID normalization created destination'
   [IO.File]::WriteAllText($normalized,'occupied destination');$occupied=Snapshot-R $normalized;$rejected=$false
   try{(Normalize-FileFixtureReservedDirectory -Source ($xdir) -Destination ($normalized) -ExpectedId ($dirBefore[0].Id) -Scope ($s.files))}catch{$rejected=$true;$script:observed.normalizationExistingDestinationError=$_.Exception.Message};Assert-R $rejected 'Normalization replaced an existing destination';$null=Assert-SnapshotR $xdir $dirBefore;$null=Assert-SnapshotR $normalized $occupied
   (Move-FileFixtureOwned -Source ($normalized) -Destination ((Join-Path $s.files 'occupied-destination-proof')) -ExpectedId ($occupied[0].Id) -Scope ($s.files))
  }catch{$caseError=$_;$script:observed.reservedCaseError=$_.Exception.Message;throw}
  finally{
   try{(Normalize-FileFixtureReservedDirectory -Source ($xdir) -Destination ($normalized) -ExpectedId ($dirBefore[0].Id) -Scope ($s.files));$script:observed.reservedNormalization=@{source=$xdir;destination=$normalized;expectedId=$dirBefore[0].Id;actualId=(Get-FileFixtureIdentity -Path ($normalized))}}
   catch{$script:observed.reservedNormalizationError=$_.Exception.Message;if(!$caseError){throw}}
  }
 }
 Case-R 'cli-reserved-locked-preflight-retains-batch' {
  $s=New-ScopeR 'reserved-locked';$p=Join-Path $s.files 'CON.txt';$xp='\\?\'+$p;[IO.File]::WriteAllBytes($xp,[byte[]](1..80));$ordinary=File-R $s 'ordinary';$before=Snapshot-R $xp;$normalBefore=Snapshot-R $ordinary;$hold=(New-FileFixtureHold -Path ($xp) -Scope $s.files -Mode no-delete)
  try{$r=Delete-R $s @($ordinary,$p);Assert-R ($r.exitCode-ne0) 'Locked reserved name did not fail preflight'}finally{$hold.Dispose()};$null=Assert-SnapshotR $xp $before;$null=Assert-SnapshotR $ordinary $normalBefore;No-FileRecordsR $s
 }
 Case-R 'cli-error-output-distinguishes-mcp-command' {
  $s=New-ScopeR 'cli-error-output'
  foreach($value in @('mcp','other')){
   $r=Invoke-R $s @('registry-delete','--view','64','--dry-run','--value-name',$value,'--','INVALID')
   Assert-R ($r.exitCode-ne0-and$r.json-and$r.json.error-and!$r.stderr.Trim()) 'CLI error did not stay in stdout JSON'
  }
  $mcp=Invoke-R $s @('mcp','unexpected')
  Assert-R ($mcp.exitCode-ne0-and!$mcp.stdout.Trim()-and$mcp.stderr.Trim()) 'MCP argument error polluted protocol stdout'
  $missing=Finish-R (Start-R $ExecutablePath (Join-Path $s.root 'missing-config.json') @('mcp'))
  Assert-R ($missing.exitCode-ne0-and!$missing.stdout.Trim()-and$missing.stderr.Trim()) 'MCP startup error polluted protocol stdout'
 }
 Case-R 'cli-file-ads-native-windows-roundtrip' {$s=New-ScopeR 'file';$p=File-R $s '空白 & 日本語.txt';[IO.File]::WriteAllText($p+':proof','ADS proof',$utf8);$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0-and![IO.File]::Exists($p)) 'CLI recycling failed';No-FileRecordsR $s;$null=Restore-BinR $s $p $before $prior}
 # DEL・C1制御文字はWin32で正当な名前として削除でき、C0制御文字だけを入力検証で拒否することを確認する。
 Case-R 'cli-del-and-c1-control-names-roundtrip-c0-rejected' {$s=New-ScopeR 'control-names';$p=File-R $s ('del'+[char]0x7f+'c1'+[char]0x80+[char]0x85+[char]0x9f+'.txt');$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0-and![IO.File]::Exists($p)) 'DEL/C1 name was not recycled';No-FileRecordsR $s;$null=Restore-BinR $s $p $before $prior;$other=File-R $s 'c0-sibling';$otherBefore=Snapshot-R $other;$bad=Join-Path $s.files ('c0'+[char]0x1+'name');$r=Delete-R $s @($other,$bad);Assert-R ($r.exitCode-ne0) 'C0 control name was accepted';$null=Assert-SnapshotR $other $otherBefore;No-FileRecordsR $s}
 Case-R 'cli-recursive-directory-members-preserved' {$s=New-ScopeR 'tree';$null=File-R $s 'tree/one.txt';$null=File-R $s 'tree/nested/two.txt' 32;$p=Join-Path $s.files 'tree';$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p) -Recursive;Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Tree recycle failed';$null=Restore-BinR $s $p $before $prior}
 Case-R 'cli-empty-directory-native-roundtrip' {$s=New-ScopeR 'empty';$p=Join-Path $s.files 'empty';$null=[IO.Directory]::CreateDirectory($p);$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Empty directory recycle failed';$null=Restore-BinR $s $p $before $prior}
 Case-R 'cli-nonrecursive-nonempty-preserved' {$s=New-ScopeR 'nonrecursive';$null=File-R $s 'tree/file';$p=Join-Path $s.files 'tree';$before=Snapshot-R $p;$r=Delete-R $s @($p);Assert-R ($r.exitCode-ne0) 'Nonrecursive nonempty directory accepted';$null=Assert-SnapshotR $p $before;No-FileRecordsR $s}
 Case-R 'cli-duplicate-and-parent-child-preflight-preserved' {$s=New-ScopeR 'overlap';$p=File-R $s 'tree/child';$root=Split-Path $p;$before=Snapshot-R $root;foreach($paths in @(@($p,$p),@($root,$p))){$r=Delete-R $s $paths -Recursive;Assert-R ($r.exitCode-ne0) 'Duplicate/overlap accepted';$null=Assert-SnapshotR $root $before};No-FileRecordsR $s}
 Case-R 'cli-one-invalid-target-preserves-whole-batch' {$s=New-ScopeR 'preflight';$good=File-R $s 'good';$bad=File-R $s 'tree/child';$bad=Split-Path $bad;$before=Snapshot-R $s.files;$r=Delete-R $s @($good,$bad);Assert-R ($r.exitCode-ne0) 'Invalid nonrecursive target accepted';$null=Assert-SnapshotR $s.files $before;No-FileRecordsR $s}
 Case-R 'cli-dry-run-source-and-metadata-unchanged' {$s=New-ScopeR 'dry';$p=File-R $s 'dry';$before=Snapshot-R $s.files;$metadata=Metadata-R $s.metadata;$config=(Get-FileHash $s.config).Hash;$r=Delete-R $s @($p) -DryRun;Assert-WireR $r @($p) @('would_recycle') $true;Assert-R ($r.exitCode-eq0-and(Metadata-R $s.metadata)-ceq$metadata-and(Get-FileHash $s.config).Hash-ceq$config) 'Dry-run changed metadata/config';$null=Assert-SnapshotR $s.files $before;No-FileRecordsR $s}
 Case-R 'cli-already-absent-has-no-operation-id' {$s=New-ScopeR 'absent';$p=Join-Path $s.files 'never-created';$r=Delete-R $s @($p);Assert-WireR $r @($p) @('already_absent');Assert-R ($r.exitCode-eq0) 'Absent target failed';No-FileRecordsR $s}
 Case-R 'cli-hardlink-surviving-alias-preserved' {$s=New-ScopeR 'hardlink';$p=File-R $s 'first';$alias=Join-Path $s.files 'survivor';(New-FileFixtureHardlink -Link ($alias) -Source ($p) -Scope $s.files);$before=Snapshot-R $p;$aliasBefore=Snapshot-R $alias;$prior=Before-BinR $before;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Hardlink recycle failed';$script:observed.survivingAliasInBin=Assert-SnapshotR $alias $aliasBefore -WindowsManagedBin;$null=Restore-BinR $s $p $before $prior;$null=Assert-SnapshotR $alias $aliasBefore -WindowsInheritance}
 Case-R 'cli-directory-link-does-not-follow-target' {$s=New-ScopeR 'junction';$target=File-R $s 'target/child';$target=Split-Path $target;$beforeTarget=Snapshot-R $target;$p=Join-Path $s.files 'junction';$null=New-Item -ItemType Junction -Path $p -Target $target;$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p) -Recursive;Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Known junction recycle failed';$null=Assert-SnapshotR $target $beforeTarget;$null=Restore-BinR $s $p $before $prior;$null=Assert-SnapshotR $target $beforeTarget}
 Case-R 'cli-readonly-file-native-roundtrip' {$s=New-ScopeR 'readonly';$p=File-R $s 'readonly';[IO.File]::SetAttributes($p,[IO.FileAttributes]::ReadOnly-bor[IO.FileAttributes]::Archive);$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Read-only recycle failed';$null=Restore-BinR $s $p $before $prior}
 Case-R 'cli-parallel-independent-input-order' {$s=New-ScopeR 'parallel';$paths=@(0..15|ForEach-Object {File-R $s ('file-'+$_) (31+$_)});$proofs=@($paths|ForEach-Object {, (Snapshot-R $_)});$prior=@($proofs|ForEach-Object {, (Before-BinR $_)});$r=Delete-R $s $paths;Assert-WireR $r $paths (@($paths|ForEach-Object {'recycled'}));Assert-R ($r.exitCode-eq0) 'Parallel recycle failed';foreach($i in 0..15){$null=Restore-BinR $s $paths[$i] $proofs[$i] $prior[$i]};No-FileRecordsR $s}
 Case-R 'cli-sync-path-limit-dry-run-and-delete' {
  # 既定の件数は src/rust/files/mod.rs の Windows の SYNC_PATH_LIMIT と同じ値。計測の合格条件は dry-run 30秒以下・実削除120秒以下。
  # 計測だけ複数の件数で行うときは PRUNLET_E2E_SYNC_SIZES（例 256,1024）で上書きする。
  $sizes=@($(if($env:PRUNLET_E2E_SYNC_SIZES){$env:PRUNLET_E2E_SYNC_SIZES-split','|ForEach-Object {[int]$_}}else{1024}));$script:observed.syncLimit=@()
  foreach($limit in $sizes){
   $s=New-ScopeR ('sync-limit-'+$limit);$paths=@(0..($limit-1)|ForEach-Object {File-R $s ('limit/f'+$_.ToString('D4')) 16})
   # ゴミ箱の往復は標本だけで確かめ、残りは Windows のゴミ箱に残す（今回 fixture の小さな項目だけ）。
   $sampleIndexes=@(0,1,[int]($limit/2),($limit-1));$proofs=@($sampleIndexes|ForEach-Object {,(Snapshot-R $paths[$_])});$prior=@($proofs|ForEach-Object {,(Before-BinR $_)})
   $metadata=Metadata-R $s.metadata;$config=(Get-FileHash $s.config).Hash
   $clock=[Diagnostics.Stopwatch]::StartNew();$r=Delete-R $s $paths -DryRun -TimeoutSeconds 600;$dryRunSeconds=$clock.Elapsed.TotalSeconds
   $timing=@{count=$limit;dryRunSeconds=$dryRunSeconds;dryRunStdoutBytes=$r.stdout.Length};$script:observed.syncLimit+=$timing
   Assert-WireR $r $paths (@($paths|ForEach-Object {'would_recycle'})) $true;Assert-R ($r.exitCode-eq0-and(Metadata-R $s.metadata)-ceq$metadata-and(Get-FileHash $s.config).Hash-ceq$config) 'Limit-sized dry-run failed or changed metadata/config'
   Assert-R (@($paths|Where-Object {[IO.File]::Exists($_)}).Count-eq$limit) 'Limit-sized dry-run changed the sources'
   Assert-R ($dryRunSeconds-le30) ('Dry-run of '+$limit+' paths took '+$dryRunSeconds+' seconds')
   $clock.Restart();$r=Delete-R $s $paths -TimeoutSeconds 600;$deleteSeconds=$clock.Elapsed.TotalSeconds;$timing.deleteSeconds=$deleteSeconds;$timing.deleteStdoutBytes=$r.stdout.Length
   Assert-WireR $r $paths (@($paths|ForEach-Object {'recycled'}));Assert-R ($r.exitCode-eq0) 'Limit-sized recycle failed'
   Assert-R (@($paths|Where-Object {[IO.File]::Exists($_)}).Count-eq0) 'Limit-sized recycle left sources'
   Assert-R ($deleteSeconds-le120) ('Delete of '+$limit+' paths took '+$deleteSeconds+' seconds')
   foreach($i in 0..($sampleIndexes.Count-1)){$null=Restore-BinR $s $paths[$sampleIndexes[$i]] $proofs[$i] $prior[$i]};No-FileRecordsR $s
  }
 }
 Case-R 'cli-sync-path-limit-exceeded-and-oversized-paths-file-preserve-sources' {
  $s=New-ScopeR 'sync-limit-refusal';$p=File-R $s 'keep';$before=Snapshot-R $p;$metadata=Metadata-R $s.metadata
  $countText='Paths file must contain between 1 and 1024 path strings; no targets were changed. This is an input limit, not a policy refusal: split larger lists into paths files of at most 1024 entries and run the same command once per file. Pass a parent folder once with --recursive only when the whole folder is authorized for deletion.'
  $bytesText='Paths file exceeds 4 MiB; no targets were changed. Split the paths into smaller paths files and run the same command once per file.'
  $many=@($p)+@(1..4096|ForEach-Object {Join-Path $s.files ('absent-'+$_)})
  foreach($dry in @($false,$true)){$r=Delete-R $s $many -DryRun:$dry -TimeoutSeconds 600;Assert-R ($r.exitCode-eq1-and$r.json.error-ceq$countText-and$r.json.type-ceq'ArgumentException') 'Over-limit paths file was not refused with the recovery guidance'}
  $long='x'*1100;$big=@(1..4000|ForEach-Object {Join-Path $s.files ($long+$_)})
  $r=Delete-R $s $big -TimeoutSeconds 600;Assert-R ($r.exitCode-eq1-and$r.json.error-ceq$bytesText) 'Oversized paths file was not refused with the split guidance'
  $null=Assert-SnapshotR $p $before;Assert-R ((Metadata-R $s.metadata)-ceq$metadata) 'Refused request changed metadata';No-FileRecordsR $s
 }
 Case-R 'mcp-path-count-limit-256-and-split-guidance' {
  $s=New-ScopeR 'mcp-limit';$paths=@(0..255|ForEach-Object {File-R $s ('m'+$_.ToString('D3')) 16});$extra=File-R $s 'm256' 16;$before=Snapshot-R $s.files
  $limitText='Paths must contain 1 to 256 strings; no targets were changed. This is an input limit, not a policy refusal: call delete_files again with batches of at most 256 paths. Pass a parent folder once with recursive=true only when the whole folder is authorized for deletion.'
  $session=Open-McpR $s
  try{
   Init-McpR $session;$initial=@($session.transcript|Where-Object {$_.received-and$_.received.id-eq1});Assert-R ($initial.Count-eq1) 'MCP initialize response missing'
   $r=Call-McpR $session 2 'delete_files' @{paths=$paths;dryRun=$true};Assert-R (!$r.failed-and$r.json.items.Count-eq256) 'MCP rejected exactly 256 paths'
   $over=@($paths)+@($extra)
   $r=Call-McpR $session 3 'delete_files' @{paths=$over;dryRun=$true};Assert-R ($r.failed-and$r.response.error.code-eq-32602-and$r.response.error.message-ceq$limitText) 'MCP did not refuse 257 paths with the split guidance'
   $r=Call-McpR $session 4 'delete_files' @{paths=$over;action='enqueue'};Assert-R ($r.failed-and$r.response.error.code-eq-32602-and$r.response.error.message-ceq$limitText) 'MCP did not refuse 257 queued paths with the split guidance'
   $r=Rpc-R $session @{jsonrpc='2.0';id=5;method='tools/list'};$tool=@($r.result.tools|Where-Object {$_.name-ceq'delete_files'})[0]
   foreach($guidance in @($initial[0].received.result.instructions,$tool.description)){Assert-R ($guidance.Contains('at most 256 paths')-and$guidance.Contains('do not automatically resend failed or ambiguous items')) 'MCP guidance omitted the path count limit'}
  }finally{Close-McpR $session};$null=Assert-SnapshotR $s.files $before;No-FileRecordsR $s
 }
 Case-R 'cli-budget-and-purge-cannot-consume-bin' {$s=New-ScopeR 'budget';$prepared=Invoke-R $s @('migrate','--apply');Assert-R ($prepared.exitCode-eq0-and$prepared.json.registryReady-and$prepared.json.complete) 'Empty registry namespace preparation failed';$s.expectedMetadataMembers=@(Get-ChildItem -LiteralPath $s.metadata -Force -Recurse|ForEach-Object {$_.FullName.Substring($s.metadata.Length+1)});$p=File-R $s 'budget' 4096;$before=Snapshot-R $p;$prior=Before-BinR $before;$config=Get-Content $s.config -Raw|ConvertFrom-Json -AsHashtable;$config.maxRecoveryBytes=1;$config.retentionDays=1;Save-R $s.config $config;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');$item=(Find-FileFixtureBinNew -ExpectedId ($before[0].Id) -PriorPidls ($prior));$bin=Snapshot-R $item.PhysicalPath;foreach($args in @(@('maintain','--dry-run'),@('maintain','--apply'))){$r=Invoke-R $s $args;Assert-R ($r.exitCode-eq0) 'Registry-only maintenance failed';$null=Assert-SnapshotR $item.PhysicalPath $bin};$r=Invoke-R $s @('purge',[guid]::NewGuid().ToString('N'),'--apply');$null=Assert-SnapshotR $item.PhysicalPath $bin;$null=Restore-BinR $s $p $before $prior}
 Case-R 'cli-locked-preflight-retains-all-originals' {$s=New-ScopeR 'locked';$p=File-R $s 'locked';$other=File-R $s 'other';$before=Snapshot-R $s.files;$hold=(New-FileFixtureHold -Path ($p) -Scope $s.files -Mode no-delete);try{$r=Delete-R $s @($other,$p);Assert-R ($r.exitCode-ne0) 'Sharing violation did not fail whole preflight';Assert-R ($r.stdout-match('PID '+$PID+'\b')-and$r.stdout.Contains('Restart Manager file user')) 'Locked file did not return its holder'}finally{$hold.Dispose()};$null=Assert-SnapshotR $s.files $before;No-FileRecordsR $s}
 Case-R 'cli-metadata-target-protection-preserves-originals' {$s=New-ScopeR 'protected';$p=File-R $s 'source';$before=Snapshot-R $p;$metadata=Metadata-R $s.metadata;$r=Delete-R $s @($p,$s.metadata) -Recursive;Assert-R ($r.exitCode-ne0-and(Metadata-R $s.metadata)-ceq$metadata) 'Protected metadata target accepted/modified';$null=Assert-SnapshotR $p $before}
 Case-R 'cli-dry-run-default-recovery-root-protected-with-custom-store' {
  $s=New-ScopeR 'protected-default-recovery';$sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value;$defaultRoot=Join-Path (Get-VerificationVolumeRoot $s.store) ('.Prunlet-Recovery-'+$sid);$script:observed.defaultRecoveryRoot=$defaultRoot
  $rootExisted=Test-Path -LiteralPath $defaultRoot;$script:observed.defaultRecoveryRootExisted=$rootExisted
  $configBefore=(Get-FileHash -LiteralPath $s.config).Hash;$metadataBefore=Metadata-R $s.metadata;$r=Delete-R $s @($defaultRoot) -DryRun -Recursive;$script:observed.dry=$r
  Assert-R ((Test-Path -LiteralPath $defaultRoot)-eq$rootExisted) 'Dry-run changed whether the default recovery root exists';Assert-R ((Get-FileHash -LiteralPath $s.config).Hash-ceq$configBefore-and(Metadata-R $s.metadata)-ceq$metadataBefore) 'Dry-run changed config or metadata'
  Assert-R ($r.exitCode-ne0-and$r.json-and$r.json.items.Count-eq1-and$r.json.items[0].status-ceq'failed'-and$r.json.items[0].error-is[string]-and$r.json.items[0].error.Contains('inside or contains a volume recovery directory')) 'Default recovery root was not rejected as protected'
 }
 Case-R 'cli-dry-run-cross-volume-junction-recovery-target-protected' {
  # 出力先volumeとは別の実在する固定ドライブを設定キーに使う。無ければfixtureを作らずskip（未検証）として残す。
  $otherVolume=Get-VerificationOtherFixedVolumeRoot $OutputDirectory;if(!$otherVolume){$script:skipReason='Cross-volume junction boundary unverified: no ready fixed drive other than the output volume was found; no fixture was created.';return};$script:observed.otherVolume=$otherVolume
  $s=New-ScopeR 'protected-cross-volume-junction' -HostVolume;$child=File-R $s 'recovery-target/child';$target=Split-Path $child;$junction=Join-Path $s.root 'recovery-junction';$null=New-Item -ItemType Junction -Path $junction -Target $target
  $beforeTarget=Snapshot-R $target;$beforeLink=Snapshot-R $junction;$targetPrior=Before-BinR $beforeTarget;$linkPrior=Before-BinR $beforeLink;$config=Get-Content $s.config -Raw|ConvertFrom-Json -AsHashtable;$config.volumeRecoveryDirectories=@{(Get-VerificationVolumeRoot $s.store)=$s.store;$otherVolume=$junction};Save-R $s.config $config;$configBefore=(Get-FileHash -LiteralPath $s.config).Hash;$metadataBefore=Metadata-R $s.metadata
  $r=Delete-R $s @($target) -DryRun -Recursive;$script:observed.dry=$r;$null=Assert-SnapshotR $target $beforeTarget;$null=Assert-SnapshotR $junction $beforeLink;Assert-NoNewBinR $beforeTarget[0].Id $targetPrior;Assert-NoNewBinR $beforeLink[0].Id $linkPrior;Assert-R ((Get-FileHash -LiteralPath $s.config).Hash-ceq$configBefore-and(Metadata-R $s.metadata)-ceq$metadataBefore) 'Dry-run changed config or metadata'
  Assert-R ($r.exitCode-ne0-and$r.json-and$r.json.items.Count-eq1-and$r.json.items[0].status-ceq'failed'-and$r.json.items[0].error-is[string]-and$r.json.items[0].error.Contains('Configured recovery directory could not be validated')) 'Cross-volume junction recovery target was not rejected'
 }
 Case-R 'cli-dry-run-cross-volume-recovery-directory-protected' {
  # 出力先volumeとは別の実在する固定ドライブを設定キーに使う。無ければfixtureを作らずskip（未検証）として残す。
  $otherVolume=Get-VerificationOtherFixedVolumeRoot $OutputDirectory;if(!$otherVolume){$script:skipReason='Cross-volume directory boundary unverified: no ready fixed drive other than the output volume was found; no fixture was created.';return};$script:observed.otherVolume=$otherVolume
  $s=New-ScopeR 'protected-cross-volume-directory' -HostVolume;$child=File-R $s 'recovery-target/child';$target=Split-Path $child;$beforeTarget=Snapshot-R $target;$targetPrior=Before-BinR $beforeTarget
  $config=Get-Content $s.config -Raw|ConvertFrom-Json -AsHashtable;$config.volumeRecoveryDirectories=@{(Get-VerificationVolumeRoot $s.store)=$s.store;$otherVolume=$target};Save-R $s.config $config;$configBefore=(Get-FileHash -LiteralPath $s.config).Hash;$metadataBefore=Metadata-R $s.metadata
  $r=Delete-R $s @($target) -DryRun -Recursive;$script:observed.dry=$r;$null=Assert-SnapshotR $target $beforeTarget;Assert-NoNewBinR $beforeTarget[0].Id $targetPrior;Assert-R ((Get-FileHash -LiteralPath $s.config).Hash-ceq$configBefore-and(Metadata-R $s.metadata)-ceq$metadataBefore) 'Dry-run changed config or metadata'
  Assert-R ($r.exitCode-ne0-and$r.json-and$r.json.items.Count-eq1-and$r.json.items[0].status-ceq'failed'-and$r.json.items[0].error-is[string]-and$r.json.items[0].error.Contains('Configured recovery directory must remain on its configured volume')) 'Cross-volume recovery directory was not rejected'
 }
 Case-R 'cli-absent-drive-recovery-setting-does-not-block-unrelated-delete' {
  # 取り外したドライブの互換設定`volumeRecoveryDirectories`が残っていても、無関係なボリューム上の削除は止まらない（警告だけを返す）。
  # 値が存在するボリューム上でキーが別ボリュームの設定は、上の2つのクロスボリュームのケースが引き続き拒否することを確認する。
  $present=@([IO.DriveInfo]::GetDrives()|ForEach-Object {$_.Name.Substring(0,1).ToUpperInvariant()});$letter=@('Z','Y','X','W','V','U','T','S','R','Q','P'|Where-Object {$present-notcontains$_-and!(Test-Path -LiteralPath ($_+':\'))})|Select-Object -First 1
  if(!$letter){$script:skipReason='Absent-drive recovery setting unverified: no unused drive letter was found; no fixture was created.';return};$script:observed.absentDrive=$letter
  $s=New-ScopeR 'absent-drive-setting';$p=File-R $s 'source';$config=Get-Content $s.config -Raw|ConvertFrom-Json -AsHashtable;$config.volumeRecoveryDirectories=@{($letter+':\')=($letter+':\Prunlet-Absent-Recovery')};Save-R $s.config $config
  $before=Snapshot-R $p;$prior=Before-BinR $before;$dry=Delete-R $s @($p) -DryRun;$script:observed.dry=$dry;Assert-WireR $dry @($p) @('would_recycle') $true
  Assert-R ($dry.exitCode-eq0-and@($dry.json.warnings|Where-Object {$_-like'*recovery directory was not evaluated because its drive is not present*'}).Count-eq1) 'Absent-drive recovery setting blocked the dry-run or omitted the warning'
  $r=Delete-R $s @($p);$script:observed.delete=$r;Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0-and@($r.json.warnings|Where-Object {$_-like'*recovery directory was not evaluated because its drive is not present*'}).Count-eq1) 'Absent-drive recovery setting blocked an unrelated deletion or omitted the warning';$null=Restore-BinR $s $p $before $prior
 }
 Case-R 'hook-refuses-raw-delete-without-input-rewrite' {$s=New-ScopeR 'hook';$p=File-R $s 'source';$before=Snapshot-R $p;$input=@{hook_event_name='PreToolUse';tool_name='Bash';tool_input=@{command="Remove-Item -LiteralPath '$p'";cwd=$s.files}}|ConvertTo-Json -Depth 10 -Compress;$r=Invoke-R $s @('hook') $input;Assert-R ($r.exitCode-eq0-and$r.json.hookSpecificOutput.permissionDecision-ceq'deny'-and!$r.json.hookSpecificOutput.updatedInput-and$r.stdout-match'(?i)prunlet') 'Hook did not refuse with guidance';$null=Assert-SnapshotR $p $before;No-FileRecordsR $s}
 Case-R 'mcp-exact-five-tools-and-no-file-restore' {
  $s=New-ScopeR 'mcp-tools';$session=Open-McpR $s
  try{
   Init-McpR $session;$initial=@($session.transcript|Where-Object {$_.received-and$_.received.id-eq1});Assert-R ($initial.Count-eq1) 'MCP initialize response missing';$instructions=$initial[0].received.result.instructions
   $r=Rpc-R $session @{jsonrpc='2.0';id=2;method='tools/list'};$names=@($r.result.tools.name|Sort-Object);$script:observed.tools=$names;Assert-R (($names-join',')-ceq'delete_files,delete_registry,list_operations,reconcile_registry,restore_registry') 'MCP must expose exactly the five current tools'
   $deleteTools=@($r.result.tools|Where-Object {$_.name-ceq'delete_files'});Assert-R ($deleteTools.Count-eq1) 'MCP delete_files description missing';$description=$deleteTools[0].description;$script:observed.fileGuidance=@{instructions=$instructions;description=$description}
   foreach($guidance in @($instructions,$description)){
    Assert-R ($guidance-is[string]-and$guidance.Contains('permanently_deleted')) 'MCP guidance omitted permanently_deleted status'
    Assert-R ($guidance-match'(?i)Windows reports[^.]*too large[^.]*permanent') 'MCP guidance omitted Windows size refusal and permanent deletion'
    Assert-R ($guidance-match'(?i)other recycling failures[^.]*(do not|never)[^.]*permanent') 'MCP guidance did not exclude other failures from permanent deletion'
    Assert-R ($guidance-match'(?i)dry.run cannot predict[^.]*bin-size outcome') 'MCP guidance omitted ordinary dry-run uncertainty'
    Assert-R ($guidance-match'(?i)reserved final name[^.]*permanently deleted[^.]*without using the bin' -and $guidance.Contains('would_permanently_delete')) 'MCP guidance omitted reserved file permanent deletion'
   }
   $r=Call-McpR $session 3 'restore_files' @{operationId=[guid]::NewGuid().ToString('N')};Assert-R $r.failed 'Removed file restore tool is still callable'
  }finally{Close-McpR $session};No-FileRecordsR $s
 }
 Case-R 'mcp-file-dry-run-and-native-windows-roundtrip' {$s=New-ScopeR 'mcp-file';$p=File-R $s 'MCP 空白 & source';[IO.File]::WriteAllText($p+':ads','MCP ADS',$utf8);$before=Snapshot-R $p;$prior=Before-BinR $before;$metadata=Metadata-R $s.metadata;$session=Open-McpR $s;try{Init-McpR $session;$r=Call-McpR $session 2 'delete_files' @{paths=@($p);dryRun=$true};Assert-R (!$r.failed) 'MCP dry-run failed';Assert-WireR $r @($p) @('would_recycle') $true;Assert-R ((Metadata-R $s.metadata)-ceq$metadata) 'MCP dry-run wrote metadata';$null=Assert-SnapshotR $p $before;$r=Call-McpR $session 3 'delete_files' @{paths=@($p)};Assert-R (!$r.failed) 'MCP recycle failed';Assert-WireR $r @($p) @('recycled')}finally{Close-McpR $session};No-FileRecordsR $s;$null=Restore-BinR $s $p $before $prior}
 Case-R 'mcp-invalid-input-and-notification-preserve-source' {$s=New-ScopeR 'mcp-refusal';$p=File-R $s 'source';$before=Snapshot-R $p;$session=Open-McpR $s;try{Init-McpR $session;$null=Rpc-R $session @{jsonrpc='2.0';method='tools/call';params=@{name='delete_files';arguments=@{paths=@($p)}}};$r=Call-McpR $session 2 'delete_files' @{paths=@($p);dryRun='false'};Assert-R $r.failed 'MCP accepted invalid boolean or executed a notification';$r=Call-McpR $session 3 'list_operations' @{};Assert-R $r.failed 'Unprepared registry listing did not require explicit migration'}finally{Close-McpR $session};$null=Assert-SnapshotR $p $before;No-FileRecordsR $s}
 Case-R 'cli-file-restore-route-is-not-available' {$s=New-ScopeR 'restore-route';$p=File-R $s 'source';$before=Snapshot-R $p;$r=Invoke-R $s @('restore-files',[guid]::NewGuid().ToString('N'));Assert-R ($r.exitCode-ne0) 'Removed file CLI restore route still exists';$null=Assert-SnapshotR $p $before;No-FileRecordsR $s}
 Case-R 'cli-parallel-independent-directories' {$s=New-ScopeR 'parallel-dirs';$paths=@(0..7|ForEach-Object {$child=File-R $s ('dir-'+$_+'/child');Split-Path $child});Roundtrip-BatchR $s $paths -Recursive}
 Case-R 'cli-directory-internal-hardlink-roundtrip' {$s=New-ScopeR 'dir-hardlink';$p=File-R $s 'tree/first';(New-FileFixtureHardlink -Link ((Join-Path (Split-Path $p) 'second')) -Source ($p) -Scope $s.files);Roundtrip-BatchR $s @((Split-Path $p)) -Recursive}
 Case-R 'cli-cross-directory-hardlink-alias-roundtrip' {$s=New-ScopeR 'cross-dir-hardlink';$p=File-R $s 'one/first';$two=Join-Path $s.files 'two';$null=[IO.Directory]::CreateDirectory($two);(New-FileFixtureHardlink -Link ((Join-Path $two 'second')) -Source ($p) -Scope $s.files);Roundtrip-BatchR $s @((Split-Path $p),$two) -Recursive}
 Case-R 'cli-directory-plus-file-root-alias-roundtrip' {$s=New-ScopeR 'dir-file-alias';$p=File-R $s 'one/first';$alias=Join-Path $s.files 'outside-alias';(New-FileFixtureHardlink -Link ($alias) -Source ($p) -Scope $s.files);Roundtrip-BatchR $s @((Split-Path $p),$alias) -Recursive}
 Case-R 'cli-oversized-sparse-mixed-batch' {Test-OversizeR 'cli'}
 Case-R 'mcp-oversized-sparse-mixed-batch' {Test-OversizeR 'mcp'}
 Case-R 'cli-oversized-directory-external-junction' {Test-OversizeR 'tree'}
 Case-R 'mcp-oversized-directory-external-junction' {Test-OversizeR 'mcp-tree'}
 Case-R 'cli-oversized-hardlink-surviving-alias' {Test-OversizeR 'hardlink'}
 Case-R 'cli-oversized-hardlink-alias-batch' {Test-OversizeAliasBatchR}
 Case-R 'cli-oversized-directory-hardlink-aliases' {Test-OversizeAliasBatchR -Tree}
 Case-R 'cli-oversized-cross-directory-hardlink-aliases' {Test-OversizeCrossDirectoryAliasesR}
 Case-R 'mcp-oversized-cross-directory-hardlink-aliases' {Test-OversizeCrossDirectoryAliasesR -Mcp}
 Case-R 'core-oversized-cross-directory-rendezvous' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'rendezvous'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-child-race' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'child-race'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-locked-child' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'locked-child'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-guard-probe' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'guard-probe'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-time-probe' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'time-probe'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-external-change' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'external-change'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-external-attributes' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'external-attributes'} -RequiresProbe
 Case-R 'core-oversized-cross-directory-external-masked-change' {Test-OversizeCrossDirectoryAliasesR -CoreMode 'external-masked-change'} -RequiresProbe
 Case-R 'cli-case-sensitive-directory-preserves-both-names' {
  $s=New-ScopeR 'case-sensitive';$p=Join-Path $s.files 'case-sensitive';$null=[IO.Directory]::CreateDirectory($p);$beforeRoot=Snapshot-R $p
  if($CaseSensitiveSetupHelperPath){
   $identity=[Security.Principal.WindowsIdentity]::GetCurrent();try{$sid=$identity.User.Value;$principal=[Security.Principal.WindowsPrincipal]::new($identity);$script:observed.deletionToken=@{userSid=$sid;isAdministrator=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)}}finally{$identity.Dispose()}
   $beforeFlag=(Get-FileFixtureCaseSensitive -Path ($p))
   $setupReport=Join-Path $s.root 'case-sensitive-setup.json'
   $arguments=@('-NoProfile','-File',('"{0}"'-f$CaseSensitiveSetupHelperPath),'-ExecutablePath',('"{0}"'-f$ExecutablePath),'-BuildManifestPath',('"{0}"'-f$BuildManifestPath),'-ExpectedBuildManifestSha256',$ExpectedBuildManifestSha256,'-FixturePath',('"{0}"'-f$p),'-ExpectedId',$beforeRoot[0].Id,'-ExpectedSecurityBase64',$beforeRoot[0].SecurityBase64,'-ExpectedUserSid',$sid,'-ReportPath',('"{0}"'-f$setupReport),'-TempDirectory',('"{0}"'-f$script:temp))
   $hostProcess=[Diagnostics.Process]::GetCurrentProcess();try{$pwsh=$hostProcess.MainModule.FileName}finally{$hostProcess.Dispose()}
   $helperPin=[IO.File]::Open($CaseSensitiveSetupHelperPath,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
   try{$helperHash=(Get-FileHash -LiteralPath $CaseSensitiveSetupHelperPath).Hash;$setup=Start-Process -FilePath $pwsh -ArgumentList $arguments -Verb RunAs -WindowStyle Hidden -Wait -PassThru}finally{$helperPin.Dispose()}
   try{$setupExit=$setup.ExitCode}finally{$setup.Dispose()}
   Assert-R ([IO.File]::Exists($setupReport)) 'Elevated setup report missing'
   $proof=[IO.File]::ReadAllText($setupReport)|ConvertFrom-Json -AsHashtable -Depth 100
   $script:observed.enable=@{helperPath=$CaseSensitiveSetupHelperPath;helperSha256=$helperHash;exitCode=$setupExit;proof=$proof}
   Assert-R ($setupExit-eq0-and$proof.exitCode-eq0-and$proof.fsutilExitCode-eq0) 'Elevated case-sensitive setup failed'
   Assert-R ($proof.fixturePath-ceq$p-and$proof.token.isElevated-eq$true-and$proof.token.isAdministrator-eq$true-and$proof.token.userSid-ceq$sid) 'Elevated setup token or fixture mismatch'
   Assert-R ($proof.beforeNativeId-ceq$beforeRoot[0].Id-and$proof.afterNativeId-ceq$beforeRoot[0].Id-and$proof.beforeSecurityBase64-ceq$beforeRoot[0].SecurityBase64-and$proof.afterSecurityBase64-ceq$beforeRoot[0].SecurityBase64-and$proof.beforeCaseSensitive-eq$beforeFlag-and$proof.afterCaseSensitive-eq$true) 'Elevated setup identity, security or flag mismatch'
   $currentRoot=Snapshot-R $p
   Assert-R ($currentRoot.Count-eq1-and$currentRoot[0].Id-ceq$beforeRoot[0].Id-and$currentRoot[0].SecurityBase64-ceq$beforeRoot[0].SecurityBase64-and(Get-FileFixtureCaseSensitive -Path ($p))) 'Normal-token setup reread mismatch'
   $code=$setupExit;$output=@($proof.fsutilOutput)
  }else{
   $fsutil=Join-Path $env:SystemRoot 'System32/fsutil.exe';$output=@(& $fsutil file SetCaseSensitiveInfo $p enable 2>&1);$code=$LASTEXITCODE;$script:observed.enable=@{exitCode=$code;output=$output}
  }
  $nativeCaseSensitive=(Get-FileFixtureCaseSensitive -Path ($p));$script:observed.enable.nativeFlag=$nativeCaseSensitive;if($code-ne0-or!$nativeCaseSensitive){Assert-R (($output-join' ')-match'(?i)access|denied|support|privilege|拒否|サポート|権限') 'Unknown case-sensitive setup failure';$null=Assert-SnapshotR $p $beforeRoot;$script:skipReason='Case-sensitive boundary unverified: native fsutil refused this token/filesystem.';return}
  (New-FileFixtureCaseSensitiveFile -Path ((Join-Path $p 'Case.txt')) -Scope $s.files -ExpectedParentId $beforeRoot[0].Id -Content ($utf8.GetBytes('upper')));(New-FileFixtureCaseSensitiveFile -Path ((Join-Path $p 'case.txt')) -Scope $s.files -ExpectedParentId $beforeRoot[0].Id -Content ($utf8.GetBytes('lower')));$before=Snapshot-R $p;Assert-R ($before.Count-eq3-and$before[1].Id-cne$before[2].Id) 'Distinct case-sensitive names not established';$prior=Before-BinR $before;$r=Delete-R $s @($p) -Recursive;$script:observed.recycle=$r
  Assert-R ($r.json.items[0].status-cne'permanently_deleted') 'FixtureRoot is on an immediate-delete configured volume; this case needs a Bin-enabled volume (immediate delete is covered by the case-sensitive-immediate-delete case)'
  if($r.exitCode-eq0){Assert-WireR $r @($p) @('recycled');$binItem=(Find-FileFixtureBinNew -ExpectedId ($before[0].Id) -PriorPidls ($prior));Assert-R ((Get-FileFixtureCaseSensitive -Path ($binItem.PhysicalPath))) 'Case-sensitive flag lost in Windows Bin';$script:observed.binCaseSensitive=$true;$null=Restore-BinR $s $p $before $prior;Assert-R ((Get-FileFixtureCaseSensitive -Path ($p))) 'Case-sensitive flag lost after restore';$script:observed.restoredCaseSensitive=$true}else{Assert-R (($r.json.items[0].error-join' ')-notmatch'Case-sensitive directory is not supported') 'Case-sensitive directory in the deletion target was rejected by the old protected-storage check';Assert-R ($r.json.items[0].status-in@('failed','ambiguous')) 'Case-sensitive refusal had an unknown result';$null=Assert-SnapshotR $p $before;$script:observed.outcome='native Shell refusal preserved both names and native proofs'};No-FileRecordsR $s
 }
 Case-R 'cli-protected-deny-acl-native-windows-roundtrip' {$s=New-ScopeR 'protected-acl';$p=File-R $s 'protected';$acl=Get-Acl -LiteralPath $p;$acl.SetAccessRuleProtection($true,$true);$guests=[Security.Principal.SecurityIdentifier]::new('S-1-5-32-546');$deny=[Security.AccessControl.FileSystemAccessRule]::new($guests,[Security.AccessControl.FileSystemRights]::ReadData,[Security.AccessControl.AccessControlType]::Deny);$acl.AddAccessRule($deny);Set-Acl -LiteralPath $p -AclObject $acl;$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p);Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Protected/Deny fixture recycle failed';$null=Restore-BinR $s $p $before $prior}
 Case-R 'cli-mcp-lock-over-sixty-seconds-progress-eof' {
  $s=New-ScopeR 'long-lock';$paths=@((File-R $s 'cli'),(File-R $s 'mcp'));$proofs=@($paths|ForEach-Object {,(Snapshot-R $_)});$priors=@($proofs|ForEach-Object {,(Before-BinR $_)});$pathFile=Join-Path $s.root 'cli-paths.json';Save-R $pathFile @($paths[0]);$mcp=Open-McpR $s;Init-McpR $mcp;$cli=$null;$held=$null;$messages=[Collections.Generic.List[object]]::new()
  try{
   $held=[IO.FileStream]::new((Join-Path $s.metadata 'maintenance.lock'),[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None);$clock=[Diagnostics.Stopwatch]::StartNew();$cli=Start-R $ExecutablePath $s.config @('delete','--paths-file',$pathFile)
   $request=@{jsonrpc='2.0';id=10;method='tools/call';params=@{name='delete_files';arguments=@{paths=@($paths[1])};_meta=@{progressToken='recordless-lock-token'}}};$mcp.process.StandardInput.WriteLine(($request|ConvertTo-Json -Depth 10 -Compress));$mcp.process.StandardInput.Flush();$lineTask=$mcp.process.StandardOutput.ReadLineAsync()
   while($clock.ElapsedMilliseconds-lt65000){if($lineTask.IsCompleted){$line=$lineTask.GetAwaiter().GetResult();Assert-R ($null-ne$line) 'MCP ended during exclusive wait';$message=$line|ConvertFrom-Json -AsHashtable -Depth 50;$messages.Add($message);Assert-R (!$message.ContainsKey('id')) 'MCP responded before exclusive lock release';Assert-R ($message.method-ceq'notifications/progress'-and$message.params.progressToken-ceq'recordless-lock-token') 'Unexpected wait notification/token';$lineTask=$mcp.process.StandardOutput.ReadLineAsync()};Assert-R (!$cli.process.HasExited) 'CLI ended during exclusive wait';[Threading.Thread]::Sleep(25)}
   $script:observed.lockHeldMilliseconds=$clock.ElapsedMilliseconds;$held.Dispose();$held=$null;$reply=Finish-R $cli;$cli=$null;Assert-WireR $reply @($paths[0]) @('recycled');Assert-R ($reply.exitCode-eq0-and$reply.stderr.Length-gt0) 'CLI wait lacked stderr progress or success';$mcp.process.StandardInput.Close();$final=$false
   while($true){Assert-R ($lineTask.Wait(60000)) 'MCP EOF drain timeout';$line=$lineTask.GetAwaiter().GetResult();if($null-eq$line){break};$message=$line|ConvertFrom-Json -AsHashtable -Depth 50;$messages.Add($message);if($message.ContainsKey('id')){Assert-R (!$final-and$message.id-eq10-and!$message.result.isError) 'MCP final response invalid';$wire=$message.result.content[0].text|ConvertFrom-Json -AsHashtable -Depth 30;Assert-WireR @{json=$wire} @($paths[1]) @('recycled');$final=$true}else{Assert-R (!$final-and$message.method-ceq'notifications/progress'-and$message.params.progressToken-ceq'recordless-lock-token') 'Unexpected token or progress after final response'};$lineTask=$mcp.process.StandardOutput.ReadLineAsync()}
   Assert-R ($final-and@($messages|Where-Object method -CEQ 'notifications/progress').Count-ge2) 'MCP progress/final evidence missing';$script:observed.messages=@($messages);$script:observed.cli=$reply;Close-McpR $mcp;$mcp=$null
   foreach($i in 0..1){$null=Restore-BinR $s $paths[$i] $proofs[$i] $priors[$i]}
  }finally{if($held){$held.Dispose()};if($cli){$null=Finish-R $cli};if($mcp){Close-McpR $mcp}}
 }
 Case-R 'cli-uncontended-stderr-quiet' {
  $s=New-ScopeR 'quiet';$p=File-R $s 'source';$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p);$script:observed.result=$r
  Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0-and$r.stderr.Length-eq0) 'Uncontended CLI emitted stderr or failed';$null=Restore-BinR $s $p $before $prior
 }
 foreach($tokenCase in @('number','absent')){
  Case-R "mcp-short-lock-$tokenCase" {
   $s=New-ScopeR ('short-lock-'+$tokenCase);$p=File-R $s 'source';$before=Snapshot-R $p;$prior=Before-BinR $before;$script:observed.original=$before;$script:observed.priorBin=$prior;$mcp=Open-McpR $s;Init-McpR $mcp;$held=$null;$messages=[Collections.Generic.List[object]]::new()
   try{
    $held=[IO.FileStream]::new((Join-Path $s.metadata 'maintenance.lock'),[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    $params=@{name='delete_files';arguments=@{paths=@($p)}};if($tokenCase-ceq'number'){$params._meta=@{progressToken=[long]123}}
    $request=@{jsonrpc='2.0';id=10;method='tools/call';params=$params};$mcp.process.StandardInput.WriteLine(($request|ConvertTo-Json -Depth 10 -Compress));$mcp.process.StandardInput.Flush();$pending=$mcp.process.StandardOutput.ReadLineAsync()
    $clock=[Diagnostics.Stopwatch]::StartNew();while($clock.ElapsedMilliseconds-lt10000){if($pending.IsCompleted){$line=$pending.GetAwaiter().GetResult();Assert-R ($null-ne$line) 'MCP ended during lock wait';$message=$line|ConvertFrom-Json -AsHashtable -Depth 50;Assert-R (!$message.ContainsKey('id')) 'MCP responded before lock release';$messages.Add($message);$pending=$mcp.process.StandardOutput.ReadLineAsync()};[Threading.Thread]::Sleep(25)}
    $held.Dispose();$held=$null;$mcp.process.StandardInput.Close();$final=$false
    while($true){Assert-R ($pending.Wait(30000)) 'MCP EOF drain timeout';$line=$pending.GetAwaiter().GetResult();if($null-eq$line){break};$message=$line|ConvertFrom-Json -AsHashtable -Depth 50;$messages.Add($message);if($message.ContainsKey('id')){Assert-R (!$final-and$message.id-eq10-and!$message.result.isError) 'MCP final response invalid';$wire=$message.result.content[0].text|ConvertFrom-Json -AsHashtable -Depth 30;Assert-WireR @{json=$wire} @($p) @('recycled');$final=$true}else{Assert-R (!$final) 'MCP sent progress after final response'};$pending=$mcp.process.StandardOutput.ReadLineAsync()}
    $stderr=$mcp.stderr.GetAwaiter().GetResult();$lines=@($stderr -split '\r?\n'|Where-Object {$_-cne''});$script:observed.messages=@($messages);$script:observed.stderr=$lines;$waiting=@($lines|Where-Object {$_-cmatch '^\[prunlet\] Waiting for recovery lock \([0-9]+\.[0-9]s elapsed\)\.$'});$acquired=@($lines|Where-Object {$_-cmatch '^\[prunlet\] Recovery lock acquired after [0-9]+\.[0-9]s\.$'});Assert-R ($waiting.Count-ge2-and$acquired.Count-eq1-and$lines.Count-eq$waiting.Count+1-and$lines[-1]-ceq$acquired[0]) 'Lock stderr sequence missing or unexpected'
    $notifications=@($messages|Where-Object {!$_.ContainsKey('id')});Assert-R ($final-and$messages.Count-eq$notifications.Count+1) 'Unexpected MCP response count'
    if($tokenCase-ceq'absent'){Assert-R ($notifications.Count-eq0) 'Progress without token'}else{Assert-R ($notifications.Count-eq$lines.Count) 'Progress and stderr count differ';$previous=0;for($i=0;$i-lt$notifications.Count;$i++){$n=$notifications[$i];Assert-R ($n.jsonrpc-ceq'2.0'-and$n.method-ceq'notifications/progress'-and$n.params.progressToken.GetType()-eq[long]-and$n.params.progressToken-eq123) 'Progress token value or type changed';Assert-R ($n.params.progress-gt$previous-and!$n.params.ContainsKey('total')-and$n.params.message-ceq$lines[$i]) 'Progress order, total, or message differs';$previous=$n.params.progress}}
    $script:observed.messages=@($messages);$script:observed.stderr=$lines;Close-McpR $mcp;$mcp=$null;$null=Restore-BinR $s $p $before $prior
   }finally{if($held){$held.Dispose()};if($mcp){Close-McpR $mcp}}
  }
 }
 foreach($dllMode in @('released','held','mcp-held','held-writable','mcp-held-writable')){
  $heldDll=$dllMode-ne'released';$writableDll=$dllMode-like'*-writable';$caseName=if($writableDll){if($dllMode-like'mcp-*'){'mcp-loaded-dll-held-writable'}else{'cli-loaded-dll-held-writable'}}elseif($dllMode-eq'mcp-held'){'mcp-loaded-dll-held'}elseif($heldDll){'cli-loaded-dll-held'}else{'cli-loaded-dll-released'}
  Case-R $caseName {
   $s=New-ScopeR $caseName -HostVolume:$writableDll;$tree=Join-Path $s.files 'tree';$parent=Join-Path $tree 'nested';$null=[IO.Directory]::CreateDirectory($parent);$dll=Join-Path $parent 'fixture.dll';[IO.File]::Copy((Join-Path $env:WINDIR 'System32/version.dll'),$dll);if(!$writableDll){[IO.File]::SetAttributes($dll,([IO.FileAttributes]::ReadOnly-bor[IO.FileAttributes]::Archive))};$before=Snapshot-R $tree;$prior=Before-BinR $before
   $module=New-FileFixtureModuleLease -Path $dll
   try{$loader=[Diagnostics.Process]::GetCurrentProcess();try{$loadedModules=@($loader.Modules|Where-Object {$_.FileName.Equals($dll,[StringComparison]::OrdinalIgnoreCase)}|ForEach-Object FileName)}finally{$loader.Dispose()};$script:observed.loader=@{pid=$PID;fixturePath=$dll;matchingModules=$loadedModules};Assert-R ($loadedModules.Count-eq1) 'Loader Modules did not expose the exact fixture DLL path';if(!$heldDll){$module.Dispose();$module=$null};if($dllMode-like'mcp-*'){$session=Open-McpR $s;try{Init-McpR $session;$reply=Call-McpR $session 10 'delete_files' @{paths=@($tree);recursive=$true};$r=@{exitCode=$(if($reply.failed){1}else{0});json=($reply.response.result.content[0].text|ConvertFrom-Json -AsHashtable -Depth 100)}}finally{Close-McpR $session}}else{$r=Delete-R $s @($tree) -Recursive};$script:observed.result=$r;$script:observed.loadedDuringRequest=$heldDll
    if($r.exitCode-eq0){Assert-WireR $r @($tree) @('recycled');Assert-R (![IO.Directory]::Exists($tree)) 'Recycled tree remains at source';$null=Restore-BinR $s $tree $before $prior;$script:observed.outcome='recycled-and-restored'}else{Assert-R $heldDll 'Released DLL deletion failed';Assert-R ($r.json.items.Count-eq1-and$r.json.items[0].status-in@('failed','ambiguous')) 'Unknown failure status';Assert-WireR $r @($tree) @($r.json.items[0].status);$null=Assert-SnapshotR $tree $before;Assert-R (@((Find-FileFixtureBinIdentity -ExpectedId ($before[0].Id))|Where-Object {$_.Pidl-notin$prior}).Count-eq0) 'Failed deletion left a new owned Bin entry';No-FileRecordsR $s;$script:observed.outcome='rejected-with-source-preserved'}
    if($writableDll){Assert-R ($r.exitCode-ne0) 'Held writable DLL deletion unexpectedly succeeded';Assert-R ($r.json.items[0].error.Contains('HRESULT 0x80070005 (derived from Win32 error 5)')-and$r.json.items[0].error.Contains('native error 5.')-and$r.json.items[0].error.Contains(('Target: '+(ConvertTo-Json -InputObject $tree -Compress)))-and$r.json.items[0].error.Contains(('Failure entry: '+(ConvertTo-Json -InputObject $dll -Compress)))) 'Writable DLL failure lacked native error 5 or exact failure entry'}
    if($r.exitCode-ne0){$diagnostic=$r.json.items[0].error;Assert-R ($diagnostic-match('PID '+$PID+'\b')-and$diagnostic.Contains('loaded module')-and$diagnostic.Contains('fixture.dll')) 'Deletion failure did not return the loaded DLL holder and path'}
   }finally{if($module){$module.Dispose()}}
  }
 }
 Case-R 'cli-large-native-recordless-windows-roundtrip' {$s=New-ScopeR 'large';foreach($index in 0..($LargeFileCount-1)){$null=File-R $s ('tree/file-'+$index.ToString('D5')) 32};$p=Join-Path $s.files 'tree';$before=Snapshot-R $p;$prior=Before-BinR $before;$r=Delete-R $s @($p) -Recursive -TimeoutSeconds $ProcessTimeoutSeconds;$script:observed.fileCount=$LargeFileCount;Assert-WireR $r @($p) @('recycled');Assert-R ($r.exitCode-eq0) 'Large recordless Shell recycle failed';$null=Restore-BinR $s $p $before $prior} -RequiresLarge
}
finally{
  $selected=@($catalog|Where-Object {$name=$_;(@($CaseFilter|Where-Object {$name-like$_}).Count-and($Large-or$name-cne'cli-large-native-recordless-windows-roundtrip')-and($RustProbePath-or($name-notlike'core-oversized-cross-directory-*'-and$name-notlike'*-immediate-delete-*'-and$name-notlike'*-case-sensitive-immediate-delete')))});if(!$selected.Count){$results.Add(@{name='no-selected-cases';passed=$false;error='CaseFilter matched no cases or requires RustProbePath and BuildManifestPath and ExpectedBuildManifestSha256'})};if($catalog.Count-ne72-or$results.Count-ne$selected.Count){$results.Add(@{name='coverage-count';passed=$false;error='Catalog expected 72 or selected/executed counts differ'})}
 $sourceFiles=@($PSCommandPath,$common)+$helperFiles
  $report=@{rustProbePath=$RustProbePath;sameSourceBuild=$buildBinding;probeScope='Same-source cfg(test) Core; shipping CLI/MCP cases are separate';suite='recordless-file-windows-bin';fixtureRun=$script:fixtureRun;suiteStage='CLI-MCP-hook-and-optional-Core-boundary';sourceSha256=$initialSourceHash;sources=$initialSources;executablePath=$ExecutablePath;executableSha256=(Get-FileHash $ExecutablePath).Hash;catalog=@($catalog);expectedCatalogCount=72;expectedDefaultCount=58;expectedDefaultWithProbeCount=71;largeRequested=[bool]$Large;largeFileCount=$LargeFileCount;actualCatalogCount=$catalog.Count;selectedExpectedCount=$selected.Count;executedCount=$results.Count;excluded=@($excluded);caseFilter=$CaseFilter;coverage=$(if(!$RustProbePath){'cli-mcp-only'}elseif(@($excluded|Where-Object {($_-cne'cli-large-native-recordless-windows-roundtrip'-or$Large)-and(($_-notlike'core-oversized-cross-directory-*'-and$_-notlike'*-immediate-delete-*')-or$RustProbePath)}).Count){'selected-subset'}else{$(if($Large){'full-large-suite'}else{'full-default-suite'})});passed=@($results|Where-Object passed).Count;failed=@($results|Where-Object {!$_.passed-and!$_.skipped}).Count;skipped=@($results|Where-Object skipped).Count;completeVerified=([bool]$RustProbePath-and@($results|Where-Object {!$_.passed}).Count-eq0-and@($excluded|Where-Object {$_-cne'cli-large-native-recordless-windows-roundtrip'}).Count-eq0);results=@($results);commands=@($script:commands);retained=$OutputDirectory;unverified=@('Native root pin/read-denied and legacy migration require separate suite boundaries. Core rendezvous requires the same-source Rust probe and does not prove CLI/MCP scheduling.')+$(if(!$RustProbePath){@('Candidate Core probe cases were not executed.')}else{@()})};Save-R $ReportPath $report;$env:TEMP=$oldTemp;$env:TMP=$oldTmp
}
$report|Select-Object passed,failed,skipped,selectedExpectedCount,executedCount|ConvertTo-Json
if($report.failed){exit 1}
exit 0
