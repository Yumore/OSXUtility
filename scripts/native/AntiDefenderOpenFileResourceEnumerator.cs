using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32.SafeHandles;

namespace AntiDefender.Native
{
    public static class OpenFileResourceEnumerator
    {
        private const int SystemExtendedHandleInformation = 64;
        private const int StatusInfoLengthMismatch = unchecked((int)0xC0000004);
        private const uint ProcessDuplicateHandle = 0x0040;
        private const uint DuplicateSameAccess = 0x00000002;
        private const uint FileTypeDisk = 1;
        private const uint MaximumSnapshotBytes = 512U * 1024U * 1024U;
        private static int scanInProgress;

        [StructLayout(LayoutKind.Sequential)]
        private struct SystemHandleEntry
        {
            public IntPtr Object;
            public UIntPtr UniqueProcessId;
            public UIntPtr HandleValue;
            public uint GrantedAccess;
            public ushort CreatorBackTraceIndex;
            public ushort ObjectTypeIndex;
            public uint HandleAttributes;
            public uint Reserved;
        }

        [DllImport("ntdll.dll")]
        private static extern int NtQuerySystemInformation(
            int informationClass,
            IntPtr information,
            uint informationLength,
            out uint returnLength);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr OpenProcess(uint desiredAccess, bool inheritHandle, int processId);

        [DllImport("kernel32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool DuplicateHandle(
            IntPtr sourceProcess,
            IntPtr sourceHandle,
            IntPtr targetProcess,
            out IntPtr targetHandle,
            uint desiredAccess,
            bool inheritHandle,
            uint options);

        [DllImport("kernel32.dll")]
        private static extern IntPtr GetCurrentProcess();

        [DllImport("kernel32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool CloseHandle(IntPtr handle);

        [DllImport("kernel32.dll")]
        private static extern uint GetFileType(IntPtr fileHandle);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern uint GetFinalPathNameByHandleW(
            IntPtr fileHandle,
            StringBuilder filePath,
            uint filePathLength,
            uint flags);

        public static Task<List<Dictionary<string, object>>> SearchAsync(string keyword, CancellationToken cancellationToken)
        {
            return Task.Run(() =>
            {
                cancellationToken.ThrowIfCancellationRequested();
                if (Interlocked.CompareExchange(ref scanInProgress, 1, 0) != 0)
                    throw new InvalidOperationException("另一个资源扫描仍在运行，请稍后重试。");
                try
                {
                    return Search(keyword, cancellationToken);
                }
                finally
                {
                    Volatile.Write(ref scanInProgress, 0);
                }
            }, cancellationToken);
        }

        private static List<Dictionary<string, object>> Search(string keyword, CancellationToken cancellationToken)
        {
            if (String.IsNullOrWhiteSpace(keyword))
                throw new ArgumentException("资源搜索关键字不能为空。", "keyword");

            using (FileStream sampleStream = OpenSampleFileStream())
            {
                SafeFileHandle sampleHandle = sampleStream.SafeFileHandle;
                var processHandles = new Dictionary<int, IntPtr>();
                var matches = new List<Dictionary<string, object>>();
                var seenResources = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                IntPtr snapshot = QuerySystemHandleSnapshot();
                try
                {
                    int entrySize = Marshal.SizeOf(typeof(SystemHandleEntry));
                    int entriesOffset = IntPtr.Size * 2;
                    ulong count = unchecked((ulong)Marshal.ReadIntPtr(snapshot).ToInt64());
                    int currentProcessId = Environment.ProcessId;
                    ulong sampleHandleValue = unchecked((ulong)sampleHandle.DangerousGetHandle().ToInt64());
                    ushort fileTypeIndex = FindFileObjectTypeIndex(snapshot, count, entrySize, entriesOffset, currentProcessId, sampleHandleValue, cancellationToken);
                    IntPtr currentProcess = GetCurrentProcess();

                    for (ulong index = 0; index < count; index++)
                    {
                        cancellationToken.ThrowIfCancellationRequested();
                        long offset = entriesOffset + checked((long)index * entrySize);
                        var entry = (SystemHandleEntry)Marshal.PtrToStructure(IntPtr.Add(snapshot, checked((int)offset)), typeof(SystemHandleEntry));
                        if (entry.ObjectTypeIndex != fileTypeIndex)
                            continue;

                        int ownerProcessId = unchecked((int)entry.UniqueProcessId.ToUInt64());
                        if (ownerProcessId <= 0)
                            continue;

                        IntPtr ownerProcess;
                        if (!processHandles.TryGetValue(ownerProcessId, out ownerProcess))
                        {
                            ownerProcess = OpenProcess(ProcessDuplicateHandle, false, ownerProcessId);
                            processHandles[ownerProcessId] = ownerProcess;
                        }
                        if (ownerProcess == IntPtr.Zero)
                            continue;

                        IntPtr duplicatedHandle;
                        IntPtr sourceHandle = new IntPtr(unchecked((long)entry.HandleValue.ToUInt64()));
                        if (!DuplicateHandle(ownerProcess, sourceHandle, currentProcess, out duplicatedHandle, 0, false, DuplicateSameAccess))
                            continue;

                        try
                        {
                            if (GetFileType(duplicatedHandle) != FileTypeDisk)
                                continue;

                            string resourcePath = GetResourcePath(duplicatedHandle);
                            if (String.IsNullOrWhiteSpace(resourcePath) || resourcePath.IndexOf(keyword, StringComparison.OrdinalIgnoreCase) < 0)
                                continue;

                            string uniqueKey = ownerProcessId.ToString() + "\n" + resourcePath;
                            if (!seenResources.Add(uniqueKey))
                                continue;

                            matches.Add(new Dictionary<string, object>(StringComparer.OrdinalIgnoreCase)
                            {
                                { "ProcessId", ownerProcessId },
                                { "ResourcePath", resourcePath }
                            });
                        }
                        finally
                        {
                            CloseHandle(duplicatedHandle);
                        }
                    }
                }
                finally
                {
                    Marshal.FreeHGlobal(snapshot);
                    foreach (IntPtr processHandle in processHandles.Values)
                    {
                        if (processHandle != IntPtr.Zero)
                            CloseHandle(processHandle);
                    }
                }

                return matches;
            }
        }

        private static FileStream OpenSampleFileStream()
        {
            var samplePaths = new List<string>();
            try
            {
                string processExecutable = Process.GetCurrentProcess().MainModule.FileName;
                if (!String.IsNullOrWhiteSpace(processExecutable))
                    samplePaths.Add(processExecutable);
            }
            catch
            {
                // Some restricted environments do not expose the current process module path.
            }
            samplePaths.Add(Path.Combine(Environment.SystemDirectory, "kernel32.dll"));

            var failures = new List<string>();
            foreach (string samplePath in samplePaths)
            {
                try
                {
                    return new FileStream(samplePath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                }
                catch (Exception ex)
                {
                    failures.Add(samplePath + " (" + ex.Message + ")");
                }
            }

            throw new InvalidOperationException("无法打开文件句柄类型识别样本。尝试结果：" + String.Join("；", failures));
        }

        private static IntPtr QuerySystemHandleSnapshot()
        {
            uint bufferSize = 1024U * 1024U;
            while (bufferSize <= MaximumSnapshotBytes)
            {
                IntPtr buffer = Marshal.AllocHGlobal(checked((int)bufferSize));
                uint requiredSize;
                int status = NtQuerySystemInformation(SystemExtendedHandleInformation, buffer, bufferSize, out requiredSize);
                if (status >= 0)
                    return buffer;

                Marshal.FreeHGlobal(buffer);
                if (status != StatusInfoLengthMismatch)
                    throw new InvalidOperationException("读取 Windows 系统句柄快照失败，NTSTATUS=0x" + status.ToString("X8"));

                ulong nextSize = requiredSize > bufferSize ? (ulong)requiredSize + 65536UL : (ulong)bufferSize * 2UL;
                if (nextSize > MaximumSnapshotBytes)
                    break;
                bufferSize = (uint)nextSize;
            }
            throw new InvalidOperationException("Windows 系统句柄快照超过安全内存上限，未执行资源搜索。");
        }

        private static ushort FindFileObjectTypeIndex(IntPtr snapshot, ulong count, int entrySize, int entriesOffset, int currentProcessId, ulong sampleHandleValue, CancellationToken cancellationToken)
        {
            for (ulong index = 0; index < count; index++)
            {
                cancellationToken.ThrowIfCancellationRequested();
                long offset = entriesOffset + checked((long)index * entrySize);
                var entry = (SystemHandleEntry)Marshal.PtrToStructure(IntPtr.Add(snapshot, checked((int)offset)), typeof(SystemHandleEntry));
                if (unchecked((int)entry.UniqueProcessId.ToUInt64()) == currentProcessId &&
                    entry.HandleValue.ToUInt64() == sampleHandleValue)
                    return entry.ObjectTypeIndex;
            }
            throw new InvalidOperationException("无法从系统句柄快照识别磁盘文件句柄类型。");
        }

        private static string GetResourcePath(IntPtr handle)
        {
            int capacity = 512;
            while (capacity <= 32768)
            {
                var pathBuffer = new StringBuilder(capacity);
                uint requiredLength = GetFinalPathNameByHandleW(handle, pathBuffer, (uint)pathBuffer.Capacity, 0);
                if (requiredLength == 0)
                    return null;
                if (requiredLength < pathBuffer.Capacity)
                    return NormalizePath(pathBuffer.ToString());
                capacity = checked((int)requiredLength + 1);
            }
            return null;
        }

        private static string NormalizePath(string path)
        {
            const string uncPrefix = "\\\\?\\UNC\\";
            const string extendedPrefix = "\\\\?\\";
            if (path.StartsWith(uncPrefix, StringComparison.OrdinalIgnoreCase))
                return "\\\\" + path.Substring(uncPrefix.Length);
            if (path.StartsWith(extendedPrefix, StringComparison.OrdinalIgnoreCase))
                return path.Substring(extendedPrefix.Length);
            return path;
        }
    }
}
