# Run a command with GROQ_API_KEY set from Windows Credential Manager (contributor profile entry
# nexus-apikey-groq.com.nexus.assistant.contributor). The key is never printed or written to disk,
# and it is removed from this process when the command ends.
#
#   pwsh -File scripts/dictation-bench/with_groq_key.ps1 <program> [args...]
$ErrorActionPreference = 'Stop'
if ($args.Count -lt 1) { throw 'usage: with_groq_key.ps1 <program> [args...]' }
Add-Type -Namespace BenchKey -Name Cred -MemberDefinition @'
[DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern bool CredReadW(string target, int type, int flags, out IntPtr cred);
[DllImport("advapi32.dll")] public static extern void CredFree(IntPtr cred);
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct CREDENTIAL { public int Flags; public int Type; public string TargetName; public string Comment;
  public long LastWritten; public int CredentialBlobSize; public IntPtr CredentialBlob; public int Persist;
  public int AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName; }
public static string Read(string target) {
  IntPtr p; if (!CredReadW(target, 1, 0, out p)) return null;
  try { var c = (CREDENTIAL)Marshal.PtrToStructure(p, typeof(CREDENTIAL));
        if (c.CredentialBlobSize == 0) return null;
        return Marshal.PtrToStringUni(c.CredentialBlob, c.CredentialBlobSize / 2); }
  finally { CredFree(p); }
}
'@
$key = [BenchKey.Cred]::Read('nexus-apikey-groq.com.nexus.assistant.contributor')
if (-not $key) { throw 'Groq key not found in Credential Manager (contributor profile)' }
$env:GROQ_API_KEY = $key
Remove-Variable key
try {
  $prog = $args[0]
  $rest = @($args | Select-Object -Skip 1)
  & $prog @rest
  exit $LASTEXITCODE
} finally {
  Remove-Item Env:GROQ_API_KEY -ErrorAction SilentlyContinue
}
