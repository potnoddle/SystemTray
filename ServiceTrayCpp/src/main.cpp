#include <winsock2.h>
#include <windows.h>
#include <shlwapi.h>
#include <filesystem>
#include "TrayApp.h"
#include "Logger.h"
#include "CliHandler.h"

int WINAPI wWinMain(HINSTANCE hInstance, HINSTANCE, PWSTR, int) {
    // 1. Initialize Logger next to executable
    wchar_t exePath[MAX_PATH]{};
    GetModuleFileNameW(nullptr, exePath, MAX_PATH);
    PathRemoveFileSpecW(exePath);
    std::filesystem::path logFile = std::filesystem::path(exePath) / "service_manager.log";
    Logger::Instance().Init(logFile, LogLevel::Info);

    // 2. Check for CLI or MCP command-line arguments
    int argc = 0;
    wchar_t** argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (argv) {
        bool handled = CliHandler::HandleCommandLine(argc, argv);
        LocalFree(argv);
        if (handled) {
            return 0;
        }
    }

    // 3. Otherwise run GUI System Tray App with Single-Instance Mutex
    HANDLE mutex = CreateMutexW(nullptr, TRUE, L"ServiceManager_SingleInstance");
    if (GetLastError() == ERROR_ALREADY_EXISTS) {
        LOG_INFO("Another ServiceManager instance is already running. Exiting.");
        return 0;
    }

    LOG_INFO("Launching ServiceManager system-tray interface.");
    TrayApp app;
    if (!app.Init(hInstance)) {
        LOG_ERROR("Failed to initialize Service Manager.");
        MessageBoxW(nullptr, L"Failed to initialize Service Manager.", L"Error", MB_ICONERROR);
        if (mutex) CloseHandle(mutex);
        return 1;
    }

    int ret = app.Run();

    if (mutex) CloseHandle(mutex);
    LOG_INFO("ServiceManager system-tray interface terminated.");
    return ret;
}
