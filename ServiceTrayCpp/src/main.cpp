#include <winsock2.h>
#include <windows.h>
#include "TrayApp.h"

int WINAPI wWinMain(HINSTANCE hInstance, HINSTANCE, PWSTR, int) {
    HANDLE mutex = CreateMutexW(nullptr, TRUE, L"ServiceManager_SingleInstance");
    if (GetLastError() == ERROR_ALREADY_EXISTS) {
        return 0;
    }

    TrayApp app;
    if (!app.Init(hInstance)) {
        MessageBoxW(nullptr, L"Failed to initialize Service Manager.", L"Error", MB_ICONERROR);
        return 1;
    }

    int ret = app.Run();

    if (mutex) CloseHandle(mutex);
    return ret;
}
