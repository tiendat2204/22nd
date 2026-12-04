# 22nd shell integration for PowerShell 5.1 and 7. Passed with -EncodedCommand, after the
# user's profile has run. It only wraps whatever prompt function exists by now, so prompts
# redefined by oh-my-posh or starship keep working. It writes no files and is safe under
# strict mode: every global is read through Get-Variable, and any error in the wrapper falls
# back to the saved prompt without OSC marks.
if (-not (Get-Variable -Scope Global -Name __22nd_integrated -ErrorAction Ignore)) {
    $global:__22nd_integrated = $true
    # ConPTY is UTF-16 inside: native programs' output must reach it as UTF-8, not the OEM
    # code page. Guarded: a constrained host may refuse it.
    try { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) } catch {}
    $global:__22nd_prompt = $function:prompt
    $global:__22nd_first = $true
    $global:__22nd_last_id = 0

    # Percent-encodes UTF-8 bytes except A-Za-z0-9 . _ ~ / : -
    # Vectors (OSC 7 URL for a ProviderPath, COMPUTERNAME=PC):
    #   C:\Users\a b        file://PC/C:/Users/a%20b
    #   C:\Việt              file://PC/C:/Vi%E1%BB%87t
    # UNC ProviderPath (OSC 9;9 instead of OSC 7, quoted, backslashes kept):
    #   \\srv\share\d       ESC]9;9;"\\srv\share\d"BEL
    function global:__22nd_uri($s) {
        $enc = New-Object System.Text.StringBuilder
        foreach ($b in [System.Text.Encoding]::UTF8.GetBytes($s)) {
            $c = [char]$b
            if ($c -match '[A-Za-z0-9._~/:-]') { [void]$enc.Append($c) }
            else { [void]$enc.Append(('%{0:X2}' -f $b)) }
        }
        $enc.ToString()
    }

    function global:prompt {
        $ok = $?
        $called = $false
        $lec = Get-Variable -Scope Global -Name LASTEXITCODE -ValueOnly -ErrorAction Ignore
        try {
            $esc = [char]27
            $bel = [char]7
            $out = New-Object System.Text.StringBuilder
            $h = @(Get-History -Count 1)
            $id = 0
            if ($h.Count -gt 0) { $id = $h[0].Id }

            # D only when a command ran since the previous prompt (not first prompt, not a
            # Ctrl+L re-prompt).
            if ($global:__22nd_first) {
                $global:__22nd_first = $false
            } elseif ($id -ne $global:__22nd_last_id) {
                $exit = 0
                if (-not $ok) {
                    $exit = 1
                    if (($lec -is [int]) -and ($lec -ne 0)) { $exit = $lec }
                }
                [void]$out.Append("$esc]133;D;$exit$bel")
            }
            $global:__22nd_last_id = $id

            try {
                $loc = $executionContext.SessionState.Path.CurrentLocation
                if ($loc.Provider.Name -eq 'FileSystem') {
                    $raw = $loc.ProviderPath
                    if ($raw.StartsWith('\\')) {
                        # UNC: OSC 7 with a remote host is ignored by the scanner, so use the
                        # Windows Terminal form, which carries the full path.
                        [void]$out.Append("$esc]9;9;`"$raw`"$bel")
                    } else {
                        $p = $raw.Replace('\', '/').TrimStart('/')
                        $host22 = __22nd_uri ([string]$env:COMPUTERNAME)
                        $encp = __22nd_uri $p
                        [void]$out.Append("$esc]7;file://$host22/$encp$bel")
                    }
                }
            } catch {}

            [void]$out.Append("$esc]133;A$bel")

            $text = $null
            if ($global:__22nd_prompt) {
                # Give the saved prompt the failure state it would have seen unwrapped.
                $global:LASTEXITCODE = $lec
                if (-not $ok) { Write-Error 'x' -ErrorAction Ignore }
                $called = $true
                try { $text = (& $global:__22nd_prompt) -join '' } catch {}
                $global:LASTEXITCODE = $lec
            }
            if ($null -eq $text) {
                $text = 'PS ' + $executionContext.SessionState.Path.CurrentLocation + [char]62 + ' '
            }
            [void]$out.Append($text)
            [void]$out.Append("$esc]133;B$bel")
            $out.ToString()
        } catch {
            $fb = $null
            try { if ($global:__22nd_prompt -and -not $called) { $fb = (& $global:__22nd_prompt) -join '' } } catch {}
            if ($null -eq $fb) { $fb = 'PS ' + $PWD.Path + [char]62 + ' ' }
            $fb
        }
    }
}
