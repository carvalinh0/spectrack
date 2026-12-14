# Builds the Windows installer: the asset a release attaches, and the artifact a
# release PR offers to try before it is approved. The installer is configured in
# [package.metadata.packager] of apps/spectrack/Cargo.toml.
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'

cargo build --release --locked -p spectrack
if ($LASTEXITCODE) { exit $LASTEXITCODE }

# Third-party files are not in the repository (their licenses differ from ours);
# each is pinned to one release and checked by sha256 before it is packaged.
$thirdParty = Join-Path $PWD 'target/third-party'
New-Item -ItemType Directory -Force "$thirdParty/licenses" | Out-Null

function Get-Pinned([string]$Url, [string]$Sha256, [string]$Path) {
    if (-not (Test-Path $Path) -or (Get-FileHash $Path).Hash -ne $Sha256) {
        Invoke-WebRequest $Url -OutFile $Path
    }
    $actual = (Get-FileHash $Path).Hash
    if ($actual -ne $Sha256) { throw "$Url has sha256 $actual, expected $Sha256" }
}

Get-Pinned 'https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe' `
    '809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A' "$thirdParty/PresentMon.exe"
Get-Pinned 'https://raw.githubusercontent.com/GameTechDev/PresentMon/v2.6.1/LICENSE.txt' `
    '4C949341B1893C8C6AD82F7FB4EEDF622CD1FD9C22A9AF8F19B2DAC19D1947B6' "$thirdParty/licenses/PresentMon-LICENSE.txt"
Get-Pinned 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe' `
    '1F519A22E47187F70A1379A48CA604981C4FCF694F4E65B734AAA74A9FBA3032' "$thirdParty/PawnIO_setup.exe"
Get-Pinned 'https://raw.githubusercontent.com/namazso/PawnIO/2.2.0/COPYING' `
    '8177F97513213526DF2CF6184D8FF986C675AFB514D4E68A404010521B880643' "$thirdParty/licenses/PawnIO-COPYING"
Get-Pinned 'https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip' `
    '09698897CE19B92F1043A2E322CFCF0B1FE823E0B576971B178A65244FB0AF9D' "$thirdParty/PawnIO.Modules.zip"
$modules = Join-Path $thirdParty 'PawnIO.Modules'
Expand-Archive "$thirdParty/PawnIO.Modules.zip" $modules -Force
# The modules the app loads (crates/platform: pawnio.rs, smu.rs).
foreach ($module in 'AMDFamily17', 'RyzenSMU', 'LpcIO', 'SmbusPIIX4', 'IntelMSR') {
    Copy-Item "$modules/$module.bin" $thirdParty
}
Copy-Item "$modules/COPYING" "$thirdParty/licenses/PawnIO.Modules-COPYING"

# No prebuilt cargo-packager exists for Windows; the release jobs cache ~/.cargo/bin.
# The output is made a string first: with cargo-packager missing it is an
# empty collection, and -notmatch on one is empty too, that is, false, so
# the install was skipped (release of v2026.1.0, run 49412129558).
$packager = '0.11.8'
if ("$(cargo packager --version 2>$null)" -notmatch [regex]::Escape($packager)) {
    cargo install cargo-packager --version $packager --locked
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
# Read by the PawnIO section of the installer script (see Cargo.toml).
$env:SPECTRACK_THIRD_PARTY = $thirdParty
Remove-Item target/package/*-setup.exe -ErrorAction SilentlyContinue
cargo packager --release -p spectrack
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$name = "spectrack-v$Version-x86_64-setup.exe"
Move-Item (Get-ChildItem target/package/*-setup.exe | Select-Object -First 1) $name -Force
$hash = (Get-FileHash $name -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$name.sha256" -Value "$hash  $name" -Encoding ascii -NoNewline
