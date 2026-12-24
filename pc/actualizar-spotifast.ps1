# Actualiza Spotifast (version mod) desde github.com/servidorfalangas/spotifast-mod
# Lo lanza "Buscar actualizacion ahora.bat". No hace falta usarlo: Spotifast
# busca version nueva cada vez que se abre, y en Ajustes hay un boton. Sirve
# para cuando ni siquiera arranca.
# Si Spotifast esta abierto, el cambio se aplica la proxima vez que lo abras.

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo      = 'servidorfalangas/spotifast-mod'
$AppDir    = Join-Path $env:LOCALAPPDATA 'Programs\Spotifast'
$Exe       = Join-Path $AppDir 'spotifast.exe'
$NewExe    = Join-Path $AppDir 'spotifast.new.exe'
$OldExe    = Join-Path $AppDir 'spotifast.old.exe'
$PrevExe   = Join-Path $AppDir 'spotifast.prev.exe'
$Version   = Join-Path $AppDir 'mod-version.txt'
$Log       = Join-Path $PSScriptRoot 'actualizar-spotifast.log'

function Write-Log($msg) {
    $line = '{0}  {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $msg
    Add-Content -Path $Log -Value $line -Encoding UTF8
}

# El log no crece sin fin: se queda con las ultimas 200 lineas.
if (Test-Path $Log) {
    $lines = Get-Content $Log -Tail 200
    Set-Content -Path $Log -Value $lines -Encoding UTF8
}

try {
    if (-not (Test-Path $Exe)) { Write-Log "No encuentro $Exe. No hago nada."; exit 0 }

    # Restos de una actualizacion anterior (si Spotifast ya no los usa).
    if (Test-Path $OldExe) { Remove-Item $OldExe -Force -ErrorAction SilentlyContinue }
    if (Test-Path $NewExe) { Remove-Item $NewExe -Force -ErrorAction SilentlyContinue }

    $headers = @{ 'User-Agent' = 'spotifast-mod-updater'; 'Accept' = 'application/vnd.github+json' }
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers $headers -TimeoutSec 30
    $tag = $release.tag_name
    $current = if (Test-Path $Version) { (Get-Content $Version -Raw).Trim() } else { '' }

    if ($tag -eq $current) { Write-Log "Al dia ($tag)."; exit 0 }

    $asset = $release.assets | Where-Object { $_.name -eq 'spotifast.exe' } | Select-Object -First 1
    if (-not $asset) { Write-Log "La version $tag no trae spotifast.exe. No hago nada."; exit 0 }

    Write-Log "Nueva version: $tag (tenias: $(if ($current) { $current } else { 'ninguna anotada' })). Descargando..."
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $NewExe -Headers @{ 'User-Agent' = 'spotifast-mod-updater' } -UseBasicParsing -TimeoutSec 600

    # Comprobaciones antes de tocar nada.
    $size = (Get-Item $NewExe).Length
    if ($size -lt 10MB) { throw "La descarga es demasiado pequena ($size bytes)." }
    if ($asset.digest -and $asset.digest -like 'sha256:*') {
        $want = $asset.digest.Substring(7).ToLower()
        $got = (Get-FileHash $NewExe -Algorithm SHA256).Hash.ToLower()
        if ($want -ne $got) { throw "El SHA256 no coincide (esperado $want, descargado $got)." }
    }

    # Windows deja renombrar un .exe aunque este abierto: asi se puede
    # actualizar con Spotifast sonando. La version nueva se usa al reabrirlo.
    # La que habia se queda como spotifast.prev.exe, para poder volver a ella.
    Move-Item -Path $Exe -Destination $PrevExe -Force
    try {
        Rename-Item -Path $NewExe -NewName 'spotifast.exe' -Force
    } catch {
        Rename-Item -Path $PrevExe -NewName 'spotifast.exe' -Force
        throw
    }
    Set-Content -Path $Version -Value $tag -Encoding ASCII
    Write-Log "Actualizado a $tag. Si Spotifast estaba abierto, se aplica al reabrirlo (Ctrl+Q y abrir)."
} catch {
    Write-Log "ERROR: $($_.Exception.Message)"
    if (Test-Path $NewExe) { Remove-Item $NewExe -Force -ErrorAction SilentlyContinue }
    exit 1
}
