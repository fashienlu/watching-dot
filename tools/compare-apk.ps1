param($left,$right)
function Get-ApkEntries($file) {
 $zip=[IO.Compression.ZipFile]::OpenRead($file)
 $entries=[Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
 try {
 foreach($item in $zip.Entries){
 $stream=$item.Open()
 try{$entries[$item.FullName]=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream))}
 finally{$stream.Dispose()}
 }
 } finally {$zip.Dispose()}
 return $entries
}
$a=Get-ApkEntries $left
$b=Get-ApkEntries $right
$diff=@((@($a.Keys)+@($b.Keys))|Sort-Object -CaseSensitive -Unique|Where-Object {$a[$_] -ne $b[$_]})
Write-Output "$($a.Count) vs $($b.Count), changed $($diff.Count)"
$diff|Select-Object -First 25
