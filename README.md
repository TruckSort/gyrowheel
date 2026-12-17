# GyroWheel

Convierte el giroscopio de un mando de PlayStation (o Switch Pro, experimental) en un volante, y lo presenta al juego como un mando de Xbox 360 virtual. Hecho para entrenar frenadas y trail braking en simuladores como Assetto Corsa Competizione.

## Requisitos

- Windows 10 u 11
- Driver ViGEmBus
- Mando DualSense, DualShock 4 o Switch Pro Controller (USB o Bluetooth)

## Compilar

Instala Rust y Inno Setup 6, y ejecuta:

    powershell -ExecutionPolicy Bypass -File .\build.ps1

El resultado queda en la carpeta dist.

## Verificar la descarga

Compara el hash del instalador con el publicado en la página de la versión:

    Get-FileHash GyroWheel-Setup.exe -Algorithm SHA256

Licencia MIT.
