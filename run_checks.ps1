# Compatibility launcher only. Python owns child processes and records exit codes.
param(
    [switch]$Full,
    [switch]$PythonReference,
    [switch]$Clippy,
    [switch]$FormatCheck,
    [ValidateRange(10,3600)][int]$BuildTimeoutSeconds = 300,
    [ValidateRange(10,3600)][int]$TestTimeoutSeconds = 120
)
$ErrorActionPreference = 'Stop'
$py = Get-Command python -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
$prefix = @()
if (-not $py) {
    $py = Get-Command py -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    $prefix = @('-3')
}
if (-not $py) { throw 'Python 3 not found. Run python --version or install Python 3.' }
$runner = Join-Path $PSScriptRoot 'run_native_checks.py'
$flags = @('--build-timeout-seconds', [string]$BuildTimeoutSeconds, '--test-timeout-seconds', [string]$TestTimeoutSeconds)
if ($Full) { $flags += '--full' }
if ($PythonReference) { $flags += '--python-reference' }
if ($Clippy) { $flags += '--clippy' }
if ($FormatCheck) { $flags += '--format-check' }
& $py.Source @prefix $runner @flags
exit $LASTEXITCODE
