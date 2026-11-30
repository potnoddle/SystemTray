#include "NamedPipeClient.h"
#include "IpcProtocol.h"
#include "Logger.h"
#include <windows.h>
#include <vector>

namespace NamedPipeClient {

bool IsServerAvailable() {
    return WaitNamedPipeW(IpcProtocol::PIPE_NAME, 100) != FALSE;
}

bool SendRequest(const std::string& requestJson, std::string& outResponse, DWORD timeoutMs) {
    if (!WaitNamedPipeW(IpcProtocol::PIPE_NAME, timeoutMs)) {
        outResponse = "{\"status\":\"error\",\"error\":\"ServiceManager tray application is not running or pipe is busy.\"}";
        return false;
    }

    HANDLE hPipe = CreateFileW(
        IpcProtocol::PIPE_NAME,
        GENERIC_READ | GENERIC_WRITE,
        0,
        nullptr,
        OPEN_EXISTING,
        0,
        nullptr
    );

    if (hPipe == INVALID_HANDLE_VALUE) {
        DWORD err = GetLastError();
        outResponse = "{\"status\":\"error\",\"error\":\"Failed to open named pipe (error " + std::to_string(err) + ")\"}";
        return false;
    }

    DWORD mode = PIPE_READMODE_MESSAGE;
    SetNamedPipeHandleState(hPipe, &mode, nullptr, nullptr);

    DWORD bytesWritten = 0;
    BOOL writeOk = WriteFile(
        hPipe,
        requestJson.data(),
        static_cast<DWORD>(requestJson.size()),
        &bytesWritten,
        nullptr
    );

    if (!writeOk) {
        CloseHandle(hPipe);
        outResponse = "{\"status\":\"error\",\"error\":\"Failed to write to named pipe\"}";
        return false;
    }

    std::vector<char> buffer(65536);
    DWORD bytesRead = 0;
    BOOL readOk = ReadFile(
        hPipe,
        buffer.data(),
        static_cast<DWORD>(buffer.size() - 1),
        &bytesRead,
        nullptr
    );

    CloseHandle(hPipe);

    if (!readOk || bytesRead == 0) {
        outResponse = "{\"status\":\"error\",\"error\":\"Failed to read response from named pipe\"}";
        return false;
    }

    buffer[bytesRead] = '\0';
    outResponse.assign(buffer.data(), bytesRead);
    return true;
}

} // namespace NamedPipeClient
