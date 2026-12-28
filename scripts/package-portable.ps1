param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$conf = Get-Content -Raw -Encoding UTF8 (Join-Path $root 'apps/desktop/src-tauri/tauri.conf.json') | ConvertFrom-Json
$exe = Join-Path $root ("target/release/{0}.exe" -f $conf.mainBinaryName)

Push-Location $root
try {
    if (-not $SkipBuild) {
        & npm run build:app
        if ($LASTEXITCODE -ne 0) {
            Write-Error "build failed with exit code $LASTEXITCODE"
            exit $LASTEXITCODE
        }
    }
    if (-not (Test-Path -LiteralPath $exe)) {
        Write-Error "missing $exe"
        exit 1
    }
    $out = Join-Path $root 'dist/portable'
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    $zip = Join-Path $out ("{0}-{1}-windows-portable.zip" -f $conf.productName, $conf.version)
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
    Compress-Archive -LiteralPath $exe -DestinationPath $zip
    Write-Output $zip
}
finally {
    Pop-Location
}
