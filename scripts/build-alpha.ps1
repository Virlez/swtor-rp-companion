param([switch]$SkipBuild)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$platform = 'x86_64-pc-windows-msvc'
Push-Location -LiteralPath $repo
try {
    $metadataJson = cargo metadata --offline --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Impossible de lire la version de Nexus.' }
    $version = ($metadataJson | ConvertFrom-Json).packages[0].version
    if ($version -notmatch '^\d+\.\d+\.\d+-alpha\.\d+$') { throw 'Version alpha attendue.' }

    if (-not $SkipBuild) {
        cargo build --locked --release --no-default-features --features desktop --bin nexus-desktop --target $platform
        if ($LASTEXITCODE -ne 0) { throw 'La compilation de Nexus a échoué.' }
    }

    $output = Join-Path $repo 'target/alpha-release'
    $name = "Nexus-RP-$version-windows-x64"
    $staging = Join-Path $output $name
    New-Item -ItemType Directory -Path $staging -Force | Out-Null
    $exe = Join-Path $staging 'Nexus.exe'
    $guide = Join-Path $staging 'DEMARRAGE.md'
    $license = Join-Path $staging 'LICENSE'
    $source = Join-Path $staging 'Nexus-RP-source.zip'
    Copy-Item -LiteralPath "target/$platform/release/nexus-desktop.exe" -Destination $exe -Force
    Copy-Item -LiteralPath 'docs/ALPHA.md' -Destination $guide -Force
    Copy-Item -LiteralPath 'LICENSE' -Destination $license -Force
    Compress-Archive -LiteralPath @('Cargo.toml', 'Cargo.lock', 'build.rs', 'LICENSE', 'README.md', 'CONTRIBUTING.md', 'src', 'tests', 'scripts', 'docs', 'assets', 'packaging') -DestinationPath $source -Force

    $archive = Join-Path $output "$name.zip"
    Compress-Archive -LiteralPath @($exe, $guide, $license, $source) -DestinationPath $archive -Force
    $sha256 = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$sha256  $name.zip" | Set-Content -LiteralPath "$archive.sha256" -Encoding ascii
    Write-Output $archive
}
finally {
    Pop-Location
}
