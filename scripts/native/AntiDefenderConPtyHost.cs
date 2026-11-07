using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace AntiDefender.UI
{
    public sealed class AntiDefenderConPtyHost : IDisposable
    {
        private const uint HandleFlagInherit = 1;
        private const uint ExtendedStartupInfoPresent = 0x00080000;
        private const uint CreateUnicodeEnvironment = 0x00000400;
        private const int ProcThreadAttributePseudoConsole = 0x00020016;
        private const uint StillActive = 259;

        [StructLayout(LayoutKind.Sequential)]
        private struct Coord { public short X; public short Y; public Coord(short x, short y) { X = x; Y = y; } }
        [StructLayout(LayoutKind.Sequential)]
        private struct SecurityAttributes { public int Length; public IntPtr SecurityDescriptor; [MarshalAs(UnmanagedType.Bool)] public bool InheritHandle; }
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct StartupInfo
        {
            public int Cb; public string Reserved; public string Desktop; public string Title;
            public int X; public int Y; public int XSize; public int YSize; public int XCountChars; public int YCountChars;
            public int FillAttribute; public int Flags; public short ShowWindow; public short Reserved2; public IntPtr Reserved2Pointer;
            public IntPtr StdInput; public IntPtr StdOutput; public IntPtr StdError;
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct StartupInfoEx { public StartupInfo StartupInfo; public IntPtr AttributeList; }
        [StructLayout(LayoutKind.Sequential)]
        private struct ProcessInformation { public IntPtr Process; public IntPtr Thread; public int ProcessId; public int ThreadId; }

        private readonly object _outputLock = new object();
        private readonly object _inputLock = new object();
        private readonly Queue<string> _output = new Queue<string>();
        private readonly IntPtr _pseudoConsole;
        private readonly IntPtr _inputWrite;
        private readonly IntPtr _outputRead;
        private readonly IntPtr _processHandle;
        private readonly Thread _readerThread;
        private volatile bool _disposed;
        private volatile bool _outputCompleted;
        private int _processId;
        private int _lastExitCode = (int)StillActive;
        private int _outputReadErrorCode;

        public int ProcessId { get { return _processId; } }
        public int Id { get { return _processId; } }
        public bool OutputCompleted { get { return _outputCompleted; } }
        public int OutputReadErrorCode { get { return _outputReadErrorCode; } }
        public bool HasExited { get { uint code; return GetExitCodeProcess(_processHandle, out code) && code != StillActive; } }
        public int ExitCode
        {
            get
            {
                uint code;
                if (GetExitCodeProcess(_processHandle, out code)) _lastExitCode = unchecked((int)code);
                return _lastExitCode;
            }
        }

        private AntiDefenderConPtyHost(IntPtr pseudoConsole, IntPtr inputWrite, IntPtr outputRead, IntPtr processHandle, int processId)
        {
            _pseudoConsole = pseudoConsole;
            _inputWrite = inputWrite;
            _outputRead = outputRead;
            _processHandle = processHandle;
            _processId = processId;
            _readerThread = new Thread(ReadOutputLoop);
            _readerThread.IsBackground = true;
            _readerThread.Name = "AntiDefender ConPTY output reader";
            _readerThread.Start();
        }

        public static AntiDefenderConPtyHost Start(string filePath, string arguments, string workingDirectory, short columns, short rows)
        {
            if (String.IsNullOrWhiteSpace(filePath) || !File.Exists(filePath)) throw new FileNotFoundException("ConPTY executable was not found.", filePath);

            IntPtr inputRead = IntPtr.Zero, inputWrite = IntPtr.Zero, outputRead = IntPtr.Zero, outputWrite = IntPtr.Zero;
            IntPtr pseudoConsole = IntPtr.Zero, attributeList = IntPtr.Zero, processHandle = IntPtr.Zero;
            ProcessInformation processInfo = new ProcessInformation();
            SecurityAttributes security = new SecurityAttributes { Length = Marshal.SizeOf(typeof(SecurityAttributes)), InheritHandle = true };
            try
            {
                if (!CreatePipe(out inputRead, out inputWrite, ref security, 0)) ThrowLastError("CreatePipe(input)");
                if (!CreatePipe(out outputRead, out outputWrite, ref security, 0)) ThrowLastError("CreatePipe(output)");
                if (!SetHandleInformation(inputWrite, HandleFlagInherit, 0)) ThrowLastError("SetHandleInformation(input)");
                if (!SetHandleInformation(outputRead, HandleFlagInherit, 0)) ThrowLastError("SetHandleInformation(output)");

                int hr;
                try { hr = CreatePseudoConsole(new Coord(columns, rows), inputRead, outputWrite, 0, out pseudoConsole); }
                catch (EntryPointNotFoundException exception)
                {
                    throw new PlatformNotSupportedException("Win11Debloat in-app console requires Windows 10 version 1809 (build 17763) or later.", exception);
                }
                if (hr < 0) throw new Win32Exception(hr, "CreatePseudoConsole failed with HRESULT 0x" + hr.ToString("X8") + ".");
                CloseHandle(inputRead); inputRead = IntPtr.Zero;
                CloseHandle(outputWrite); outputWrite = IntPtr.Zero;

                IntPtr attributeListSize = IntPtr.Zero;
                InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref attributeListSize);
                if (attributeListSize == IntPtr.Zero) throw new InvalidOperationException("InitializeProcThreadAttributeList did not return the required buffer size.");
                attributeList = Marshal.AllocHGlobal(attributeListSize);
                if (!InitializeProcThreadAttributeList(attributeList, 1, 0, ref attributeListSize)) ThrowLastError("InitializeProcThreadAttributeList");
                if (!UpdateProcThreadAttribute(attributeList, 0, new IntPtr(ProcThreadAttributePseudoConsole), pseudoConsole, new IntPtr(IntPtr.Size), IntPtr.Zero, IntPtr.Zero)) ThrowLastError("UpdateProcThreadAttribute(PSEUDOCONSOLE)");

                StartupInfoEx startup = new StartupInfoEx();
                startup.StartupInfo.Cb = Marshal.SizeOf(typeof(StartupInfoEx));
                startup.AttributeList = attributeList;
                string commandLine = QuoteArgument(filePath) + (String.IsNullOrWhiteSpace(arguments) ? String.Empty : " " + arguments);
                if (!CreateProcessW(filePath, new StringBuilder(commandLine), IntPtr.Zero, IntPtr.Zero, false,
                    ExtendedStartupInfoPresent | CreateUnicodeEnvironment, IntPtr.Zero,
                    String.IsNullOrWhiteSpace(workingDirectory) ? null : workingDirectory,
                    ref startup, out processInfo)) ThrowLastError("CreateProcessW(ConPTY)");

                processHandle = processInfo.Process;
                CloseHandle(processInfo.Thread);
                processInfo.Thread = IntPtr.Zero;
                return new AntiDefenderConPtyHost(pseudoConsole, inputWrite, outputRead, processHandle, processInfo.ProcessId);
            }
            catch
            {
                if (processInfo.Process != IntPtr.Zero)
                {
                    TerminateProcess(processInfo.Process, 1);
                    WaitForSingleObject(processInfo.Process, 1000);
                }
                if (processInfo.Thread != IntPtr.Zero) CloseHandle(processInfo.Thread);
                if (processInfo.Process != IntPtr.Zero) CloseHandle(processInfo.Process);
                if (pseudoConsole != IntPtr.Zero) ClosePseudoConsole(pseudoConsole);
                if (inputRead != IntPtr.Zero) CloseHandle(inputRead);
                if (inputWrite != IntPtr.Zero) CloseHandle(inputWrite);
                if (outputRead != IntPtr.Zero) CloseHandle(outputRead);
                if (outputWrite != IntPtr.Zero) CloseHandle(outputWrite);
                throw;
            }
            finally
            {
                if (attributeList != IntPtr.Zero)
                {
                    DeleteProcThreadAttributeList(attributeList);
                    Marshal.FreeHGlobal(attributeList);
                }
            }
        }

        public bool TryReadOutput(out string chunk)
        {
            lock (_outputLock)
            {
                if (_output.Count > 0) { chunk = _output.Dequeue(); return true; }
            }
            chunk = null;
            return false;
        }

        public void WriteInput(string text)
        {
            if (_disposed) throw new ObjectDisposedException("AntiDefenderConPtyHost");
            if (String.IsNullOrEmpty(text)) return;
            byte[] bytes = new UTF8Encoding(false).GetBytes(text);
            lock (_inputLock)
            {
                int offset = 0;
                while (offset < bytes.Length)
                {
                    int chunkLength = Math.Min(1024, bytes.Length - offset);
                    byte[] chunk = new byte[chunkLength];
                    Buffer.BlockCopy(bytes, offset, chunk, 0, chunkLength);
                    uint written;
                    if (!WriteFile(_inputWrite, chunk, (uint)chunk.Length, out written, IntPtr.Zero)) ThrowLastError("WriteFile(ConPTY input)");
                    if (written == 0) throw new IOException("ConPTY input pipe accepted zero bytes.");
                    offset += unchecked((int)written);
                }
            }
        }

        public void Dispose()
        {
            if (_disposed) return;
            _disposed = true;
            if (_pseudoConsole != IntPtr.Zero) ClosePseudoConsole(_pseudoConsole);
            if (_inputWrite != IntPtr.Zero) CloseHandle(_inputWrite);
            if (_outputRead != IntPtr.Zero) CloseHandle(_outputRead);
            if (_readerThread != null && Thread.CurrentThread != _readerThread) _readerThread.Join(1000);
            if (_processHandle != IntPtr.Zero) CloseHandle(_processHandle);
        }

        private void ReadOutputLoop()
        {
            Decoder decoder = new UTF8Encoding(false, false).GetDecoder();
            byte[] bytes = new byte[4096];
            char[] chars = new char[4096];
            DateTime lastOutputAt = DateTime.UtcNow;
            while (!_disposed)
            {
                uint available;
                if (!PeekNamedPipe(_outputRead, IntPtr.Zero, 0, IntPtr.Zero, out available, IntPtr.Zero))
                {
                    _outputReadErrorCode = Marshal.GetLastWin32Error();
                    break;
                }
                if (available == 0)
                {
                    if (HasExited && (DateTime.UtcNow - lastOutputAt).TotalMilliseconds >= 1000) break;
                    Thread.Sleep(10);
                    continue;
                }
                uint read;
                if (!ReadFile(_outputRead, bytes, Math.Min((uint)bytes.Length, available), out read, IntPtr.Zero) || read == 0)
                {
                    _outputReadErrorCode = Marshal.GetLastWin32Error();
                    break;
                }
                lastOutputAt = DateTime.UtcNow;
                int byteOffset = 0;
                while (byteOffset < read)
                {
                    int byteUsed, charUsed;
                    bool completed;
                    decoder.Convert(bytes, byteOffset, unchecked((int)read) - byteOffset, chars, 0, chars.Length, false, out byteUsed, out charUsed, out completed);
                    byteOffset += byteUsed;
                    if (charUsed > 0)
                    {
                        string output = new String(chars, 0, charUsed);
                        lock (_outputLock) _output.Enqueue(output);
                    }
                    if (byteUsed == 0 && charUsed == 0) break;
                }
            }
            int finalBytes, finalChars;
            bool finalCompleted;
            decoder.Convert(new byte[0], 0, 0, chars, 0, chars.Length, true, out finalBytes, out finalChars, out finalCompleted);
            if (finalChars > 0) lock (_outputLock) _output.Enqueue(new String(chars, 0, finalChars));
            _outputCompleted = true;
        }

        private static void ThrowLastError(string operation) { throw new Win32Exception(Marshal.GetLastWin32Error(), operation + " failed."); }
        private static string QuoteArgument(string value)
        {
            StringBuilder quoted = new StringBuilder();
            quoted.Append('"');
            int backslashes = 0;
            for (int i = 0; i < value.Length; i++)
            {
                char current = value[i];
                if (current == '\\') { backslashes++; continue; }
                if (current == '"')
                {
                    quoted.Append('\\', backslashes * 2 + 1);
                    quoted.Append('"');
                    backslashes = 0;
                    continue;
                }
                if (backslashes > 0) quoted.Append('\\', backslashes);
                backslashes = 0;
                quoted.Append(current);
            }
            if (backslashes > 0) quoted.Append('\\', backslashes * 2);
            quoted.Append('"');
            return quoted.ToString();
        }

        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        private static extern bool CreateProcessW(string applicationName, StringBuilder commandLine, IntPtr processAttributes, IntPtr threadAttributes, bool inheritHandles, uint creationFlags, IntPtr environment, string currentDirectory, ref StartupInfoEx startupInfo, out ProcessInformation processInformation);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool CreatePipe(out IntPtr readPipe, out IntPtr writePipe, ref SecurityAttributes attributes, uint size);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool SetHandleInformation(IntPtr handle, uint mask, uint flags);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool ReadFile(IntPtr handle, byte[] buffer, uint bytesToRead, out uint bytesRead, IntPtr overlapped);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool PeekNamedPipe(IntPtr handle, IntPtr buffer, uint bufferSize, IntPtr bytesRead, out uint bytesAvailable, IntPtr bytesLeftThisMessage);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool WriteFile(IntPtr handle, byte[] buffer, uint bytesToWrite, out uint bytesWritten, IntPtr overlapped);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool GetExitCodeProcess(IntPtr process, out uint exitCode);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool TerminateProcess(IntPtr process, uint exitCode);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll")] private static extern int CreatePseudoConsole(Coord size, IntPtr input, IntPtr output, uint flags, out IntPtr pseudoConsole);
        [DllImport("kernel32.dll")] private static extern void ClosePseudoConsole(IntPtr pseudoConsole);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool InitializeProcThreadAttributeList(IntPtr attributeList, int attributeCount, int flags, ref IntPtr size);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern bool UpdateProcThreadAttribute(IntPtr attributeList, uint flags, IntPtr attribute, IntPtr value, IntPtr size, IntPtr previousValue, IntPtr returnSize);
        [DllImport("kernel32.dll")] private static extern void DeleteProcThreadAttributeList(IntPtr attributeList);
    }
}
