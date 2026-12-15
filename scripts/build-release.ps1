$ErrorActionPreference = 'Stop'

$missing = @('GOOGLE_CLIENT_ID', 'GOOGLE_CLIENT_SECRET') | Where-Object {
    [string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($_))
}
if ($missing) {
    throw "Set the release build environment variables: $($missing -join ', ')."
}

$target = 'x86_64-pc-windows-msvc'
$originalPath = $env:Path
Push-Location -LiteralPath (Join-Path $PSScriptRoot '..')
try {
    if (-not (Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue)) {
        $cargoHome = $env:CARGO_HOME
        if ([string]::IsNullOrWhiteSpace($cargoHome)) {
            $cargoHome = Join-Path $env:USERPROFILE '.cargo'
        }
        $cargoBin = Join-Path $cargoHome 'bin'
        $cargoExecutable = Join-Path $cargoBin 'cargo.exe'
        if (-not (Test-Path -LiteralPath $cargoExecutable -PathType Leaf)) {
            throw 'Cargo was not found. Install Rust with rustup or add the directory containing cargo.exe to PATH.'
        }
        $cargoBin = (Get-Item -LiteralPath $cargoExecutable).DirectoryName
        $env:Path = "$cargoBin;$originalPath"
    }

    npx.cmd --no-install tsc --noEmit
    if ($LASTEXITCODE -ne 0) { throw "TypeScript check failed (exit $LASTEXITCODE)." }

    npm.cmd test
    if ($LASTEXITCODE -ne 0) { throw "Frontend tests failed (exit $LASTEXITCODE)." }

    Push-Location -LiteralPath 'src-tauri'
    try {
        cargo.exe test
        if ($LASTEXITCODE -ne 0) { throw "Rust tests failed (exit $LASTEXITCODE)." }

        $metadataJson = cargo.exe metadata --no-deps --format-version 1
        if ($LASTEXITCODE -ne 0) { throw "Cargo metadata failed (exit $LASTEXITCODE)." }
        $targetDirectory = ($metadataJson | ConvertFrom-Json).target_directory
        $config = Get-Content -LiteralPath 'tauri.conf.json' -Raw | ConvertFrom-Json
    }
    finally {
        Pop-Location
    }

    npm.cmd run tauri build -- --target $target
    if ($LASTEXITCODE -ne 0) { throw "Tauri build failed (exit $LASTEXITCODE)." }

    $installerName = '{0}_{1}_x64-setup.exe' -f $config.productName, $config.version
    $installerPath = Join-Path $targetDirectory "$target/release/bundle/nsis/$installerName"
    $installer = Get-Item -LiteralPath $installerPath
    Write-Host "NSIS installer: $($installer.FullName)"
    Write-Host "File size: $($installer.Length) bytes"
}
finally {
    $env:Path = $originalPath
    Pop-Location
}
