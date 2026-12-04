param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Destination)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/payload.ps1"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$sourcePath = (Resolve-Path -LiteralPath $Source).Path
$destinationPath = [IO.Path]::GetFullPath($Destination)
$temporary = Join-Path ([IO.Path]::GetDirectoryName($destinationPath)) ('.snip2pin-' + [guid]::NewGuid().ToString() + '.tmp')
try {
    [IO.Compression.ZipFile]::CreateFromDirectory($sourcePath, $temporary)
    $archive = [IO.Compression.ZipFile]::OpenRead($temporary)
    try {
        foreach ($name in $payloadFiles) {
            $entry = $archive.GetEntry($name)
            if ($null -eq $entry -or $entry.Length -eq 0) { throw "Package is missing a nonempty $name" }
        }
    } finally { $archive.Dispose() }
    [IO.File]::Move($temporary, $destinationPath)
} finally {
    [IO.File]::Delete($temporary)
}
