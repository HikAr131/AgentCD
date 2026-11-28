param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
# FileDescription is Chinese; emit UTF-8 regardless of the console code page.
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$v = (Get-Item -LiteralPath $Path).VersionInfo
[ordered]@{
    FileDescription   = $v.FileDescription
    ProductName       = $v.ProductName
    LegalCopyright    = $v.LegalCopyright
    CompanyName       = $v.CompanyName
    FileVersion       = $v.FileVersion
    ProductVersion    = $v.ProductVersion
    FileVersionRaw    = "$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart).$($v.FilePrivatePart)"
    ProductVersionRaw = "$($v.ProductMajorPart).$($v.ProductMinorPart).$($v.ProductBuildPart).$($v.ProductPrivatePart)"
} | ConvertTo-Json -Compress
