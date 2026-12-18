param(
  [string]$Output = 'data/auth.json',
  [string]$Username = 'admin'
)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $Output) { throw 'Refusing to overwrite an existing authentication file.' }
$node = Get-Command node -ErrorAction Stop
$password = Read-Host 'Set a local password (at least 12 characters)' -AsSecureString
$plain = [System.Net.NetworkCredential]::new('', $password).Password
if ($plain.Length -lt 12) { throw 'Use at least 12 characters.' }
$js = 'const fs=require("node:fs"), c=require("node:crypto"); const i=JSON.parse(fs.readFileSync(0,"utf8").replace(/^\uFEFF/,"")); const salt=c.randomBytes(24).toString("hex"); process.stdout.write(JSON.stringify({username:i.username,salt,hash:c.scryptSync(i.password,salt,64,{N:16384,r:8,p:1}).toString("hex")},null,2));'
try {
  $hashFile = @{ username = $Username; password = $plain } | ConvertTo-Json -Compress | & $node.Source -e $js
  if ($LASTEXITCODE -ne 0 -or !$hashFile) { throw 'Authentication data could not be generated.' }
  $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
  New-Item -ItemType Directory -Path (Split-Path -Parent $full) -Force | Out-Null
  $mode = [IO.FileMode]::CreateNew
  $stream = [IO.File]::Open($full,$mode,[IO.FileAccess]::Write,[IO.FileShare]::None)
  try { $bytes = [Text.UTF8Encoding]::new($false).GetBytes($hashFile -join [Environment]::NewLine); $stream.Write($bytes,0,$bytes.Length) } finally { $stream.Dispose() }
  'Local authentication file written. Keep it outside Git.'
} finally {
  $plain = $null
  $password.Dispose()
}
