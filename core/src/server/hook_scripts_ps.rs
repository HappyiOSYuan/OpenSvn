// OpenSvn original code. The Windows form of the hook scripts (`hook_scripts`): one PowerShell
// 5.1 script per check with the same decisions as the sh one, and the .bat svn runs.

use super::hook_scripts::{is_post, script_name, DIRS, HOOK_MARKER};

// i18n-ignore-start: script written to the server, the same in both languages
const HEAD: &str = r##"# OPENSVN-HOOK-CHECK
# Written by OpenSvn. Do not edit; change the settings in OpenSvn and save again.
$ErrorActionPreference = 'Continue'
$argv = @($args)
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false) } catch { }
$utf8 = New-Object System.Text.UTF8Encoding($false)
$try = ($argv.Count -gt 0) -and ($argv[0] -eq '--try')

function Write-Err([string]$Text) {
  $stream = [Console]::OpenStandardError()
  $bytes = $utf8.GetBytes($Text + "`n")
  $stream.Write($bytes, 0, $bytes.Length)
  $stream.Flush()
}
# The check cannot do its job: refuse and say why.
function Cannot([string]$Text) {
  Write-Err $Text
  if ($try) { exit 2 }
  exit 1
}
function Finish([int]$Code) {
  if ($Code -ne 0 -and -not $try) { exit 1 }
  exit $Code
}
"##;

const CONF: &str = r##"$confPath = Join-Path $PSScriptRoot "opensvn-$key.conf"
try {
  $conf = Get-Content -Raw -Encoding UTF8 -LiteralPath $confPath -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
} catch {
  Cannot "OpenSvn 的钩子设置读不到：$confPath。为安全起见，这次操作被拒绝，请联系服务器管理员。"
}
if ($null -eq $conf -or $conf.hook -cne $key -or $null -eq $conf.config) {
  Cannot "OpenSvn 的钩子设置不完整：$confPath。为安全起见，这次操作被拒绝，请联系服务器管理员。"
}
$cfg = $conf.config
"##;

const INPUT: &str = r##"$user = ''
$steal = ''
$rev = ''
$paths = @()
$day = (([int][DateTime]::Now.DayOfWeek + 6) % 7) + 1
$minute = [DateTime]::Now.Hour * 60 + [DateTime]::Now.Minute
function ToMinute([string]$Time) { $p = $Time.Split(':'); return [int]$p[0] * 60 + [int]$p[1] }
if ($try) {
  $repos = Split-Path -Parent $PSScriptRoot
  $reader = New-Object System.IO.StreamReader([Console]::OpenStandardInput(), $utf8)
  $user = "$($reader.ReadLine())"
  $day = [int]$reader.ReadLine()
  $minute = ToMinute $reader.ReadLine()
  $steal = "$($reader.ReadLine())"
  $rev = "$($reader.ReadLine())"
  while ($null -ne ($line = $reader.ReadLine())) { if ($line -ne '') { $paths += $line } }
} else {
  $repos = $argv[0]
}
"##;

const RULES: &str = r##"$script:groups = $null
$script:aliases = $null

function Read-Lines([string]$File) {
  try { return [System.IO.File]::ReadAllLines($File, $utf8) } catch { Cannot "OpenSvn 读不到文件，没法按组判断，这次操作被拒绝：$File" }
}
function Load-Groups {
  if ($null -ne $script:groups) { return }
  $script:groups = New-Object System.Collections.Hashtable ([System.StringComparer]::Ordinal)
  $script:aliases = New-Object System.Collections.Hashtable ([System.StringComparer]::Ordinal)
  $azdb = ''
  $gdb = ''
  $section = ''
  foreach ($raw in (Read-Lines (Join-Path $repos 'conf\svnserve.conf'))) {
    $line = $raw.Trim()
    if ($line.StartsWith('[')) { $section = $line; continue }
    $at = $line.IndexOf('=')
    if ($line.StartsWith('#') -or $line.StartsWith(';') -or $at -lt 0 -or $section -ne '[general]') { continue }
    $k = $line.Substring(0, $at).Trim().ToLowerInvariant()
    $v = $line.Substring($at + 1).Trim()
    if ($k -eq 'authz-db') { $azdb = $v }
    if ($k -eq 'groups-db') { $gdb = $v }
  }
  $file = if ($gdb) { $gdb } else { $azdb }
  if (-not $file) { Cannot 'OpenSvn 的规则里用到了组，但仓库的 svnserve.conf 没有设置 authz-db，这次操作被拒绝。' }
  if ($file.StartsWith('file:') -or $file.StartsWith('^/')) { Cannot "组定义放在仓库内部，OpenSvn 的钩子读不到，这次操作被拒绝：$file" }
  if (-not [System.IO.Path]::IsPathRooted($file)) { $file = Join-Path (Join-Path $repos 'conf') $file }
  $section = ''
  $current = $null
  foreach ($raw in (Read-Lines $file)) {
    $line = $raw.Trim()
    if ($line -eq '' -or $line.StartsWith('#') -or $line.StartsWith(';')) { continue }
    if (($raw.StartsWith(' ') -or $raw.StartsWith("`t")) -and $null -ne $current -and -not $line.StartsWith('[')) {
      $script:groups[$current] = $script:groups[$current] + ',' + $line
      continue
    }
    $current = $null
    if ($line.StartsWith('[')) { $section = $line; continue }
    $at = $line.IndexOf('=')
    if ($at -lt 0) { continue }
    $k = $line.Substring(0, $at).Trim()
    $v = $line.Substring($at + 1).Trim()
    if ($section -ceq '[groups]') { $script:groups[$k] = $v; $current = $k }
    if ($section -ceq '[aliases]') { $script:aliases[$k] = $v }
  }
}
function Test-Member([string]$Group, [string]$Name, $Seen) {
  if ($Seen.ContainsKey($Group)) { return $false }
  $Seen[$Group] = 1
  if (-not $script:groups.ContainsKey($Group)) { return $false }
  foreach ($raw in $script:groups[$Group].Split(',')) {
    $m = $raw.Trim()
    if ($m -eq '') { continue }
    if ($m.StartsWith('@')) { if (Test-Member $m.Substring(1) $Name $Seen) { return $true } }
    elseif ($m.StartsWith('&')) { if ($script:aliases.ContainsKey($m.Substring(1)) -and $script:aliases[$m.Substring(1)] -ceq $Name) { return $true } }
    elseif ($m -ceq $Name) { return $true }
  }
  return $false
}
function Test-Listed($List, [string]$Name) {
  $all = @($List)
  foreach ($p in $all) { if ("$p".StartsWith('@')) { Load-Groups } }
  if ($Name -eq '') { return $false }
  foreach ($p in $all) {
    if ("$p".StartsWith('@')) {
      $seen = New-Object System.Collections.Hashtable ([System.StringComparer]::Ordinal)
      if (Test-Member ("$p".Substring(1)) $Name $seen) { return $true }
    } elseif ("$p" -ceq $Name) { return $true }
  }
  return $false
}
function Test-InPeriods($Periods) {
  $all = @($Periods)
  if ($all.Count -eq 0) { return $true }
  $before = if ($day -eq 1) { 7 } else { $day - 1 }
  foreach ($p in $all) {
    $s = ToMinute $p.start
    $e = ToMinute $p.end
    $days = @($p.days)
    if ($s -lt $e) {
      if (($days -contains $day) -and $minute -ge $s -and $minute -lt $e) { return $true }
    } elseif ((($days -contains $day) -and $minute -ge $s) -or (($days -contains $before) -and $minute -lt $e)) { return $true }
  }
  return $false
}
function Test-LetThrough($Rule, [string]$Name) {
  if (Test-Listed $Rule.exceptions $Name) { return $true }
  if (-not (Test-InPeriods $Rule.periods)) { return $true }
  return (Test-Listed $Rule.allowed $Name)
}
function Test-Under([string]$Path, [string]$Root) {
  return ($Root -ceq '/') -or ($Path -ceq $Root) -or $Path.StartsWith($Root + '/', [System.StringComparison]::Ordinal)
}
"##;

const START_COMMIT: &str = r##"if (-not $try) { $user = "$($argv[1])" }
if (-not (Test-LetThrough $cfg $user)) { Write-Err $cfg.message; Finish 1 }
Finish 0
"##;

const DIRS_BODY: &str = r##"$broken = 'OpenSvn 目录规则读不到这次提交的内容（svnlook 运行失败）。为安全起见，这次提交被拒绝。'
$rules = @($cfg)
if ($try) {
  $lines = @($paths | ForEach-Object { 'U   ' + $_.TrimStart('/') })
} else {
  try {
    $user = "$(& $conf.svnlook author -t $argv[1] $repos 2>$null)".Trim()
    if ($LASTEXITCODE -ne 0) { Cannot $broken }
    $lines = @(& $conf.svnlook changed -t $argv[1] $repos 2>$null)
    if ($LASTEXITCODE -ne 0) { Cannot $broken }
  } catch { Cannot $broken }
  $wide = @($rules | Where-Object { $_.enabled -and $_.path -match '[^\x00-\x7F]' })
  if ($wide.Count -gt 0 -and (($lines -join "`n") -match '\{U\+[0-9A-Fa-f]{4,}\}|\?\\\d{3}|\uFFFD')) {
    Cannot 'OpenSvn 目录规则读不出这次提交里的中文路径。为安全起见，这次提交被拒绝，请联系服务器管理员。'
  }
}
$hit = @{}
foreach ($raw in $lines) {
  $line = "$raw".TrimEnd("`r")
  if ($line.Length -lt 4) { continue }
  $act = "$($line[0])"
  $entry = if ($line.Length -gt 4) { $line.Substring(4).TrimEnd('/') } else { '' }
  $e = '/' + $entry
  for ($i = 0; $i -lt $rules.Count; $i++) {
    $r = $rules[$i]
    if (-not $r.enabled -or $hit.ContainsKey($i)) { continue }
    $p = [string]$r.path
    if (Test-Under $e $p) {
      if ($r.recursive -or $e -ceq $p) { $hit[$i] = 1 }
      else {
        $from = if ($p -ceq '/') { 1 } else { $p.Length + 1 }
        if ($e.Substring($from).IndexOf('/') -lt 0) { $hit[$i] = 1 }
      }
    } elseif (($act -ceq 'D' -or $act -ceq 'R') -and $p.StartsWith($e + '/', [System.StringComparison]::Ordinal)) { $hit[$i] = 1 }
  }
}
$refused = 0
for ($i = 0; $i -lt $rules.Count; $i++) {
  if ($hit.ContainsKey($i) -and -not (Test-LetThrough $rules[$i] $user)) {
    Write-Err $rules[$i].message
    if ($try) { Write-Err ('OPENSVN-TRY-RULE: ' + $rules[$i].name) }
    $refused = 1
  }
}
Finish $refused
"##;

const REVPROP: &str = r##"if ($try) {
  $prop = 'svn:log'
  $action = 'M'
} else {
  $rev = "$($argv[1])"
  $user = "$($argv[2])"
  $prop = "$($argv[3])"
  $action = "$($argv[4])"
}
if ($prop -cne 'svn:log') { Write-Err "这个仓库只允许修改提交说明（svn:log），不能改 $prop。"; Finish 1 }
if ($action -ceq 'D') { Write-Err '提交说明不能删除。'; Finish 1 }
$mode = "$($cfg.mode)"
if (@('own', 'listed', 'own_or_listed') -cnotcontains $mode) { Cannot "OpenSvn 的钩子设置不完整：$confPath。为安全起见，这次操作被拒绝，请联系服务器管理员。" }
if ($mode -cne 'listed') {
  $failed = 'OpenSvn 读不到这个版本的作者（svnlook 运行失败）。为安全起见，这次修改被拒绝。'
  try {
    $owner = "$(& $conf.svnlook author -r $rev $repos 2>$null)".Trim()
    if ($LASTEXITCODE -ne 0) { Cannot $failed }
  } catch { Cannot $failed }
  if ($user -ne '' -and $user -ceq $owner) { Finish 0 }
}
if ($mode -cne 'own' -and (Test-Listed $cfg.allowed $user)) { Finish 0 }
Write-Err $cfg.message
Finish 1
"##;

const PRE_LOCK: &str = r##"if ($try) {
  $path = "$($paths | Select-Object -First 1)"
} else {
  $path = "$($argv[1])"
  $user = "$($argv[2])"
  $steal = "$($argv[3])"
}
$wanted = @($cfg.paths)
if ($path -match '\{U\+[0-9A-Fa-f]{4,}\}|\?\\\d{3}|\uFFFD' -and @($wanted | Where-Object { $_ -match '[^\x00-\x7F]' }).Count -gt 0) {
  Cannot 'OpenSvn 锁定规则读不出中文路径。为安全起见，这次锁定被拒绝，请联系服务器管理员。'
}
if (-not $path.StartsWith('/')) { $path = '/' + $path }
$inPath = $wanted.Count -eq 0
foreach ($p in $wanted) { if (Test-Under $path $p) { $inPath = $true } }
$kinds = @($cfg.extensions)
$inKind = $kinds.Count -eq 0
foreach ($x in $kinds) { if ($path.ToLowerInvariant().EndsWith('.' + $x)) { $inKind = $true } }
# Only these folders and file types may be locked, whoever asks.
if (-not $inPath -or -not $inKind) { Write-Err $cfg.message; Finish 1 }
if (@($cfg.allowed).Count -gt 0 -and -not (Test-Listed $cfg.allowed $user)) { Write-Err $cfg.message; Finish 1 }
if ($steal -eq '1' -and $cfg.forbid_steal -and -not (Test-Listed $cfg.steal_exceptions $user)) { Write-Err $cfg.message; Finish 1 }
Finish 0
"##;

const PRE_UNLOCK: &str = r##"if ($try) {
  $path = "$($paths | Select-Object -First 1)"
} else {
  $path = "$($argv[1])"
  $user = "$($argv[2])"
  $steal = "$($argv[3])"
}
if (-not $cfg.restrict -or $steal -ne '1') { Finish 0 }
# Releasing one's own lock by force is not breaking somebody's lock.
# A trial run takes the caller's word that the lock is somebody else's.
if (-not $try -and $user -ne '') {
  $owner = ''
  try {
    foreach ($line in @(& $conf.svnlook lock $repos $path 2>$null)) { if ("$line".StartsWith('Owner: ')) { $owner = "$line".Substring(7).Trim() } }
  } catch { }
  if ($owner -ceq $user) { Finish 0 }
}
if (-not (Test-Listed $cfg.allowed $user)) { Write-Err $cfg.message; Finish 1 }
Finish 0
"##;

/// Sending in the background: the script starts itself again, detached from the hook's output.
const SEND: &str = r##"$logDir = Join-Path (Split-Path -Parent $PSScriptRoot) 'opensvn-logs'
if ($argv.Count -gt 1 -and $argv[0] -eq '--send') {
  $result = ''
  try {
    if (-not (Test-Path -LiteralPath $logDir)) { New-Item -ItemType Directory -Path $logDir | Out-Null }
    $text = [System.IO.File]::ReadAllText($argv[1], $utf8)
    Remove-Item -LiteralPath $argv[1] -Force
    if ($text.Length -gt 600) { $text = $text.Substring(0, 600) + '...' }
    $format = "$($conf.format)"
    if ($format -eq 'wecom' -or $format -eq 'dingtalk') { $body = @{ msgtype = 'text'; text = @{ content = $text } } }
    elseif ($format -eq 'feishu') { $body = @{ msg_type = 'text'; content = @{ text = $text } } }
    else { $body = @{ text = $text } }
    $bytes = $utf8.GetBytes((ConvertTo-Json -Compress -Depth 4 $body))
    try {
      $url = [System.IO.File]::ReadAllText((Join-Path $PSScriptRoot "opensvn-$key.url"), $utf8).Trim()
    } catch { $url = ''; $result = 'nourl' }
    if ($url -match '^https?://') {
      try {
        [System.Net.ServicePointManager]::SecurityProtocol = [System.Net.ServicePointManager]::SecurityProtocol -bor [System.Net.SecurityProtocolType]::Tls12
        $reply = Invoke-WebRequest -UseBasicParsing -Method Post -Uri $url -Body $bytes -ContentType 'application/json; charset=utf-8' -TimeoutSec 5 -MaximumRedirection 0
        $name = if ($format -eq 'feishu') { 'code' } else { 'errcode' }
        if (@('wecom', 'dingtalk', 'feishu') -contains $format -and "$($reply.Content)" -match "`"$name`"\s*:\s*(-?\d+)" -and $matches[1] -ne '0') { $result = 'reply:' + $matches[1] }
      } catch {
        $status = $null
        try { $status = [int]$_.Exception.Response.StatusCode } catch { }
        if ($status) { $result = "http:$status" }
        elseif ($_.Exception.Status -eq [System.Net.WebExceptionStatus]::Timeout) { $result = 'timeout' }
        else { $result = 'connect' }
      }
    } elseif (-not $result) { $result = 'nourl' }
  } catch { $result = 'failed' }
  $state = if ($result) { 'fail' } else { 'ok' }
  try { [System.IO.File]::WriteAllText((Join-Path $logDir "$key.notify"), "$state`t$([DateTime]::Now.ToString('yyyy-MM-ddTHH:mm:sszzz'))`t$result`n", $utf8) } catch { }
  exit 0
}
"##;

const POST_LIB: &str = r##"$repos = $argv[0]
$name = Split-Path -Leaf "$repos".TrimEnd('/', '\')
$now = [DateTime]::Now.ToString('yyyy-MM-dd HH:mm:ss')
function Protect-Line([string]$Text) { return $Text.Replace('\', '\\').Replace("`t", '\t').Replace("`r", '\r').Replace("`n", '\n') }
function Look([string[]]$Arguments) {
  try { return ((@(& $conf.svnlook @Arguments 2>$null)) -join "`n") } catch { return '' }
}
# Appends lines to the record of this hook; over 10 MB one older file is kept. Never fails.
function Add-Record($Lines) {
  if (-not $cfg.log) { return }
  try {
    if (-not (Test-Path -LiteralPath $logDir)) { New-Item -ItemType Directory -Path $logDir -ErrorAction Stop | Out-Null }
    $file = Join-Path $logDir "$key.log"
    if ((Test-Path -LiteralPath $file) -and (Get-Item -LiteralPath $file).Length -gt 10485760) { Move-Item -LiteralPath $file -Destination "$file.1" -Force -ErrorAction Stop }
    [System.IO.File]::AppendAllText($file, ((@($Lines) -join "`n") + "`n"), $utf8)
  } catch { }
}
function Send-Notify([string]$Text) {
  if (-not $cfg.notify.enabled) { return }
  try {
    $temp = [System.IO.Path]::GetTempFileName()
    [System.IO.File]::WriteAllText($temp, $Text, $utf8)
    # Started through the shell: nothing of the hook's output is inherited, so nobody waits.
    Start-Process -FilePath 'powershell.exe' -WindowStyle Hidden -ArgumentList "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$PSCommandPath`" --send `"$temp`""
  } catch { }
}
"##;

/// The repository's own script, given the same standard input.
const RUN_LOCAL: &str = r##"$data = New-Object System.IO.MemoryStream
[Console]::OpenStandardInput().CopyTo($data)
$bytes = $data.ToArray()
function Invoke-Local {
  foreach ($ext in '.bat', '.cmd', '.exe') {
    $local = Join-Path $PSScriptRoot "$key.local$ext"
    if (-not (Test-Path -LiteralPath $local)) { continue }
    $quoted = (@($argv) | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = 'cmd.exe'
    $info.Arguments = '/d /s /c ""' + $local + '" ' + $quoted + '"'
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($info)
    $ignored = $process.StandardOutput.ReadToEndAsync()
    $errors = New-Object System.IO.MemoryStream
    $copy = $process.StandardError.BaseStream.CopyToAsync($errors)
    try {
      $process.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
      $process.StandardInput.Close()
    } catch { }
    $process.WaitForExit()
    $copy.Wait()
    if ($process.ExitCode -ne 0) {
      $said = $errors.ToArray()
      $stream = [Console]::OpenStandardError()
      $stream.Write($said, 0, $said.Length)
      $stream.Flush()
      return $process.ExitCode
    }
  }
  return 0
}
"##;

const POST_COMMIT: &str = r##"$rev = "$($argv[1])"
$author = (Look @('author', '-r', $rev, $repos)).Trim()
if (-not $author) { $author = '匿名用户' }
$message = Look @('propget', '--revprop', '-r', $rev, $repos, 'svn:log')
Send-Notify "仓库 $name 版本 ${rev}：$author 提交了修改`n$message"
exit 0
"##;

const POST_REVPROP: &str = r##"$rev = "$($argv[1])"
$who = "$($argv[2])"
if (-not $who) { $who = '匿名用户' }
$prop = "$($argv[3])"
$action = "$($argv[4])"
$old = $utf8.GetString($bytes)
$new = Look @('propget', '--revprop', '-r', $rev, $repos, $prop)
Add-Record "$now`t$who`tr$rev`t$prop`t$action`t旧：$(Protect-Line $old)`t新：$(Protect-Line $new)"
Send-Notify "仓库 $name 版本 ${rev}：$who 修改了 $prop`n$new"
exit (Invoke-Local)
"##;

const POST_LOCK: &str = r##"$who = "$($argv[1])"
if (-not $who) { $who = '匿名用户' }
$verb = if ($key -eq 'post-unlock') { '解锁' } else { '锁定' }
$paths = @($utf8.GetString($bytes).Split("`n") | ForEach-Object { $_.TrimEnd("`r") } | Where-Object { $_ -ne '' })
if ($paths.Count -gt 0) { Add-Record @($paths | ForEach-Object { "$now`t$who`t$verb`t$(Protect-Line $_)" }) }
Send-Notify "仓库 ${name}：$who ${verb}了 $($paths.Count) 个文件`n$(@($paths | Select-Object -First 10) -join "`n")"
exit (Invoke-Local)
"##;
// i18n-ignore-end

pub fn check_text(key: &str) -> String {
    let mut out = format!("\u{feff}{HEAD}$key = '{key}'\n{CONF}");
    let parts: &[&str] = match key {
        "post-commit" => &[SEND, POST_LIB, POST_COMMIT],
        "post-revprop-change" => &[SEND, RUN_LOCAL, POST_LIB, POST_REVPROP],
        "post-lock" | "post-unlock" => &[SEND, RUN_LOCAL, POST_LIB, POST_LOCK],
        "start-commit" => &[INPUT, RULES, START_COMMIT],
        DIRS => &[INPUT, RULES, DIRS_BODY],
        "pre-revprop-change" => &[INPUT, RULES, REVPROP],
        "pre-lock" => &[INPUT, RULES, PRE_LOCK],
        _ => &[INPUT, RULES, PRE_UNLOCK],
    };
    for part in parts {
        out.push_str(part);
    }
    out
}

/// The arguments of a hook passed on to its check (the lock comment is left out: it is free text).
pub fn check_args(hook: &str) -> &'static str {
    match hook {
        "start-commit" => "%1 %2",
        "pre-revprop-change" | "post-revprop-change" => "%1 %2 %3 %4 %5",
        "pre-lock" => "%1 %2 %3 %5",
        "pre-unlock" => "%1 %2 %3 %5",
        "post-lock" | "post-unlock" => "%1 %2",
        _ => "%1 %2 %3",
    }
}

pub fn entry_text(hook: &str) -> String {
    let script = script_name("windows", hook);
    let args = check_args(hook);
    let call = format!("powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"%~dp0{script}\" {args}");
    let head = format!(
        "@echo off\r\n\
rem {HOOK_MARKER}\r\n\
rem Written by OpenSvn. Runs OpenSvn's {hook} first, then the repository's own {hook}\r\n\
rem (kept as {hook}.local.*).\r\n"
    );
    if is_post(hook) {
        // The script reads standard input, so it also starts the repository's own one.
        return format!("{head}{call}\r\nexit /b %errorlevel%\r\n");
    }
    // Standard output of pre-lock is the lock token: only the repository's own script may write it.
    let mut out = format!("{head}{call} >nul\r\nif errorlevel 1 exit /b 1\r\n");
    for ext in ["bat", "cmd", "exe"] {
        let run = if ext == "exe" { "" } else { "call " };
        out.push_str(&format!(
            "if exist \"%~dp0{hook}.local.{ext}\" (\r\n  {run}\"%~dp0{hook}.local.{ext}\" %*\r\n  if errorlevel 1 exit /b 1\r\n)\r\n"
        ));
    }
    out.push_str("exit /b 0\r\n");
    out
}
