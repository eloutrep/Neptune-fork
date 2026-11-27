#requires -Version 7.0
# Calls the Lab's agent API using native argument lists and redirected output.
param(
    [Parameter(Mandatory = $true)][string]$Tool,
    [string]$Lab = $env:LEONIDA_LAB_EXE,
    [string]$InputFile = '',
    [switch]$FromStdin
)
$ErrorActionPreference = 'Stop'
if ($InputFile -and $FromStdin) { throw 'Choose -InputFile or -FromStdin.' }
if (-not $Lab) {
    $documents = @([Environment]::GetFolderPath('MyDocuments'), (Join-Path $env:USERPROFILE 'Documents'))
    $Lab = $documents | ForEach-Object {
        Join-Path $_ 'Leonida-Test-Lab-portable\Leonida Test Lab\Leonida Test Lab.exe'
    } | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
}
if (-not $Lab) { throw 'Leonida executable not found; set -Lab or LEONIDA_LAB_EXE.' }
if (-not (Test-Path -LiteralPath $Lab -PathType Leaf)) { throw "Leonida executable not found: $Lab; set -Lab." }
$json = if ($InputFile) { Get-Content -LiteralPath $InputFile -Raw -Encoding utf8 } elseif ($FromStdin) { [Console]::In.ReadToEnd() } else { '{}' }
$parameters = ConvertFrom-Json -InputObject $json -AsHashtable -NoEnumerate
if ($parameters -isnot [System.Collections.IDictionary]) { throw 'Tool arguments must be a JSON object.' }
$start = [System.Diagnostics.ProcessStartInfo]::new()
$start.FileName = (Resolve-Path -LiteralPath $Lab).Path
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$start.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
$start.StandardErrorEncoding = [System.Text.UTF8Encoding]::new($false)
# No shell or hand-built quoting: Windows paths and JSON quotes stay intact.
$start.ArgumentList.Add('agent')
$start.ArgumentList.Add($Tool)
$start.ArgumentList.Add($json)
$process = [System.Diagnostics.Process]::new()
$process.StartInfo = $start
try {
    if (-not $process.Start()) { throw 'Leonida agent did not start.' }
    # A Windows GUI executable needs pipes; drain both concurrently.
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    [Console]::Out.Write($stdout.GetAwaiter().GetResult())
    [Console]::Error.Write($stderr.GetAwaiter().GetResult())
    $result = $process.ExitCode
} finally {
    $process.Dispose()
}
exit $result
