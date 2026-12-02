# Installs, updates and uninstalls the built installer and looks at what is left each time. For a
# throwaway machine (GitHub Actions): it removes an installed termwall and adds a Windows user.
#
#     ./installer/test.ps1            the built installer in build\
#     ./installer/test.ps1 -Signed    the same file, whose programs have to carry a signature

param([switch]$Signed)

$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'this uninstalls termwall and creates a user: only where $env:CI is set' }

$root = Split-Path $PSScriptRoot -Parent
$setup = (Get-ChildItem (Join-Path $root 'build') -Filter 'termwall-setup-*.exe' | Select-Object -First 1).FullName
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$app = Join-Path $env:LOCALAPPDATA 'Programs\termwall'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value

function Say($text) { Write-Host "== $text" }
function Must($what, $ok) { if (-not $ok) { throw "FAILED: $what" } else { Write-Host "   ok  $what" } }
function Install($file, [string[]]$more) {
    $p = Start-Process $file -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $more) -PassThru
    if (-not $p.WaitForExit(300000)) { throw "$file did not finish in 5 minutes" }
    Must "$(Split-Path $file -Leaf) $more exits with 0" ($p.ExitCode -eq 0)
}
function Uninstall {
    (Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -PassThru).WaitForExit()
    Start-Sleep 5  # the uninstaller hands off to a temp copy of itself, which finishes the job
    Must 'uninstalling leaves no program' (-not (Test-Path "$app\termwall.exe"))
    Must 'no logon task' (-not (Task server) -and -not (Task host))
    Must 'no Run entry' (-not (RunEntry termwall) -and -not (RunEntry termwall-host))
    Must 'nothing running' (-not (Running))
}
function Task($what) { Get-ScheduledTask -TaskName "termwall-$what-$sid" -ErrorAction SilentlyContinue }
function RunEntry($name) { (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).$name }
function Running { @(Get-Process termwallw, termwall -ErrorAction SilentlyContinue) }
function Health { try { (Invoke-RestMethod 'http://127.0.0.1:9002/health' -TimeoutSec 5).termwall } catch { $null } }
function WaitHealth($want) {
    foreach ($i in 1..20) { if ((Health) -eq $want) { return $true }; Start-Sleep 1 }
    return $false
}

Say 'a silent first install, as winget runs it'
Install $setup
Must 'the page is there, no Python is' ((Test-Path "$app\index.html") -and -not (Test-Path "$app\python"))
& "$app\termwall.exe" --version
Must 'termwall.exe runs' ($LASTEXITCODE -eq 0)
Must 'it is on PATH' (([Environment]::GetEnvironmentVariable('Path', 'User') -split ';') -contains $app)
Start-Sleep 3
Must 'it leaves nothing running' (-not (Running))
$t = Task server
Must 'the server starts at logon through a task' ($t -and $t.State -ne 'Disabled')
Must 'and not through the Run key too' (-not (RunEntry termwall))
Must 'the host is not switched on' (-not (Task host) -and -not (RunEntry termwall-host))
& "$app\termwall.exe" autostart
foreach ($f in 'termwall.exe', 'termwallw.exe', 'unins000.exe') {
    $v = (Get-Item "$app\$f").VersionInfo
    Must "$f is named termwall $version" ($v.ProductName.Trim() -eq 'termwall' -and $v.ProductVersion.Trim() -eq $version)
    if ($Signed) { Must "$f is signed" ((Get-AuthenticodeSignature "$app\$f").Status -ne 'NotSigned') }
}

Say 'the server, started the way an update starts it'
& "$app\termwall.exe" --after-install update silent ran=server
Must 'it answers' (WaitHealth $version)
$refused = try { Invoke-WebRequest 'http://127.0.0.1:9002/theme' -UseBasicParsing | Out-Null; $false } catch { $_.Exception.Response.StatusCode.value__ -eq 403 }
Must '/theme without a token is refused' $refused
$token = (Get-Content "$app\token.js" -Raw) -replace '(?s).*"(.+)".*', '$1'
$s = Invoke-RestMethod "http://127.0.0.1:9002/stats?t=$token"
Must '/stats has data' ($s.cpu_model -and $s.cores -ge 1)
$info = Get-ScheduledTaskInfo -TaskName "termwall-server-$sid"
Write-Host "   (the task's last run: $($info.LastRunTime), result $($info.LastTaskResult))"

Say 'a silent update over the running server (termwall update)'
$old = (Running).Id
Install $setup
Must 'the new server answers' (WaitHealth $version)
Must 'the old one is gone' (-not ((Running).Id | Where-Object { $old -contains $_ }))

Say 'a start somebody switched off stays off'
Disable-ScheduledTask -TaskName "termwall-server-$sid" | Out-Null
& "$app\termwall.exe" --stop
Start-Sleep 2
Install $setup
Must 'the task is still switched off' ((Task server).State -eq 'Disabled')
Must 'and nothing was started' (-not (Running))
& "$app\termwall.exe" autostart off
Install $setup
Must 'removed: an update does not bring it back' (-not (Task server) -and -not (RunEntry termwall))
Uninstall

Say 'the host, only where it is asked for'
Install $setup '/TASKS=host'
$wv = Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue
if ($wv.pv) { Must 'it starts at logon' ((Task host).State -ne 'Disabled' -and (Task host).Actions[0].Arguments -eq 'host') }
else { Must 'no WebView2 runtime here: it stays off' (-not (Task host)) }
Must 'and nothing runs' (-not (Running))
Uninstall

Say 'over 3.1.0, which used the Run key'
$prev = Join-Path $env:RUNNER_TEMP 'termwall-setup-3.1.0.exe'
Invoke-WebRequest 'https://github.com/PantoYT/termwall/releases/download/v3.1.0/termwall-setup-3.1.0.exe' -OutFile $prev
Install $prev
Must '3.1.0 has its Run entry' ([bool](RunEntry termwall))
Start-Process "$app\termwallw.exe"
Must '3.1.0 runs' (WaitHealth '3.1.0')
Install $setup
Must 'the Run entry became the task' ((Task server) -and -not (RunEntry termwall))
Must 'this version runs' (WaitHealth $version)
Uninstall

Say 'over 3.1.0 whose start was switched off in Task Manager'
Install $prev
if (-not (Test-Path $approved)) { New-Item $approved -Force | Out-Null }
New-ItemProperty $approved -Name termwall -PropertyType Binary -Value ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Force | Out-Null
Install $setup
Must 'still off, where it was switched off' ((RunEntry termwall) -and -not (Task server))
& "$app\termwall.exe" autostart on
Must 'termwall autostart on: the task alone' ((Task server) -and -not (RunEntry termwall))

Say 'a user without administrator rights'
$name = 'termwalluser'
$password = ConvertTo-SecureString "Tw-$([guid]::NewGuid())" -AsPlainText -Force
New-LocalUser $name -Password $password -AccountNeverExpires | Out-Null
Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $name -ErrorAction SilentlyContinue
$pub = Join-Path $env:PUBLIC 'termwall-test'
Copy-Item $app $pub -Recurse
$cred = New-Object pscredential "$env:COMPUTERNAME\$name", $password
function AsUser([string]$line) {
    $bat = Join-Path $pub 'run.cmd'
    $log = Join-Path $pub "out-$([guid]::NewGuid()).txt"
    Set-Content $bat "@`"$pub\termwall.exe`" $line > `"$log`" 2>&1" -Encoding ascii
    icacls $pub /grant "${name}:(OI)(CI)M" | Out-Null
    $p = Start-Process cmd.exe -ArgumentList '/c', $bat -Credential $cred -WorkingDirectory $pub -PassThru -WindowStyle Hidden
    if (-not $p.WaitForExit(60000)) { throw "termwall $line as $name did not finish" }
    $text = Get-Content $log -Raw
    Write-Host ($text -replace '(?m)^', '   | ')
    $text
}
$group = net localgroup Administrators
Must 'it really is no administrator' (-not ($group -contains $name))
Must 'may register their own logon task' ((AsUser 'autostart on') -match 'server at logon: on \(scheduled task\)')
Must 'and remove it' ((AsUser 'autostart off') -match 'server at logon: off')
Remove-LocalUser $name

Uninstall
Write-Host 'all fine'
