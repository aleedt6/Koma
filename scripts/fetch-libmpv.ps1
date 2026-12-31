# Descarga libmpv-2.dll y las cabeceras de mpv desde las builds oficiales de shinchiro
# (shinchiro/mpv-winbuild-cmake) y las coloca en vendor\mpv\. No se versiona la DLL (123 MB,
# por encima del límite de GitHub); este script la obtiene en local y en CI.
#
# Uso:  pwsh scripts/fetch-libmpv.ps1   (o powershell -ExecutionPolicy Bypass -File ...)
param(
    [string]$Dest = (Join-Path $PSScriptRoot "..\vendor\mpv")
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

# 1) 7-Zip
$sevenZip = $null
$cmd = Get-Command 7z.exe -ErrorAction SilentlyContinue
if ($cmd) { $sevenZip = $cmd.Source }
if (-not $sevenZip) {
    foreach ($p in @("C:\Program Files\7-Zip\7z.exe", "C:\Program Files (x86)\7-Zip\7z.exe")) {
        if (Test-Path $p) { $sevenZip = $p; break }
    }
}
if (-not $sevenZip) {
    throw "No se encontró 7-Zip (7z.exe). Instálalo o añádelo al PATH."
}

# 2) Última build de desarrollo para x86_64 (sin requisito de AVX2: se descarta la variante -v3).
$headers = @{ "User-Agent" = "Koma-build"; "Accept" = "application/vnd.github+json" }
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest" -Headers $headers
$asset = $release.assets |
    Where-Object { $_.name -match '^mpv-dev-x86_64-\d[^/]*\.7z$' } |
    Sort-Object name -Descending |
    Select-Object -First 1
if (-not $asset) { throw "No se encontró el archivo mpv-dev-x86_64-*.7z en la última release de shinchiro." }
Write-Host "libmpv: $($asset.name) ($([math]::Round($asset.size / 1MB, 1)) MB)"

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("koma-mpv-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $tmp | Out-Null
try {
    $archive = Join-Path $tmp $asset.name
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $archive -UseBasicParsing
    $extract = Join-Path $tmp "extract"
    & $sevenZip x $archive "-o$extract" -y | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "7-Zip falló al extraer $($asset.name)." }

    $destFull = [IO.Path]::GetFullPath($Dest)
    New-Item -ItemType Directory -Force $destFull | Out-Null
    Copy-Item (Join-Path $extract "libmpv-2.dll") (Join-Path $destFull "libmpv-2.dll") -Force
    $inc = Join-Path $extract "include"
    if (Test-Path $inc) {
        $incDest = Join-Path $destFull "include"
        if (Test-Path $incDest) { Remove-Item $incDest -Recurse -Force }
        Copy-Item $inc $incDest -Recurse -Force
    }
    foreach ($required in @("libmpv-2.dll", "include\mpv\client.h", "include\mpv\render.h", "include\mpv\render_gl.h")) {
        if (-not (Test-Path (Join-Path $destFull $required))) { throw "Falta $required tras extraer $($asset.name)." }
    }
    Write-Host "libmpv instalado en $destFull"
} finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
