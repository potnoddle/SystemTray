using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.Json;
using Microsoft.Win32.SafeHandles;

namespace ServiceTrayNet;

public static class CliHandler
{
    private const int ATTACH_PARENT_PROCESS = -1;
    private const int STD_OUTPUT_HANDLE = -11;
    private const uint FILE_TYPE_DISK = 0x0001;
    private const uint FILE_TYPE_PIPE = 0x0003;

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AttachConsole(int dwProcessId);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr GetStdHandle(int nStdHandle);

    [DllImport("kernel32.dll")]
    private static extern uint GetFileType(IntPtr hFile);

    private static void EnsureConsole()
    {
        var hStdOut = GetStdHandle(STD_OUTPUT_HANDLE);
        uint fileType = (hStdOut != IntPtr.Zero && hStdOut != new IntPtr(-1)) ? GetFileType(hStdOut) : 0;

        if (fileType != FILE_TYPE_PIPE && fileType != FILE_TYPE_DISK)
        {
            if (AttachConsole(ATTACH_PARENT_PROCESS))
            {
                var stdOutStream = Console.OpenStandardOutput();
                Console.SetOut(new StreamWriter(stdOutStream) { AutoFlush = true });
                var stdErrStream = Console.OpenStandardError();
                Console.SetError(new StreamWriter(stdErrStream) { AutoFlush = true });
            }
        }
    }

    public static bool HandleCommandLine(string[] args)
    {
        if (args.Length == 0) return false;

        if (args.Any(a => a == "--mcp"))
        {
            McpServer.RunStdioServer();
            return true;
        }

        EnsureConsole();

        bool jsonOutput = args.Any(a => a == "--json");
        string? pipeReq = null;
        string? actionName = null;

        for (int i = 0; i < args.Length; i++)
        {
            string a = args[i];
            if (a == "-h" || a == "--help" || a == "/?")
            {
                PrintHelp();
                return true;
            }
            else if (a == "--list")
            {
                actionName = IpcProtocol.CmdList;
                pipeReq = "{\"action\":\"list\"}";
                break;
            }
            else if (a == "--status")
            {
                actionName = IpcProtocol.CmdStatus;
                pipeReq = "{\"action\":\"status\"}";
                break;
            }
            else if (a == "--reload")
            {
                actionName = IpcProtocol.CmdReload;
                pipeReq = "{\"action\":\"reload\"}";
                break;
            }
            else if (a == "--start" && i + 1 < args.Length)
            {
                actionName = IpcProtocol.CmdStart;
                pipeReq = JsonSerializer.Serialize(new { action = "start", service = args[++i] });
                break;
            }
            else if (a == "--stop" && i + 1 < args.Length)
            {
                actionName = IpcProtocol.CmdStop;
                pipeReq = JsonSerializer.Serialize(new { action = "stop", service = args[++i] });
                break;
            }
            else if (a == "--restart" && i + 1 < args.Length)
            {
                actionName = IpcProtocol.CmdRestart;
                pipeReq = JsonSerializer.Serialize(new { action = "restart", service = args[++i] });
                break;
            }
            else if (a == "--start-group" && i + 1 < args.Length)
            {
                actionName = IpcProtocol.CmdStartGroup;
                pipeReq = JsonSerializer.Serialize(new { action = "start_group", group = args[++i] });
                break;
            }
            else if (a == "--stop-group" && i + 1 < args.Length)
            {
                actionName = IpcProtocol.CmdStopGroup;
                pipeReq = JsonSerializer.Serialize(new { action = "stop_group", group = args[++i] });
                break;
            }
        }

        if (pipeReq == null)
        {
            PrintHelp();
            return true;
        }

        bool ok = NamedPipeClient.SendRequest(pipeReq, out string pipeResp);

        if (jsonOutput)
        {
            Console.WriteLine(pipeResp);
            return true;
        }

        if (!ok)
        {
            using var errDoc = JsonDocument.Parse(pipeResp);
            var errMsg = errDoc.RootElement.TryGetProperty("error", out var e) ? e.GetString() : pipeResp;
            Console.Error.WriteLine($"Error: {errMsg}");
            Console.Error.WriteLine("(Make sure the ServiceTrayNet tray app is running)");
            return true;
        }

        if (actionName == IpcProtocol.CmdList)
        {
            FormatServicesTable(pipeResp);
        }
        else if (actionName == IpcProtocol.CmdStatus)
        {
            using var doc = JsonDocument.Parse(pipeResp);
            var root = doc.RootElement;
            string light = root.TryGetProperty("traffic_light", out var l) ? l.GetString() ?? "" : "";
            int total = root.TryGetProperty("total", out var t) ? t.GetInt32() : 0;
            int running = root.TryGetProperty("running", out var r) ? r.GetInt32() : 0;
            int starting = root.TryGetProperty("starting", out var st) ? st.GetInt32() : 0;
            int stopping = root.TryGetProperty("stopping", out var sp) ? sp.GetInt32() : 0;
            int stopped = root.TryGetProperty("stopped", out var sd) ? sd.GetInt32() : 0;

            Console.WriteLine();
            Console.WriteLine("ServiceManager Status:");
            Console.WriteLine($"  Traffic Light : {light}");
            Console.WriteLine($"  Running       : {running} / {total}");
            Console.WriteLine($"  Starting      : {starting}");
            Console.WriteLine($"  Stopping      : {stopping}");
            Console.WriteLine($"  Stopped       : {stopped}");
            Console.WriteLine();
        }
        else
        {
            using var doc = JsonDocument.Parse(pipeResp);
            var root = doc.RootElement;
            string status = root.TryGetProperty("status", out var s) ? s.GetString() ?? "" : "";
            string msg = root.TryGetProperty("message", out var m) ? m.GetString() ?? "" : "";
            if (string.IsNullOrEmpty(msg))
            {
                msg = root.TryGetProperty("error", out var err) ? err.GetString() ?? pipeResp : pipeResp;
            }
            Console.WriteLine($"[{status}] {msg}");
        }

        return true;
    }

    private static void FormatServicesTable(string json)
    {
        Console.WriteLine();
        Console.WriteLine("{0,-34}{1,-20}{2,-12}{3,-8}{4}", "NAME", "GROUP", "STATUS", "PORT", "DETAILS");
        Console.WriteLine(new string('-', 85));

        using var doc = JsonDocument.Parse(json);
        if (doc.RootElement.TryGetProperty("services", out var services) && services.ValueKind == JsonValueKind.Array)
        {
            foreach (var svc in services.EnumerateArray())
            {
                string name = svc.TryGetProperty("name", out var n) ? n.GetString() ?? "" : "";
                string group = svc.TryGetProperty("group", out var g) ? g.GetString() ?? "" : "";
                string state = svc.TryGetProperty("state", out var st) ? st.GetString() ?? "" : "";
                int port = svc.TryGetProperty("port", out var p) ? p.GetInt32() : 0;
                string proc = svc.TryGetProperty("process", out var pr) ? pr.GetString() ?? "" : "";
                string openUrl = svc.TryGetProperty("open", out var op) ? op.GetString() ?? "" : "";

                string dispName = name.Length > 32 ? name.Substring(0, 31) + "~" : name;
                string dispGroup = string.IsNullOrEmpty(group) ? "-" : group;
                string dispPort = port == 0 ? "-" : port.ToString();
                string details = !string.IsNullOrEmpty(proc) ? $"proc: {proc}" : openUrl;

                Console.WriteLine("{0,-34}{1,-20}{2,-12}{3,-8}{4}", dispName, dispGroup, state, dispPort, details);
            }
        }
        Console.WriteLine();
    }

    private static void PrintHelp()
    {
        Console.WriteLine("ServiceTrayNet - Windows System Tray & Service Controller CLI\n");
        Console.WriteLine("Usage: ServiceTrayNet.exe [options]\n");
        Console.WriteLine("Options:");
        Console.WriteLine("  --list                 List all services and their live running states");
        Console.WriteLine("  --status               Show overall status summary (counts & traffic light)");
        Console.WriteLine("  --start <name>         Start a service by name");
        Console.WriteLine("  --stop <name>          Stop a service by name");
        Console.WriteLine("  --restart <name>       Restart a service by name");
        Console.WriteLine("  --start-group <group>  Start all services in a group");
        Console.WriteLine("  --stop-group <group>   Stop all services in a group");
        Console.WriteLine("  --reload               Reload services.yaml configuration");
        Console.WriteLine("  --json                 Output responses in raw JSON (for scripts/tools)");
        Console.WriteLine("  --mcp                  Run as a native Model Context Protocol (MCP) server over stdio");
        Console.WriteLine("  -h, --help             Show this help message\n");
        Console.WriteLine("Without options, ServiceTrayNet launches in the Windows system tray.");
    }
}
