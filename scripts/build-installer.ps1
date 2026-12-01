param(
    [string]$IsccPath,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $repo
try {
    if (-not $IsccPath) {
        $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
        if ($command) { $IsccPath = $command.Source }
        foreach ($candidate in @(
            "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
            "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
            "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
            "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        )) {
            if (-not $IsccPath -and (Test-Path -LiteralPath $candidate)) { $IsccPath = $candidate }
        }
    }
    if (-not $IsccPath -or -not (Test-Path -LiteralPath $IsccPath -PathType Leaf)) {
        throw 'Installe Inno Setup 6 ou 7 (https://jrsoftware.org/isdl.php), ou passe -IsccPath vers ISCC.exe.'
    }
    & "$PSScriptRoot/build-alpha.ps1" -SkipBuild:$SkipBuild
    $metadataJson = cargo metadata --offline --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Impossible de lire la version de Nexus.' }
    $version = ($metadataJson | ConvertFrom-Json).packages[0].version
    $output = Join-Path $repo 'target/alpha-release'
    $name = "Nexus-RP-$version-windows-x64"
    $staging = Join-Path $output $name
    $numericVersion = ($version -split '-')[0]
    & $IsccPath "/DMyAppVersion=$version" "/DMyNumericVersion=$numericVersion" "/DPackageDir=$staging" "/DInstallerOutput=$output" 'packaging/nexus.iss'
    if ($LASTEXITCODE -ne 0) { throw "La création de l’installateur a échoué." }
    $installer = Join-Path $output "$name-setup.exe"
    $sha256 = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant()
    "$sha256  $name-setup.exe" | Set-Content -LiteralPath "$installer.sha256" -Encoding ascii
    Write-Output $installer
}
finally {
    Pop-Location
}
