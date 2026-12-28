$ErrorActionPreference = 'Stop'
$src = Join-Path $PSScriptRoot '..\integrations\antigravity-plugin'
$dst = Join-Path $env:USERPROFILE '.gemini\config\plugins\agent-desktop-pet'

New-Item -ItemType Directory -Force -Path $dst | Out-Null
Copy-Item -Force -Path (Join-Path $src '*') -Destination $dst

Write-Output "Installed Antigravity plugin to: $dst"
Write-Output "Antigravity discovers new plugins automatically on the next turn."
