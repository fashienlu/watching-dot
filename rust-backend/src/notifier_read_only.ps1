$ErrorActionPreference='Stop'
function PathOf($process){if(!$process){return ''};try{return $process.Path}catch{return ''}}
try{
 $expected='LOCAL_PATH_REQUIRED'
 $obsExpected='LOCAL_PATH_REQUIRED'
 $root='LOCAL_PATH_REQUIRED'
 if(Test-Path -LiteralPath "$root\data\obs-notifier.hold" -PathType Leaf){'held';exit}
 $task=Get-ScheduledTask -TaskPath '\' -TaskName 'Big Desktop OBS Notifier GUI'
 $action=@($task.Actions)
 if($action.Count -ne 1 -or $action[0].Execute -ine $expected -or $action[0].Arguments -or $task.Principal.LogonType -ne 'Interactive' -or $task.Principal.RunLevel -ne 'Limited'){'unverified';exit}
 if($task.State -eq 'Disabled'){'blocked';exit}
 $notifier=@(Get-CimInstance Win32_Process -Filter "Name='OBSNotifier.exe'" | Where-Object {$_.ExecutablePath -ieq $expected})
 if($notifier.Count -eq 0){'absent';exit}
 if($notifier.Count -ne 1 -or $task.State -ne 'Running'){'unverified';exit}
 $n=$notifier[0]
 $net=& "$env:SystemRoot\System32\netstat.exe" -ano -p tcp
 if($LASTEXITCODE -ne 0){'unverified';exit}
 $listeners=@(foreach($line in $net){
  if($line -match '^\s*TCP\s+(?:127\.0\.0\.1|0\.0\.0\.0|\[::\]|\[::1\]):28615\s+\S+\s+LISTENING\s+(\d+)\s*$'){[int]$Matches[1]}
 }) | Sort-Object -Unique
 if(@($listeners).Count -ne 1){'obs_unavailable';exit}
 $obs=Get-CimInstance Win32_Process -Filter ("ProcessId="+@($listeners)[0])
 if($obs.ExecutablePath -ine $obsExpected -or $obs.SessionId -ne $n.SessionId){'unverified';exit}
 $hasSocket=$false
 $pattern='^\s*TCP\s+127\.0\.0\.1:(\d+)\s+127\.0\.0\.1:28615\s+ESTABLISHED\s+'+$n.ProcessId+'\s*$'
 foreach($line in $net){if($line -match $pattern){$hasSocket=$true;break}}
 if(!$hasSocket){'disconnected';exit}
 $log='LOCAL_PATH_REQUIRED'
 $f=Get-Item -LiteralPath $log -ErrorAction SilentlyContinue
 if(!$f -or $f.PSIsContainer -or ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)){'unconfirmed';exit}
 $start=$n.CreationDate;if($obs.CreationDate -gt $start){$start=$obs.CreationDate};$start=$start.AddSeconds(-1)
 $last=$null
 foreach($line in (Get-Content -LiteralPath $log -Tail 100)){
  if($line -notmatch '^\[(?<date>[^\]]+)\]\s+(?<event>Connected to OBS|Disconnected from OBS|Authentication failed)\s*$'){continue}
  $date=[datetime]::MinValue
  if([datetime]::TryParse($Matches.date,[Globalization.CultureInfo]::InvariantCulture,[Globalization.DateTimeStyles]::AssumeLocal,[ref]$date) -and $date -ge $start){$last=$Matches.event}
 }
 if($last -ceq 'Connected to OBS'){'connected'}elseif($last -ceq 'Authentication failed'){'mismatch'}else{'unconfirmed'}
}catch{'unverified'}
