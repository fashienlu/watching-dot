[CmdletBinding()]
param([ValidateSet('Validate','Configure','Revoke')][string]$Mode='Validate',
 [string]$InstallRoot=(Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'WatchingDotPublic'),
 [string]$LocalIp,[string]$PeerIp,[string]$DeviceId,[string]$ProofSha256,[string]$CertPem='server-cert.pem',[string]$KeyPem='server-key.pem')
$ErrorActionPreference='Stop'
$utf8=[Text.UTF8Encoding]::new($false)
function Canon([string]$p){[IO.Path]::GetFullPath($p).TrimEnd('\')}
function SafePath([string]$path){$p=Canon $path;while($p){if(Test-Path -LiteralPath $p){if((Get-Item -LiteralPath $p -Force).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unsafe reparse point'}};$next=[IO.Path]::GetDirectoryName($p);if(!$next -or $next -eq $p){break};$p=$next}}
function PrivateIp([string]$ip){
 $parsed=$null;if(![Net.IPAddress]::TryParse($ip,[ref]$parsed) -or $parsed.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork -or $parsed.ToString() -cne $ip){throw 'Canonical IPv4 required'}
 $b=$parsed.GetAddressBytes();if(!($b[0] -eq 10 -or ($b[0] -eq 172 -and $b[1] -ge 16 -and $b[1] -le 31) -or ($b[0] -eq 192 -and $b[1] -eq 168) -or ($b[0] -eq 100 -and $b[1] -ge 64 -and $b[1] -le 127))){throw 'Private IPv4 required'}
 return $parsed
}
function WriteAtomic([string]$file,[string]$value){SafePath $file;$temp=Join-Path ([IO.Path]::GetDirectoryName($file)) ('.stage-'+[guid]::NewGuid().ToString('N'));[IO.File]::WriteAllText($temp,$value,$utf8);try{if(Test-Path -LiteralPath $file){[IO.File]::Replace($temp,$file,(Join-Path ([IO.Path]::GetDirectoryName($file)) ('.backup-'+[guid]::NewGuid().ToString('N'))))}else{[IO.File]::Move($temp,$file)}}finally{if(Test-Path -LiteralPath $temp){Remove-Item -LiteralPath $temp -Force}}}
$root=Canon $InstallRoot;SafePath $root
if([IO.Path]::GetFileName($root) -cne 'WatchingDotPublic' -or !(Test-Path -LiteralPath (Join-Path $root '.watching-dot-public-install-root')) -or [IO.File]::ReadAllText((Join-Path $root '.watching-dot-public-install-root')) -cne 'WATCHING-DOT-PUBLIC-INSTALL-ROOT-V1'){throw 'Only installed public WD root accepted'}
$data=Join-Path $root 'data';SafePath $data
$enroll=Join-Path $data 'public-enrollment.json';$ingress=Join-Path $data 'public-ingress.txt'
if($Mode -eq 'Revoke'){SafePath $enroll;if(Test-Path -LiteralPath $enroll -PathType Leaf){Remove-Item -LiteralPath $enroll -Force};'Enrollment removed. Backend rereads registration and denies existing grant on subsequent requests.';return}
$local=PrivateIp $LocalIp;$peer=PrivateIp $PeerIp;if($local.Equals($peer)){throw 'Peer and local addresses must differ'}
if($DeviceId -cnotmatch '^[0-9a-f]{32}$' -or $ProofSha256 -cnotmatch '^[0-9a-f]{64}$'){throw 'Registration requires installation ID and proof SHA256, not the proof itself'}
if([IO.Path]::GetFileName($CertPem) -cne $CertPem -or [IO.Path]::GetFileName($KeyPem) -cne $KeyPem){throw 'Certificate and key must be within public installation data'}
$certPath=Join-Path $data $CertPem;$keyPath=Join-Path $data $KeyPem;SafePath $certPath;SafePath $keyPath
$cert=[Security.Cryptography.X509Certificates.X509Certificate2]::CreateFromPemFile($certPath,$keyPath)
try{
 if(!$cert.HasPrivateKey -or $cert.NotBefore -gt (Get-Date) -or $cert.NotAfter -lt (Get-Date)){throw 'Invalid or expired TLS certificate'}
 $san=$cert.Extensions | Where-Object {$_.Oid.Value -eq '2.5.29.17'} | Select-Object -First 1
 if(!$san){throw 'TLS certificate requires IP SANs for loopback and owner private IP'}
 $reader=[System.Formats.Asn1.AsnReader]::new($san.RawData,[System.Formats.Asn1.AsnEncodingRules]::DER);$seq=$reader.ReadSequence();$actual=@();$ipTag=[System.Formats.Asn1.Asn1Tag]::new([System.Formats.Asn1.TagClass]::ContextSpecific,7)
 while($seq.HasData){if($seq.PeekTag().HasSameClassAndValue($ipTag)){ $actual+=([Net.IPAddress]::new($seq.ReadOctetString($ipTag))).ToString() }else{[void]$seq.ReadEncodedValue()}}
 if('127.0.0.1' -notin $actual -or $LocalIp -notin $actual){throw 'TLS certificate SAN does not match both endpoints'}
 $chain=[Security.Cryptography.X509Certificates.X509Chain]::new();try{$chain.ChainPolicy.RevocationMode=[Security.Cryptography.X509Certificates.X509RevocationMode]::Offline;$trusted=$chain.Build($cert)}finally{$chain.Dispose()}
 $fingerprint=$cert.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256).ToLowerInvariant()
 $assigned=@(Get-NetIPAddress -AddressFamily IPv4 -ErrorAction Stop|Where-Object IPAddress -eq $LocalIp).Count -gt 0
 [pscustomobject]@{CertificateValid=$true;SystemTrust=$trusted;LocalIpAssigned=$assigned;CertificateSha256=$fingerprint;Endpoint="https://${LocalIp}:28446";Mode=$Mode}|ConvertTo-Json -Compress
 if($Mode -eq 'Validate'){return}
 if(!$assigned -or !$trusted){throw 'Configure requires local assigned IP and OS-trusted owner TLS certificate; no configuration changed'}
 # Write ingress and host configuration first, then enabled enrollment last.
 if(!(Test-Path -LiteralPath $data -PathType Container)){throw 'Public data directory not initialized'}
 WriteAtomic $ingress "local=$LocalIp`npeer=$PeerIp`n"
 WriteAtomic (Join-Path $data 'desktop-backend.json') ([ordered]@{mode='production';cert=$certPath;key=$keyPath}|ConvertTo-Json -Compress)
 WriteAtomic $enroll ([ordered]@{device=$DeviceId;proofSha256=$ProofSha256}|ConvertTo-Json -Compress)
 'Public enrollment configured; owned backend restart required for changed ingress IP. No service launched and no certificate trust settings changed.'
}finally{$cert.Dispose()}
