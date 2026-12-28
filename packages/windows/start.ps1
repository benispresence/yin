# Runs yin.exe and opens its pages in the browser. Yin.cmd starts this, with the
# options of `yin run`.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$options = @($args)
if (-not ($options -contains '--data') -and -not ($options -contains '--dev')) {
    # The next download has another folder, so what is yours goes to one that stays.
    $own = Join-Path $env:USERPROFILE 'Yin'
    $options = @('--data', $own) + $options
    Write-Host "Your keys and the chain are in $own. Keep a copy of the keys."
}
# Only the newer terminal is sure to show colors.
if ($env:WT_SESSION -and -not $env:NO_COLOR) { $env:CLICOLOR_FORCE = '1' }
$opened = $false
& (Join-Path $PSScriptRoot 'yin.exe') run @options | ForEach-Object {
    Write-Host $_
    if (-not $opened -and $_ -match 'http://\S+/ui/[0-9a-f]+') {
        $opened = $true
        if (-not $env:YIN_NO_BROWSER) { Start-Process $Matches[0] }
    }
}
exit $LASTEXITCODE
