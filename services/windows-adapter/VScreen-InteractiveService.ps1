
$ErrorActionPreference='Stop'
$root=$PSScriptRoot
$folder=Join-Path $root 'windows-queue'
$processor=Join-Path $root 'VScreen-InteractiveBridge.ps1'
$req=Join-Path $folder 'request.json'
$alive=Join-Path $folder 'broker-alive.txt'
if([Environment]::UserName -ine 'watchingdot-example' -or !(Test-Path -LiteralPath $folder -PathType Container)){exit 1}
$m=Get-Item -LiteralPath $folder
if($m.Attributes -band [IO.FileAttributes]::ReparsePoint){exit 1}
$lock=[Threading.Mutex]::new($false,'Local\WatchingDotInteractiveBridge')
if(!$lock.WaitOne(0)){exit 0}
$last='';$beat=[DateTimeOffset]::MinValue
try{
 while($true){
   $now=[DateTimeOffset]::UtcNow
   if(($now-$beat).TotalSeconds -ge 4){
    [IO.File]::WriteAllText($alive,$now.ToUnixTimeMilliseconds().ToString())
    $beat=$now
   }
   if(Test-Path -LiteralPath $req -PathType Leaf){
    try{
     $m=Get-Item -LiteralPath $req
     if($m.Length -le 512 -and !(($m.Attributes -band [IO.FileAttributes]::ReparsePoint))){
      $q=Get-Content -LiteralPath $req -Encoding UTF8 -Raw|ConvertFrom-Json
      if($q.nonce -cne $last -and $q.nonce -cmatch '^[0-9a-f]{32}$'){
       $last=$q.nonce
       & $processor -WindowsOps
      }
     }
    }catch{}
   }
   Start-Sleep -Milliseconds 500
 }
}finally{
 if(Test-Path -LiteralPath $alive){Remove-Item -LiteralPath $alive -ErrorAction SilentlyContinue}
 $lock.ReleaseMutex();$lock.Dispose()
}
