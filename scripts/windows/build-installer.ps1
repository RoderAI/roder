param([Parameter(Mandatory)][string]$Archive)
$ErrorActionPreference = 'Stop'
$archiveFile = Get-Item -LiteralPath $Archive
$compiler = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (!$compiler) { throw 'Install Inno Setup 6 (winget install JRSoftware.InnoSetup)' }

# Package the repo artwork as a PNG-compressed Windows icon.
function Write-FlashIcon([string]$Path) {
    Add-Type -AssemblyName PresentationCore
    $image = [Windows.Media.Imaging.BitmapImage]::new()
    $image.BeginInit()
    $image.UriSource = [uri](Resolve-Path "$PSScriptRoot\..\..\docs\images\roder-flash-icon.png").Path
    $image.DecodePixelWidth = 256
    $image.EndInit()
    $png = [Windows.Media.Imaging.PngBitmapEncoder]::new()
    $png.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($image))
    $buffer = [IO.MemoryStream]::new()
    $png.Save($buffer)
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($Path))
    try {
        $writer.Write([byte[]](0,0,1,0,1,0, 0,0,0,0,1,0,32,0))
        $writer.Write([int]$buffer.Length)
        $writer.Write([int]22)
        $writer.Write($buffer.ToArray())
    } finally {
        $writer.Dispose()
        $buffer.Dispose()
    }
}

$stage = [IO.Directory]::CreateTempSubdirectory('flash-setup-')
try {
    Expand-Archive -LiteralPath $archiveFile.FullName -DestinationPath $stage.FullName
    $payload = Join-Path $stage.FullName 'Roder-Flash'
    $version = & "$payload\bin\roder-flash.exe" --version | Out-String
    if ($LASTEXITCODE -or $version.Trim() -notmatch '^roder-flash (\d+\.\d+\.\d+)$') {
        throw "Cannot determine Flash version from $Archive"
    }
    $flashVersion = $Matches[1]
    Write-FlashIcon "$payload\Flash.ico"
    & $compiler /Q "/DFlashVersion=$flashVersion" "/DPayload=$payload" "/O$($archiveFile.DirectoryName)" "$PSScriptRoot\flash.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup compilation failed' }
    $setup = Join-Path $archiveFile.DirectoryName 'Roder-Flash-Setup-x64.exe'
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  Roder-Flash-Setup-x64.exe" | Set-Content -LiteralPath "$setup.sha256" -Encoding ascii
} finally {
    $stage.Delete($true)
}
