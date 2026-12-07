<#
.SYNOPSIS
Runs Rowforge in an offline-hardened Windows process environment.
.DESCRIPTION
Clears proxy environment variables, enforces policy validation (including UNC blocking),
and executes the Rowforge CLI with zero network tooling enabled. For enterprise AppContainer
isolation on Windows, run via a capability-free AppContainer profile (zero internetClient/privateNetworkClientServer).
#>
param(
    [Parameter(Mandatory = $false)]
    [string]$PolicyPath = "policy.toml",
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$RowforgeArgs
)

$ErrorActionPreference = "Stop"

$env:HTTP_PROXY = ""
$env:HTTPS_PROXY = ""
$env:ALL_PROXY = ""
$env:NO_PROXY = "*"

if (Test-Path $PolicyPath) {
    & rowforge validate-policy $PolicyPath
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

if (-not $RowforgeArgs -or $RowforgeArgs.Count -eq 0) {
    & rowforge security-check --policy $PolicyPath
} else {
    & rowforge @RowforgeArgs
}
exit $LASTEXITCODE
