# 复用 Studio 锁文件和 Vue 组件，仅将前端资源内嵌到独立设置进程。
# 许可证：GPL-3.0-or-later
param([Parameter(Mandatory=$true)][string]$BuildDir)
$ErrorActionPreference = 'Stop'
$bin = Join-Path $BuildDir 'Release'
$web = Join-Path $BuildDir 'studio'
$sdk = Join-Path $BuildDir 'webview2'
$archive = Join-Path $BuildDir 'webview2-1.0.2903.40.zip'
if (!(Test-Path -LiteralPath $archive)) {
    Invoke-WebRequest -UseBasicParsing -Uri 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.2903.40/microsoft.web.webview2.1.0.2903.40.nupkg' -OutFile $archive
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne 'EF128016DD1E51C59178C827ED5B8AA3322C57AFA8675D930F8109505542AD74') {
    throw 'WebView2 SDK 校验失败。'
}
Expand-Archive -LiteralPath $archive -DestinationPath $sdk -Force
Copy-Item -LiteralPath "$sdk\build\native\x64\WebView2Loader.dll","$sdk\lib\net462\Microsoft.Web.WebView2.Core.dll","$sdk\lib\net462\Microsoft.Web.WebView2.WinForms.dll" -Destination $bin -Force
Copy-Item -LiteralPath "$sdk\LICENSE.txt" -Destination "$bin\LICENSE-WebView2.txt" -Force
Copy-Item -LiteralPath "$sdk\NOTICE.txt" -Destination "$bin\NOTICE-WebView2.txt" -Force
Push-Location "$PSScriptRoot\..\..\apps\studio"
try {
    pnpm.cmd install --frozen-lockfile --ignore-scripts
    if ($LASTEXITCODE) { throw '安装 Studio 依赖失败。' }
    pnpm.cmd exec vue-tsc --noEmit -p windows/tsconfig.json
    if ($LASTEXITCODE) { throw 'Studio 类型检查失败。' }
    pnpm.cmd exec vite build --config windows/vite.config.ts --outDir $web
    if ($LASTEXITCODE) { throw 'Studio 打包失败。' }
    Copy-Item -LiteralPath 'node_modules\@fontsource-variable\geist\LICENSE' -Destination "$bin\LICENSE-Geist.txt" -Force
    Copy-Item -LiteralPath 'node_modules\@fontsource-variable\geist-mono\LICENSE' -Destination "$bin\LICENSE-GeistMono.txt" -Force
} finally { Pop-Location }
$csc = Join-Path $env:windir 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
$options = @('/nologo','/target:winexe','/platform:x64','/codepage:65001',
    "/r:$bin\Microsoft.Web.WebView2.Core.dll","/r:$bin\Microsoft.Web.WebView2.WinForms.dll",
    "/resource:$PSScriptRoot\studio.html,studio.html","/resource:$web\studio.css,studio.css",
    "/resource:$web\studio.js,studio.js","/out:$bin\Otoha-Settings.exe","$PSScriptRoot\Settings.cs")
& $csc @options
if ($LASTEXITCODE) { throw '设置窗口编译失败。' }
$test = Start-Process -FilePath "$bin\Otoha-Settings.exe" -ArgumentList '--check' -WindowStyle Hidden -Wait -PassThru
if ($test.ExitCode) { throw "Studio 页面自检失败（$($test.ExitCode)）。" }
