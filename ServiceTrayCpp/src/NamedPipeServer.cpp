#include "NamedPipeServer.h"
#include "IpcProtocol.h"
#include "Logger.h"
#include <sddl.h>
#include <vector>

NamedPipeServer::NamedPipeServer(RequestHandler handler)
    : handler_(std::move(handler)) {
    hStopEvent_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
}

NamedPipeServer::~NamedPipeServer() {
    Stop();
    if (hStopEvent_) {
        CloseHandle(hStopEvent_);
        hStopEvent_ = nullptr;
    }
}

bool NamedPipeServer::Start() {
    if (running_.load()) return true;

    running_.store(true);
    ResetEvent(hStopEvent_);
    workerThread_ = std::thread(&NamedPipeServer::ServerWorker, this);
    LOG_INFO("Named Pipe IPC Server started on " + std::string(IpcProtocol::PIPE_NAME == nullptr ? "" : "\\\\.\\pipe\\ServiceManager"));
    return true;
}

void NamedPipeServer::Stop() {
    if (!running_.load()) return;

    running_.store(false);
    if (hStopEvent_) {
        SetEvent(hStopEvent_);
    }

    // Connect a dummy client to wake up any pending ConnectNamedPipe if needed
    HANDLE hWake = CreateFileW(
        IpcProtocol::PIPE_NAME,
        GENERIC_READ | GENERIC_WRITE,
        0, nullptr, OPEN_EXISTING, 0, nullptr
    );
    if (hWake != INVALID_HANDLE_VALUE) {
        CloseHandle(hWake);
    }

    if (workerThread_.joinable()) {
        workerThread_.join();
    }
    LOG_INFO("Named Pipe IPC Server stopped.");
}

void NamedPipeServer::ServerWorker() {
    while (running_.load()) {
        PSECURITY_DESCRIPTOR pSD = nullptr;
        SECURITY_ATTRIBUTES sa{};
        SECURITY_ATTRIBUTES* pSA = nullptr;
        // Restrict pipe access strictly to the Owner (current user)
        if (ConvertStringSecurityDescriptorToSecurityDescriptorW(
                L"D:P(A;;GA;;;OW)", SDDL_REVISION_1, &pSD, nullptr)) {
            sa.nLength = sizeof(SECURITY_ATTRIBUTES);
            sa.lpSecurityDescriptor = pSD;
            sa.bInheritHandle = FALSE;
            pSA = &sa;
        } else {
            LOG_WARN("Failed to create owner-only pipe security descriptor (error " + std::to_string(GetLastError()) + ")");
        }

        HANDLE hPipe = CreateNamedPipeW(
            IpcProtocol::PIPE_NAME,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536, // out buffer size
            65536, // in buffer size
            5000,  // default timeout ms
            pSA
        );

        if (pSD) {
            LocalFree(pSD);
        }

        if (hPipe == INVALID_HANDLE_VALUE) {
            DWORD err = GetLastError();
            LOG_ERROR("CreateNamedPipe failed with error: " + std::to_string(err));
            Sleep(500);
            continue;
        }

        OVERLAPPED ovConnect{};
        ovConnect.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);

        BOOL connected = ConnectNamedPipe(hPipe, &ovConnect);
        if (!connected) {
            DWORD err = GetLastError();
            if (err == ERROR_IO_PENDING) {
                HANDLE events[2] = { ovConnect.hEvent, hStopEvent_ };
                DWORD wait = WaitForMultipleObjects(2, events, FALSE, INFINITE);
                if (wait == WAIT_OBJECT_0) {
                    connected = TRUE;
                } else {
                    // Stop event or wait failed
                    CancelIo(hPipe);
                    CloseHandle(ovConnect.hEvent);
                    CloseHandle(hPipe);
                    break;
                }
            } else if (err == ERROR_PIPE_CONNECTED) {
                connected = TRUE;
            }
        }

        CloseHandle(ovConnect.hEvent);

        if (connected && running_.load()) {
            std::vector<char> buffer(65536);
            DWORD bytesRead = 0;
            OVERLAPPED ovRead{};
            ovRead.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);

            BOOL readOk = ReadFile(hPipe, buffer.data(), static_cast<DWORD>(buffer.size() - 1), &bytesRead, &ovRead);
            if (!readOk && GetLastError() == ERROR_IO_PENDING) {
                HANDLE readEvents[2] = { ovRead.hEvent, hStopEvent_ };
                DWORD wait = WaitForMultipleObjects(2, readEvents, FALSE, 5000);
                if (wait == WAIT_OBJECT_0) {
                    GetOverlappedResult(hPipe, &ovRead, &bytesRead, FALSE);
                    readOk = TRUE;
                }
            }
            CloseHandle(ovRead.hEvent);

            if (readOk && bytesRead > 0) {
                buffer[bytesRead] = '\0';
                std::string request(buffer.data(), bytesRead);
                LOG_DEBUG("IPC Pipe Request: " + request);

                std::string response = handler_ ? handler_(request) : "{\"status\":\"error\",\"error\":\"No handler\"}";
                LOG_DEBUG("IPC Pipe Response: " + response);

                DWORD bytesWritten = 0;
                OVERLAPPED ovWrite{};
                ovWrite.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
                WriteFile(hPipe, response.data(), static_cast<DWORD>(response.size()), &bytesWritten, &ovWrite);
                WaitForSingleObject(ovWrite.hEvent, 5000);
                CloseHandle(ovWrite.hEvent);
                FlushFileBuffers(hPipe);
            }

            DisconnectNamedPipe(hPipe);
        }

        CloseHandle(hPipe);
    }
}
