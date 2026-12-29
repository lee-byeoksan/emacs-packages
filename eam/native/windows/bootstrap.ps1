$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$stage=Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    $zip=Join-Path $stage 'host.zip'
    $file=[IO.File]::Create($zip)
    try { [Console]::OpenStandardInput().CopyTo($file) } finally { $file.Dispose() }
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne '@DIGEST@') { throw 'Incomplete EAM upload' }
    Expand-Archive -LiteralPath $zip -DestinationPath $stage -Force
    & (Join-Path $stage 'install.ps1')
} finally { Remove-Item -LiteralPath $stage -Recurse -Force }
