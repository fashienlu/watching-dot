param([Parameter(Mandatory)][string]$Source,[Parameter(Mandatory)][string]$Work,[Parameter(Mandatory)][string]$Toolchain)
$ErrorActionPreference='Stop'
$src=(Resolve-Path $Source).Path
$workDir=(New-Item -ItemType Directory -Force $Work).FullName
if ($workDir -eq $src -or (Get-ChildItem -LiteralPath $workDir -Force | Select-Object -First 1)) {throw 'Use an empty, isolated work directory'}
$expected=@{
  'src/main.rs'='A1EE590A52A0CFA42856857F08B5A71D084CDB4F5BDF1788EC1EEDFB6B85D520'
  'src/operations.rs'='19D67A5B0603727085760C1E93AE15347A6D6258D667DFFA35AE99D687185DA1'
  'Cargo.lock'='3B07CA82FE4852C3AE4D5C3ECCF52844329D44BD3FD99DD193D2A1BA00A4B4E2'
  'crates/wd-messaging/src/routes.rs'='195DD92C0A50829ADB8546C33A1EB8C43D6818411AFE738C7CA9C0EC9DBE48B7'
}
foreach ($path in $expected.Keys) {
    if ((Get-FileHash -LiteralPath (Join-Path $src $path)).Hash -ne $expected[$path]) {throw "Unexpected backend baseline in $path"}
}
$Toolchain=(Resolve-Path $Toolchain).Path
$env:CARGO_HOME="$Toolchain/cargo"
$env:RUSTUP_HOME="$Toolchain/rustup"
$env:Path="$Toolchain/cargo/bin;$Toolchain/mingw/mingw64/bin;$env:Path"
foreach ($item in @('src','crates','Cargo.toml','Cargo.lock','build.rs')) {Copy-Item -LiteralPath "$src/$item" -Destination $workDir -Recurse}
Copy-Item "$PSScriptRoot/../frontend/react-console/dist" "$workDir/web-react" -Recurse
New-Item -ItemType Directory "$workDir/desktop-react/assets" | Out-Null
[IO.File]::WriteAllText("$workDir/desktop-react/index.html",'<!doctype html>')
$main=[IO.File]::ReadAllText("$workDir/src/main.rs")
$start=$main.IndexOf('fn router(a:Shared,')
if ($start -lt 0) {throw 'Unexpected joint backend'}
[IO.File]::WriteAllText("$workDir/src/main.rs",$main.Substring(0,$start)+'include!("preview_entry.rs");')
Copy-Item "$PSScriptRoot/preview_entry.rs" "$workDir/src/"
[IO.File]::AppendAllText("$workDir/src/operations.rs",[IO.File]::ReadAllText("$PSScriptRoot/queue.rs"))
$env:TEMP=$env:TMP=$env:TMPDIR=(New-Item -ItemType Directory -Force "$workDir/isolated/tmp").FullName
$env:CARGO_TARGET_DIR=(New-Item -ItemType Directory -Force "$workDir/isolated/target").FullName
Push-Location $workDir
try {
 cargo build --locked --offline --release --jobs 2
 if ($LASTEXITCODE) { throw 'Isolated Rust build failed' }
} finally {Pop-Location}
