# The built installer on a Windows without the Visual C++ runtime, as a fresh one is. For a throwaway
# machine (GitHub Actions): it moves Windows' copies of that runtime away while it runs.
#
# First a control: 3.1.1 needs the runtime, so it has to fail here. If it doesn't, the runtime is
# still found somewhere and the rest would prove nothing.

$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'this takes DLLs out of System32: only where $env:CI is set' }

$root = Split-Path $PSScriptRoot -Parent
$setup = (Get-ChildItem (Join-Path $root 'build') -Filter 'termwall-setup-*.exe' | Select-Object -First 1).FullName
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$app = Join-Path $env:LOCALAPPDATA 'Programs\termwall'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1D2C0B-8E54-4C47-9B6A-3C2E7D9F4A11}_is1'
$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'

# The titles of the windows a process shows (an error box of the loader belongs to csrss, so all of them)
Add-Type -Namespace Win -Name Titles -MemberDefinition @'
public delegate bool Callback(System.IntPtr w, System.IntPtr l);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool EnumWindows(Callback cb, System.IntPtr l);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr w);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr w, System.Text.StringBuilder s, int n);
public static System.Collections.Generic.List<string> All() {
    var found = new System.Collections.Generic.List<string>();
    EnumWindows((w, l) => { var s = new System.Text.StringBuilder(300); if (IsWindowVisible(w) && GetWindowText(w, s, 300) > 0) found.Add(s.ToString()); return true; }, System.IntPtr.Zero);
    return found;
}
'@

$old = Join-Path $env:RUNNER_TEMP 'termwall-setup-3.1.1.exe'
if (-not (Test-Path $old)) { Invoke-WebRequest 'https://github.com/PantoYT/termwall/releases/download/v3.1.1/termwall-setup-3.1.1.exe' -OutFile $old }

$path = $env:PATH
$moved = @()
try {
    foreach ($f in Get-ChildItem "$env:SystemRoot\System32\*" -Include 'vcruntime140*.dll', 'msvcp140*.dll', 'concrt140.dll') {
        takeown /f $f.FullName /a | Out-Null
        icacls $f.FullName /grant '*S-1-5-32-544:F' | Out-Null
        Rename-Item $f.FullName "$($f.Name).away"
        $moved += $f.FullName
    }
    Write-Host "moved away: $($moved | Split-Path -Leaf)"
    # other programs' folders on PATH have copies of their own
    $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\Wbem;$env:SystemRoot\System32\WindowsPowerShell\v1.0"

    Write-Host '== control: 3.1.1, which needs the runtime'
    $before = [Win.Titles]::All()
    $p = Start-Process $old -ArgumentList $silent -PassThru
    $done = $p.WaitForExit(90000)
    $boxes = [Win.Titles]::All() | Where-Object { $before -notcontains $_ }
    if ($done) { Write-Host "   its silent install ended with $($p.ExitCode)" } else { Write-Host '   its silent install still hangs after 90 s' }
    Write-Host "   windows that came up: $(if ($boxes) { $boxes -join ' | ' } else { 'none' })"
    $runs = $false
    if ($done) {
        $t = Start-Process "$app\termwall.exe" -ArgumentList '--stats' -PassThru -WindowStyle Hidden
        $runs = $t.WaitForExit(20000) -and $t.ExitCode -eq 0
        Write-Host "   its termwall.exe runs: $runs ($(if ($t.HasExited) { '0x{0:X8}' -f $t.ExitCode } else { 'hangs' }))"
    }
    Get-Process termwall, termwallw, 'termwall-setup*' -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 2
    if ($runs) { throw '3.1.1 runs here, so the runtime is still found: this machine is not bare and the test proves nothing' }
    Remove-Item $app -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item $uninstallKey -Recurse -Force -ErrorAction SilentlyContinue

    Write-Host "== termwall $version"
    $p = Start-Process $setup -ArgumentList $silent -PassThru
    if (-not $p.WaitForExit(120000)) { throw "FAILED: the silent install hangs; windows: $([Win.Titles]::All() -join ' | ')" }
    if ($p.ExitCode -ne 0) { throw "FAILED: the silent install ended with $($p.ExitCode)" }
    Write-Host '   ok  the silent install ends'
    foreach ($exe in 'termwall.exe', 'termwallw.exe') {
        $t = Start-Process "$app\$exe" -ArgumentList '--stats' -PassThru -WindowStyle Hidden
        if (-not $t.WaitForExit(30000) -or $t.ExitCode -ne 0) { throw "FAILED: $exe does not run" }
        Write-Host "   ok  $exe runs"
    }
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    if (-not (Get-ScheduledTask -TaskName "termwall-server-$sid" -ErrorAction SilentlyContinue)) { throw 'FAILED: no start at logon' }
    Write-Host '   ok  it starts at logon'
    $p = Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -PassThru
    if (-not $p.WaitForExit(120000)) { throw 'FAILED: uninstalling hangs' }
    Start-Sleep 5
    if (Test-Path "$app\termwall.exe") { throw 'FAILED: uninstalling left the program' }
    Write-Host '   ok  it uninstalls'
} finally {
    $env:PATH = $path
    foreach ($f in $moved) { Rename-Item "$f.away" (Split-Path $f -Leaf) }
}
Write-Host 'all fine'
