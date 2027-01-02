# 生成离线安装包，不注册输入法，不下载或发布模型。
# 许可证：GPL-3.0-or-later
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Model,
    [string]$BuildDir = (Join-Path $PSScriptRoot '../../target/windows-setup'),
    [string]$Generator,
    [string]$Iscc
)
$ErrorActionPreference = 'Stop'
if (!$Iscc) {
    $Iscc = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    ) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
}
if (!$Iscc) { throw '需要 Inno Setup 6，请用 -Iscc 指定 ISCC.exe。' }
$Iscc = (Resolve-Path -LiteralPath $Iscc).Path
$build = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BuildDir))
& (Join-Path $PSScriptRoot 'build.ps1') -Model $Model -BuildDir $build -Generator $Generator
if ($LASTEXITCODE) { throw '前端构建或测试失败。' }

$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$meta = cargo metadata --locked --no-deps --format-version 1 --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE) { throw '读取工作区版本失败。' }
$version = (($meta | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'otoha-inference' }).version
if ($version -notmatch '^\d+\.\d+\.\d+[-.a-zA-Z0-9]*$') { throw '工作区版本无效。' }
$bin = Join-Path $build 'Release'
$out = Join-Path $build 'installer'
$stage = Join-Path $build ('model-' + [guid]::NewGuid().ToString('N'))
try {
    & (Join-Path $bin 'otoha-tsf-engine.exe') --stage-model $stage
    if ($LASTEXITCODE) { throw '模型解包或校验失败。' }
    # 新规格若引入其他模型文件，需要同步审核安装和卸载清单。
    $allowed = @('manifest.json','weights.safetensors','lexicon.olex','NOTICE','COMPLETE',
                 'LICENSE-LEXICON.txt','LICENSE-NEURAL.txt','MODEL_CARD.md')
    foreach ($file in Get-ChildItem -LiteralPath $stage -Force) {
        if ($file.PSIsContainer -or $file.Name -notin $allowed) {
            throw "安装清单不支持此模型文件：$($file.Name)"
        }
    }
    & $Iscc "/DBin=$bin" "/DModel=$stage" "/DOut=$out" "/DAppVersion=$version" (Join-Path $PSScriptRoot 'setup.iss')
    if ($LASTEXITCODE) { throw "安装器编译失败（$LASTEXITCODE）。" }
    $exe = Join-Path $out "Otoha-TSF-$version-x64.exe"
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
    "$hash  $([IO.Path]::GetFileName($exe))" | Set-Content -LiteralPath "$exe.sha256" -Encoding Ascii
    Write-Host "安装包已生成：$exe"
} finally {
    # 仅清理本次创建的单层暂存目录，不递归进入意外出现的子目录。
    if (Test-Path -LiteralPath $stage -PathType Container) {
        $dir = Get-Item -LiteralPath $stage -Force
        if ($dir.Parent.FullName -eq (Get-Item -LiteralPath $build).FullName -and
            !($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Get-ChildItem -LiteralPath $stage -Force -File | ForEach-Object { Remove-Item -LiteralPath $_.FullName }
            [IO.Directory]::Delete($dir.FullName, $false)
        }
    }
}
