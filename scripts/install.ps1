#requires -Version 7.4
# Offline installer for a verified Windows CLI tar.gz and adjacent SHA256SUMS.txt.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Archive,
    [string]$Checksums,
    [string]$Prefix = (Join-Path $HOME '.local')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Confirm-ArchiveDigest([string]$Path, [string]$Manifest) {
    $name = [Regex]::Escape([IO.Path]::GetFileName($Path))
    $digests = @(foreach ($line in Get-Content -LiteralPath $Manifest) {
        if ($line -cmatch ("^([0-9a-fA-F]{64})\s+\*?" + $name + '$')) {
            $Matches[1]
        }
    })
    if ($digests.Count -ne 1 -or $digests[0] -ne (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash) {
        throw 'Missing, duplicate or incorrect archive checksum'
    }
}

function Expand-ProgramFiles([string]$Path, [string]$Stage) {
    $source = [IO.File]::OpenRead($Path)
    try {
        $gzip = [IO.Compression.GZipStream]::new($source, [IO.Compression.CompressionMode]::Decompress)
        $reader = [System.Formats.Tar.TarReader]::new($gzip)
        try {
            $root = ''
            while ($null -ne ($entry = $reader.GetNextEntry())) {
                $parts = $entry.Name.Split('/')
                if (!$root) { $root = $parts[0] }
                if (!$root -or $parts[0] -cne $root -or $parts -contains '..') {
                    throw 'Expected one package directory'
                }
                if ($entry.EntryType -eq 'Directory') { continue }
                if ($entry.EntryType -notin 'RegularFile', 'V7RegularFile') {
                    throw 'Expected regular files'
                }
                if ($parts.Length -ne 2 -or $parts[1] -cnotin 'prpl.exe', 'prpl-jq.exe', 'prpl-grep.exe', 'prpl-task.exe') {
                    continue
                }
                if ($entry.Length -eq 0) { throw 'Empty executable' }
                $file = Join-Path $Stage $parts[1]
                $entry.ExtractToFile($file, $false)
                if (!$IsWindows) { [IO.File]::SetUnixFileMode($file, [IO.UnixFileMode]493) }
            }
            if ($root -cnotmatch '^prpl-v(\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?)$') {
                throw 'Expected a versioned PRPL package'
            }
            return $Matches[1]
        } finally { $reader.Dispose() }
    } finally { $source.Dispose() }
}

function Install-ProgramFiles([string]$Bin, [string]$Stage, [string]$Expected) {
    $cli = Join-Path $Stage 'prpl.exe'
    if (![IO.File]::Exists($cli)) { throw 'Missing prpl.exe' }
    $version = & $cli --version
    if ($LASTEXITCODE -ne 0 -or "$version" -cne "prpl $Expected") {
        throw 'PRPL version probe failed'
    }
    foreach ($tool in 'prpl-jq', 'prpl-grep', 'prpl-task') {
        $path = Join-Path $Stage "$tool.exe"
        if (![IO.File]::Exists($path)) { throw "Missing $tool.exe" }
        $info = & $path -V
        $pattern = '^' + [Regex]::Escape("$tool $Expected") + '( \(.*\))?$'
        if ($LASTEXITCODE -ne 0 -or "$info" -cnotmatch $pattern) { throw "Wrong version for $tool" }
    }
    $installed = [Collections.Generic.List[string]]::new()
    try {
        foreach ($name in 'prpl-jq.exe', 'prpl-grep.exe', 'prpl-task.exe', 'prpl.exe') {
            $file = Join-Path $Stage $name
            if (![IO.File]::Exists($file)) { throw "Missing $name" }
            $dest = Join-Path $Bin $name
            if ([IO.File]::Exists($dest)) {
                if ([IO.FileInfo]::new($dest).LinkTarget) { throw "Linked destination $name" }
                [IO.File]::Replace($file, $dest, "$file.previous")
            } else {
                [IO.File]::Move($file, $dest)
            }
            $installed.Add($name)
        }
    } catch {
        foreach ($name in $installed) {
            $dest = Join-Path $Bin $name
            $old = Join-Path $Stage "$name.previous"
            if ([IO.File]::Exists($old)) {
                [IO.File]::Move($old, $dest, $true)
            } else {
                [IO.File]::Delete($dest)
            }
        }
        throw
    }
    Write-Output $version
}

$Archive = (Get-Item -LiteralPath $Archive).FullName
if (!$Checksums) { $Checksums = Join-Path (Split-Path $Archive) 'SHA256SUMS.txt' }
Confirm-ArchiveDigest $Archive $Checksums
$bin = [IO.Directory]::CreateDirectory((Join-Path $Prefix 'bin')).FullName
$stage = Join-Path $bin ('.prpl-stage.' + [Guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($stage)
try {
    $expected = Expand-ProgramFiles $Archive $stage
    Install-ProgramFiles $bin $stage $expected
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
