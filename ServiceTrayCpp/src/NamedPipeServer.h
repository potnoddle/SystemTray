#pragma once

#include <windows.h>
#include <string>
#include <functional>
#include <thread>
#include <atomic>

class NamedPipeServer {
public:
    using RequestHandler = std::function<std::string(const std::string& requestJson)>;

    NamedPipeServer(RequestHandler handler);
    ~NamedPipeServer();

    bool Start();
    void Stop();

private:
    void ServerWorker();

    RequestHandler handler_;
    std::thread workerThread_;
    HANDLE hStopEvent_ = nullptr;
    std::atomic<bool> running_{false};
};
