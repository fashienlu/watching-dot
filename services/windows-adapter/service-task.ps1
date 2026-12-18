param([ValidateSet('webdav-c','webdav-d','receiver','relay','obs-camera','obs-desktop')][string]$Id,[ValidateSet('start','stop')][string]$Verb)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$project=$PSScriptRoot
$u=[Environment]::GetFolderPath('UserProfile')
if($u -ine 'C:\Users\watchingdot-example'){throw 'Wrong service account'}

function Test-WdRecorderFallbackIdentity([object]$task,[string]$role,[string]$homePath) {
 if(!$task -or @($task).Count -ne 1 -or @($task.Actions).Count -ne 1 -or $task.TaskPath -ne '\'){return $false}
 $a=$task.Actions[0]
 if($task.Principal.UserId -ine 'watchingdot-example' -or [string]$task.Principal.LogonType -notin @('Interactive','3') -or [string]$task.Principal.RunLevel -notin @('Limited','0') -or
    $a.WorkingDirectory -ine "$homePath\AI\obs-dual-capture"){return $false}
 switch($role){
 'Desktop' {return $a.Execute -ieq "$homePath\AppData\Local\WatchingDotRecorderRuntime\DesktopResident\desktop-resident.exe" -and $a.Arguments -ceq '--run-desktop-production' }
 'Camera' {return $a.Execute -ieq "$homePath\AppData\Local\WatchingDotRecorderRuntime\BgNode.exe" -and $a.Arguments -ieq ('"'+$homePath+'\AI\obs-dual-capture\resident-supervisor.cjs" Camera') }
 default{return $false}
 }
}

if($Id -in 'obs-camera','obs-desktop') {
 if($Verb -ne 'start'){throw 'OBS stops via its per-role recorder guard'}
 $role=if($Id -eq 'obs-camera'){'Camera'}else{'Desktop'}
 $task='Dot-OBS-Recording-'+$role;$t=Get-ScheduledTask -TaskName $task
 if(!(Test-WdRecorderFallbackIdentity $t $role $u)){throw 'Unexpected role task'}
 if($t.Settings.Enabled -eq $false){Enable-ScheduledTask -TaskName $task|Out-Null}
 if($t.State -ne 'Running'){Start-ScheduledTask -TaskName $task}
 return
}
$spec=@{
 'webdav-c'=@{Task='Big WebDAV Drive C';Port=18443;Path="$u\AppData\Local\BigWebDAV\rclone.exe";Expected='18443';Action='drive-c.vbs'};
 'webdav-d'=@{Task='Big WebDAV Drive D';Port=18444;Path="$u\AppData\Local\BigWebDAV\rclone.exe";Expected='18444';Action='drive-d.vbs'};
 receiver=@{Task='MixFlip Companion Big Receiver';Port=8443;Path='C:\Program Files\nodejs\node.exe';Expected='receiver-integrated.cjs';Action='Start-BigNoticeReceiverHidden.vbs'};
 relay=@{Task='Dot-OBS-Camera-LAN-Live';Port=48888;Path="$u\AI\obs-dual-capture\camera-live\mediamtx.exe";Expected='live.yml';Action='camera-live.cjs'};
}[$Id]
$t=Get-ScheduledTask -TaskName $spec.Task

# The receiver task may target its original Node launcher or the reviewed Rust launcher.
# Match the whole action and bind the corresponding exact executable identity; never broaden other services.
if($Id -eq 'receiver'){
 $a=$t.Actions
 if(!$t -or @($t).Count -ne 1 -or @($a).Count -ne 1 -or
    $t.Principal.UserId -ine 'watchingdot-example' -or [string]$t.Principal.LogonType -notin @('Interactive','3') -or
    [string]$t.Principal.RunLevel -notin @('Limited','0') -or
    $a.Execute -ine "$env:SystemRoot\System32\wscript.exe" -or
    $a.WorkingDirectory -ine "$u\AI\MixFlip-Companion"){throw 'Unexpected receiver task identity'}
 $rustRoot="$u\AI\MixFlip-Companion\staging\rust-receiver-preview"
 $old='//B //Nologo "'+"$u\AI\MixFlip-Companion\scripts\big-notice-v2\Start-BigNoticeReceiverHidden.vbs"+'"'
 $new='//B //Nologo "'+"$rustRoot\Start-BigNoticeReceiverRustRuntimeHidden.vbs"+'"'
 if($a.Arguments -ieq $new){
   $spec.Path="$u\AppData\Local\WatchingDotRecorderRuntime\MixFlipReceiver\mixflip-receiver-rust-preview.exe"
   $spec.Expected='--managed-private'
   $spec.Action='Start-BigNoticeReceiverRustRuntimeHidden.vbs'
 }elseif($a.Arguments -ine $old){throw 'Unexpected receiver task wrapper'}
}

if(!$t -or @($t).Count -ne 1 -or $t.Actions[0].Arguments -notlike ('*'+$spec.Action+'*')){throw 'Unexpected task target'}
function Get-Pids { @(Get-NetTCPConnection -State Listen -LocalPort $spec.Port -ErrorAction SilentlyContinue | Select-Object -ExpandProperty OwningProcess -Unique) }
if($Verb -eq 'stop') {
 $known=@{}
 foreach($pidValue in Get-Pids) {
  $q=Get-CimInstance Win32_Process -Filter "ProcessId=$pidValue" -ErrorAction SilentlyContinue
  if($q.ExecutablePath -ine $spec.Path -or $q.CommandLine -notlike ('*'+$spec.Expected+'*')){throw 'Unexpected process on service port; no process stopped'}
  $known[$pidValue]=$q.CreationDate
 }
 Disable-ScheduledTask -TaskName $spec.Task | Out-Null
 if((Get-ScheduledTask -TaskName $spec.Task).Settings.Enabled -eq $true){throw 'Scheduled task did not stay disabled'}
 Stop-ScheduledTask -TaskName $spec.Task
 Start-Sleep -Milliseconds 900
 foreach($pidValue in Get-Pids) {
  $q=Get-CimInstance Win32_Process -Filter "ProcessId=$pidValue" -ErrorAction SilentlyContinue
  if(!$q){continue}
  if(!$known.ContainsKey($pidValue) -or $q.CreationDate -ne $known[$pidValue] -or $q.ExecutablePath -ine $spec.Path -or $q.CommandLine -notlike ('*'+$spec.Expected+'*')){throw 'Unexpected replacement process; not stopped'}
  Stop-Process -Id $pidValue
 }
} else {
 if($Id -eq 'receiver'){
   foreach($pidValue in Get-Pids){
      $q=Get-CimInstance Win32_Process -Filter "ProcessId=$pidValue" -ErrorAction SilentlyContinue
      if(!$q -or $q.ExecutablePath -ine $spec.Path -or $q.CommandLine -notlike ('*'+$spec.Expected+'*')){throw 'Unexpected receiver listener; not changed'}
   }
 }
 Enable-ScheduledTask -TaskName $spec.Task|Out-Null
 if(!(Get-Pids).Count){Start-ScheduledTask -TaskName $spec.Task}
}
