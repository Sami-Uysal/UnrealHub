param([switch]$SkipBuild, [switch]$Test)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[cultureinfo]::CurrentCulture = [cultureinfo]::InvariantCulture
Set-Location (Split-Path $PSScriptRoot)

$triple = 'x86_64-pc-windows-msvc'
$nsisVersion = '3.13'
$nsisHash = 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8'

$metadata = cargo metadata --format-version 1 --locked --filter-platform $triple | ConvertFrom-Json -Depth 64
$version = ($metadata.packages | Where-Object name -eq 'unreal-hub').version
$dist = Join-Path $PWD 'target/dist'
$tools = Join-Path $PWD 'target/tools'
$makensis = Join-Path $tools "nsis-$nsisVersion/makensis.exe"
$notices = Join-Path $dist 'THIRD-PARTY-LICENSES.txt'
$app = Join-Path $PWD 'target/release/unreal-hub.exe'

function Write-Notices {
    $packages = @{}
    $metadata.packages | ForEach-Object { $packages["$($_.name) $($_.version)"] = $_ }
    $used = cargo tree --locked -e normal --target $triple --prefix none --format '{p}' |
        ForEach-Object { if ($_ -match '^(\S+) v(\S+)') { "$($Matches[1]) $($Matches[2])" } } |
        Where-Object { $_ -notlike 'unreal-hub *' } | Sort-Object -Unique
    $texts = [ordered]@{}
    $lines = [Collections.Generic.List[string]]::new()
    $bare = [Collections.Generic.List[string]]::new()
    $mitFallback = (@'
MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
'@).Trim() -replace "`r`n", "`n"
    foreach ($name in $used) {
        $package = $packages[$name]
        $lines.Add("$name | $($package.license) | $($package.repository)")
        $folder = Split-Path $package.manifest_path
        $files = Get-ChildItem $folder -Recurse -Depth 3 -File |
            Where-Object { $_.Name -match '^(un)?(licen[cs]e|copying|notice|copyright)' -and $_.Extension -notin '.rs', '.py', '.json' }
        if (!$files) {
            if ($package.license -notmatch 'Apache-2\.0|BSL-1\.0|\bMIT\b') { throw "no license text for $name ($($package.license))" }
            $bare.Add($name)
            if ($package.license -notmatch 'Apache-2\.0|BSL-1\.0') {
                if (!$texts.Contains($mitFallback)) { $texts[$mitFallback] = [Collections.Generic.List[string]]::new() }
                if (!$texts[$mitFallback].Contains($name)) { $texts[$mitFallback].Add($name) }
            }
        }
        foreach ($file in $files) {
            $text = (Get-Content $file -Raw).Trim() -replace "`r`n", "`n"
            if (!$texts.Contains($text)) { $texts[$text] = [Collections.Generic.List[string]]::new() }
            if (!$texts[$text].Contains($name)) { $texts[$text].Add($name) }
        }
    }
    $texts[(Get-Content assets/Inter-LICENSE.txt -Raw).Trim() -replace "`r`n", "`n"] = @('Inter font')
    $texts[(Get-Content assets/Phosphor-LICENSE.txt -Raw).Trim() -replace "`r`n", "`n"] = @('Phosphor icons')
    $rule = '=' * 78
    $output = [Text.StringBuilder]::new("UnrealHub $version includes the following third-party software.`n`n")
    [void]$output.Append("Inter font | OFL-1.1 | https://github.com/rsms/inter`n")
    [void]$output.Append("Phosphor icons | MIT | https://github.com/phosphor-icons/core`n")
    [void]$output.Append(($lines -join "`n") + "`n")
    [void]$output.Append("`nThese packages ship without a license file and are used under their declared license (Apache-2.0, MIT, or BSL-1.0): $($bare -join ', ')`n")
    foreach ($entry in $texts.GetEnumerator()) {
        [void]$output.Append("`n$rule`n$($entry.Value -join ', ')`n$rule`n`n$($entry.Key)`n")
    }
    [IO.File]::WriteAllText($notices, $output.ToString())
}

function Get-Nsis {
    if (Test-Path $makensis) { return }
    New-Item -ItemType Directory -Force $tools | Out-Null
    $archive = Join-Path $tools "nsis-$nsisVersion.zip"
    $url = "https://downloads.sourceforge.net/project/nsis/NSIS%203/$nsisVersion/nsis-$nsisVersion.zip"
    Invoke-WebRequest $url -OutFile $archive -UserAgent 'curl/8' -MaximumRetryCount 4 -RetryIntervalSec 10
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $nsisHash) {
        Remove-Item $archive
        throw 'NSIS archive hash does not match'
    }
    Expand-Archive $archive $tools -Force
}

function Build-Installer([string]$out, [string[]]$extra) {
    & $makensis /V2 /WX /INPUTCHARSET UTF8 "/DVERSION=$version" "/DFILE_VERSION=$(($version -split '-')[0]).0" `
        "/DAPP=$app" "/DNOTICES_FILE=$notices" "/DOUT=$out" @extra packaging/installer.nsi
}

if (!$SkipBuild) { cargo build --release --locked }
if ([Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($app)).Contains('VCRUNTIME140.dll')) {
    throw 'the program needs VCRUNTIME140.dll, which is missing on a clean Windows; check .cargo/config.toml'
}
New-Item -ItemType Directory -Force $dist | Out-Null
Get-ChildItem $dist -File | Remove-Item
Write-Notices
Get-Nsis

if ($Test) {
    $out = Join-Path $PWD 'target/test-installer/UnrealHub-Setup-test.exe'
    New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
    Build-Installer $out '/DTEST'
    return
}

$setupName = "UnrealHub-Setup-$version.exe"
$portableName = "UnrealHub-Portable-$version.exe"
$setup = Join-Path $dist $setupName
Build-Installer $setup
Copy-Item $app (Join-Path $dist $portableName)

$sums = foreach ($name in $setupName, $portableName) {
    "$((Get-FileHash (Join-Path $dist $name) -Algorithm SHA256).Hash.ToLower())  $name"
}
[IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), ($sums -join "`n") + "`n")

$sha512 = [Convert]::ToBase64String([Security.Cryptography.SHA512]::HashData([IO.File]::ReadAllBytes($setup)))
$size = (Get-Item $setup).Length
$date = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ', [Globalization.CultureInfo]::InvariantCulture)
[IO.File]::WriteAllText((Join-Path $dist 'latest.yml'), @"
version: $version
files:
  - url: $setupName
    sha512: $sha512
    size: $size
path: $setupName
sha512: $sha512
releaseDate: '$date'

"@.Replace("`r`n", "`n"))

Get-ChildItem $dist | Select-Object Name, Length | Format-Table | Out-String | Write-Host
