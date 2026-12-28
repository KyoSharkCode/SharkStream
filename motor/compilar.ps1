# Compila el motor de SharkStream: libobs y los módulos que usamos, sin la
# interfaz de OBS (sin Qt), y deja el resultado listo para usar en motor/salida.
#
#   pwsh motor/compilar.ps1
#
# Necesita Windows de 64 bits, Visual Studio 2026 (C++ de escritorio y el SDK de
# Windows 10.0.26100), CMake 3.28 o posterior, Git y PowerShell 7. Las bibliotecas
# de las que depende el motor (FFmpeg, x264, curl…) las descarga la propia
# configuración de OBS, ya compiladas, en motor/obs-studio/.deps.
#
# El código de motor/obs-studio no se modifica: aquí solo se elige qué se compila.

[CmdletBinding()]
param(
    [ValidateSet('RelWithDebInfo', 'Release', 'Debug')]
    [string] $Configuracion = 'RelWithDebInfo',
    # Carpeta de salida (por defecto, motor/salida).
    [string] $Salida = (Join-Path $PSScriptRoot 'salida')
)

$ErrorActionPreference = 'Stop'

$obs = Join-Path $PSScriptRoot 'obs-studio'
$version = (Get-Content (Join-Path $PSScriptRoot 'version.txt') -Raw).Trim()
$compilacion = Join-Path $obs 'build_x64'

# Lo que se compila. Cada módulo arrastra a sus ayudantes (el de captura, por
# ejemplo, a graphics-hook e inject-helper, también en 32 bits).
$objetivos = @(
    # Núcleo: el motor, su dibujado por Direct3D 11 y la captura moderna de Windows.
    'libobs', 'libobs-d3d11', 'libobs-winrt',
    # Fuentes: pantalla, ventana y juego; audio; cámaras; imágenes; texto.
    'win-capture', 'win-wasapi', 'win-dshow', 'image-source', 'obs-text',
    # Filtros y transiciones.
    'obs-filters', 'obs-transitions',
    # Codificadores (NVENC, AMF y FFmpeg; QuickSync; x264) y sus comprobadores.
    'obs-ffmpeg', 'obs-ffmpeg-mux', 'obs-amf-test',
    'obs-nvenc', 'obs-nvenc-test',
    'obs-qsv11', 'obs-qsv-test',
    'obs-x264',
    # Salidas (RTMP y grabación) y la lista de servicios de directo.
    'obs-outputs', 'rtmp-services',
    # Fuente de navegador (CEF y Qt, que la configuración descarga ya compilados),
    # su proceso de páginas y la biblioteca de la interfaz que pide (sin interfaz
    # detrás, sus llamadas no hacen nada).
    'obs-browser', 'obs-browser-helper', 'obs-frontend-api'
)

function Ejecutar {
    param([string] $Programa, [string[]] $Argumentos)
    Write-Host "> $Programa $($Argumentos -join ' ')"
    & $Programa @Argumentos
    if ($LASTEXITCODE -ne 0) { throw "$Programa terminó con el código $LASTEXITCODE" }
}

if (-not (Test-Path (Join-Path $obs 'CMakeLists.txt'))) {
    throw 'Falta el motor. Ejecuta: git submodule update --init --recursive --depth 1'
}

# Los submódulos del propio OBS: su configuración los exige aunque aquí no se
# compilen todos (obs-websocket no; de él solo se usa una cabecera).
if (-not (Test-Path (Join-Path $obs 'deps/libdshowcapture/src/CMakeLists.txt')) -or
    -not (Test-Path (Join-Path $obs 'plugins/obs-browser/CMakeLists.txt')) -or
    -not (Test-Path (Join-Path $obs 'plugins/obs-websocket/CMakeLists.txt'))) {
    Ejecutar git @('-C', $obs, 'submodule', 'update', '--init', '--recursive', '--depth', '1')
}

# OBS saca su versión de la etiqueta de Git, y el submódulo se descarga sin
# etiquetas. La configuración principal la recibe por OBS_VERSION_OVERRIDE, pero la
# de 32 bits que lanza por su cuenta (para los ayudantes de captura) no: se le deja
# la etiqueta puesta en la copia local.
$descrita = (git -C $obs describe --always --tags 2>$null)
if ("$descrita" -notlike "$version*") {
    Ejecutar git @('-C', $obs, 'tag', '-f', $version, 'HEAD')
}

Push-Location $obs
try {
    Write-Host "== Configurar el motor (OBS $version) =="
    Ejecutar cmake @(
        '--preset', 'windows-x64',
        "-DOBS_VERSION_OVERRIDE=$version",
        # Sin la interfaz de OBS ni lo que depende de ella.
        '-DENABLE_FRONTEND=OFF',
        '-DENABLE_SCRIPTING=OFF',
        '-DENABLE_VST=OFF',
        # La fuente de navegador. Su código incluye Qt aunque no haya interfaz (solo
        # lo usa para los paneles y las ayudas emergentes, que aquí no aparecen).
        '-DENABLE_BROWSER=ON',
        # Hardware y salidas que SharkStream no usa.
        '-DENABLE_AJA=OFF',
        '-DENABLE_DECKLINK=OFF',
        '-DENABLE_VLC=OFF',
        '-DENABLE_WEBRTC=OFF',
        # Nada de llamar a los servidores de OBS para actualizar listas.
        '-DENABLE_SERVICE_UPDATES=OFF',
        '-DENABLE_COMPAT_UPDATES=OFF'
    )

    Write-Host '== Compilar =='
    Ejecutar cmake (@('--build', $compilacion, '--config', $Configuracion, '--parallel', '--target') +
        $objetivos + @('--', '/consoleLoggerParameters:Summary', '/noLogo'))
}
finally {
    Pop-Location
}

Write-Host '== Reunir el resultado =='
$origen = Join-Path $compilacion "rundir/$Configuracion"
if (-not (Test-Path $origen)) { throw "No existe ${origen}: la compilación no dejó nada" }

if (Test-Path $Salida) { Remove-Item $Salida -Recurse -Force }
New-Item -ItemType Directory -Force $Salida | Out-Null
Copy-Item (Join-Path $origen '*') $Salida -Recurse

# Los símbolos de depuración pesan mucho y no hacen falta para usar el motor.
Get-ChildItem $Salida -Recurse -Filter '*.pdb' | Remove-Item -Force

# Las bibliotecas de terceros de las que dependen el motor y sus módulos. En OBS
# las reúne su interfaz, que aquí no se compila.
$dependencias = Get-ChildItem (Join-Path $obs '.deps') -Directory |
    Where-Object { $_.Name -like 'obs-deps-*-x64' -and $_.Name -notlike '*qt6*' } |
    Select-Object -First 1
if (-not $dependencias) { throw 'No se encontraron las dependencias descargadas (.deps/obs-deps-*-x64)' }
$binarios = Join-Path $Salida 'bin/64bit'
New-Item -ItemType Directory -Force $binarios | Out-Null
Copy-Item (Join-Path $dependencias.FullName 'bin/*.dll') $binarios

# Las tres bibliotecas de Qt con las que se enlaza la fuente de navegador.
$qt = Get-ChildItem (Join-Path $obs '.deps') -Directory |
    Where-Object { $_.Name -like 'obs-deps-qt6-*-x64' } | Select-Object -First 1
if (-not $qt) { throw 'No se encontró Qt en las dependencias descargadas (.deps/obs-deps-qt6-*-x64)' }
foreach ($biblioteca in 'Qt6Core.dll', 'Qt6Gui.dll', 'Qt6Widgets.dll') {
    Copy-Item (Join-Path $qt.FullName "bin/$biblioteca") $binarios
}

# Para enlazar la aplicación con el motor: la biblioteca de importación y la
# cabecera que genera la configuración.
$enlace = Join-Path $Salida 'lib'
New-Item -ItemType Directory -Force $enlace | Out-Null
$obsLib = Get-ChildItem (Join-Path $compilacion 'libobs') -Recurse -Filter 'obs.lib' |
    Where-Object { $_.FullName -like "*$Configuracion*" } | Select-Object -First 1
if (-not $obsLib) { throw 'No se encontró obs.lib' }
Copy-Item $obsLib.FullName $enlace
$obsConfig = Join-Path $compilacion 'config/obsconfig.h'
if (Test-Path $obsConfig) {
    New-Item -ItemType Directory -Force (Join-Path $Salida 'include') | Out-Null
    Copy-Item $obsConfig (Join-Path $Salida 'include')
}

# FFmpeg, para la grabación sin fondo (motor/puente/mov.c): sus cabeceras y las
# bibliotecas de importación de las que ya van en bin/64bit.
foreach ($biblioteca in 'avcodec', 'avformat', 'avutil') {
    $importacion = Get-ChildItem $dependencias.FullName -Recurse -Filter "$biblioteca.lib" | Select-Object -First 1
    if (-not $importacion) { throw "No se encontró $biblioteca.lib en las dependencias descargadas" }
    Copy-Item $importacion.FullName $enlace
    New-Item -ItemType Directory -Force (Join-Path $Salida 'include') | Out-Null
    Copy-Item (Join-Path $dependencias.FullName "include/lib$biblioteca") (Join-Path $Salida 'include') -Recurse
}

# Los textos legales del motor viajan con él.
Copy-Item (Join-Path $obs 'COPYING') (Join-Path $Salida 'LICENCIA-OBS.txt')
Copy-Item (Join-Path $obs 'AUTHORS') (Join-Path $Salida 'AUTORES-OBS.txt')

# The list of what the embedded browser (Chromium) includes, with its licenses. Its own
# license is in licenses/motor/CEF-BSD.txt.
$cef = Get-ChildItem (Join-Path $obs '.deps') -Directory |
    Where-Object { $_.Name -like 'cef_binary_*' } | Select-Object -First 1
if (-not $cef) { throw 'No se encontró el navegador en las dependencias descargadas (.deps/cef_binary_*)' }
Write-Host "Navegador: $((Get-ChildItem $cef.FullName).Name -join ', ')"
$creditos = Get-ChildItem $cef.FullName -Recurse -Filter 'CREDITS.html' | Select-Object -First 1
if ($creditos) { Copy-Item $creditos.FullName (Join-Path $Salida 'CREDITOS-CEF.html') }
else { Write-Warning 'El paquete del navegador no trae CREDITS.html' }

Set-Content (Join-Path $Salida 'VERSION-MOTOR.txt') "OBS Studio $version ($(git -C $obs rev-parse HEAD))"

# Comprobación: que esté lo imprescindible, esté donde esté.
$imprescindibles = @(
    'obs.dll', 'libobs-d3d11.dll', 'libobs-winrt.dll', 'default.effect',
    'win-capture.dll', 'graphics-hook64.dll', 'graphics-hook32.dll', 'inject-helper64.exe',
    'win-wasapi.dll', 'win-dshow.dll', 'image-source.dll', 'obs-text.dll',
    'obs-filters.dll', 'obs-transitions.dll',
    'obs-ffmpeg.dll', 'obs-ffmpeg-mux.exe', 'obs-nvenc.dll', 'obs-qsv11.dll', 'obs-x264.dll',
    'obs-outputs.dll', 'rtmp-services.dll',
    'obs-browser.dll', 'obs-browser-page.exe', 'libcef.dll', 'obs-frontend-api.dll',
    'Qt6Core.dll', 'Qt6Gui.dll', 'Qt6Widgets.dll'
)
$nombres = Get-ChildItem $Salida -Recurse -File | ForEach-Object { $_.Name }
$faltan = $imprescindibles | Where-Object { $_ -notin $nombres }
if (-not ($nombres | Where-Object { $_ -like 'avcodec-*.dll' })) { $faltan += 'avcodec-*.dll (FFmpeg)' }
if ($faltan) { throw "Faltan en el motor compilado: $($faltan -join ', ')" }

$megas = [math]::Round((Get-ChildItem $Salida -Recurse -File | Measure-Object Length -Sum).Sum / 1MB, 1)
Write-Host "Motor listo en $Salida ($megas MB, $($nombres.Count) archivos)"
