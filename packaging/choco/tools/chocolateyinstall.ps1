$ErrorActionPreference = 'Stop'

# Unpack the release zip into the package folder; Chocolatey makes a shim for nexa-link.exe.
# There is no 32-bit build: the same x64 zip is given for both slots (choco wants both).
$toolsDir = Split-Path -Parent $MyInvocation.MyCommand.Definition

Install-ChocolateyZipPackage `
  -PackageName 'nexa-link' `
  -Url         'https://github.com/SosomLab/nexa-link/releases/download/v@VERSION@/nexa-link-@VERSION@-windows-x64.zip' `
  -Checksum    '@SHA_WIN_X64@' -ChecksumType 'sha256' `
  -Url64bit    'https://github.com/SosomLab/nexa-link/releases/download/v@VERSION@/nexa-link-@VERSION@-windows-x64.zip' `
  -Checksum64  '@SHA_WIN_X64@' -ChecksumType64 'sha256' `
  -UnzipLocation $toolsDir

Write-Host 'nexa-link is installed as a command-line program. No service was registered.'
Write-Host '  nexa-link id                    # this device''s ID'
Write-Host '  nexa-link connect <ID> rdp      # connect to a PC that allowed this device'
