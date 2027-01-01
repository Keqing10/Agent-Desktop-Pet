param(
    [string]$Version = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargoToml = Get-Content (Join-Path $root 'Cargo.toml') -Raw
    if ($cargoToml -match '(?m)^\s*version\s*=\s*"([^"]+)"') {
        $Version = "v$($Matches[1])"
    } else {
        throw "Could not determine version from Cargo.toml. Pass -Version explicitly."
    }
}

Push-Location $root
try {
    if (-not $SkipBuild) {
        Write-Output "Building release binary..."
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    }

    $dist = Join-Path $root 'dist'
    $stage = Join-Path $dist 'agent-desktop-pet'
    if (Test-Path $dist) {
        Remove-Item -Recurse -Force $dist
    }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'scripts') | Out-Null

    $exeSrc = Join-Path $root 'target\release\agent-desktop-pet.exe'
    if (-not (Test-Path $exeSrc)) {
        throw "Release binary not found: $exeSrc"
    }

    Copy-Item -Force $exeSrc (Join-Path $stage 'agent-desktop-pet.exe')
    Copy-Item -Recurse -Force (Join-Path $root 'assets') (Join-Path $stage 'assets')
    Copy-Item -Force (Join-Path $root 'config.default.toml') (Join-Path $stage 'config.default.toml')
    Copy-Item -Recurse -Force (Join-Path $root 'integrations') (Join-Path $stage 'integrations')
    Copy-Item -Force (Join-Path $root 'scripts\install-antigravity-plugin.ps1') (Join-Path $stage 'scripts\install-antigravity-plugin.ps1')
    Copy-Item -Force (Join-Path $root 'README.md') (Join-Path $stage 'README.md')
    Copy-Item -Force (Join-Path $root 'README.en.md') (Join-Path $stage 'README.en.md')
    Copy-Item -Force (Join-Path $root 'LICENSE') (Join-Path $stage 'LICENSE')

    # Fail fast if any required asset or config file is missing.
    $requiredFiles = @(
        'agent-desktop-pet.exe',
        'config.default.toml',
        'assets\ARTWORK.md',
        'assets\LICENSE.md',
        'assets\tray-icon.webp',
        'assets\app-icon.ico',
        'integrations\antigravity-plugin\plugin.json',
        'integrations\antigravity-plugin\hooks.json',
        'integrations\antigravity-plugin\hook-push.mjs',
        'scripts\install-antigravity-plugin.ps1',
        'README.md',
        'README.en.md',
        'LICENSE'
    )
    foreach ($rel in $requiredFiles) {
        $p = Join-Path $stage $rel
        if (-not (Test-Path $p)) {
            throw "Missing required packaged file: $rel"
        }
    }

    $webpCount = (Get-ChildItem (Join-Path $stage 'assets\characters') -Recurse -Filter '*.webp').Count
    if ($webpCount -ne 229) {
        throw "Expected 229 character WebP sprites in staged assets, found $webpCount"
    }

    $zipName = "agent-desktop-pet-$Version-windows-x64.zip"
    $zipPath = Join-Path $dist $zipName
    Compress-Archive -Path $stage -DestinationPath $zipPath -CompressionLevel Optimal -Force

    $hash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumsPath = Join-Path $dist 'SHA256SUMS.txt'
    "$hash  $zipName" | Set-Content -Path $sumsPath -Encoding ascii

    $sizeMB = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)
    Write-Output "Staged folder: $stage ($webpCount WebP sprites verified)"
    Write-Output "Archive ready: $zipPath ($sizeMB MB)"
    Write-Output "SHA256:        $hash"
} finally {
    Pop-Location
}
