$bytes = [System.IO.File]::ReadAllBytes($args[0]) 
try { 
  $s = [System.Text.Encoding]::UTF8.GetString($bytes) 
  if ($s -notmatch [char]0xFFFD) { exit 0 } 
} catch {} 
$txt = [System.Text.Encoding]::GetEncoding(1251).GetString($bytes) 
[System.IO.File]::WriteAllText($args[0], $txt, [System.Text.UTF8Encoding]::new($false)) 
git add $args[0] 
