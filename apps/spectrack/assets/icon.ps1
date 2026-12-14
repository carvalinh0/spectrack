# Builds spectrack.ico and ..\spectrack.res from spectrack.png, the one source of the
# logo. Run it after changing the PNG and commit the three. Needs ImageMagick 7
# (`magick`) and the Windows SDK's rc.exe.
#
# The small sizes (tray, title bar, file lists) crop the dark margin around the
# speedometer: with it, the bird is a blur of a few pixels at 16 px.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$small = 16, 24, 32
$large = 48, 64, 256
$pngs = foreach ($size in $small + $large) {
    $png = Join-Path ([IO.Path]::GetTempPath()) "spectrack-$size.png"
    if ($small -contains $size) {
        magick spectrack.png -crop 340x340+86+86 +repage -resize "${size}x$size" PNG32:$png
    } else {
        magick spectrack.png -resize "${size}x$size" PNG32:$png
    }
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $png
}

# The icon file packs the PNGs as they are, which Windows reads since Vista.
# ImageMagick would store each size as an uncompressed bitmap: 300 KB more in
# the executable for the 256 px one alone.
$images = $pngs | ForEach-Object { , [IO.File]::ReadAllBytes($_) }
$ico = [IO.BinaryWriter]::new([IO.File]::Create("$PSScriptRoot\spectrack.ico"))
$ico.Write([uint16]0); $ico.Write([uint16]1); $ico.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
for ($i = 0; $i -lt $images.Count; $i++) {
    $size = ($small + $large)[$i]
    $ico.Write([byte]($size % 256)); $ico.Write([byte]($size % 256)) # 0 means 256
    $ico.Write([byte]0); $ico.Write([byte]0)                          # no palette
    $ico.Write([uint16]1); $ico.Write([uint16]32)                     # planes, bits
    $ico.Write([uint32]$images[$i].Length); $ico.Write([uint32]$offset)
    $offset += $images[$i].Length
}
$images | ForEach-Object { $ico.Write($_) }
$ico.Dispose()
Remove-Item $pngs

# The compiled resource the linker takes (see build.rs). rc.exe comes with the
# Windows SDK that the MSVC build tools install.
$rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" |
    Sort-Object FullName | Select-Object -Last 1
& $rc.FullName /nologo /fo ..\spectrack.res ..\spectrack.rc
if ($LASTEXITCODE) { exit $LASTEXITCODE }
