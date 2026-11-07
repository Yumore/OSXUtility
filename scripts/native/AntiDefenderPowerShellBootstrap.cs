using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace AntiDefender
{
    internal static class AntiDefenderPowerShellBootstrap
    {
        private static readonly Regex VersionLine = new Regex(@"^(?<edition>Core)\|(?<version>\d+(?:\.\d+){1,3})$", RegexOptions.CultureInvariant);

        internal static string GetApplicationRoot(string executablePath)
        {
            string executableDirectory = Path.GetDirectoryName(Path.GetFullPath(executablePath));
            if (Directory.Exists(Path.Combine(executableDirectory, "scripts"))) return executableDirectory;
            DirectoryInfo parent = Directory.GetParent(executableDirectory);
            if (parent != null && Directory.Exists(Path.Combine(parent.FullName, "scripts"))) return parent.FullName;
            return executableDirectory;
        }

        internal static string FindPowerShell7(string applicationRoot)
        {
            string runtimeRoot = Path.GetFullPath(Path.Combine(applicationRoot, "runtimes", "powershell")).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
            List<string> installedCandidates = new List<string>();
            AddProgramFilesCandidate(installedCandidates, Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles));
            AddProgramFilesCandidate(installedCandidates, Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86));

            string localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (!String.IsNullOrWhiteSpace(localAppData))
                installedCandidates.Add(Path.Combine(localAppData, "Microsoft", "WindowsApps", "pwsh.exe"));

            string path = Environment.GetEnvironmentVariable("PATH") ?? String.Empty;
            foreach (string directory in path.Split(Path.PathSeparator))
            {
                if (!String.IsNullOrWhiteSpace(directory))
                    installedCandidates.Add(Path.Combine(directory.Trim().Trim('"'), "pwsh.exe"));
            }

            foreach (string candidate in DistinctPaths(installedCandidates))
            {
                if (IsUnderRoot(candidate, runtimeRoot)) continue;
                if (IsPowerShell7(candidate)) return candidate;
            }

            string bundledRoot = Path.Combine(applicationRoot, "runtimes", "powershell");
            if (!Directory.Exists(bundledRoot)) return null;
            string directCandidate = Path.Combine(bundledRoot, "pwsh.exe");
            if (IsPowerShell7(directCandidate)) return directCandidate;
            List<Tuple<Version, string>> bundledCandidates = new List<Tuple<Version, string>>();
            foreach (string directory in Directory.GetDirectories(bundledRoot))
            {
                Version version;
                string name = Path.GetFileName(directory);
                if (Version.TryParse(name, out version))
                    bundledCandidates.Add(Tuple.Create(version, Path.Combine(directory, "pwsh.exe")));
            }

            foreach (Tuple<Version, string> candidate in bundledCandidates.OrderByDescending(item => item.Item1))
            {
                if (IsPowerShell7(candidate.Item2)) return candidate.Item2;
            }
            return null;
        }

        internal static string BuildPowerShellArguments(string scriptPath, IEnumerable<string> scriptArguments, bool sta)
        {
            List<string> arguments = new List<string> { "-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass" };
            if (sta) arguments.Add("-STA");
            arguments.Add("-File");
            arguments.Add(scriptPath);
            if (scriptArguments != null) arguments.AddRange(scriptArguments);
            return JoinArguments(arguments);
        }

        internal static string JoinArguments(IEnumerable<string> arguments)
        {
            return String.Join(" ", arguments.Select(QuoteArgument).ToArray());
        }

        internal static string QuoteArgument(string value)
        {
            if (value == null) return "\"\"";
            if (value.Length > 0 && value.IndexOfAny(new[] { ' ', '\t', '\n', '\v', '"' }) < 0) return value;

            StringBuilder quoted = new StringBuilder("\"");
            int backslashes = 0;
            foreach (char character in value)
            {
                if (character == '\\') { backslashes++; continue; }
                if (character == '"')
                {
                    quoted.Append('\\', backslashes * 2 + 1);
                    quoted.Append('"');
                    backslashes = 0;
                    continue;
                }
                quoted.Append('\\', backslashes);
                backslashes = 0;
                quoted.Append(character);
            }
            quoted.Append('\\', backslashes * 2);
            quoted.Append('"');
            return quoted.ToString();
        }

        private static void AddProgramFilesCandidate(List<string> candidates, string programFiles)
        {
            if (!String.IsNullOrWhiteSpace(programFiles))
                candidates.Add(Path.Combine(programFiles, "PowerShell", "7", "pwsh.exe"));
        }

        private static IEnumerable<string> DistinctPaths(IEnumerable<string> paths)
        {
            HashSet<string> seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (string path in paths)
            {
                if (String.IsNullOrWhiteSpace(path)) continue;
                string fullPath;
                try { fullPath = Path.GetFullPath(path); }
                catch { continue; }
                if (seen.Add(fullPath)) yield return fullPath;
            }
        }

        private static bool IsUnderRoot(string candidate, string rootPrefix)
        {
            try { return Path.GetFullPath(candidate).StartsWith(rootPrefix, StringComparison.OrdinalIgnoreCase); }
            catch { return false; }
        }

        private static bool IsPowerShell7(string path)
        {
            if (!File.Exists(path)) return false;
            Process process = null;
            StringBuilder standardOutput = new StringBuilder();
            try
            {
                ProcessStartInfo startInfo = new ProcessStartInfo
                {
                    FileName = path,
                    Arguments = "-NoLogo -NoProfile -NonInteractive -Command \"[Console]::Write(($PSVersionTable.PSEdition + '|' + $PSVersionTable.PSVersion.ToString()))\"",
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    RedirectStandardOutput = true,
                    RedirectStandardError = true
                };
                process = Process.Start(startInfo);
                if (process == null) return false;
                process.OutputDataReceived += (sender, eventArgs) => { if (eventArgs.Data != null) standardOutput.Append(eventArgs.Data); };
                process.ErrorDataReceived += (sender, eventArgs) => { };
                process.BeginOutputReadLine();
                process.BeginErrorReadLine();
                if (!process.WaitForExit(12000))
                {
                    try { process.Kill(); } catch { }
                    return false;
                }
                process.WaitForExit();
                Match match = VersionLine.Match(standardOutput.ToString().Trim());
                Version version;
                return process.ExitCode == 0 && match.Success && Version.TryParse(match.Groups["version"].Value, out version) && version.Major >= 7;
            }
            catch { return false; }
            finally { if (process != null) process.Dispose(); }
        }
    }
}
