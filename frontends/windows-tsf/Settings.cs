// 仅承载本地 Studio，页面不直接访问文件系统。
// 许可证：GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

sealed class Settings : Form
{
    const string Origin = "https://studio.otoha.invalid/";
    readonly WebView2 view = new WebView2 { Dock = DockStyle.Fill };
    readonly bool check;
    readonly string root;
    bool busy;
    int result;

    Settings(bool test)
    {
        check = test;
        root = test ? Path.Combine(Path.GetTempPath(), "OtohaTest-" + Guid.NewGuid().ToString("N"))
                    : Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        Text = "Otoha Studio";
        AutoScaleMode = AutoScaleMode.Dpi;
        AutoScaleDimensions = new SizeF(96, 96);
        ClientSize = new Size(1100, 760);
        MinimumSize = new Size(780, 560);
        StartPosition = FormStartPosition.CenterScreen;
        if (check)
        {
            ShowInTaskbar = false;
            Opacity = 0;
            result = 1;
        }
        Controls.Add(view);
        Shown += Start;
    }

    async void Start(object sender, EventArgs args)
    {
        try
        {
            var env = await CoreWebView2Environment.CreateAsync(null, Path.Combine(root, "OtohaTSF", "Studio"));
            await view.EnsureCoreWebView2Async(env);
            var web = view.CoreWebView2;
            web.Settings.AreDevToolsEnabled = false;
            web.Settings.AreHostObjectsAllowed = false;
            web.Settings.AreDefaultContextMenusEnabled = false;
            web.Settings.IsPasswordAutosaveEnabled = false;
            web.Settings.IsGeneralAutofillEnabled = false;
            web.NavigationStarting += (s, e) => e.Cancel = e.Uri != Origin;
            web.NewWindowRequested += (s, e) => e.Handled = true;
            web.DownloadStarting += (s, e) => e.Cancel = true;
            web.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All);
            web.WebResourceRequested += (s, e) =>
            {
                var uri = e.Request.Uri;
                string name = uri == Origin ? "studio.html" : uri == Origin + "studio.js" ? "studio.js"
                            : uri == Origin + "studio.css" ? "studio.css" : null;
                if (name == null)
                {
                    e.Response = env.CreateWebResourceResponse(null, 403, "Forbidden", "");
                    return;
                }
                var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name);
                string type = name == "studio.html" ? "text/html" : name == "studio.css" ? "text/css" : "text/javascript";
                e.Response = env.CreateWebResourceResponse(stream, 200, "OK", "Content-Type: " + type +
                    "; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; " +
                    "script-src 'self'; style-src 'self' 'unsafe-inline'; font-src data:; img-src data:; base-uri 'none'; form-action 'none'");
            };
            web.WebMessageReceived += MessageReceived;
            web.Navigate(Origin);
            if (check) await CheckPage(web);
        }
        catch (Exception)
        {
            if (!check && !IsDisposed)
                MessageBox.Show(this, "无法启动本地 Studio。请检查 WebView2 运行时及工具箱安装文件。", Text);
            if (!IsDisposed) Close();
        }
    }

    // 不在进程命令行中传递用户数据。
    string Request(string request)
    {
        var info = new ProcessStartInfo(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "otoha-tsf-engine.exe"), "--studio")
        {
            CreateNoWindow = true, UseShellExecute = false, RedirectStandardInput = true,
            RedirectStandardOutput = true, StandardOutputEncoding = Encoding.UTF8
        };
        if (check) info.EnvironmentVariables["LOCALAPPDATA"] = root;
        using (var p = Process.Start(info))
        {
            using (var input = new StreamWriter(p.StandardInput.BaseStream, new UTF8Encoding(false)))
                input.Write(request);
            var response = p.StandardOutput.ReadToEnd();
            p.WaitForExit();
            if (p.ExitCode != 0) throw new IOException();
            return response;
        }
    }

    async void MessageReceived(object sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        if (e.Source != Origin || busy) return;
        busy = true;
        try
        {
            var request = e.WebMessageAsJson;
            var response = await Task.Run(() => Request(request));
            if (!IsDisposed) view.CoreWebView2.PostWebMessageAsJson(response);
        }
        catch (Exception)
        {
            if (!IsDisposed) view.CoreWebView2.PostWebMessageAsJson(
                "{\"error\":\"操作失败，请检查本机配置、文件权限、模型兼容性或重复的模型 ID。\"}");
        }
        finally { busy = false; }
    }

    async Task CheckPage(CoreWebView2 web)
    {
        string[] tests = {
            "document.querySelectorAll('main [role=switch]').length === 9 && click('[aria-label=科学计算与进制]')",
            "off('科学计算与进制') && tab('输入方案')",
            "document.querySelector('main').innerText.includes('小鹤') && tab('手感与隐私')",
            "document.querySelector('main').innerText.includes('修订矩阵') && off('当前句前文消歧') && click('[aria-label=减弱候选框动态效果]')",
            "document.querySelector('[aria-label=减弱候选框动态效果]').getAttribute('aria-checked') === 'true' && tab('推理引擎')",
            "document.querySelector('main').innerText.includes('导入 .omp') && !document.querySelector('main').innerText.includes('在线模型')"
        };
        for (int step = 0; step < tests.Length; ++step)
        {
            int attempt = 0;
            while (attempt++ < 80)
            {
                await Task.Delay(80);
                string js = @"(() => {
                    const click = s => {const b = document.querySelector(s); if (!b || b.disabled) return false; b.click(); return true};
                    const tab = t => {const b = [...document.querySelectorAll('aside button')].find(x => x.textContent.includes(t)); if (!b) return false; b.click(); return true};
                    const off = s => document.querySelector('[aria-label='+s+']')?.getAttribute('aria-checked') === 'false';
                    return " + tests[step] + ";})()";
                if (await web.ExecuteScriptAsync(js) == "true") break;
            }
            if (attempt > 80) { result = 10 + step; Close(); return; }
        }
        var saved = File.ReadAllText(Path.Combine(root, "OtohaTSF", "settings.json"));
        result = saved.Contains("\"calculator\":false") && saved.Contains("\"reduced_motion\":true") ? 0 : 20;
        Close();
    }

    [STAThread]
    static int Main(string[] args)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        using (var window = new Settings(args.Length == 1 && args[0] == "--check"))
        {
            Application.Run(window);
            return window.result;
        }
    }
}
