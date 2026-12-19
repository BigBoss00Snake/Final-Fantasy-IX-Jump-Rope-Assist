# Builds both versions, each with its licence notices, as a folder and a zip in "dist".
# The names of this PC's folders are kept out of the programs.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$rustHome=rustup", "--remap-path-prefix=$PSScriptRoot=source") -join [char]0x1f
if (Test-Path dist) { Remove-Item dist -Recurse -Force }
foreach ($v in @(@('PlayStation', @()), @('Steam', @('--features', 'steam')))) {
    $more = $v[1]
    cargo build --release @more
    if ($LASTEXITCODE) { exit 1 }
    $name = "FFIX Jump Rope Assist ($($v[0]))"
    New-Item -ItemType Directory -Force "dist\$name" | Out-Null
    Copy-Item target\release\ffix-jump-rope-assist.exe "dist\$name\$name.exe"
}
node licences.mjs
if ($LASTEXITCODE) { exit 1 }
foreach ($v in 'PlayStation', 'Steam') {
    $name = "FFIX Jump Rope Assist ($v)"
    Copy-Item README.md, LICENSE, dist\THIRD-PARTY-LICENCES.txt "dist\$name"
    Copy-Item docs "dist\$name\docs" -Recurse
    Compress-Archive "dist\$name" "dist\FFIX-Jump-Rope-Assist-$v.zip"
}
Get-ChildItem dist\*.zip | Select-Object Name, Length
