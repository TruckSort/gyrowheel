$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (Test-Path "Cargo.lock") { cargo build --release --locked } else { cargo build --release }
if ($LASTEXITCODE -ne 0) { throw "Falló la compilación" }

New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item "target\release\gyrowheel.exe" "dist\GyroWheel.exe" -Force

$iscc = @(
  "$env:ProgramFiles (x86)\Inno Setup 6\ISCC.exe",
  "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if ($iscc) {
  & $iscc "installer\gyrowheel.iss"
  if ($LASTEXITCODE -ne 0) { throw "Falló el instalador" }
} else {
  Write-Host "Inno Setup no está instalado: solo se creó dist\GyroWheel.exe"
}

Get-ChildItem dist\*.exe | ForEach-Object {
  $h = (Get-FileHash $_.FullName -Algorithm SHA256).Hash
  "$h  $($_.Name)"
} | Tee-Object -FilePath dist\SHA256.txt
