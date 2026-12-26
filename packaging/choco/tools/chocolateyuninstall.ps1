$ErrorActionPreference = 'Stop'

# Everything this package installed is in the package folder, which Chocolatey removes (shim included).
# The settings folder (%APPDATA%\nexa-link: device identity, allow list, settings) is kept.
Write-Host 'nexa-link: the package folder is removed; %APPDATA%\nexa-link (identity, allow list, settings) is kept.'
