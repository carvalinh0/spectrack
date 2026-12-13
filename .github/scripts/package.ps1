# Builds the release binary and zips it with the licenses: the asset a release attaches,
# and the artifact a release PR offers to try before it is approved.
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'

cargo build --release --locked -p spectrack
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$name = "spectrack-v$Version-x86_64-pc-windows-msvc"
New-Item -ItemType Directory -Force $name | Out-Null
Copy-Item target/release/spectrack.exe, LICENSE $name
# SIL OFL 1.1: the embedded font's license travels with the program.
Copy-Item crates/render/assets/terminus/OFL.TXT "$name/OFL-Terminus.txt"
Compress-Archive -Path "$name/*" -DestinationPath "$name.zip" -Force
$hash = (Get-FileHash "$name.zip" -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$name.zip.sha256" -Value "$hash  $name.zip" -Encoding ascii -NoNewline
