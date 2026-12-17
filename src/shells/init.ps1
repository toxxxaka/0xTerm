if (-not (Test-Path Function:\PSConsoleHostReadLine)) { Import-Module PSReadLine -ErrorAction SilentlyContinue }
if (Test-Path Function:\PSConsoleHostReadLine) {
    $global:__xtRead = $function:PSConsoleHostReadLine
    $global:__xtPrompt = $function:prompt
    function global:PSConsoleHostReadLine {
        $line = & $global:__xtRead
        if ($line) {
            $encoded = [Uri]::EscapeDataString($line)
            [Console]::Write("$([char]27)]133;C;$([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() / 1000);cmdline_url=$encoded$([char]7)")
        }
        return $line
    }
    function global:prompt {
        $ok = $?
        $code = if ($ok) {0} elseif ($global:LASTEXITCODE) {$global:LASTEXITCODE} else {1}
        [Console]::Write("$([char]27)]133;D;$code;$([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() / 1000)$([char]7)$([char]27)]133;A$([char]7)")
        return "$(& $global:__xtPrompt)$([char]27)]133;B$([char]7)"
    }
}
