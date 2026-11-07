using System;
using System.Diagnostics;
using System.IO;
using System.Text;

namespace AntiDefender
{
    internal static class AntiDefenderEngineLauncher
    {
        private static int Main(string[] args)
        {
            try { Console.OutputEncoding = new UTF8Encoding(false); } catch { }
            string executablePath = Process.GetCurrentProcess().MainModule.FileName;
            string runtimesDirectory = Path.GetDirectoryName(executablePath);
            string applicationRoot = Directory.GetParent(runtimesDirectory).FullName;
            string scriptPath = Path.Combine(applicationRoot, "scripts", "InvokeDefenderMaintenance.ps1");
            if (!File.Exists(scriptPath)) return WriteStartupError("维护引擎脚本不存在：" + scriptPath);

            string powerShellPath = AntiDefenderPowerShellBootstrap.FindPowerShell7(applicationRoot);
            if (String.IsNullOrWhiteSpace(powerShellPath))
                return WriteStartupError("找不到可启动的 PowerShell 7。请检查系统安装或 runtimes\\powershell 随包运行时及其 .NET 前置依赖。");

            Process process = null;
            try
            {
                ProcessStartInfo startInfo = new ProcessStartInfo
                {
                    FileName = powerShellPath,
                    Arguments = AntiDefenderPowerShellBootstrap.BuildPowerShellArguments(scriptPath, args, false),
                    WorkingDirectory = applicationRoot,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    StandardOutputEncoding = new UTF8Encoding(false),
                    StandardErrorEncoding = new UTF8Encoding(false)
                };
                process = new Process { StartInfo = startInfo, EnableRaisingEvents = true };
                process.OutputDataReceived += (sender, eventArgs) => { if (eventArgs.Data != null) Console.Out.WriteLine(eventArgs.Data); };
                process.ErrorDataReceived += (sender, eventArgs) => { if (eventArgs.Data != null) Console.Error.WriteLine(eventArgs.Data); };
                if (!process.Start()) return WriteStartupError("无法启动 PowerShell 7：" + powerShellPath);
                process.BeginOutputReadLine();
                process.BeginErrorReadLine();
                process.WaitForExit();
                process.WaitForExit();
                return process.ExitCode;
            }
            catch (Exception exception) { return WriteStartupError("启动维护引擎失败：" + exception.Message); }
            finally { if (process != null) process.Dispose(); }
        }

        private static int WriteStartupError(string message)
        {
            try { Console.Error.WriteLine(message); } catch { }
            return 1;
        }
    }
}
