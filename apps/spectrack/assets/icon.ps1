# Builds spectrack.ico and ..\spectrack.res from spectrack.svg, the one source of the
# logo. Run it after changing the SVG and commit the three. Needs ImageMagick 7
# (`magick`) and the Windows SDK's rc.exe.
#
# The logo is pixel art on a 16x16 grid: each size is a whole multiple of it, drawn
# with the point filter so edges stay sharp, as the Terminus font of the overlay.
# 24 px is left out: it is not a whole multiple, and Windows scales 32 down for it.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$sizes = 16, 32, 48, 64, 256
$pngs = foreach ($size in $sizes) {
    $png = Join-Path ([IO.Path]::GetTempPath()) "spectrack-$size.png"
    magick -background none -density (72 * $size / 16) spectrack.svg -filter point -resize "${size}x$size" $png
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $png
}
magick @pngs spectrack.ico
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Remove-Item $pngs

# The compiled resource the linker takes (see build.rs). rc.exe comes with the
# Windows SDK that the MSVC build tools install.
$rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" |
    Sort-Object FullName | Select-Object -Last 1
& $rc.FullName /nologo /fo ..\spectrack.res ..\spectrack.rc
if ($LASTEXITCODE) { exit $LASTEXITCODE }
