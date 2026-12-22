# 포터블 폴더를 만든다: dist\L99StreamDeck. 개인 설정(data)은 포함하지 않는다.
$ErrorActionPreference = 'Stop'
$dest = Join-Path $PSScriptRoot 'dist\L99StreamDeck'
Push-Location $PSScriptRoot
try { cargo build --release --locked; if ($LASTEXITCODE) { throw 'build failed' } } finally { Pop-Location }
New-Item -ItemType Directory -Force "$dest\assets" | Out-Null
Copy-Item "$PSScriptRoot\target\release\L99StreamDeck.exe" $dest -Force
Copy-Item "$PSScriptRoot\assets\stock-screen.zip" "$dest\assets" -Force
Copy-Item "$PSScriptRoot\vendor" $dest -Recurse -Force
Copy-Item "$PSScriptRoot\..\LICENSE", "$PSScriptRoot\..\THIRD_PARTY.md", "$PSScriptRoot\README.md" $dest -Force
Write-Output "OK: $dest"
