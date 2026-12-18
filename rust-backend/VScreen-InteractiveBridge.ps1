param([switch]$WindowsOps)

$ErrorActionPreference='Stop'
function Trace([string]$step){try{[IO.File]::AppendAllText((Join-Path $PSScriptRoot 'bridge-preflight-trace.txt'),([DateTimeOffset]::UtcNow.ToString("o")+" "+$step+[Environment]::NewLine))}catch{}}
Trace "started"
$root=$PSScriptRoot
$folder=Join-Path $root $(if($WindowsOps){'windows-queue'}else{'vscreen-queue'})
if(!(Test-Path -LiteralPath $folder -PathType Container)){return}
if((Get-Item -LiteralPath $folder).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Bridge preflight rejected request'}
if ([string]::IsNullOrWhiteSpace($env:WATCHING_DOT_BRIDGE_USER) -or [Environment]::UserName -ine $env:WATCHING_DOT_BRIDGE_USER) {throw 'Bridge preflight rejected request'}
$req=Join-Path $folder 'request.json'
if(!(Test-Path -LiteralPath $req -PathType Leaf)){return}
$it=Get-Item -LiteralPath $req
if($it.Length -gt 512 -or $it.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Bridge preflight rejected request'}
$q=Get-Content -LiteralPath $req -Encoding UTF8 -Raw|ConvertFrom-Json
$n=[string]$q.nonce
if($n -cnotmatch '^[0-9a-f]{32}$'){throw 'Bridge preflight rejected request'}
$clock=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
if($q.deadline -lt $clock -or $q.deadline -gt $clock+48000){throw 'Bridge preflight rejected request'}
$commands=@{status='status';look='look'; done='done';clock='launch com.android.deskclock';calculator='launch com.miui.calculator';compass='launch com.miui.compass';'obs-window'='obs-window';'browse-desktop'='browse-desktop';'browse-replay'='browse-replay';'browse-camera'='browse-camera';'browse-zte'='browse-zte';'service-operation'='service-operation'}
if(!$commands.ContainsKey([string]$q.op)){throw 'Bridge preflight rejected request'}
$op=[string]$q.op
if($WindowsOps -and $op -notin 'obs-window','browse-desktop','browse-replay','browse-camera','browse-zte','service-operation'){throw 'Invalid Windows queue operation'}
if(!$WindowsOps -and $op -notin 'status','look','done','clock','calculator','compass'){throw 'Invalid VScreen queue operation'}
Trace ("validated:"+$op)
$reply=Join-Path $folder ($n+'.json')
$next=Join-Path $folder ($n+'.json.next')
$image=Join-Path $folder ($n+'.image')
$helper=$env:WATCHING_DOT_VSCREEN_HELPER
if ($env:WATCHING_DOT_ADB_DIR) {
  if (-not [IO.Path]::IsPathFullyQualified($env:WATCHING_DOT_ADB_DIR)) {throw 'ADB directory must be absolute'}
  $env:PATH=$env:WATCHING_DOT_ADB_DIR+[IO.Path]::PathSeparator+$env:PATH
}
$env:ADB_MDNS_AUTO_CONNECT='0'
try{
 if($op -in 'obs-window','browse-desktop','browse-replay','browse-camera','browse-zte','service-operation'){
  if($op -eq 'service-operation'){
   $id=[string]$q.spec.id;$verb=[string]$q.spec.verb
   if($id -cnotmatch '^(webdav-c|webdav-d|receiver|relay|obs-camera|obs-desktop)$' -or $verb -cnotmatch '^(start|stop)$' -or ($id.StartsWith('obs-') -and $verb -eq 'stop')){throw 'Unsupported service operation'}
   $taskScript=Join-Path (Split-Path -Parent $root) 'service-task.ps1'
   & $taskScript -Id $id -Verb $verb
  }else{
   $tasks=@{'obs-window'='Big Console OBS Window Bridge';'browse-desktop'='Big Console Browse Desktop';'browse-replay'='Big Console Browse Replay';'browse-camera'='Big Console Browse Camera';'browse-zte'='Big Console Browse ZTE'}
   Start-ScheduledTask -TaskName $tasks[$op]
  }
  [IO.File]::WriteAllText($next,'{"ok":true,"result":{}}')
  [IO.File]::Move($next,$reply)
  return
 }
 $parameters=@{Command=$commands[$op]}
 if($op -in 'look','clock','calculator','compass'){$parameters.ImagePath=$image}
 if ([string]::IsNullOrWhiteSpace($helper) -or -not [IO.Path]::IsPathFullyQualified($helper) -or -not (Test-Path -LiteralPath $helper -PathType Leaf)) {throw 'VScreen helper not configured'}
 Trace "calling helper"
 $answer=& $helper @parameters
 Trace "helper returned"
 if(!$answer){throw 'No result'}
 $json=($answer -join [Environment]::NewLine)|ConvertFrom-Json
 $result=$json.result
 $v=@{ok=$json.ok -eq $true;result=@{
  ready=$result.ready;display_id=$result.display_id;generation=$result.generation;idle=$result.idle;owned_by_this_session=$result.owned_by_this_session
  user_takeover=$result.user_takeover;user_stopped=$result.user_stopped
 }}
 [IO.File]::WriteAllText($next,($v|ConvertTo-Json -Depth 4 -Compress))
 [IO.File]::Move($next,$reply)
}catch{Trace ("failed:"+$_.Exception.GetType().Name); $reason=switch -Regex ($_.Exception.Message) {"identity not verified"{"device-identity";break} "not reachable"{"loopback-unreachable";break} "initialize failed"{"mcp-initialize";break} "reference identity"{"reference-missing";break} "MCP tool error"{"mcp-command";break} "SecureString|key not valid|invalid data"{"credential-access";break} "Unauthorized|401"{"credential-rejected";break} default{"other"}}; Trace ("reason:"+$reason);if($op -eq 'status' -and $reason -eq 'loopback-unreachable'){[IO.File]::WriteAllText($next,'{"ok":false,"reason":"phone-endpoint-unreachable","result":{"ready":false}}');[IO.File]::Move($next,$reply)}else{throw}}finally{
 if(Test-Path -LiteralPath $next){Remove-Item -LiteralPath $next}
}
