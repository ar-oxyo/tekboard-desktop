# Windows counterpart of tauri.sh: runs the Tauri CLI (or cargo) with the rustup toolchain,
# even when %USERPROFILE%\.cargo\bin is not in PATH.
#   .\scripts\tauri.ps1 dev                 (npm run app:dev)
#   .\scripts\tauri.ps1 build --bundles nsis
#   .\scripts\tauri.ps1 cargo test          (cargo, from src-tauri)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (Test-Path $cargoBin) { $env:PATH = "$cargoBin;$env:PATH" }
if ($args.Count -gt 0 -and $args[0] -eq 'cargo') {
  $rest = @($args | Select-Object -Skip 1)
  Set-Location src-tauri
  & cargo @rest
  exit $LASTEXITCODE
}
& npx tauri @args
exit $LASTEXITCODE
