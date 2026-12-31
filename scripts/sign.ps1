# Firma de binarios de Koma con Authenticode (signtool.exe) y sellado de tiempo RFC 3161.
#
# Certificado (elige una opción):
#   - Variable CERT_B64 con el .pfx codificado en base64 (pensado para secretos de CI).
#   - Variable KOMA_PFX_PATH con la ruta a un .pfx.
#   - Parámetro -PfxPath.
# Contraseña del .pfx: variable CERT_PASS (o -PfxPassword).
#
# Uso:
#   pwsh scripts/sign.ps1 -Files artifacts\Koma-Setup-1.0.0.exe, staging\Koma.exe
#
# NOTA: la firma solo evita avisos de SmartScreen si el certificado es de una CA de confianza
# (OV/EV). Un certificado autofirmado sirve únicamente para probar el flujo de firma.
param(
    [Parameter(Mandatory = $true)][string[]]$Files,
    [string]$PfxPath = $env:KOMA_PFX_PATH,
    [string]$PfxPassword = $env:CERT_PASS,
    [string]$TimestampUrl = "http://timestamp.digicert.com",
    [string]$Description = "Koma"
)
$ErrorActionPreference = "Stop"

# 1) signtool.exe (Windows SDK).
$signtool = $null
$cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
if ($cmd) { $signtool = $cmd.Source }
if (-not $signtool) {
    $kits = @("${env:ProgramFiles(x86)}\Windows Kits\10\bin", "$env:ProgramFiles\Windows Kits\10\bin")
    foreach ($root in $kits) {
        if (-not (Test-Path $root)) { continue }
        $found = Get-ChildItem $root -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' } |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) { $signtool = $found.FullName; break }
    }
}
if (-not $signtool) { throw "No se encontró signtool.exe (Windows SDK)." }

# 2) Certificado.
$tempPfx = $null
try {
    if (-not $PfxPath -and $env:CERT_B64) {
        $tempPfx = Join-Path ([IO.Path]::GetTempPath()) ("koma-sign-" + [guid]::NewGuid().ToString("N") + ".pfx")
        [IO.File]::WriteAllBytes($tempPfx, [Convert]::FromBase64String($env:CERT_B64))
        $PfxPath = $tempPfx
    }
    if (-not $PfxPath -or -not (Test-Path $PfxPath)) {
        throw "No hay certificado de firma: define CERT_B64 (PFX en base64) o KOMA_PFX_PATH."
    }
    foreach ($f in $Files) {
        if (-not (Test-Path $f)) { throw "No existe el archivo a firmar: $f" }
        Write-Host "Firmando $f ..."
        $signArgs = @("sign", "/fd", "SHA256", "/f", $PfxPath, "/tr", $TimestampUrl, "/td", "SHA256", "/d", $Description)
        if ($PfxPassword) { $signArgs += @("/p", $PfxPassword) }
        $signArgs += $f
        & $signtool @signArgs
        if ($LASTEXITCODE -ne 0) { throw "signtool sign falló para $f (código $LASTEXITCODE)." }
        & $signtool verify /pa /v $f | Out-Null
        if ($LASTEXITCODE -ne 0) {
            Write-Warning "La firma de $f se aplicó, pero la cadena de confianza no se pudo verificar (normal con certificados autofirmados o si falta la CA raíz)."
        }
    }
} finally {
    if ($tempPfx -and (Test-Path $tempPfx)) { Remove-Item $tempPfx -Force -ErrorAction SilentlyContinue }
}
