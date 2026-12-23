[CmdletBinding()]
param([Parameter(Mandatory)][string]$NdkRoot,[switch]$Offline)
$ErrorActionPreference='Stop'
$manifest=Join-Path $PSScriptRoot 'Cargo.toml'
$llvm=Join-Path (Resolve-Path -LiteralPath $NdkRoot).Path 'toolchains/llvm/prebuilt/windows-x86_64'
$clang=Join-Path $llvm 'bin/clang.exe'
$sysroot=Join-Path $llvm 'sysroot'
if(!(Test-Path -LiteralPath $clang) -or !(Test-Path -LiteralPath $sysroot)){throw 'Android NDK 28.2.13676358 Windows toolchain is required'}
$env:CARGO_TARGET_DIR=Join-Path $PSScriptRoot 'target'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$clang
$env:CC_aarch64_linux_android=$clang
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="--sysroot `"$sysroot`" -Clink-arg=--target=aarch64-linux-android24"
$locked=@('--locked');if($Offline){$locked+='--offline'}
& cargo test @locked --manifest-path $manifest
if($LASTEXITCODE){exit $LASTEXITCODE}
& cargo build --target aarch64-linux-android @locked --release --manifest-path $manifest
exit $LASTEXITCODE
