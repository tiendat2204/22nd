# 22nd shell integration for PowerShell 5.1 and 7. Passed with -EncodedCommand, after the
# user's profile has run. It only wraps whatever prompt function exists by now, so prompts
# redefined by oh-my-posh or starship keep working. It writes no files.
if (-not $global:__22nd_integrated) {
    $global:__22nd_integrated = $true
    $global:__22nd_prompt = $function:prompt
    $global:__22nd_first = $true

    function global:prompt {
        $ok = $?
        $code = $global:LASTEXITCODE
        $esc = [char]27
        $bel = [char]7
        $out = New-Object System.Text.StringBuilder

        if ($global:__22nd_first) {
            $global:__22nd_first = $false
        } else {
            $exit = 0
            if (-not $ok) {
                $exit = 1
                if (($code -is [int]) -and ($code -ne 0)) { $exit = $code }
            }
            [void]$out.Append("$esc]133;D;$exit$bel")
        }

        try {
            $loc = $executionContext.SessionState.Path.CurrentLocation
            if ($loc.Provider.Name -eq 'FileSystem') {
                $enc = New-Object System.Text.StringBuilder
                foreach ($b in [System.Text.Encoding]::UTF8.GetBytes($loc.ProviderPath.Replace('\', '/'))) {
                    $c = [char]$b
                    if (($c -match '[A-Za-z0-9._~/:-]')) { [void]$enc.Append($c) }
                    else { [void]$enc.Append(('%{0:X2}' -f $b)) }
                }
                [void]$out.Append("$esc]7;file://$($env:COMPUTERNAME)/$($enc.ToString().TrimStart('/'))$bel")
            }
        } catch {}

        [void]$out.Append("$esc]133;A$bel")

        $text = $null
        if ($global:__22nd_prompt) {
            try { $text = (& $global:__22nd_prompt) -join '' } catch {}
        }
        if ($null -eq $text) {
            $text = 'PS ' + $executionContext.SessionState.Path.CurrentLocation + [char]62 + ' '
        }
        [void]$out.Append($text)
        [void]$out.Append("$esc]133;B$bel")

        $global:LASTEXITCODE = $code
        $out.ToString()
    }
}
