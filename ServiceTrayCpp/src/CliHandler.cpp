#include "CliHandler.h"
#include "NamedPipeClient.h"
#include "McpServer.h"
#include "IpcProtocol.h"
#include "JsonHelper.h"
#include "Logger.h"
#include <windows.h>
#include <iostream>
#include <iomanip>
#include <vector>
#include <io.h>
#include <fcntl.h>

namespace CliHandler {

static void EnsureConsole() {
    HANDLE hStdOut = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD fileType = (hStdOut != INVALID_HANDLE_VALUE && hStdOut != nullptr) ? GetFileType(hStdOut) : FILE_TYPE_UNKNOWN;

    if (fileType == FILE_TYPE_PIPE || fileType == FILE_TYPE_DISK) {
        int fd = _open_osfhandle((intptr_t)hStdOut, _O_TEXT);
        if (fd != -1) {
            FILE* fp = _fdopen(fd, "w");
            if (fp) {
                *stdout = *fp;
                setvbuf(stdout, nullptr, _IONBF, 0);
            }
        }
    } else {
        if (AttachConsole(ATTACH_PARENT_PROCESS)) {
            FILE* fpOut;
            FILE* fpErr;
            FILE* fpIn;
            freopen_s(&fpOut, "CONOUT$", "w", stdout);
            freopen_s(&fpErr, "CONOUT$", "w", stderr);
            freopen_s(&fpIn, "CONIN$", "r", stdin);
        }
    }
}

static std::string WStringToUtf8(const std::wstring& w) {
    if (w.empty()) return {};
    int n = WideCharToMultiByte(CP_UTF8, 0, w.data(), (int)w.size(), nullptr, 0, nullptr, nullptr);
    std::string s(n, '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), (int)w.size(), s.data(), n, nullptr, nullptr);
    return s;
}

static void PrintHelp() {
    std::cout << "ServiceManager - Windows System Tray & Service Controller CLI\n\n"
              << "Usage: ServiceManager.exe [options]\n\n"
              << "Options:\n"
              << "  --list                 List all services and their live running states\n"
              << "  --status               Show overall status summary (counts & traffic light)\n"
              << "  --start <name>         Start a service by name\n"
              << "  --stop <name>          Stop a service by name\n"
              << "  --restart <name>       Restart a service by name\n"
              << "  --start-group <group>  Start all services in a group\n"
              << "  --stop-group <group>   Stop all services in a group\n"
              << "  --reload               Reload services.yaml configuration\n"
              << "  --json                 Output responses in raw JSON (for scripts/tools)\n"
              << "  --mcp                  Run as a native Model Context Protocol (MCP) server over stdio\n"
              << "  -h, --help             Show this help message\n\n"
              << "Without options, ServiceManager launches in the Windows system tray.\n";
}

static void FormatServicesTable(const std::string& json) {
    std::cout << "\n"
              << std::left << std::setw(34) << "NAME"
              << std::left << std::setw(20) << "GROUP"
              << std::left << std::setw(12) << "STATUS"
              << std::left << std::setw(8)  << "PORT"
              << "DETAILS\n";
    std::cout << std::string(85, '-') << "\n";

    size_t pos = 0;
    while ((pos = json.find("{\"name\":", pos)) != std::string::npos) {
        size_t endObj = json.find('}', pos);
        if (endObj == std::string::npos) break;

        std::string obj = json.substr(pos, endObj - pos + 1);
        std::string name = JsonHelper::GetStringField(obj, "name");
        std::string group = JsonHelper::GetStringField(obj, "group");
        std::string state = JsonHelper::GetStringField(obj, "state");
        std::string portStr = JsonHelper::GetRawField(obj, "port");
        std::string proc = JsonHelper::GetStringField(obj, "process");
        std::string openUrl = JsonHelper::GetStringField(obj, "open");

        std::string details = !proc.empty() ? ("proc: " + proc) : openUrl;

        std::cout << std::left << std::setw(34) << (name.size() > 32 ? name.substr(0, 31) + "~" : name)
                  << std::left << std::setw(20) << (group.empty() ? "-" : group)
                  << std::left << std::setw(12) << state
                  << std::left << std::setw(8)  << (portStr == "0" ? "-" : portStr)
                  << details << "\n";

        pos = endObj + 1;
    }
    std::cout << "\n";
}

bool HandleCommandLine(int argc, wchar_t* argv[]) {
    if (argc <= 1) return false;

    std::vector<std::wstring> args;
    for (int i = 1; i < argc; ++i) {
        args.emplace_back(argv[i]);
    }

    // Check for --mcp first (no console attachment needed, works on standard stdio)
    for (const auto& a : args) {
        if (a == L"--mcp") {
            McpServer::RunStdioServer();
            return true;
        }
    }

    EnsureConsole();

    bool jsonOutput = false;
    for (const auto& a : args) {
        if (a == L"--json") jsonOutput = true;
    }

    std::string pipeReq;

    for (size_t i = 0; i < args.size(); ++i) {
        const auto& a = args[i];

        if (a == L"-h" || a == L"--help" || a == L"/?") {
            PrintHelp();
            return true;
        }
        else if (a == L"--list") {
            pipeReq = "{\"action\":\"list\"}";
            break;
        }
        else if (a == L"--status") {
            pipeReq = "{\"action\":\"status\"}";
            break;
        }
        else if (a == L"--reload") {
            pipeReq = "{\"action\":\"reload\"}";
            break;
        }
        else if (a == L"--start" && i + 1 < args.size()) {
            std::string name = WStringToUtf8(args[++i]);
            pipeReq = "{\"action\":\"start\",\"service\":\"" + JsonHelper::Escape(name) + "\"}";
            break;
        }
        else if (a == L"--stop" && i + 1 < args.size()) {
            std::string name = WStringToUtf8(args[++i]);
            pipeReq = "{\"action\":\"stop\",\"service\":\"" + JsonHelper::Escape(name) + "\"}";
            break;
        }
        else if (a == L"--restart" && i + 1 < args.size()) {
            std::string name = WStringToUtf8(args[++i]);
            pipeReq = "{\"action\":\"restart\",\"service\":\"" + JsonHelper::Escape(name) + "\"}";
            break;
        }
        else if (a == L"--start-group" && i + 1 < args.size()) {
            std::string group = WStringToUtf8(args[++i]);
            pipeReq = "{\"action\":\"start_group\",\"group\":\"" + JsonHelper::Escape(group) + "\"}";
            break;
        }
        else if (a == L"--stop-group" && i + 1 < args.size()) {
            std::string group = WStringToUtf8(args[++i]);
            pipeReq = "{\"action\":\"stop_group\",\"group\":\"" + JsonHelper::Escape(group) + "\"}";
            break;
        }
    }

    if (pipeReq.empty()) {
        PrintHelp();
        return true;
    }

    std::string pipeResp;
    bool ok = NamedPipeClient::SendRequest(pipeReq, pipeResp);

    if (jsonOutput) {
        std::cout << pipeResp << "\n" << std::flush;
        return true;
    }

    if (!ok) {
        std::cerr << "Error: " << JsonHelper::GetStringField(pipeResp, "error") << "\n"
                  << "(Make sure the ServiceManager tray app is running)\n";
        return true;
    }

    std::string action = JsonHelper::GetStringField(pipeReq, "action");
    if (action == "list") {
        FormatServicesTable(pipeResp);
    } else if (action == "status") {
        std::string light = JsonHelper::GetStringField(pipeResp, "traffic_light");
        std::string total = JsonHelper::GetRawField(pipeResp, "total");
        std::string running = JsonHelper::GetRawField(pipeResp, "running");
        std::string starting = JsonHelper::GetRawField(pipeResp, "starting");
        std::string stopping = JsonHelper::GetRawField(pipeResp, "stopping");
        std::string stopped = JsonHelper::GetRawField(pipeResp, "stopped");
        std::cout << "\nServiceManager Status:\n"
                  << "  Traffic Light : " << light << "\n"
                  << "  Running       : " << running << " / " << total << "\n"
                  << "  Starting      : " << starting << "\n"
                  << "  Stopping      : " << stopping << "\n"
                  << "  Stopped       : " << stopped << "\n\n" << std::flush;
    } else {
        std::string status = JsonHelper::GetStringField(pipeResp, "status");
        std::string msg = JsonHelper::GetStringField(pipeResp, "message");
        if (msg.empty()) msg = pipeResp;
        std::cout << "[" << status << "] " << msg << "\n" << std::flush;
    }

    return true;
}

} // namespace CliHandler
