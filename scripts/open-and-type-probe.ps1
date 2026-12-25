# Helper for scripts/test-open-and-type-e2e.mjs.
#   -Decoy <file>        shows a small window with a text box and writes whatever lands in it to <file> (runs until killed)
#   -Front <pid>         brings that process's window to the front and prints who is in front
#   (no argument)        prints JSON: who is in front, the text in Notepad's editor, seconds since the last input
param([string]$Decoy, [int]$Front)
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct LII { public uint cbSize, dwTime; }
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LII l);
  public static double Idle() { var l = new LII(); l.cbSize = 8; GetLastInputInfo(ref l); return unchecked((uint)Environment.TickCount - l.dwTime) / 1000.0; }
  public static bool Raise(IntPtr h) { uint p; uint t = GetWindowThreadProcessId(GetForegroundWindow(), out p), me = GetCurrentThreadId();
    AttachThreadInput(me, t, true); bool ok = SetForegroundWindow(h); AttachThreadInput(me, t, false); return ok; }
}
"@
if ($Decoy) {
    Add-Type -AssemblyName System.Windows.Forms
    $f = New-Object Windows.Forms.Form; $f.Text = 'NEXUS typing test: please leave the laptop alone'; $f.Width = 560; $f.Height = 220; $f.StartPosition = 'CenterScreen'
    $t = New-Object Windows.Forms.TextBox; $t.Multiline = $true; $t.Dock = 'Fill'; $f.Controls.Add($t)
    [IO.File]::WriteAllText($Decoy, '')
    $t.Add_TextChanged({ [IO.File]::WriteAllText($Decoy, $t.Text) })
    $f.Add_Shown({ $f.Activate(); $t.Focus() | Out-Null })
    [Windows.Forms.Application]::Run($f); return
}
if ($Front) { [W]::Raise((Get-Process -Id $Front).MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 400 }
$h = [W]::GetForegroundWindow(); $p = [uint32]0; [W]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
$text = $null
if (-not $Front) {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    foreach ($n in (Get-Process notepad -EA SilentlyContinue | Where-Object MainWindowHandle)) {
        $root = [Windows.Automation.AutomationElement]::FromHandle($n.MainWindowHandle)
        $doc = $root.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Document)))
        if ($doc) { $text = $doc.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(5000) }
    }
}
@{ pid = $p; front = (Get-Process -Id $p -EA SilentlyContinue).ProcessName; notepad = $text; idle = [W]::Idle() } | ConvertTo-Json -Compress
