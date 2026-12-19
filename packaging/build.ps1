param([switch]$SignUpdate, [string]$Makensis = "$PSScriptRoot\..\target\nsis\makensis.exe")
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
# Keep local source, Cargo cache and PDB paths out of public executables.
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $flags = @()
    if ($previousFlags) { $flags += $previousFlags -split [char]31 }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split '\s+' }
    $flags += "--remap-path-prefix=$PWD=/vexel"
    if ($env:CARGO_HOME) { $flags += "--remap-path-prefix=$env:CARGO_HOME=/cargo" }
    $flags += "--remap-path-prefix=$HOME=/home/build"
    $flags += '-Clink-arg=/PDBALTPATH:%_PDB%'
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --release --locked
    if ($LASTEXITCODE) {throw 'Build failed'}
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
}
$stage = Join-Path $PWD 'target\package'
$app = Join-Path $stage 'app'
$dist = Join-Path $PWD 'dist'
New-Item -ItemType Directory -Force $dist,$stage | Out-Null
if (Test-Path -LiteralPath $app) {
    $expected = Join-Path (Get-Location) 'target\package\app'
    if ((Resolve-Path -LiteralPath $app).Path -ne $expected -or (Get-Item -LiteralPath $app).LinkType) {throw 'Invalid staging path'}
    Remove-Item -LiteralPath $app -Force -Recurse
}
New-Item -ItemType Directory -Force $app,"$app\bin","$app\licenses" | Out-Null
Copy-Item -LiteralPath target/release/Vexel.exe,packaging/README.txt -Destination $app
Copy-Item -LiteralPath bin/tor.exe,bin/lyrebird.exe,bin/geoip,bin/geoip6,bin/presets.json,bin/docs -Destination "$app\bin" -Recurse
Copy-Item ui/assets/*-LICENSE.txt "$app\licenses"
$lines = foreach ($f in Get-ChildItem $app -File -Recurse) {
    'Delete "$INSTDIR\' + [IO.Path]::GetRelativePath($app,$f.FullName) + '"'
}
$lines += foreach ($d in Get-ChildItem $app -Directory -Recurse | Sort-Object FullName -Descending) {
    'RMDir "$INSTDIR\' + [IO.Path]::GetRelativePath($app,$d.FullName) + '"'
}
$lines | Set-Content "$stage\remove.nsh" -Encoding utf8BOM
Write-Host "Building Windows Setup..."
& $Makensis /INPUTCHARSET UTF8 /V3 packaging/installer.nsi
if ($LASTEXITCODE) {throw 'NSIS failed'}
New-Item "$app\portable.flag" -ItemType File | Out-Null
Write-Host "Building portable ZIP..."
$zip = "$dist\Vexel-1.0.0-Portable-x64.zip"
if(Test-Path -LiteralPath $zip){Remove-Item -LiteralPath $zip}
[IO.Compression.ZipFile]::CreateFromDirectory($app,$zip)
Get-FileHash $zip,"$dist\Vexel-1.0.0-Setup-x64.exe" | ForEach-Object {
    $_.Hash.ToLowerInvariant()+'  '+[IO.Path]::GetFileName($_.Path)
} | Set-Content "$dist\SHA256SUMS.txt" -Encoding ascii
if ($SignUpdate) { & "$PSScriptRoot/sign.ps1" }
Get-ChildItem $dist | Select-Object Name,Length
