Set-StrictMode -Version Latest

function ConvertFrom-AntiDefenderHostsText {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$Text)

    $mapping = [System.Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
    $idn = [Globalization.IdnMapping]::new()
    foreach ($rawLine in ($Text -split '\r\n|\n|\r')) {
        $line = ($rawLine -split '#', 2)[0].Trim()
        if ($line.Length -eq 0) { continue }
        $tokens = @($line -split '\s+' | Where-Object { $_ })
        if ($tokens.Count -lt 2) { throw "Hosts 来源包含无效条目：$rawLine" }
        $ip = $null
        if ($tokens[0].Contains('%') -or -not [Net.IPAddress]::TryParse($tokens[0], [ref]$ip)) { throw "Hosts 来源包含无效 IP：$($tokens[0])" }
        foreach ($name in $tokens[1..($tokens.Count - 1)]) {
            try {
                $hostname = $idn.GetAscii(([string]$name).TrimEnd('.')).ToLowerInvariant()
                if ($hostname -notmatch '^(?=.{1,253}$)[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)*$') {
                    throw '无效域名格式'
                }
            }
            catch { throw "Hosts 来源包含无效域名：$name" }
            if ($mapping.ContainsKey($hostname)) {
                if ($mapping[$hostname] -ne $ip.ToString()) { throw "Hosts 来源中域名 $hostname 对应多个 IP。" }
                continue
            }
            $mapping.Add($hostname, $ip.ToString())
            if ($mapping.Count -gt 5000) { throw 'Hosts 来源超过 5000 个域名条目。' }
        }
    }
    if ($mapping.Count -eq 0) { throw 'Hosts 来源中没有有效映射。' }
    return @($mapping.GetEnumerator() | Sort-Object -Property Key | ForEach-Object {
        [pscustomobject]@{ Hostname = $_.Key; Address = $_.Value }
    })
}

function Get-AntiDefenderHostsSource {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$ToolRoot, [Parameter(Mandatory)][string]$Url)

    $uri = $null
    if (-not [Uri]::TryCreate($Url, [UriKind]::Absolute, [ref]$uri) -or
        $uri.Scheme -ne 'https' -or $uri.UserInfo.Length -gt 0 -or $uri.AbsoluteUri.Length -gt 2048) {
        throw 'Hosts 来源必须是无内嵌凭据的 HTTPS URL，且长度不超过 2048 字符。'
    }
    $handler = [Net.Http.HttpClientHandler]::new()
    $handler.AllowAutoRedirect = $false
    $client = [Net.Http.HttpClient]::new($handler)
    $client.Timeout = [TimeSpan]::FromSeconds(30)
    $client.DefaultRequestHeaders.UserAgent.ParseAdd('AntiDefender/1.0')
    try {
        for ($redirect = 0; $redirect -le 3; $redirect++) {
            $response = $client.GetAsync($uri, [Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
            try {
                if ([int]$response.StatusCode -in @(301, 302, 303, 307, 308)) {
                    if ($redirect -eq 3 -or -not $response.Headers.Location) { throw 'Hosts 来源重定向次数过多。' }
                    $uri = [Uri]::new($uri, $response.Headers.Location)
                    if ($uri.Scheme -ne 'https' -or $uri.UserInfo.Length -gt 0 -or $uri.AbsoluteUri.Length -gt 2048) { throw 'Hosts 来源重定向地址不符合 HTTPS 安全要求。' }
                    continue
                }
                $response.EnsureSuccessStatusCode() | Out-Null
                if ($response.Content.Headers.ContentLength -gt 1048576) { throw 'Hosts 来源超过 1 MiB。' }
                $inputStream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
                $buffer = [byte[]]::new(8192)
                $outputStream = [IO.MemoryStream]::new()
                try {
                    while (($count = $inputStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                        if ($outputStream.Length + $count -gt 1048576) { throw 'Hosts 来源超过 1 MiB。' }
                        $outputStream.Write($buffer, 0, $count)
                    }
                    $bytes = $outputStream.ToArray()
                }
                finally { $inputStream.Dispose(); $outputStream.Dispose() }
                $utf8 = [Text.UTF8Encoding]::new($false, $true)
                $text = $utf8.GetString($bytes).TrimStart([char]0xFEFF)
                if ($text -match '[\x00-\x08\x0B\x0C\x0E-\x1F]') { throw 'Hosts 来源包含控制字符。' }
                $entries = @(ConvertFrom-AntiDefenderHostsText -Text $text)
                $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
                return [pscustomobject]@{ Entries = $entries; SourceHash = $hash; EntryCount = $entries.Count }
            }
            finally { $response.Dispose() }
        }
    }
    finally { $client.Dispose(); $handler.Dispose() }
}

function Get-AntiDefenderSystemHostsPath {
    if (-not [Environment]::Is64BitProcess) { throw '更新 Hosts 需要 64 位 PowerShell 7。' }
    $path = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::System)) 'drivers\etc\hosts'
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "系统 Hosts 文件不存在：$path" }
    if (([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw '系统 Hosts 文件是重解析点，已拒绝写入。'
    }
    return $path
}

function Read-AntiDefenderHostsDocument {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$Path)

    $bytes = [IO.File]::ReadAllBytes($Path)
    [Text.Encoding]::RegisterProvider([Text.CodePagesEncodingProvider]::Instance)
    $encoding = $null
    $offset = 0
    if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
        $encoding = [Text.UTF8Encoding]::new($false, $true); $offset = 3
    }
    elseif ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE) {
        $encoding = [Text.UnicodeEncoding]::new($false, $false, $true); $offset = 2
    }
    elseif ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFE -and $bytes[1] -eq 0xFF) {
        $encoding = [Text.UnicodeEncoding]::new($true, $false, $true); $offset = 2
    }
    else {
        $encoding = [Text.UTF8Encoding]::new($false, $true)
        try { $null = $encoding.GetString($bytes) }
        catch { $encoding = [Text.Encoding]::GetEncoding(54936, [Text.EncoderFallback]::ExceptionFallback, [Text.DecoderFallback]::ExceptionFallback) }
    }
    $content = $encoding.GetString($bytes, $offset, $bytes.Length - $offset)
    $preamble = if ($offset -gt 0) { [byte[]]$bytes[0..($offset - 1)] } else { [byte[]]::new(0) }
    $roundTrip = [byte[]]($preamble + $encoding.GetBytes($content))
    if ([Convert]::ToBase64String($bytes) -cne [Convert]::ToBase64String($roundTrip)) {
        throw '系统 Hosts 编码无法无损读取，已停止更新。'
    }
    return [pscustomobject]@{
        Bytes = $bytes
        Text = $content
        Encoding = $encoding
        Preamble = $preamble
        Hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    }
}

function Remove-AntiDefenderManagedHostsBlocks {
    [CmdletBinding()]
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Text)

    $output = [Text.StringBuilder]::new()
    $state = ''
    foreach ($match in [regex]::Matches($Text, '[^\r\n]*(?:\r\n|\n|\r|$)')) {
        $fullLine = $match.Value
        if ($fullLine.Length -eq 0) { continue }
        $trimmed = ($fullLine -replace '[\r\n]+$', '').Trim()
        $begin = if ($trimmed -eq '# AntiDefender Hosts begin') { 'AntiDefender' } elseif ($trimmed -eq '# fetch-github-hosts begin') { 'Licoy' } else { '' }
        $end = if ($trimmed -eq '# AntiDefender Hosts end') { 'AntiDefender' } elseif ($trimmed -match '^# fetch-github-hosts end(?:\s|$)') { 'Licoy' } else { '' }
        if ($begin) {
            if ($state) { throw 'Hosts 管理标记存在嵌套，已停止更新。' }
            $state = $begin
            continue
        }
        if ($end) {
            if ($state -ne $end) { throw 'Hosts 管理标记起止不配对，已停止更新。' }
            $state = ''
            continue
        }
        if (-not $state) { $null = $output.Append($fullLine) }
    }
    if ($state) { throw 'Hosts 管理标记缺少结束行，已停止更新。' }
    return $output.ToString()
}

function Get-AntiDefenderHostsPlan {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$HostsPath, [Parameter(Mandatory)][object[]]$Entries)

    $document = Read-AntiDefenderHostsDocument -Path $HostsPath
    $unmanagedText = Remove-AntiDefenderManagedHostsBlocks -Text $document.Text
    $replaced = [System.Collections.Generic.List[string]]::new()
    $managed = $false
    foreach ($oldLine in ($document.Text -split '\r\n|\n|\r')) {
        $oldTrimmed = $oldLine.Trim()
        if ($oldTrimmed -in @('# AntiDefender Hosts begin', '# fetch-github-hosts begin')) { $managed = $true; continue }
        if ($oldTrimmed -eq '# AntiDefender Hosts end' -or $oldTrimmed -match '^# fetch-github-hosts end(?:\s|$)') { $managed = $false; continue }
        if ($managed -and $oldTrimmed -and -not $oldTrimmed.StartsWith('#')) { $replaced.Add($oldTrimmed) }
    }
    $existing = [System.Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($rawLine in ($unmanagedText -split '\r\n|\n|\r')) {
        $line = ($rawLine -split '#', 2)[0].Trim()
        $tokens = @($line -split '\s+' | Where-Object { $_ })
        if ($tokens.Count -lt 2) { continue }
        $ip = $null
        if (-not [Net.IPAddress]::TryParse($tokens[0], [ref]$ip)) { continue }
        foreach ($name in $tokens[1..($tokens.Count - 1)]) {
            if (-not $existing.ContainsKey($name)) { $existing.Add($name, $ip.ToString()) }
        }
    }
    $applied = [System.Collections.Generic.List[object]]::new()
    $conflicts = [System.Collections.Generic.List[object]]::new()
    foreach ($entry in $Entries) {
        $hostname = [string]$entry.Hostname
        $address = [string]$entry.Address
        if ($existing.ContainsKey($hostname)) {
            $conflicts.Add([pscustomobject]@{ Hostname = $hostname; ExistingAddress = $existing[$hostname]; ProposedAddress = $address })
        }
        else { $applied.Add([pscustomobject]@{ Hostname = $hostname; Address = $address }) }
    }
    $newline = if ($unmanagedText.Contains("`r`n")) { "`r`n" } elseif ($unmanagedText.Contains("`n")) { "`n" } else { "`r`n" }
    $result = [Text.StringBuilder]::new($unmanagedText)
    if ($applied.Count -gt 0) {
        if ($result.Length -gt 0 -and -not $unmanagedText.EndsWith("`n") -and -not $unmanagedText.EndsWith("`r")) { $null = $result.Append($newline) }
        $null = $result.Append('# AntiDefender Hosts begin').Append($newline)
        foreach ($entry in $applied) { $null = $result.Append($entry.Address).Append(' ').Append($entry.Hostname).Append($newline) }
        $null = $result.Append('# AntiDefender Hosts end').Append($newline)
    }
    $body = $document.Encoding.GetBytes($result.ToString())
    $resultBytes = [byte[]]($document.Preamble + $body)
    return [pscustomobject]@{
        HostsPath = $HostsPath
        OriginalHash = $document.Hash
        ResultHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($resultBytes))
        ResultBytes = $resultBytes
        Applied = @($applied)
        Conflicts = @($conflicts)
        Replaced = @($replaced)
    }
}

Export-ModuleMember -Function ConvertFrom-AntiDefenderHostsText, Get-AntiDefenderHostsSource, Get-AntiDefenderSystemHostsPath, Read-AntiDefenderHostsDocument, Remove-AntiDefenderManagedHostsBlocks, Get-AntiDefenderHostsPlan
