# Windows x64 社区前端。只构建和运行本地测试，不注册输入法。
# 许可证：GPL-3.0-or-later
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Model,
    [string]$BuildDir = (Join-Path $PSScriptRoot '../../target/windows-tsf'),
    [string]$Generator
)
$ErrorActionPreference = 'Stop'
$omp = (Resolve-Path -LiteralPath $Model).Path
if (!(Test-Path -LiteralPath $omp -PathType Leaf) -or [IO.Path]::GetExtension($omp) -ne '.omp') {
    throw '请用 -Model 指定可信的 OMP v2.0 模型文件。'
}
$build = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BuildDir))
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE) { throw '读取 Cargo 工作区失败。' }
    $target = ($metadata | ConvertFrom-Json).target_directory
    # 显式指定目标，静态运行库只作用于目标程序，不影响宿主过程宏。
    $triple = 'x86_64-pc-windows-msvc'
    $previous = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $flags = if ($previous) { $previous } else { ($env:RUSTFLAGS -split '\s+' | Where-Object { $_ }) -join [char]31 }
        $env:CARGO_ENCODED_RUSTFLAGS = (@($flags, '-Ctarget-feature=+crt-static') | Where-Object { $_ }) -join [char]31
        cargo build --locked --release --target $triple -p otoha-inference --example otoha-tsf-engine
        if ($LASTEXITCODE) { throw '离线引擎编译失败。' }
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $previous
    }

    $options = @('-S', $PSScriptRoot, '-B', $build, '-A', 'x64', '-DBUILD_TESTING=ON')
    if ($Generator) { $options += @('-G', $Generator) }
    cmake @options
    if ($LASTEXITCODE) { throw 'CMake 配置失败，请使用 Visual Studio 生成器。' }
    cmake --build $build --config Release
    if ($LASTEXITCODE) { throw 'Windows 前端编译失败。' }

    $bin = Join-Path $build 'Release'
    $engine = Join-Path $target "$triple/release/examples/otoha-tsf-engine.exe"
    Copy-Item -LiteralPath $engine -Destination $bin -Force
    $dest = Join-Path $bin 'model.omp'
    if ($dest -ne $omp) { Copy-Item -LiteralPath $omp -Destination $dest -Force }
    & (Join-Path $bin 'otoha-tsf-engine.exe') --check
    if ($LASTEXITCODE) { throw '模型包校验或加载失败。' }
    & (Join-Path $PSScriptRoot 'build-studio.ps1') -BuildDir $build
    ctest --test-dir $build -C Release --output-on-failure --no-tests=error
    if ($LASTEXITCODE) { throw 'Windows 前端测试失败。' }
    Write-Host "免注册试打程序位于 $bin\otoha-preview.exe"
} finally {
    Pop-Location
}
