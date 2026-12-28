[CmdletBinding()]
param([Parameter(Mandatory)][string]$NdkRoot,[Parameter(Mandatory)][string]$RustBin,[Parameter(Mandatory)][string]$CargoHome,[Parameter(Mandatory)][string]$TargetDirectory,[switch]$Execute)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $PSScriptRoot).Path
$ndk=(Resolve-Path -LiteralPath $NdkRoot).Path
$rust=(Resolve-Path -LiteralPath $RustBin).Path
$cargo=(Resolve-Path -LiteralPath $CargoHome).Path
$target=[IO.Path]::GetFullPath($TargetDirectory)
$clang=Join-Path $ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe'
$sysroot=Join-Path $ndk 'toolchains\llvm\prebuilt\windows-x86_64\sysroot'
$rustc=Join-Path $rust 'rustc.exe';$cargoExe=Join-Path $rust 'cargo.exe'
if(!(Test-Path -LiteralPath $clang) -or !(Test-Path -LiteralPath $sysroot) -or !(Test-Path -LiteralPath $rustc) -or !(Test-Path -LiteralPath $cargoExe)){throw 'Missing NDK or Rust toolchain'}
$targetLib=(& $rustc --print target-libdir --target aarch64-linux-android).Trim()
if($LASTEXITCODE -or !(Test-Path -LiteralPath $targetLib -PathType Container) -or !(Get-ChildItem -LiteralPath $targetLib -Filter 'libstd-*.rlib' -File)){throw 'Missing aarch64-linux-android Rust standard library; no build started'}
if(!(Test-Path -LiteralPath $target)){[IO.Directory]::CreateDirectory($target)|Out-Null};$env:CARGO_HOME=$cargo;$env:CARGO_TARGET_DIR=$target;$env:RUSTC=$rustc;$env:CARGO_BUILD_JOBS='1';$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$clang;$env:CC_aarch64_linux_android=$clang
$env:PATH="$rust;$env:PATH"
$mappings=@(@($root,'/wd-public/android-core'),@($cargo,'/wd-public/cargo'),@($target,'/wd-public/target'),@((Split-Path $rust -Parent),'/wd-public/toolchain'),@([IO.Path]::GetTempPath().TrimEnd('\'),'/wd-public/tmp'))
$flags=@();foreach($map in $mappings){$flags+=@('--remap-path-prefix',($map[0]+'='+$map[1]))}
$env:CARGO_ENCODED_RUSTFLAGS=($flags -join [char]31)
if(!$Execute){'READY: explicit source path remapping, target and toolchain verified; no build started';return}
function Safe { $m=Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory; ($m.PercentCommittedBytesInUse -lt 85 -and $m.AvailableMBytes -ge 1536 -and (Get-PSDrive C).Free -ge 5GB -and (Get-PSDrive D).Free -ge 6GB -and !(Get-Process 'League of Legends' -ErrorAction SilentlyContinue)) }
if(!(Safe)){throw 'Build resource guard refuses start'}
if(Get-Process cargo,rustc -ErrorAction SilentlyContinue){throw 'Another Rust build is running'}
function Run([string[]]$arguments,[string]$label){
 $si=[Diagnostics.ProcessStartInfo]::new($cargoExe);$si.UseShellExecute=$false;$si.CreateNoWindow=$true;$si.WorkingDirectory=$root;$si.RedirectStandardOutput=$true;$si.RedirectStandardError=$true;foreach($a in $arguments){$si.ArgumentList.Add($a)}
 $proc=[Diagnostics.Process]::Start($si);$stdout=$proc.StandardOutput.ReadToEndAsync();$stderr=$proc.StandardError.ReadToEndAsync();$until=[DateTime]::UtcNow.AddMinutes(8)
 try{while(!$proc.WaitForExit(1500)){if(!(Safe) -or [DateTime]::UtcNow -ge $until){$proc.Kill($true);$proc.WaitForExit();throw "$label stopped by resource/time guard"}};$log=Join-Path $root ($label+'.log');[IO.File]::WriteAllText($log,$stdout.GetAwaiter().GetResult()+$stderr.GetAwaiter().GetResult());if($proc.ExitCode -ne 0){throw "$label failed; see log"}}finally{$proc.Dispose()}
}
Run @('test','--locked','--offline','-j','1') 'host-tests'
$android=@('-C',"link-arg=--sysroot=$sysroot",'-C','link-arg=--target=aarch64-linux-android24','-C','link-arg=-Wl,-z,max-page-size=16384')
$env:CARGO_ENCODED_RUSTFLAGS=(($flags+$android)-join [char]31)
Run @('build','--release','--target','aarch64-linux-android','--locked','--offline','-j','1') 'arm64-release'
$artifact=Join-Path $target 'aarch64-linux-android\release\libwd_android_core.so';if(!(Test-Path -LiteralPath $artifact)){throw 'Expected actual .so not produced'}
Get-FileHash -LiteralPath $artifact -Algorithm SHA256
